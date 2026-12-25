//! Colours, fonts and the few custom widgets. A neutral dark surface lets the
//! user's own pictures be the only strong colour besides the accent.

use eframe::egui::{self, *};
use std::sync::Arc;

pub const RAIL: Color32 = Color32::from_rgb(0x0E, 0x10, 0x11);
pub const BG: Color32 = Color32::from_rgb(0x13, 0x15, 0x17);
pub const SURFACE: Color32 = Color32::from_rgb(0x1B, 0x1E, 0x21);
pub const RAISED: Color32 = Color32::from_rgb(0x26, 0x2A, 0x2E);
pub const HOVER: Color32 = Color32::from_rgb(0x31, 0x36, 0x3B);
pub const BORDER: Color32 = Color32::from_rgb(0x3A, 0x40, 0x46);
pub const TEXT: Color32 = Color32::from_rgb(0xEC, 0xEE, 0xF0);
pub const MUTED: Color32 = Color32::from_rgb(0xA6, 0xAE, 0xB6);
pub const ACCENT: Color32 = Color32::from_rgb(0xFF, 0xB4, 0x54);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(0xFF, 0xC5, 0x7A);
pub const ON_ACCENT: Color32 = Color32::from_rgb(0x1E, 0x14, 0x05);
pub const DANGER: Color32 = Color32::from_rgb(0xFF, 0x8F, 0x85);
pub const RADIUS: f32 = 8.0;

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// Uses the fonts Windows already has instead of shipping our own.
pub fn install(ctx: &Context) -> std::io::Result<()> {
    let windows =
        std::env::var_os("SystemRoot").map_or_else(|| r"C:\Windows".into(), std::path::PathBuf::from);
    let load = |name: &str| std::fs::read(windows.join("Fonts").join(name));
    let regular = load("segoeui.ttf").or_else(|_| load("arial.ttf"))?;
    let strong = load("seguisb.ttf").unwrap_or_else(|_| regular.clone());

    let mut fonts = FontDefinitions::empty();
    fonts.font_data.insert("regular".into(), Arc::new(FontData::from_owned(regular)));
    fonts.font_data.insert("strong".into(), Arc::new(FontData::from_owned(strong)));
    for (family, first) in [
        (FontFamily::Proportional, "regular"),
        (FontFamily::Monospace, "regular"),
        (FontFamily::Name("bold".into()), "strong"),
    ] {
        fonts.families.insert(family, vec![first.into(), "regular".into()]);
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Heading, bold(20.0)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, FontId::proportional(14.0)),
            (TextStyle::Small, FontId::proportional(12.5)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.button_padding = vec2(12.0, 8.0);
        s.interaction.selectable_labels = false;
        let v = &mut s.visuals;
        v.panel_fill = BG;
        v.window_fill = RAISED;
        v.window_stroke = Stroke::new(1.0, BORDER);
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = ACCENT;
        v.selection.stroke = Stroke::new(1.0, ON_ACCENT);
        for (w, fill) in [
            (&mut v.widgets.inactive, RAISED),
            (&mut v.widgets.hovered, HOVER),
            (&mut v.widgets.active, HOVER),
            (&mut v.widgets.open, HOVER),
        ] {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::NONE;
            w.fg_stroke = Stroke::new(1.0, TEXT);
            w.corner_radius = CornerRadius::same(RADIUS as u8);
            w.expansion = 0.0;
        }
    });
    Ok(())
}

pub fn focus_ring(ui: &Ui, response: &Response, rect: Rect) {
    if response.has_focus() {
        ui.painter().rect_stroke(rect.expand(3.0), RADIUS + 3.0, Stroke::new(2.0, TEXT), StrokeKind::Middle);
    }
}

pub fn primary_button(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), sense);
    let (fill, ink) = match (enabled, response.hovered()) {
        (false, _) => (RAISED, MUTED),
        (true, true) => (ACCENT_HOVER, ON_ACCENT),
        (true, false) => (ACCENT, ON_ACCENT),
    };
    ui.painter().rect_filled(rect, RADIUS, fill);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, bold(15.0), ink);
    focus_ring(ui, &response, rect);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, text));
    if enabled { response.on_hover_cursor(CursorIcon::PointingHand) } else { response }
}

/// A full-width settings row; the whole row is the click target.
pub fn switch_row(ui: &mut Ui, on: &mut bool, title: &str, hint: Option<&str>) -> bool {
    let height = if hint.is_some() { 50.0 } else { 38.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    if response.clicked() {
        *on = !*on;
    }
    let t = ui.ctx().animate_bool_with_time(response.id, *on, 0.15);
    let p = ui.painter();
    let track = Rect::from_center_size(pos2(rect.right() - 19.0, rect.center().y), vec2(38.0, 22.0));
    let off = if response.hovered() { HOVER } else { RAISED };
    p.rect_filled(track, 11.0, off.lerp_to_gamma(ACCENT, t));
    p.rect_stroke(track, 11.0, Stroke::new(1.0, BORDER.lerp_to_gamma(ACCENT, t)), StrokeKind::Inside);
    let knob = pos2(lerp(track.left() + 11.0..=track.right() - 11.0, t), track.center().y);
    p.circle_filled(knob, 7.0, MUTED.lerp_to_gamma(ON_ACCENT, t));

    let width = rect.width() - 54.0;
    let draw = |y: f32, text: &str, font: FontId, color: Color32| {
        let mut job = text::LayoutJob::simple_singleline(text.into(), font, color);
        job.wrap = text::TextWrapping::truncate_at_width(width);
        let galley = ui.painter().layout_job(job);
        let at = pos2(rect.left(), y - galley.size().y / 2.0);
        ui.painter().galley(at, galley, color);
    };
    if let Some(hint) = hint {
        draw(rect.center().y - 9.0, title, FontId::proportional(14.0), TEXT);
        draw(rect.center().y + 10.0, hint, FontId::proportional(12.5), MUTED);
    } else {
        draw(rect.center().y, title, FontId::proportional(14.0), TEXT);
    }
    focus_ring(ui, &response, rect);
    response.widget_info(|| WidgetInfo::selected(Role::Switch, true, *on, title));
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// Equal-width choices in one control. Returns whether the value changed.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
    ui.painter().rect_filled(rect, RADIUS, RAISED);
    let width = rect.width() / options.len() as f32;
    let mut changed = false;
    for (i, (option, label)) in options.iter().enumerate() {
        let cell = Rect::from_min_size(rect.min + vec2(width * i as f32, 0.0), vec2(width, rect.height()))
            .shrink(3.0);
        let response = ui.interact(cell, ui.scope_id().with(("segment", *label)), Sense::click());
        let selected = *value == *option;
        if selected {
            ui.painter().rect_filled(cell, RADIUS - 2.0, TEXT);
        } else if response.hovered() {
            ui.painter().rect_filled(cell, RADIUS - 2.0, HOVER);
        }
        let ink = if selected { BG } else { TEXT };
        ui.painter().text(cell.center(), Align2::CENTER_CENTER, label, FontId::proportional(14.0), ink);
        focus_ring(ui, &response, cell.shrink(2.0));
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, selected, *label));
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() && !selected {
            *value = *option;
            changed = true;
        }
    }
    changed
}

pub fn plus(p: &Painter, center: Pos2, size: f32, color: Color32) {
    let s = Stroke::new(2.0, color);
    p.line_segment([center - egui::vec2(size, 0.0), center + egui::vec2(size, 0.0)], s);
    p.line_segment([center - egui::vec2(0.0, size), center + egui::vec2(0.0, size)], s);
}

pub fn cross(p: &Painter, center: Pos2, size: f32, color: Color32) {
    let s = Stroke::new(1.5, color);
    p.line_segment([center + egui::vec2(-size, -size), center + egui::vec2(size, size)], s);
    p.line_segment([center + egui::vec2(-size, size), center + egui::vec2(size, -size)], s);
}

pub fn check(p: &Painter, center: Pos2, size: f32, color: Color32) {
    let s = Stroke::new(2.0, color);
    let corner = center + egui::vec2(-size * 0.25, size * 0.7);
    p.line_segment([center + egui::vec2(-size, 0.0), corner], s);
    p.line_segment([corner, center + egui::vec2(size, -size * 0.7)], s);
}

/// A small rounded choice. Returns whether it was clicked while not selected.
pub fn chip(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let ink = if selected { BG } else { TEXT };
    let galley = ui.painter().layout_no_wrap(label.into(), FontId::proportional(13.0), ink);
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 26.0, 32.0), Sense::click());
    let fill = match (selected, response.hovered()) {
        (true, _) => TEXT,
        (false, true) => HOVER,
        (false, false) => RAISED,
    };
    ui.painter().rect_filled(rect, 16.0, fill);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, ink);
    focus_ring(ui, &response, rect.shrink(2.0));
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, selected, label));
    response.on_hover_cursor(CursorIcon::PointingHand).clicked() && !selected
}

pub fn picture_icon(p: &Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.8, color);
    p.rect_stroke(Rect::from_center_size(c, vec2(26.0, 20.0)), 4.0, s, StrokeKind::Middle);
    p.circle_filled(c + vec2(6.0, -4.0), 2.2, color);
    let hills = [vec2(-11.0, 7.0), vec2(-4.0, -1.0), vec2(1.0, 4.0), vec2(4.0, 1.0), vec2(11.0, 7.0)];
    p.add(Shape::line(hills.map(|v| c + v).to_vec(), s));
}

pub fn snow_icon(p: &Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.8, color);
    for i in 0..6 {
        let turn = emath::Rot2::from_angle(i as f32 * std::f32::consts::TAU / 6.0);
        let at = |x: f32, y: f32| c + turn * vec2(x, y);
        p.line_segment([c, at(12.0, 0.0)], s);
        p.line_segment([at(7.0, 0.0), at(10.0, 3.6)], s);
        p.line_segment([at(7.0, 0.0), at(10.0, -3.6)], s);
    }
}

pub fn cursor_icon(p: &Painter, c: Pos2, color: Color32) {
    let shape = [
        vec2(-7.0, -11.0),
        vec2(-7.0, 8.0),
        vec2(-2.5, 4.0),
        vec2(0.5, 11.0),
        vec2(3.5, 9.7),
        vec2(0.6, 3.0),
        vec2(7.0, 2.5),
    ];
    p.add(Shape::closed_line(shape.map(|v| c + v).to_vec(), Stroke::new(1.8, color)));
}
