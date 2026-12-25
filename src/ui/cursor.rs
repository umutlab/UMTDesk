//! The cursor page: the user's cursor files, and which Windows cursor each one replaces.

use super::theme::*;
use super::{App, platform};
use crate::cursor::{self, Problem, Role, Tip};
use crate::i18n::Strings;
use eframe::egui::{self, *};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

const PREVIEW: u32 = 64;
const CARD: f32 = 116.0;

pub struct State {
    role: Role,
    /// Chosen but not applied yet.
    pub(super) pending: BTreeMap<Role, PathBuf>,
    /// What Windows uses now; read again after every change.
    current: Option<BTreeMap<Role, PathBuf>>,
    pictures: HashMap<PathBuf, Option<TextureHandle>>,
    tip: Tip,
}

impl Default for State {
    fn default() -> Self {
        Self {
            role: Role::Arrow,
            pending: BTreeMap::new(),
            current: None,
            pictures: HashMap::new(),
            tip: Tip::TopLeft,
        }
    }
}

impl State {
    fn picture(&mut self, ctx: &Context, path: &Path) -> Option<TextureHandle> {
        self.load(ctx, path, || cursor::preview(path, PREVIEW))
    }

    fn builtin(&mut self, ctx: &Context, role: Role) -> Option<TextureHandle> {
        let name = format!("builtin {role:?}");
        self.load(ctx, Path::new(&name), || cursor::preview_builtin(role, PREVIEW))
    }

    fn load(
        &mut self,
        ctx: &Context,
        path: &Path,
        draw: impl FnOnce() -> Option<image::RgbaImage>,
    ) -> Option<TextureHandle> {
        let load = || {
            let image = cursor::centered(&draw()?);
            let side = PREVIEW as usize;
            let image = ColorImage::from_rgba_unmultiplied([side, side], &image);
            Some(ctx.load_texture(path.to_string_lossy(), image, TextureOptions::LINEAR))
        };
        self.pictures.entry(path.into()).or_insert_with(load).clone()
    }

    fn current(&mut self) -> &BTreeMap<Role, PathBuf> {
        self.current.get_or_insert_with(|| {
            Role::ALL.into_iter().filter_map(|r| Some((r, cursor::current(r)?))).collect()
        })
    }
}

fn label(s: &Strings, role: Role) -> &'static str {
    match role {
        Role::Arrow => s.role_arrow,
        Role::Hand => s.role_hand,
        Role::IBeam => s.role_text,
        Role::Wait => s.role_busy,
        Role::AppStarting => s.role_working,
        Role::Help => s.role_help,
        Role::Crosshair => s.role_cross,
        Role::No => s.role_no,
        Role::SizeAll => s.role_move,
        Role::SizeNS => s.role_ns,
        Role::SizeWE => s.role_we,
        Role::SizeNWSE => s.role_nwse,
        Role::SizeNESW => s.role_nesw,
        Role::UpArrow => s.role_up,
        Role::NWPen => s.role_pen,
        Role::Pin => s.role_pin,
        Role::Person => s.role_person,
    }
}

impl App {
    pub(super) fn add_cursors(&mut self, files: Vec<PathBuf>) {
        let folder = self.dir.join("cursors");
        let mut added = 0;
        for file in &files {
            let path = match cursor::import(file, &folder, self.cursor.tip) {
                Ok(path) => path,
                Err(problem) => {
                    let text = match problem {
                        Problem::Unsupported => self.s.unsupported,
                        Problem::Damaged => self.s.cursor_damaged,
                        Problem::Disk => self.s.save_failed,
                    };
                    self.say(format!("{}: {text}", platform::file_name(file)), true);
                    continue;
                }
            };
            // A single file goes to the chosen role unless its name says otherwise.
            let role = Role::guess(file).or((files.len() == 1).then_some(self.cursor.role));
            if let Some(role) = role {
                self.cursor.role = role;
                self.cursor.pending.insert(role, path.clone());
            }
            self.config.cursors.insert(0, path);
            added += 1;
        }
        if added > 0 {
            self.save();
        }
    }

    /// Remembers the user's own cursors before the first change. The backup must be on
    /// disk before anything else happens.
    fn back_up_cursors(&mut self) -> bool {
        if self.config.cursor_backup.is_some() {
            return true;
        }
        self.config.cursor_backup = Some(cursor::snapshot());
        let saved = self.save();
        if !saved {
            self.config.cursor_backup = None;
        }
        saved
    }

    fn cursors_changed(&mut self, result: std::io::Result<()>, done: &'static str) {
        self.cursor.current = None;
        match result {
            Ok(()) => {
                self.cursor.pending.clear();
                self.say(done, false);
            }
            Err(e) => self.say(format!("{}: {e}", self.s.cursor_failed), true),
        }
    }

    pub(super) fn cursors(&mut self, ui: &mut Ui) {
        let s = self.s;
        ui.horizontal(|ui| {
            ui.label(RichText::new(s.cursors).font(bold(20.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.scope(|ui| {
                    ui.set_max_width(160.0);
                    let tips = [(Tip::TopLeft, s.tip_corner), (Tip::Center, s.tip_center)];
                    segmented(ui, &mut self.cursor.tip, &tips);
                });
                ui.label(RichText::new(s.png_tip).small().color(MUTED));
            });
        });
        ui.add_space(4.0);
        let mut remove = None;
        ScrollArea::vertical().id_salt("cursors").auto_shrink(false).show(ui, |ui| {
            let gap = 12.0;
            ui.spacing_mut().item_spacing = vec2(gap, gap);
            let columns = (((ui.available_width() + gap) / (CARD + gap)) as usize).max(1);
            let width = ((ui.available_width() - gap * (columns - 1) as f32) / columns as f32).floor();
            let files = self.config.cursors.clone();
            for row in 0..(files.len() + 1).div_ceil(columns) {
                ui.horizontal(|ui| {
                    for index in row * columns..((row + 1) * columns).min(files.len() + 1) {
                        if index == 0 {
                            self.add_cursor_card(ui, vec2(width, CARD));
                        } else if self.cursor_card(ui, &files[index - 1], vec2(width, CARD)) {
                            remove = Some(files[index - 1].clone());
                        }
                    }
                });
            }
        });
        if let Some(path) = remove {
            // The file stays on disk, because Windows may be using it.
            self.config.cursors.retain(|p| *p != path);
            self.cursor.pending.retain(|_, p| *p != path);
            self.save();
        }
    }

    fn add_cursor_card(&mut self, ui: &mut Ui, size: Vec2) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let fill = if response.hovered() { RAISED } else { SURFACE };
        ui.painter().rect(rect, RADIUS, fill, Stroke::new(1.0, BORDER), StrokeKind::Inside);
        let c = rect.center();
        plus(ui.painter(), c - vec2(0.0, 22.0), 8.0, ACCENT);
        ui.painter().text(c + vec2(0.0, 8.0), Align2::CENTER_CENTER, self.s.cursor_add, bold(13.0), TEXT);
        let small = FontId::proportional(11.5);
        ui.painter().text(c + vec2(0.0, 27.0), Align2::CENTER_CENTER, self.s.cursor_formats, small, MUTED);
        focus_ring(ui, &response, rect.shrink(3.0));
        response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, self.s.cursor_add));
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.open_picker(ui.ctx());
        }
    }

    /// Returns whether the cursor should be removed.
    fn cursor_card(&mut self, ui: &mut Ui, path: &Path, size: Vec2) -> bool {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        if !ui.is_rect_visible(rect) {
            return false;
        }
        let role = self.cursor.role;
        let used = match self.cursor.pending.get(&role) {
            Some(p) => p == path,
            None => self.cursor.current().get(&role).is_some_and(|p| p == path),
        };
        let fill = if response.hovered() { RAISED } else { SURFACE };
        let outline = if used { Stroke::new(3.0, ACCENT) } else { Stroke::new(1.0, BORDER) };
        ui.painter().rect(rect, RADIUS, fill, outline, StrokeKind::Inside);
        if let Some(texture) = self.cursor.picture(ui.ctx(), path) {
            let at = egui::Rect::from_center_size(rect.center() - vec2(0.0, 12.0), vec2(48.0, 48.0));
            Image::new((texture.id(), at.size())).paint_at(ui, at);
        } else {
            cross(ui.painter(), rect.center() - vec2(0.0, 12.0), 8.0, DANGER);
        }
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let font = FontId::proportional(12.0);
        let mut job = text::LayoutJob::simple_singleline(name.clone(), font, MUTED);
        job.wrap = text::TextWrapping::truncate_at_width(size.x - 16.0);
        let galley = ui.painter().layout_job(job);
        let at = pos2(rect.center().x - galley.size().x / 2.0, rect.bottom() - 26.0);
        ui.painter().galley(at, galley, MUTED);
        focus_ring(ui, &response, rect.shrink(5.0));
        response.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, used, &name));
        let mut remove = response.has_focus() && ui.input(|i| i.key_pressed(Key::Delete));
        response.context_menu(|ui| {
            if ui.button(self.s.remove_item).clicked() {
                remove = true;
                ui.close();
            }
        });
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.cursor.pending.insert(role, path.into());
        }
        remove
    }

    pub(super) fn cursor_side(&mut self, ui: &mut Ui) {
        let s = self.s;
        ui.label(RichText::new(s.cursor_roles).font(bold(20.0)));
        ui.label(RichText::new(s.cursor_roles_hint).small().color(MUTED));
        ui.add_space(4.0);
        if primary_button(ui, s.cursor_apply, !self.cursor.pending.is_empty()).clicked()
            && self.back_up_cursors()
        {
            let result = cursor::apply(&self.cursor.pending);
            self.cursors_changed(result, s.cursor_applied);
        }
        let wide = vec2(ui.available_width(), 38.0);
        if self.config.cursor_backup.is_some()
            && ui.add_sized(wide, Button::new(s.cursor_previous)).clicked()
            && let Some(saved) = self.config.cursor_backup.take()
        {
            let result = cursor::restore(&saved);
            if result.is_err() {
                self.config.cursor_backup = Some(saved);
            } else {
                self.save();
            }
            self.cursors_changed(result, s.cursor_restored);
        }
        if ui.add_sized(wide, Button::new(s.cursor_default)).clicked() && self.back_up_cursors() {
            self.cursors_changed(cursor::windows_default(), s.cursor_restored);
        }
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.y = 4.0;
        for role in Role::ALL {
            self.role_row(ui, role);
        }
    }

    fn role_row(&mut self, ui: &mut Ui, role: Role) {
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
        let selected = self.cursor.role == role;
        if selected || response.hovered() {
            ui.painter().rect_filled(rect, RADIUS, if selected { HOVER } else { RAISED });
        }
        let pending = self.cursor.pending.get(&role).cloned();
        let path = pending.clone().or_else(|| self.cursor.current().get(&role).cloned());
        let spot = egui::Rect::from_center_size(rect.left_center() + vec2(24.0, 0.0), vec2(28.0, 28.0));
        let texture = match path {
            Some(path) => self.cursor.picture(ui.ctx(), &path),
            None => self.cursor.builtin(ui.ctx(), role),
        };
        if let Some(texture) = texture {
            Image::new((texture.id(), spot.size())).paint_at(ui, spot);
        }
        let name = label(self.s, role);
        let at = rect.left_center() + vec2(52.0, 0.0);
        ui.painter().text(at, Align2::LEFT_CENTER, name, FontId::proportional(14.0), TEXT);
        if pending.is_some() {
            ui.painter().circle_filled(rect.right_center() - vec2(16.0, 0.0), 4.0, ACCENT);
        }
        focus_ring(ui, &response, rect.shrink(3.0));
        response.widget_info(|| WidgetInfo::selected(egui::Role::RadioButton, true, selected, name));
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.cursor.role = role;
        }
    }
}
