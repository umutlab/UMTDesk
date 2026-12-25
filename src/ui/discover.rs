//! Browsing online wallpapers. Nothing is requested until the user opens this view.

use super::theme::*;
use super::{App, TILE, paint_media};
use crate::gallery::{self, Category, Page, Remote};
use crate::geometry::Fit;
use crate::net::{self, NetError};
use crate::platform;
use eframe::egui::{self, *};
use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

const MAX_JSON: u64 = 2 * 1024 * 1024;
const MAX_THUMB: u64 = 4 * 1024 * 1024;
const MAX_FILE: u64 = 300 * 1024 * 1024;
const WORKERS: usize = 4;

enum Job {
    Search { generation: u32, url: String },
    Thumb { generation: u32, id: String, url: String },
    Download { item: Remote, dest: PathBuf },
}

pub enum Event {
    Found { generation: u32, result: Result<Page, NetError> },
    Thumb { id: String, image: Option<ColorImage> },
    Saved { id: String, result: Result<PathBuf, NetError> },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Photos,
    Moving,
}

pub struct State {
    ctx: Context,
    jobs: Option<Sender<Job>>,
    events: (Sender<Event>, Receiver<Event>),
    kind: Kind,
    category: Option<Category>,
    text: String,
    /// Raised with every new search, so that late answers to old ones are ignored.
    generation: u32,
    /// The same number, for the threads.
    newest: Arc<AtomicU32>,
    page: u32,
    items: Vec<Remote>,
    more: bool,
    loading: bool,
    problem: Option<NetError>,
    /// `None` while loading or when there is no picture.
    thumbs: HashMap<String, Option<TextureHandle>>,
    saving: HashSet<String>,
}

impl State {
    pub fn new(ctx: Context) -> Self {
        Self {
            ctx,
            jobs: None,
            events: channel(),
            kind: Kind::Photos,
            category: Some(Category::Gaming),
            text: String::new(),
            generation: 0,
            newest: Arc::default(),
            page: 0,
            items: Vec::new(),
            more: false,
            loading: false,
            problem: None,
            thumbs: HashMap::new(),
            saving: HashSet::new(),
        }
    }

    fn send(&mut self, job: Job) {
        let jobs = self.jobs.get_or_insert_with(|| start_workers(&self.ctx, &self.events.0, &self.newest));
        let _ = jobs.send(job);
    }

    fn restart(&mut self) {
        self.generation += 1;
        self.newest.store(self.generation, Ordering::Relaxed);
        self.page = 0;
        self.items.clear();
        self.thumbs.clear();
        self.more = false;
        self.next_page();
    }

    fn next_page(&mut self) {
        self.problem = None;
        if self.kind == Kind::Moving {
            self.page = 1;
            self.items = gallery::catalog(self.category, &self.text);
            self.loading = false;
            return;
        }
        self.loading = true;
        let url = gallery::search_url(self.category, &self.text, self.page + 1);
        self.send(Job::Search { generation: self.generation, url });
    }

    fn found(&mut self, generation: u32, result: Result<Page, NetError>) {
        if generation != self.generation {
            return;
        }
        self.loading = false;
        match result {
            Ok(page) => {
                self.page += 1;
                self.more = page.more;
                // Rankings move between requests, so a picture can come twice.
                for item in page.items {
                    if !self.items.iter().any(|i| i.id == item.id) {
                        self.items.push(item);
                    }
                }
            }
            Err(e) => self.problem = Some(e),
        }
    }
}

/// Whether nobody is interested in the answer any more.
fn is_stale(job: &Job, newest: &AtomicU32) -> bool {
    match job {
        Job::Search { generation, .. } | Job::Thumb { generation, .. } => {
            *generation != newest.load(Ordering::Relaxed)
        }
        Job::Download { .. } => false,
    }
}

/// The threads end by themselves when the window, and with it the sender, is gone.
fn start_workers(ctx: &Context, events: &Sender<Event>, newest: &Arc<AtomicU32>) -> Sender<Job> {
    let (tx, rx) = channel::<Job>();
    let rx = Arc::new(Mutex::new(rx));
    for _ in 0..WORKERS {
        let (rx, events, ctx) = (Arc::clone(&rx), events.clone(), ctx.clone());
        let newest = Arc::clone(newest);
        thread::spawn(move || {
            loop {
                let job = rx.lock().unwrap_or_else(PoisonError::into_inner).recv();
                let Ok(job) = job else { return };
                if is_stale(&job, &newest) {
                    continue;
                }
                if events.send(run(job)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
    }
    tx
}

fn run(job: Job) -> Event {
    match job {
        Job::Search { generation, url } => {
            let result = net::get(&url, MAX_JSON).and_then(|b| gallery::parse(&b).ok_or(NetError::Server));
            Event::Found { generation, result }
        }
        Job::Thumb { id, url, .. } => {
            let image = net::get(&url, MAX_THUMB).ok().and_then(|bytes| decode(&bytes));
            Event::Thumb { id, image }
        }
        Job::Download { item, dest } => {
            let folder = dest.parent().map_or(Ok(()), std::fs::create_dir_all);
            let result = folder
                .map_err(|_| NetError::Disk)
                .and_then(|()| net::download(&item.full, &dest, MAX_FILE, item.sha256.as_deref()))
                .map(|()| dest);
            Event::Saved { id: item.id, result }
        }
    }
}

fn decode(bytes: &[u8]) -> Option<ColorImage> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    reader.limits(limits);
    // A decoder bug must cost one thumbnail, not the worker thread.
    let image = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| reader.decode())).ok()?.ok()?;
    let rgba = image.into_rgba8();
    Some(ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], &rgba))
}

impl App {
    fn net_text(&self, e: NetError) -> &'static str {
        match e {
            NetError::Offline => self.s.net_offline,
            NetError::Busy => self.s.net_busy,
            NetError::Disk => self.s.save_failed,
            NetError::TooLarge | NetError::Refused | NetError::Server => self.s.net_failed,
        }
    }

    pub(super) fn receive_discover(&mut self, ctx: &Context) {
        while let Ok(event) = self.discover.events.1.try_recv() {
            match event {
                Event::Found { generation, result } => self.discover.found(generation, result),
                Event::Thumb { id, image } => {
                    // Not in the map any more: the user searched for something else.
                    if let Some(slot) = self.discover.thumbs.get_mut(&id) {
                        *slot = image.map(|i| ctx.load_texture(id, i, TextureOptions::LINEAR));
                    }
                }
                Event::Saved { id, result } => {
                    self.discover.saving.remove(&id);
                    match result {
                        Ok(path) => {
                            self.add(vec![path]);
                            self.say(self.s.downloaded, false);
                        }
                        Err(e) => self.say(self.net_text(e), true),
                    }
                }
            }
        }
    }

    fn local(&self, item: &Remote) -> PathBuf {
        self.dir.join("downloads").join(item.file_name())
    }

    pub(super) fn discover(&mut self, ui: &mut Ui) {
        let s = self.s;
        let mut changed = self.discover.generation == 0;
        ui.horizontal(|ui| {
            let field = TextEdit::singleline(&mut self.discover.text)
                .hint_text(s.search_hint)
                .char_limit(80)
                .margin(Margin::symmetric(12, 9))
                .desired_width((ui.available_width() - 236.0).max(120.0));
            let response = ui.add(field);
            changed |= response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            ui.scope(|ui| {
                ui.set_max_width(220.0);
                changed |= segmented(
                    ui,
                    &mut self.discover.kind,
                    &[(Kind::Photos, s.photos), (Kind::Moving, s.moving)],
                );
            });
        });
        ui.horizontal_wrapped(|ui| {
            for category in [None].into_iter().chain(Category::ALL.map(Some)) {
                let label = match category {
                    None => s.cat_all,
                    Some(Category::Gaming) => s.cat_gaming,
                    Some(Category::Anime) => s.cat_anime,
                    Some(Category::Nature) => s.cat_nature,
                    Some(Category::Space) => s.cat_space,
                    Some(Category::Cars) => s.cat_cars,
                    Some(Category::Christmas) => s.cat_christmas,
                };
                if chip(ui, label, self.discover.category == category) {
                    self.discover.category = category;
                    changed = true;
                }
            }
        });
        if changed {
            self.discover.restart();
        }
        ui.add_space(4.0);

        ScrollArea::vertical().id_salt(self.discover.generation).auto_shrink(false).show(ui, |ui| {
            let gap = 12.0;
            let columns = (((ui.available_width() + gap) / (TILE.x + gap)) as usize).max(1);
            let width = ((ui.available_width() - gap * (columns - 1) as f32) / columns as f32).floor();
            let size = vec2(width, width * 9.0 / 16.0);
            ui.spacing_mut().item_spacing = vec2(gap, gap);
            let items = self.discover.items.clone();
            for row in items.chunks(columns) {
                ui.horizontal(|ui| {
                    for item in row {
                        self.remote_tile(ui, item, size);
                    }
                });
            }
            self.discover_footer(ui, items.is_empty());
        });
    }

    fn discover_footer(&mut self, ui: &mut Ui, empty: bool) {
        let s = self.s;
        ui.vertical_centered(|ui| {
            if let Some(problem) = self.discover.problem {
                ui.add_space(16.0);
                ui.label(RichText::new(self.net_text(problem)).color(DANGER));
                if ui.button(s.retry).clicked() {
                    self.discover.next_page();
                }
            } else if self.discover.loading {
                ui.add_space(16.0);
                ui.add(Spinner::new().size(24.0).color(MUTED));
            } else if empty {
                ui.add_space(40.0);
                ui.label(RichText::new(s.nothing_found).color(MUTED));
            } else if self.discover.more && ui.button(s.load_more).clicked() {
                self.discover.next_page();
            }
            if !empty && self.discover.kind == Kind::Photos {
                ui.label(RichText::new(s.photo_credit).small().color(MUTED));
            }
        });
    }

    fn remote_tile(&mut self, ui: &mut Ui, item: &Remote, size: Vec2) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        if !ui.is_rect_visible(rect) {
            return;
        }
        if !self.discover.thumbs.contains_key(&item.id) {
            self.discover.thumbs.insert(item.id.clone(), None);
            let generation = self.discover.generation;
            self.discover.send(Job::Thumb { generation, id: item.id.clone(), url: item.thumb.clone() });
        }
        ui.painter().rect_filled(rect, RADIUS, SURFACE);
        if let Some(Some(texture)) = self.discover.thumbs.get(&item.id) {
            paint_media(ui, texture, rect, rect.size(), Fit::Fill, RADIUS);
        }
        let saving = self.discover.saving.contains(&item.id);
        let path = self.local(item);
        let owned = self.config.library.contains(&path);
        let selected = owned && self.media.as_deref() == Some(path.as_path());
        let outline = if selected {
            Stroke::new(3.0, ACCENT)
        } else if response.hovered() {
            Stroke::new(1.0, TEXT)
        } else {
            Stroke::new(1.0, BORDER)
        };
        if response.hovered() || saving || owned {
            let bar = egui::Rect::from_min_max(pos2(rect.left(), rect.bottom() - 30.0), rect.max);
            let round = CornerRadius { sw: RADIUS as u8, se: RADIUS as u8, ..Default::default() };
            ui.painter().rect_filled(bar, round, Color32::from_black_alpha(190));
            let font = FontId::proportional(12.5);
            let at = bar.left_center() + vec2(10.0, 0.0);
            ui.painter().text(at, Align2::LEFT_CENTER, &item.title, font, TEXT);
            let mark = bar.right_center() - vec2(16.0, 0.0);
            if saving {
                Spinner::new()
                    .color(ACCENT)
                    .paint_at(ui, egui::Rect::from_center_size(mark, vec2(16.0, 16.0)));
            } else if owned {
                check(ui.painter(), mark, 5.0, ACCENT);
            }
        }
        ui.painter().rect_stroke(rect, RADIUS, outline, StrokeKind::Inside);
        focus_ring(ui, &response, rect.shrink(5.0));
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &item.title));
        let response = response.on_hover_cursor(CursorIcon::PointingHand);
        if response.clicked() && !saving {
            if path.is_file() {
                self.add(vec![path]);
            } else {
                self.discover.saving.insert(item.id.clone());
                self.discover.send(Job::Download { item: item.clone(), dest: path });
            }
        }
        response.context_menu(|ui| {
            if ui.button(self.s.open_source).clicked() {
                platform::open_page(&item.source);
                ui.close();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(ids: &[&str]) -> Page {
        let items = ids
            .iter()
            .map(|id| Remote {
                sha256: None,
                id: (*id).into(),
                title: String::new(),
                thumb: String::new(),
                full: "x.jpg".into(),
                source: String::new(),
                size: (1, 1),
            })
            .collect();
        Page { items, more: true }
    }

    #[test]
    fn late_answers_and_repeats_are_ignored() {
        let mut state = State::new(Context::default());
        state.generation = 2;
        state.loading = true;
        state.found(1, Ok(page(&["old"])));
        assert!(state.items.is_empty() && state.loading, "answer to a previous search");
        state.found(2, Ok(page(&["a", "b"])));
        state.found(2, Ok(page(&["b", "c"])));
        assert_eq!(state.items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
    }

    #[test]
    fn pictures_of_an_older_search_are_not_loaded_any_more() {
        let newest = AtomicU32::new(3);
        let job = |generation| Job::Thumb { generation, id: "a".into(), url: String::new() };
        assert!(is_stale(&job(2), &newest) && !is_stale(&job(3), &newest));
        let search = Job::Search { generation: 2, url: String::new() };
        assert!(is_stale(&search, &newest), "nobody waits for its answer either");
    }

    #[test]
    fn a_failed_page_keeps_what_is_shown_and_can_be_retried() {
        let mut state = State::new(Context::default());
        state.found(0, Ok(page(&["a"])));
        state.found(0, Err(NetError::Busy));
        assert_eq!((state.items.len(), state.page, state.problem), (1, 1, Some(NetError::Busy)));
    }

    #[test]
    #[ignore = "needs the internet: cargo test -- --ignored"]
    fn wallhaven_answers_and_its_pictures_open() {
        let url = gallery::search_url(Some(Category::Gaming), "", 1);
        let Event::Found { result, .. } = run(Job::Search { generation: 1, url }) else { panic!() };
        let page = result.unwrap();
        assert!(page.items.len() > 10 && page.more, "{} items", page.items.len());
        let item = page.items[0].clone();
        let Event::Thumb { image, .. } =
            run(Job::Thumb { generation: 1, id: item.id.clone(), url: item.thumb.clone() })
        else {
            panic!()
        };
        assert!(image.is_some());
        let dir = std::env::temp_dir().join(format!("umt-live-{}", std::process::id()));
        let dest = dir.join(item.file_name());
        let Event::Saved { result, .. } = run(Job::Download { item, dest: dest.clone() }) else { panic!() };
        assert_eq!(result.as_deref(), Ok(dest.as_path()));
        assert!(crate::media::probe(&dest).is_ok());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
