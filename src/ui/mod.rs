//! The settings window. It lives in its own process, so closing it frees everything.

mod cursor;
mod discover;
mod loader;
mod snow;
mod snowfall;
mod theme;
mod wallpaper;

use crate::config::{ANIMATION_EXT, Assignment, Config, PHOTO_EXT, VIDEO_EXT, data_dir, media_kind};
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
const RAIL_WIDTH: f32 = 96.0;
const SIDE_WIDTH: f32 = 340.0;
const TILE: Vec2 = vec2(188.0, 142.0);

enum Item {
    Loading,
    Ready(Option<TextureHandle>),
    Failed(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Wallpaper,
    Cursor,
    Snow,
}

type Picked = (Tab, Vec<PathBuf>);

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
    /// Files from the system dialog, and the page that asked for them.
    picked: (Sender<Picked>, Receiver<Picked>),
    autostart: bool,
    toast: Option<Toast>,
    tab: Tab,
    view: View,
    cursor: cursor::State,
    discover: discover::State,
    snowfall: snowfall::Snowfall,
    snow_picture: Option<TextureHandle>,
}

pub fn run() -> eframe::Result {
    let icon = image::load_from_memory(include_bytes!("../../assets/icon.png")).ok().map(|i| {
        let i = i.into_rgba8();
        IconData { width: i.width(), height: i.height(), rgba: i.into_raw() }
    });
    let mut viewport = ViewportBuilder::default()
        .with_inner_size([1140.0, 780.0])
        .with_min_inner_size([860.0, 560.0])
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
            tab: Tab::Wallpaper,
            view: View::Library,
            cursor: cursor::State::default(),
            discover: discover::State::new(ctx.clone()),
            snowfall: snowfall::Snowfall::default(),
            snow_picture: None,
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

    fn add_to(&mut self, tab: Tab, files: Vec<PathBuf>) {
        match tab {
            Tab::Wallpaper => self.add(files),
            Tab::Cursor => self.add_cursors(files),
            Tab::Snow => {}
        }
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
        let (tx, ctx, tab) = (self.picked.0.clone(), ctx.clone(), self.tab);
        let (label, extensions) = match tab {
            Tab::Wallpaper => (self.s.media_filter, [VIDEO_EXT, ANIMATION_EXT, PHOTO_EXT].concat()),
            Tab::Cursor => (self.s.cursor_filter, vec!["cur", "ani", "png"]),
            Tab::Snow => return,
        };
        std::thread::spawn(move || {
            use windows::Win32::System::Com::*;
            // SAFETY: paired initialisation on this thread; the dialog needs an STA.
            unsafe {
                let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                if let Ok(files) = platform::pick_files(label, &extensions) {
                    let _ = tx.send((tab, files));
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
        while let Ok((tab, files)) = self.picked.1.try_recv() {
            self.add_to(tab, files);
        }
        let dropped: Vec<PathBuf> =
            ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if !dropped.is_empty() {
            self.add_to(self.tab, dropped);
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

    fn rail(&mut self, ui: &mut Ui) {
        let s = self.s;
        ui.spacing_mut().item_spacing.y = 6.0;
        let tabs = [(Tab::Wallpaper, s.tab_wallpaper), (Tab::Cursor, s.tab_cursor), (Tab::Snow, s.tab_snow)];
        for (tab, label) in tabs {
            let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::click());
            let selected = self.tab == tab;
            if selected || response.hovered() {
                ui.painter().rect_filled(rect, RADIUS, if selected { RAISED } else { SURFACE });
            }
            let ink = if selected { ACCENT } else { MUTED };
            let at = rect.center_top() + vec2(0.0, 24.0);
            match tab {
                Tab::Wallpaper => picture_icon(ui.painter(), at, ink),
                Tab::Cursor => cursor_icon(ui.painter(), at, ink),
                Tab::Snow => snow_icon(ui.painter(), at, ink),
            }
            let font = FontId::proportional(12.0);
            let ink = if selected { TEXT } else { MUTED };
            ui.painter().text(rect.center_top() + vec2(0.0, 49.0), Align2::CENTER_CENTER, label, font, ink);
            focus_ring(ui, &response, rect.shrink(3.0));
            response.widget_info(|| WidgetInfo::selected(Role::Tab, true, selected, label));
            if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.tab = tab;
            }
        }
    }

    fn pages(&mut self, ui: &mut Ui) {
        // The panels have no colour of their own, so that snow falls behind their contents.
        let area = ui.max_rect();
        let (rail, side) = (area.left() + RAIL_WIDTH, area.right() - SIDE_WIDTH);
        let p = ui.painter();
        p.rect_filled(area, 0.0, BG);
        p.rect_filled(area.with_max_x(rail), 0.0, RAIL);
        p.rect_filled(area.with_min_x(side), 0.0, SURFACE);
        if self.config.app_snow && self.config.snow.in_app(platform::month()) {
            self.snowfall.show(ui, area);
        }
        egui::Panel::left("rail")
            .exact_size(RAIL_WIDTH)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().inner_margin(Margin::symmetric(8, 16)))
            .show(ui, |ui| self.rail(ui));
        egui::Panel::right("side")
            .exact_size(SIDE_WIDTH)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().inner_margin(Margin::same(20)))
            .show(ui, |ui| {
                ScrollArea::vertical().id_salt(self.tab as u8).auto_shrink(false).show(ui, |ui| {
                    match self.tab {
                        Tab::Wallpaper => self.side(ui),
                        Tab::Cursor => self.cursor_side(ui),
                        Tab::Snow => self.snow_side(ui),
                    }
                });
            });
        CentralPanel::default().frame(Frame::new().inner_margin(Margin::same(20))).show(ui, |ui| match self
            .tab
        {
            Tab::Wallpaper => self.wallpapers(ui),
            Tab::Cursor => self.cursors(ui),
            Tab::Snow => self.snow(ui),
        });
    }

    fn overlays(&self, ctx: &Context) {
        let area = ctx.content_rect();
        let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("overlay")));
        if self.tab != Tab::Snow && ctx.input(|i| !i.raw.hovered_files.is_empty()) {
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
        self.pages(ui);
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
            app.pages(ui);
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

    #[test]
    fn dropped_files_go_to_the_open_tab() {
        let dir = std::env::temp_dir().join(format!("umt-tabs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("Link.png");
        image::RgbaImage::from_pixel(16, 16, image::Rgba([255; 4])).save(&png).unwrap();
        let ctx = Context::default();
        theme::install(&ctx).unwrap();
        let mut app = App::new(&ctx, dir.join("data"));

        app.tab = Tab::Cursor;
        frame(&mut app, &ctx, &[&png]);
        assert_eq!(app.config.cursors, [dir.join("data").join("cursors").join("Link.cur")]);
        assert!(app.config.library.is_empty());
        assert_eq!(
            app.cursor.pending.keys().copied().collect::<Vec<_>>(),
            [crate::cursor::Role::Hand],
            "the role comes from the file name"
        );
        frame(&mut app, &ctx, &[]);

        app.tab = Tab::Wallpaper;
        frame(&mut app, &ctx, &[&png]);
        assert_eq!((app.config.library.len(), app.config.cursors.len()), (1, 1));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
