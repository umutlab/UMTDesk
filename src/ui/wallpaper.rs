//! The wallpaper page: library, screens and performance settings.

use super::theme::*;
use super::{App, Item, TILE, View};
use crate::geometry::{self, Fit, place};
use crate::platform;
use eframe::egui::*;
use std::collections::BTreeSet;
use std::path::Path;

impl App {
    // ------------------------------------------------------------ library

    pub(super) fn wallpapers(&mut self, ui: &mut Ui) {
        ui.scope(|ui| {
            ui.set_max_width(260.0);
            let choices = [(View::Library, self.s.library), (View::Discover, self.s.discover)];
            segmented(ui, &mut self.view, &choices);
        });
        ui.add_space(4.0);
        match self.view {
            View::Library => self.library(ui),
            View::Discover => self.discover(ui),
        }
    }

    pub(super) fn library(&mut self, ui: &mut Ui) {
        if self.config.library.is_empty() {
            self.empty(ui);
            return;
        }
        let mut remove = None;
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let gap = 12.0;
            let columns = (((ui.available_width() + gap) / (TILE.x + gap)) as usize).max(1);
            let width = (ui.available_width() - gap * (columns - 1) as f32) / columns as f32;
            let size = vec2(width.floor(), TILE.y * (width / TILE.x).min(1.25));
            ui.spacing_mut().item_spacing = vec2(gap, gap);
            let library = self.config.library.clone();
            let total = library.len() + 1;
            for row in 0..total.div_ceil(columns) {
                ui.horizontal(|ui| {
                    for index in row * columns..((row + 1) * columns).min(total) {
                        if index == 0 {
                            self.add_tile(ui, size);
                        } else if self.tile(ui, &library[index - 1], size) {
                            remove = Some(library[index - 1].clone());
                        }
                    }
                });
            }
        });
        if let Some(path) = remove {
            self.forget(&path);
        }
    }

    fn empty(&mut self, ui: &mut Ui) {
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click());
        let fill = if response.hovered() { SURFACE } else { BG };
        ui.painter().rect(rect, 12.0, fill, Stroke::new(1.0, BORDER), StrokeKind::Inside);
        let c = rect.center();
        ui.painter().circle_filled(c - vec2(0.0, 58.0), 28.0, RAISED);
        plus(ui.painter(), c - vec2(0.0, 58.0), 10.0, ACCENT);
        ui.painter().text(c, Align2::CENTER_CENTER, self.s.empty_title, bold(18.0), TEXT);
        ui.painter().text(
            c + vec2(0.0, 28.0),
            Align2::CENTER_CENTER,
            self.s.empty_body,
            FontId::proportional(13.0),
            MUTED,
        );
        focus_ring(ui, &response, rect.shrink(5.0));
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, self.s.add));
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.open_picker(ui.ctx());
        }
    }

    fn add_tile(&mut self, ui: &mut Ui, size: Vec2) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let fill = if response.hovered() { RAISED } else { SURFACE };
        ui.painter().rect(rect, RADIUS, fill, Stroke::new(1.0, BORDER), StrokeKind::Inside);
        let c = rect.center();
        plus(ui.painter(), c - vec2(0.0, 24.0), 9.0, ACCENT);
        ui.painter().text(c + vec2(0.0, 6.0), Align2::CENTER_CENTER, self.s.add, bold(14.0), TEXT);
        let hint = FontId::proportional(12.5);
        ui.painter().text(c + vec2(0.0, 26.0), Align2::CENTER_CENTER, self.s.add_hint, hint, MUTED);
        focus_ring(ui, &response, rect.shrink(3.0));
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, self.s.add));
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.open_picker(ui.ctx());
        }
    }

    /// Returns whether the item should be removed.
    fn tile(&mut self, ui: &mut Ui, path: &Path, size: Vec2) -> bool {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        if !ui.is_rect_visible(rect) {
            return false;
        }
        let name = platform::file_name(path);
        let selected = self.media.as_deref() == Some(path);
        let picture = Rect::from_min_max(rect.min, rect.max - vec2(0.0, 28.0));
        ui.painter().rect_filled(picture, RADIUS, SURFACE);

        let mut problem = None;
        match self.items.get(path) {
            Some(Item::Ready(Some(texture))) => {
                paint_media(ui, texture, picture, picture.size(), Fit::Fill, RADIUS);
            }
            Some(Item::Ready(None)) => {
                let kind = path.extension().unwrap_or_default().to_string_lossy().to_uppercase();
                ui.painter().text(picture.center(), Align2::CENTER_CENTER, kind, bold(16.0), MUTED);
            }
            Some(Item::Failed(text)) => {
                problem = Some(*text);
                cross(ui.painter(), picture.center(), 9.0, DANGER);
            }
            Some(Item::Loading) | None => {
                Spinner::new()
                    .color(MUTED)
                    .paint_at(ui, Rect::from_center_size(picture.center(), vec2(20.0, 20.0)));
            }
        }
        let over = response.contains_pointer();
        let outline = if selected {
            Stroke::new(3.0, ACCENT)
        } else if over {
            Stroke::new(1.0, MUTED)
        } else {
            Stroke::new(1.0, BORDER)
        };
        ui.painter().rect_stroke(picture, RADIUS, outline, StrokeKind::Inside);

        let color = if problem.is_some() {
            DANGER
        } else if selected {
            TEXT
        } else {
            MUTED
        };
        let mut job = text::LayoutJob::simple_singleline(name.clone(), FontId::proportional(13.0), color);
        job.wrap = text::TextWrapping::truncate_at_width(size.x - 4.0);
        let galley = ui.painter().layout_job(job);
        ui.painter().galley(pos2(rect.left() + 2.0, picture.bottom() + 7.0), galley, color);
        focus_ring(ui, &response, picture.shrink(5.0));
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &name));

        let mut remove = response.has_focus() && ui.input(|i| i.key_pressed(Key::Delete));
        if over || selected {
            let spot = Rect::from_center_size(picture.right_top() + vec2(-20.0, 20.0), vec2(28.0, 28.0));
            let button = ui.interact(spot, response.id.with("remove"), Sense::click());
            let fill = if button.hovered() { HOVER } else { Color32::from_black_alpha(190) };
            ui.painter().circle_filled(spot.center(), 13.0, fill);
            cross(ui.painter(), spot.center(), 4.5, TEXT);
            focus_ring(ui, &button, spot.shrink(4.0));
            button.widget_info(|| WidgetInfo::labeled(Role::Button, true, self.s.remove_item));
            remove |= button.on_hover_text(self.s.remove_item).clicked();
        }
        if response.clicked() {
            match problem {
                Some(text) => {
                    self.say(format!("{name}: {text}"), true);
                    // The file may have come back, or a codec may have been installed.
                    self.request(path.into());
                }
                None => self.media = Some(path.into()),
            }
        }
        if response.double_clicked() && problem.is_none() && self.can_apply() {
            self.apply();
        }
        response.context_menu(|ui| {
            if ui.button(self.s.show_in_folder).clicked() {
                platform::show_in_folder(path.into());
                ui.close();
            }
            if ui.button(self.s.remove_item).clicked() {
                remove = true;
                ui.close();
            }
        });
        remove
    }

    // ------------------------------------------------------------ side panel

    pub(super) fn side(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(self.s.screens).font(bold(20.0)));
            if self.monitors.len() > 1 {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let all = self.chosen.len() == self.monitors.len();
                    if ui.add_enabled(!all, Button::new(self.s.all_screens)).clicked() {
                        self.chosen = self.monitors.iter().map(|m| m.id.clone()).collect();
                    }
                });
            }
        });
        if self.monitors.len() > 1 {
            ui.label(RichText::new(self.s.screens_hint).small().color(MUTED));
        }
        self.map(ui);
        ui.add_space(8.0);

        ui.label(RichText::new(self.s.placement).font(bold(14.0)));
        segmented(
            ui,
            &mut self.fit,
            &[(Fit::Fill, self.s.fill), (Fit::Contain, self.s.fit), (Fit::Stretch, self.s.stretch)],
        );
        ui.add_space(4.0);

        let ready = self.can_apply();
        let apply = primary_button(ui, self.s.apply, ready);
        if apply.clicked() {
            self.apply();
        }
        if self.media.is_none() && !ready {
            apply.on_hover_text(self.s.pick_first);
        }
        if self.chosen.iter().any(|id| self.config.monitors.contains_key(id))
            && ui.add_sized([ui.available_width(), 38.0], Button::new(self.s.remove_wallpaper)).clicked()
        {
            self.clear_chosen();
        }

        ui.add_space(12.0);
        ui.label(RichText::new(self.s.performance).font(bold(14.0)));
        let c = &mut self.config;
        let mut changed =
            switch_row(ui, &mut c.pause_when_covered, self.s.covered, Some(self.s.covered_hint));
        changed |= switch_row(ui, &mut c.limit_30fps, self.s.limit, Some(self.s.limit_hint));
        changed |= switch_row(ui, &mut c.pause_on_battery, self.s.battery, None);
        if changed {
            self.save_and_notify();
        }
        self.autostart_row(ui);
    }

    pub(super) fn autostart_row(&mut self, ui: &mut Ui) {
        if switch_row(ui, &mut self.autostart, self.s.autostart, None)
            && let Err(e) = platform::set_autostart(self.autostart)
        {
            self.autostart = !self.autostart;
            self.say(format!("{}: {e}", self.s.save_failed), true);
        }
    }

    /// The real monitor arrangement, previewing the choice before it is applied.
    fn map(&mut self, ui: &mut Ui) {
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 210.0), Sense::hover());
        ui.painter().rect_filled(area, 12.0, BG);
        let Some(first) = self.monitors.first() else { return };
        let bounds = self.monitors.iter().fold(first.rect, |b, m| {
            geometry::Rect::new(
                b.left.min(m.rect.left),
                b.top.min(m.rect.top),
                b.right.max(m.rect.right),
                b.bottom.max(m.rect.bottom),
            )
        });
        let room = area.shrink(16.0);
        let scale =
            (room.width() / bounds.width().max(1) as f32).min(room.height() / bounds.height().max(1) as f32);
        let origin = room.center() - vec2(bounds.width() as f32, bounds.height() as f32) * scale / 2.0;

        for (index, m) in self.monitors.clone().iter().enumerate() {
            let min =
                origin + vec2((m.rect.left - bounds.left) as f32, (m.rect.top - bounds.top) as f32) * scale;
            let real = vec2(m.rect.width() as f32, m.rect.height() as f32);
            let rect = Rect::from_min_size(min, real * scale).shrink(2.0);
            let response = ui.interact(rect, ui.scope_id().with(("monitor", &m.id)), Sense::click());
            let chosen = self.chosen.contains(&m.id);
            let path = if chosen { self.pending(&m.id) } else { self.assigned(&m.id) };
            let fit =
                if chosen { self.fit } else { self.config.monitors.get(&m.id).map_or(Fit::Fill, |a| a.fit) };

            ui.painter().rect_filled(rect, 4.0, if path.is_some() { Color32::BLACK } else { RAISED });
            if let Some(Item::Ready(Some(texture))) = path.and_then(|p| self.items.get(p)) {
                paint_media(ui, texture, rect, real, fit, 4.0);
            }
            let stroke = if chosen {
                Stroke::new(2.5, ACCENT)
            } else if response.hovered() {
                Stroke::new(1.5, TEXT)
            } else {
                Stroke::new(1.0, BORDER)
            };
            ui.painter().rect_stroke(rect, 4.0, stroke, StrokeKind::Outside);
            let badge = rect.left_top() + vec2(14.0, 14.0);
            ui.painter().circle_filled(
                badge,
                9.0,
                if chosen { ACCENT } else { Color32::from_black_alpha(190) },
            );
            let ink = if chosen { ON_ACCENT } else { TEXT };
            ui.painter().text(badge, Align2::CENTER_CENTER, index + 1, bold(12.0), ink);
            focus_ring(ui, &response, rect);
            let label = format!("{} {}", self.s.screens, index + 1);
            response.widget_info(|| WidgetInfo::selected(Role::Button, true, chosen, &label));
            let response = response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(format!(
                "{} × {}",
                m.rect.width(),
                m.rect.height()
            ));
            if response.clicked() {
                self.chosen = BTreeSet::from([m.id.clone()]);
                if let Some(a) = self.config.monitors.get(&m.id) {
                    self.fit = a.fit;
                }
            }
        }
    }
}

/// Paints `texture` into `rect` the way the engine would fit it on a surface of size `real`.
pub(super) fn paint_media(ui: &Ui, texture: &TextureHandle, rect: Rect, real: Vec2, fit: Fit, radius: f32) {
    let [w, h] = texture.resolution();
    let (w, h) = (w as f32, h as f32);
    // Work at a higher resolution than the thumbnail, so rounding does not show.
    const K: f32 = 16.0;
    let (src, dst) = place(((w * K) as u32, (h * K) as u32), (real.x as u32, real.y as u32), fit);
    let uv = Rect::from_min_max(
        pos2(src.left as f32 / (w * K), src.top as f32 / (h * K)),
        pos2(src.right as f32 / (w * K), src.bottom as f32 / (h * K)),
    );
    let scale = rect.size() / vec2(real.x.floor().max(1.0), real.y.floor().max(1.0));
    let target = Rect::from_min_max(
        rect.min + vec2(dst.left as f32, dst.top as f32) * scale,
        rect.min + vec2(dst.right as f32, dst.bottom as f32) * scale,
    );
    Image::new((texture.id(), target.size())).uv(uv).corner_radius(radius).paint_at(ui, target);
}
