//! Snow falling behind the contents of the settings window.

use crate::snow::{ATLAS, CELL, FLAKE, Flake, Flakes, LANDED, Pile};
use eframe::egui::*;
use std::time::Duration;

/// Lower than the page margin, so that the snow never covers a control.
const DEPTH: f32 = 15.0;
const FRAME: Duration = Duration::from_millis(33);
const SNOW: Color32 = Color32::from_rgb(0xEB, 0xEB, 0xE8);

#[derive(Default)]
pub struct Snowfall {
    scene: Option<(Vec2, Flakes, Pile)>,
    atlas: Option<TextureHandle>,
}

impl Snowfall {
    #[cfg(test)]
    pub fn first_flake(&self) -> Option<(f32, f32)> {
        self.scene.as_ref().map(|s| (s.1.all[0].x, s.1.all[0].y))
    }

    pub fn show(&mut self, ui: &Ui, area: Rect) {
        let size = area.size();
        if !self.scene.as_ref().is_some_and(|s| s.0 == size) {
            self.scene = Some((size, Flakes::new(size.x, size.y, 11), Pile::with_cap(size.x, DEPTH)));
        }
        let Some((_, flakes, pile)) = &mut self.scene else { return };
        // Without the focus the picture stands still and costs nothing.
        let (focused, dt) = ui.input(|i| (i.focused, i.stable_dt.min(0.1)));
        if focused {
            flakes.step(dt, size.x, |f, _| {
                let down = f.y > size.y - pile.height(f.x);
                if down {
                    pile.snow(f.x, LANDED.0, LANDED.1 / 2.0);
                }
                down
            });
            pile.relax();
            ui.ctx().request_repaint_after(FRAME);
        }
        let atlas = self.atlas.get_or_insert_with(|| {
            let image = image::load_from_memory(ATLAS).expect("part of the program").into_rgba8();
            let size = [image.width() as usize, image.height() as usize];
            let image = ColorImage::from_rgba_unmultiplied(size, &image);
            ui.ctx().load_texture("snow", image, TextureOptions::LINEAR)
        });
        let mut mesh = Mesh::with_texture(atlas.id());
        for f in &flakes.all {
            add(&mut mesh, f, area.min, atlas.resolution_vec2());
        }
        ui.painter().add(Shape::mesh(mesh));
        ui.painter().add(Shape::mesh(ground(pile, area)));
    }
}

fn add(mesh: &mut Mesh, f: &Flake, origin: Pos2, atlas: Vec2) {
    let mut one = Mesh::with_texture(mesh.texture_id);
    let at = origin + vec2(f.x, f.y);
    let side = FLAKE as f32;
    let from = Rect::from_min_size(pos2(f.sprite as f32 * side, 0.0), Vec2::splat(side));
    let uv =
        Rect::from_min_max((from.min.to_vec2() / atlas).to_pos2(), (from.max.to_vec2() / atlas).to_pos2());
    let tint = Color32::WHITE.gamma_multiply(f.alpha * 0.8);
    one.add_rect_with_uv(Rect::from_center_size(at, Vec2::splat(f.size)), uv, tint);
    one.rotate(emath::Rot2::from_angle(f.angle), at);
    mesh.append(one);
}

fn ground(pile: &Pile, area: Rect) -> Mesh {
    let mut mesh = Mesh::default();
    for (i, h) in pile.surface().enumerate() {
        let x = (area.left() + (i as f32 + 0.5) * CELL).min(area.right());
        // The upper pair is a soft edge.
        mesh.colored_vertex(pos2(x, area.bottom() - h - 0.8), Color32::TRANSPARENT);
        mesh.colored_vertex(pos2(x, area.bottom() - h + 0.4), SNOW);
        mesh.colored_vertex(pos2(x, area.bottom()), SNOW);
        if i > 0 {
            let v = i as u32 * 3;
            for k in [0, 1] {
                mesh.add_triangle(v + k - 3, v + k, v + k - 2);
                mesh.add_triangle(v + k - 2, v + k, v + k + 1);
            }
        }
    }
    mesh
}
