//! The settings window. It lives in its own process, so closing it frees everything.

mod discover;
mod loader;
mod theme;
mod wallpaper;

use crate::config::{Assignment, Config, data_dir, media_kind};
use crate::geometry::Fit;
use crate::i18n::{Strings, strings};
use crate::monitors::{self, Monitor};
use crate::platform;
use eframe::egui::{self, *};
use loader::{Loader, Problem};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use theme::*;
use wallpaper::paint_media;

const TOAST: Duration = Duration::from_secs(5);
const TILE: Vec2 = vec2(188.0, 142.0);

enum Item {
    Loading,
    Ready(Option<TextureHandle>),
    Failed(&'static str),
}

/// What the wallpaper page shows next to the screens.
#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Library,
    Discover,
}

struct Toast {
    text: String,
    bad: bool,
    until: Instant,
}

struct App {
    s: &'static Strings,
    dir: PathBuf,
    config: Config,
    monitors: Vec<Monitor>,
    monitors_checked: Instant,
    /// Ids of the monitors that "apply" will change.
    chosen: BTreeSet<String>,
    media: Option<PathBuf>,
    fit: Fit,
    items: HashMap<PathBuf, Item>,
    loader: Loader,
    picked: (Sender<Vec<PathBuf>>, Receiver<Vec<PathBuf>>),
    autostart: bool,
    toast: Option<Toast>,
    view: View,
    discover: discover::State,
}

pub fn run() -> eframe::Result {
    let icon = image::load_from_memory(include_bytes!("../../assets/icon.png")).ok().map(|i| {
        let i = i.into_rgba8();
        IconData { width: i.width(), height: i.height(), rgba: i.into_raw() }
    });
    let mut viewport = ViewportBuilder::default()
        .with_inner_size([1040.0, 780.0])
        .with_min_inner_size([760.0, 560.0])
        .with_drag_and_drop(true);
    if let Some(icon) = icon {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(
        "UMTDesk",
        options,
        Box::new(|cc| {
            theme::install(&cc.egui_ctx)?;
            Ok(Box::new(App::new(&cc.egui_ctx, data_dir())))
        }),
    )
}

impl App {
    fn new(ctx: &Context, dir: PathBuf) -> Self {
        let config = Config::load(&dir);
        let monitors = monitors::list();
        let chosen: BTreeSet<String> = monitors.iter().map(|m| m.id.clone()).collect();
        let fit = monitors.iter().find_map(|m| config.monitors.get(&m.id)).map_or(Fit::Fill, |a| a.fit);
        let mut app = Self {
            s: strings(),
            dir,
            monitors,
            monitors_checked: Instant::now(),
            chosen,
            media: None,
            fit,
            items: HashMap::new(),
            loader: Loader::new(ctx.clone()),
            picked: channel(),
            autostart: platform::autostart_enabled(),
            toast: None,
            view: View::Library,
            discover: discover::State::new(ctx.clone()),
            config,
        };
        let known: Vec<PathBuf> =
            app.config.library.iter().chain(app.config.monitors.values().map(|a| &a.path)).cloned().collect();
        for path in known {
            app.request(path);
        }
        app
    }

    fn request(&mut self, path: PathBuf) {
        if !matches!(self.items.get(&path), Some(Item::Loading | Item::Ready(_))) {
            self.items.insert(path.clone(), Item::Loading);
            self.loader.request(path);
        }
    }

    fn say(&mut self, text: impl Into<String>, bad: bool) {
        self.toast = Some(Toast { text: text.into(), bad, until: Instant::now() + TOAST });
    }

    fn add(&mut self, files: Vec<PathBuf>) {
        let mut last = None;
        for path in files {
            if media_kind(&path).is_none() {
                self.say(format!("{}: {}", platform::file_name(&path), self.s.unsupported), true);
                continue;
            }
            self.config.remember(path.clone());
            self.request(path.clone());
            last = Some(path);
        }
        if last.is_some() {
            self.media = last;
            self.save();
        }
    }

    fn save(&mut self) -> bool {
        let result = self.config.save(&self.dir);
        if let Err(e) = &result {
            self.say(format!("{}: {e}", self.s.save_failed), true);
        }
        result.is_ok()
    }

    fn save_and_notify(&mut self) -> bool {
        if !self.save() {
            return false;
        }
        if let Err(e) = platform::notify_engine() {
            self.say(e.to_string(), true);
            return false;
        }
        true
    }

    fn assigned(&self, monitor: &str) -> Option<&Path> {
        self.config.monitors.get(monitor).map(|a| a.path.as_path())
    }

    /// What a chosen monitor would show after "apply".
    fn pending(&self, monitor: &str) -> Option<&Path> {
        self.media.as_deref().or_else(|| self.assigned(monitor))
    }

    fn can_apply(&self) -> bool {
        let mut paths = self.chosen.iter().filter_map(|id| self.pending(id)).peekable();
        paths.peek().is_some() && paths.all(|p| matches!(self.items.get(p), Some(Item::Ready(_))))
    }

    fn apply(&mut self) {
        for id in self.chosen.clone() {
            if let Some(path) = self.pending(&id).map(Path::to_path_buf) {
                self.config.monitors.insert(id, Assignment { path, fit: self.fit });
            }
        }
        if self.save_and_notify() {
            self.say(self.s.applied, false);
        }
    }

    fn clear_chosen(&mut self) {
        for id in &self.chosen {
            self.config.monitors.remove(id);
        }
        self.media = None;
        if self.save_and_notify() {
            self.say(self.s.removed, false);
        }
    }

    fn forget(&mut self, path: &Path) {
        self.config.library.retain(|p| p != path);
        if self.media.as_deref() == Some(path) {
            self.media = None;
        }
        self.save();
    }

    fn open_picker(&self, ctx: &Context) {
        let (tx, ctx, label) = (self.picked.0.clone(), ctx.clone(), self.s.media_filter);
        std::thread::spawn(move || {
            use windows::Win32::System::Com::*;
            // SAFETY: paired initialisation on this thread; the dialog needs an STA.
            unsafe {
                let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                if let Ok(files) = platform::pick_files(label) {
                    let _ = tx.send(files);
                    ctx.request_repaint();
                }
                if com.is_ok() {
                    CoUninitialize();
                }
            }
        });
    }

    fn receive(&mut self, ctx: &Context) {
        while let Ok(done) = self.loader.results.try_recv() {
            let item = match done.result {
                Ok(image) => Item::Ready(image.map(|image| {
                    ctx.load_texture(done.path.to_string_lossy(), image, TextureOptions::LINEAR)
                })),
                Err(problem) => {
                    let text = match problem {
                        Problem::Missing => self.s.missing,
                        Problem::Unsupported => self.s.unsupported,
                        Problem::CannotOpen => self.s.no_codec,
                    };
                    if self.media.as_deref() == Some(&*done.path) {
                        self.say(format!("{}: {text}", platform::file_name(&done.path)), true);
                    }
                    Item::Failed(text)
                }
            };
            self.items.insert(done.path, item);
        }
        self.receive_discover(ctx);
        while let Ok(files) = self.picked.1.try_recv() {
            self.add(files);
        }
        let dropped: Vec<PathBuf> =
            ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if !dropped.is_empty() {
            self.add(dropped);
        }
        if self.monitors_checked.elapsed() > Duration::from_secs(1) {
            self.monitors_checked = Instant::now();
            let now = monitors::list();
            if now != self.monitors {
                self.chosen.retain(|id| now.iter().any(|m| m.id == *id));
                if self.chosen.is_empty() {
                    self.chosen = now.iter().map(|m| m.id.clone()).collect();
                }
                self.monitors = now;
            }
        }
        if let Some(t) = &self.toast {
            match t.until.checked_duration_since(Instant::now()) {
                Some(left) => ctx.request_repaint_after(left),
                None => self.toast = None,
            }
        }
    }

    fn overlays(&self, ctx: &Context) {
        let area = ctx.content_rect();
        let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("overlay")));
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            painter.rect_filled(area, 0.0, Color32::from_black_alpha(200));
            painter.rect_stroke(area.shrink(14.0), 14.0, Stroke::new(3.0, ACCENT), StrokeKind::Inside);
            painter.text(area.center(), Align2::CENTER_CENTER, self.s.drop_here, bold(26.0), TEXT);
        } else if let Some(toast) = &self.toast {
            let color = if toast.bad { DANGER } else { TEXT };
            let galley =
                painter.layout(toast.text.clone(), FontId::proportional(14.0), color, area.width() * 0.6);
            let size = galley.size() + vec2(32.0, 22.0);
            let rect = Rect::from_center_size(area.center_bottom() - vec2(0.0, 24.0 + size.y / 2.0), size);
            painter.rect(
                rect,
                RADIUS,
                RAISED,
                Stroke::new(1.0, if toast.bad { DANGER } else { ACCENT }),
                StrokeKind::Inside,
            );
            painter.galley(rect.min + vec2(16.0, 11.0), galley, color);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.receive(&ctx);
        egui::Panel::right("side")
            .exact_size(340.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(SURFACE).inner_margin(Margin::same(20)))
            .show(ui, |ui| {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.side(ui));
            });
        CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(Margin::same(20)))
            .show(ui, |ui| self.wallpapers(ui));
        self.overlays(&ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[derive(Debug)]
    struct Dropped(PathBuf);
    impl egui::DroppedFile for Dropped {
        fn path(&self) -> &Path {
            &self.0
        }
        fn bytes(&self) -> Result<Vec<u8>, String> {
            Err("not needed".into())
        }
    }

    fn frame(app: &mut App, ctx: &Context, files: &[&Path]) {
        let dropped_files =
            files.iter().map(|p| Arc::new(Dropped(p.to_path_buf())) as egui::DroppedFileHandle).collect();
        let input = RawInput {
            dropped_files,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            app.receive(ui.ctx());
            app.library(ui);
        });
        output.textures_delta.clear();
    }

    #[test]
    fn dropping_files_adds_selects_and_checks_them() {
        let dir = std::env::temp_dir().join(format!("umt-drop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let photo = dir.join("çiçek.png");
        image::RgbImage::new(4, 4).save(&photo).unwrap();

        let ctx = Context::default();
        theme::install(&ctx).unwrap();
        let mut app = App::new(&ctx, dir.clone());
        frame(&mut app, &ctx, &[&photo, Path::new(r"C:\virus.exe")]);

        assert_eq!(app.config.library, std::slice::from_ref(&photo));
        assert_eq!(app.media.as_deref(), Some(photo.as_path()));
        assert!(app.toast.as_ref().is_some_and(|t| t.bad), "unsupported file is reported");
        assert_eq!(Config::load(&dir).library, std::slice::from_ref(&photo), "library is saved");

        let deadline = Instant::now() + Duration::from_secs(10);
        while !matches!(app.items.get(&photo), Some(Item::Ready(_))) {
            assert!(Instant::now() < deadline, "file was never checked");
            std::thread::sleep(Duration::from_millis(20));
            frame(&mut app, &ctx, &[]);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
