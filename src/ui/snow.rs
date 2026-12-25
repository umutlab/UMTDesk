//! The snow page: when it snows, and what can be done with it.

use super::App;
use super::theme::*;
use crate::config::SnowMode;
use eframe::egui::*;

impl App {
    pub(super) fn snow(&mut self, ui: &mut Ui) {
        let s = self.s;
        ui.label(RichText::new(s.snow_title).font(bold(20.0)));
        ui.add_space(4.0);
        let picture = self.snow_picture.get_or_insert_with(|| {
            let bytes = include_bytes!("../../assets/snow/scene.png");
            let image = image::load_from_memory(bytes).expect("part of the program").into_rgb8();
            let size = [image.width() as usize, image.height() as usize];
            ui.ctx().load_texture("snow scene", ColorImage::from_rgb(size, &image), TextureOptions::LINEAR)
        });
        let picture = load::SizedTexture::from_handle(picture);
        ScrollArea::vertical().id_salt("snow").auto_shrink(false).show(ui, |ui| {
            let width = ui.available_width();
            let size = vec2(width, width * picture.size.y / picture.size.x);
            ui.add(Image::new((picture.id, size)).corner_radius(RADIUS).alt_text(s.snow_title));
            ui.add_space(12.0);
            for (title, text) in [
                (s.snow_ball, s.snow_ball_hint),
                (s.snow_throw, s.snow_throw_hint),
                (s.snow_man, s.snow_man_hint),
            ] {
                ui.label(RichText::new(title).font(bold(15.0)));
                ui.add(Label::new(RichText::new(text).color(MUTED)).wrap());
                ui.add_space(8.0);
            }
        });
    }

    pub(super) fn snow_side(&mut self, ui: &mut Ui) {
        let s = self.s;
        ui.label(RichText::new(s.snow_when).font(bold(20.0)));
        ui.add_space(4.0);
        let options = [(SnowMode::Auto, s.snow_auto), (SnowMode::On, s.snow_on), (SnowMode::Off, s.snow_off)];
        let mut changed = segmented(ui, &mut self.config.snow, &options);
        let hint = match self.config.snow {
            SnowMode::Auto => s.snow_auto_hint,
            SnowMode::On => s.snow_on_hint,
            SnowMode::Off => s.snow_off_hint,
        };
        ui.add(Label::new(RichText::new(hint).small().color(MUTED)).wrap());
        ui.add_space(8.0);
        changed |= switch_row(ui, &mut self.config.snow_windows, s.snow_windows, Some(s.snow_windows_hint));
        if self.config.snow_windows {
            changed |= switch_row(ui, &mut self.config.snow_fields, s.snow_fields, Some(s.snow_fields_hint));
        }
        changed |= switch_row(ui, &mut self.config.app_snow, s.snow_app, Some(s.snow_app_hint));
        if changed {
            self.save_and_notify();
        }
        self.autostart_row(ui);
        ui.add_space(8.0);
        ui.add(Label::new(RichText::new(s.snow_light).small().color(MUTED)).wrap());
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Tab, theme};
    use super::*;

    #[test]
    fn it_snows_in_the_window_only_when_wanted() {
        let dir = std::env::temp_dir().join(format!("umt-snow-{}", std::process::id()));
        let ctx = Context::default();
        theme::install(&ctx).unwrap();
        let mut app = App::new(&ctx, dir);
        app.tab = Tab::Snow;
        app.config.snow = SnowMode::On;
        let triangles = |app: &mut App, focused| {
            let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0)));
            let input = RawInput { screen_rect, focused, ..Default::default() };
            let mut output = ctx.run_ui(input, |ui| app.pages(ui));
            output.textures_delta.clear();
            let count = |s: &epaint::ClippedShape| match &s.shape {
                Shape::Mesh(m) => m.indices.len() / 3,
                _ => 0,
            };
            output.shapes.iter().map(count).sum::<usize>()
        };
        assert!(triangles(&mut app, true) > 40, "flakes and ground");
        let place = |app: &App| app.snowfall.first_flake();
        let before = place(&app);
        triangles(&mut app, false);
        assert_eq!(place(&app), before, "it rests without the focus");
        triangles(&mut app, true);
        assert_ne!(place(&app), before);
        app.config.app_snow = false;
        assert!(triangles(&mut app, true) < 40);
    }
}
