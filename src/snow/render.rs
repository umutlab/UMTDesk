//! Draws a snowy world with Direct2D into a transparent window.

use super::flakes::SPRITES;
use super::pile::CELL;
use super::world::{Body, Point, World};
use windows::Win32::Foundation::{E_POINTER, HMODULE, HWND};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{Interface, Result};
use windows_numerics::{Matrix3x2, Vector2};

/// Eight flakes at 96 pixels, the same at 32, then the snowball's shading and its texture.
pub const ATLAS: &[u8] = include_bytes!("../../assets/snow/atlas.png");
const BIG: u32 = 96;
const SMALL: u32 = 32;
const BALL: f32 = 128.0;
/// The ball's radius inside its 128 pixel cell.
const BALL_RADIUS: f32 = 59.5;

pub struct Gpu {
    device: ID3D11Device,
    dxgi: IDXGIFactory2,
    composition: IDCompositionDevice,
    factory: ID2D1Factory1,
    dc: ID2D1DeviceContext3,
    atlas: ID2D1Bitmap1,
    batch: ID2D1SpriteBatch,
    snow: ID2D1LinearGradientBrush,
    ink: ID2D1SolidColorBrush,
    round: ID2D1StrokeStyle1,
}

pub struct Surface {
    swapchain: IDXGISwapChain1,
    bitmap: ID2D1Bitmap1,
    /// Keep the swap chain connected to the window.
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual,
}

const PREMULTIPLIED: D2D1_PIXEL_FORMAT =
    D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };

const fn color(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

const COAL: D2D1_COLOR_F = color(0.09, 0.09, 0.11, 1.0);
const CARROT: D2D1_COLOR_F = color(0.96, 0.47, 0.11, 1.0);
const CARROT_SHADE: D2D1_COLOR_F = color(0.80, 0.34, 0.06, 1.0);
const WOOD: D2D1_COLOR_F = color(0.36, 0.23, 0.14, 1.0);
const WHITE: D2D1_COLOR_F = color(1.0, 1.0, 1.0, 1.0);

impl Gpu {
    pub fn new() -> Result<Self> {
        let mut device = None;
        // SAFETY: out pointers live for the call; every interface is checked.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )?;
            let device: ID3D11Device = device.ok_or(E_POINTER)?;
            let dxgi_device: IDXGIDevice = device.cast()?;
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dc: ID2D1DeviceContext3 = factory
                .CreateDevice(&dxgi_device)?
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?
                .cast()?;
            let stops = [
                D2D1_GRADIENT_STOP { position: 0.0, color: color(0.985, 0.992, 1.0, 1.0) },
                D2D1_GRADIENT_STOP { position: 0.45, color: color(0.93, 0.96, 0.99, 1.0) },
                D2D1_GRADIENT_STOP { position: 1.0, color: color(0.77, 0.85, 0.94, 1.0) },
            ];
            let base: &ID2D1RenderTarget = &dc;
            let stops = base.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
            let snow = base.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: Vector2 { x: 0.0, y: -60.0 },
                    endPoint: Vector2 { x: 0.0, y: 0.0 },
                },
                None,
                &stops,
            )?;
            let round = factory.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES1 {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 1.0,
                    ..Default::default()
                },
                None,
            )?;
            Ok(Self {
                atlas: load_atlas(&dc)?,
                batch: dc.CreateSpriteBatch()?,
                ink: base.CreateSolidColorBrush(&WHITE, None)?,
                snow,
                round,
                dxgi: dxgi_device.GetAdapter()?.GetParent()?,
                composition: DCompositionCreateDevice(&dxgi_device)?,
                factory,
                dc,
                device,
            })
        }
    }

    pub fn surface(&self, hwnd: HWND, size: (u32, u32)) -> Result<Surface> {
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: size.0,
            Height: size.1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            ..Default::default()
        };
        // SAFETY: `hwnd` outlives the surface; buffer 0 is always the current back buffer.
        unsafe {
            let swapchain = self.dxgi.CreateSwapChainForComposition(&self.device, &desc, None)?;
            let target = self.composition.CreateTargetForHwnd(hwnd, true)?;
            let visual = self.composition.CreateVisual()?;
            visual.SetContent(&swapchain)?;
            target.SetRoot(&visual)?;
            self.composition.Commit()?;
            let back: IDXGISurface = swapchain.GetBuffer(0)?;
            let bitmap = self.dc.CreateBitmapFromDxgiSurface(
                &back,
                Some(&D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: PREMULTIPLIED,
                    dpiX: 96.0,
                    dpiY: 96.0,
                    bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                    ..Default::default()
                }),
            )?;
            Ok(Surface { swapchain, bitmap, _target: target, _visual: visual })
        }
    }

    pub fn draw(&self, surface: &Surface, world: &World, scale: f32) -> Result<()> {
        self.paint(&surface.bitmap, world, scale)?;
        // SAFETY: plain COM call on a live swap chain.
        unsafe { surface.swapchain.Present(0, DXGI_PRESENT(0)).ok() }
    }

    fn paint(&self, target: &ID2D1Bitmap1, world: &World, scale: f32) -> Result<()> {
        // SAFETY: all resources belong to `self.dc`; BeginDraw is always paired with EndDraw.
        unsafe {
            self.dc.SetTarget(target);
            self.dc.BeginDraw();
            self.dc.Clear(None);
            let painted = self.scene(world, scale);
            let ended = self.dc.EndDraw(None, None);
            self.dc.SetTarget(None);
            painted.and(ended)
        }
    }

    unsafe fn scene(&self, world: &World, scale: f32) -> Result<()> {
        // SAFETY: called between BeginDraw and EndDraw.
        unsafe {
            self.flakes(world, scale)?;
            let base = Matrix3x2::scale(scale, scale);
            for body in world.bodies() {
                self.body(body, base)?;
            }
            self.dc.SetTransform(&base);
            self.pile(world)
        }
    }

    unsafe fn flakes(&self, world: &World, scale: f32) -> Result<()> {
        let all = &world.flakes.all;
        let (mut to, mut from, mut tint, mut turn) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for f in all {
            let size = f.size * scale;
            let (x, y) = (f.x * scale, f.y * scale);
            to.push(rect(x - size / 2.0, y - size / 2.0, size, size));
            // The small copy is already smooth at this size; shrinking the big one flickers.
            let (side, top) = if size > 40.0 { (BIG, 0) } else { (SMALL, BIG) };
            let left = f.sprite.min(SPRITES - 1) as u32 * side;
            from.push(D2D_RECT_U { left, top, right: left + side, bottom: top + side });
            tint.push(color(1.0, 1.0, 1.0, f.alpha));
            turn.push(turn_around(f.angle, Vector2 { x, y }));
        }
        if all.is_empty() {
            return Ok(());
        }
        // SAFETY: four arrays of `all.len()` elements, read during the call only.
        unsafe {
            self.batch.Clear();
            self.batch.AddSprites(
                all.len() as u32,
                to.as_ptr(),
                Some(from.as_ptr()),
                Some(tint.as_ptr()),
                Some(turn.as_ptr()),
                size_of::<D2D_RECT_F>() as u32,
                size_of::<D2D_RECT_U>() as u32,
                size_of::<D2D1_COLOR_F>() as u32,
                size_of::<Matrix3x2>() as u32,
            )?;
            self.dc.SetTransform(&Matrix3x2::identity());
            self.dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED); // sprite batches need it
            self.dc.DrawSpriteBatch(
                &self.batch,
                0,
                all.len() as u32,
                &self.atlas,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                D2D1_SPRITE_OPTIONS_CLAMP_TO_SOURCE_RECTANGLE,
            );
            self.dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        Ok(())
    }

    unsafe fn pile(&self, world: &World) -> Result<()> {
        let heights = world.pile.heights();
        if heights.iter().all(|h| *h < 0.3) {
            return Ok(());
        }
        let top: Vec<Vector2> = world
            .pile
            .surface()
            .enumerate()
            .map(|(i, h)| Vector2 { x: (i as f32 + 0.5) * CELL, y: world.floor - h - bump(i, h) })
            .collect();
        let first = Vector2 { x: -2.0, y: top[0].y };
        let last = Vector2 { x: world.width + 2.0, y: top[top.len() - 1].y };
        let floor = world.floor + 2.0;
        // SAFETY: geometry calls in the documented order.
        unsafe {
            let shape = self.path(first, true, |sink| {
                sink.AddLines(&top);
                sink.AddLines(&[last, Vector2 { x: last.x, y: floor }, Vector2 { x: first.x, y: floor }]);
            })?;
            let move_down = Matrix3x2::translation(0.0, world.floor);
            self.snow.SetTransform(&move_down);
            self.dc.FillGeometry(&shape, &self.snow, None);
            let crest = self.path(first, false, |sink| {
                sink.AddLines(&top);
                sink.AddLine(last);
            })?;
            self.ink.SetColor(&color(1.0, 1.0, 1.0, 0.85));
            self.dc.DrawGeometry(&crest, &self.ink, 1.4, &self.round);
        }
        Ok(())
    }

    fn path(
        &self,
        start: Vector2,
        filled: bool,
        add: impl FnOnce(&ID2D1GeometrySink),
    ) -> Result<ID2D1PathGeometry1> {
        let (begin, end) = if filled {
            (D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED)
        } else {
            (D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN)
        };
        // SAFETY: the sink is opened, filled and closed in order.
        unsafe {
            let path = self.factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(start, begin);
            add(&sink);
            sink.EndFigure(end);
            sink.Close()?;
            Ok(path)
        }
    }

    unsafe fn body(&self, body: &Body, base: Matrix3x2) -> Result<()> {
        let balls: Vec<(Point, f32)> = body.balls().collect();
        // SAFETY: called between BeginDraw and EndDraw.
        unsafe {
            for &(c, r) in &balls {
                // A little deeper, so that the ball sits in the snow instead of on it.
                let sink = if body.is_snowman() { 0.0 } else { r * 0.06 };
                let c = Vector2 { x: c.x, y: c.y + sink };
                let side = BALL * r / BALL_RADIUS;
                let to = rect(c.x - side / 2.0, c.y - side / 2.0, side, side);
                for (left, angle) in [(0.0, 0.0), (BALL, body.angle)] {
                    // The light stays where it is; only the surface turns.
                    self.dc.SetTransform(&(turn_around(angle, c) * base));
                    self.dc.DrawBitmap(
                        &self.atlas,
                        Some(&to),
                        1.0,
                        D2D1_INTERPOLATION_MODE_LINEAR,
                        Some(&rect(left, BALL, BALL, BALL)),
                        None,
                    );
                }
            }
            self.dc.SetTransform(&base);
            if let [.., torso, head] = balls[..] {
                self.face(head, torso, (body.age / 0.6).clamp(0.0, 1.0))?;
            }
        }
        Ok(())
    }

    /// `grown` goes from 0 to 1 while eyes, nose and arms pop out.
    unsafe fn face(&self, head: (Point, f32), torso: (Point, f32), grown: f32) -> Result<()> {
        // Overshoots a little and settles.
        let g = 1.0 + 2.2 * (grown - 1.0).powi(3) + 1.2 * (grown - 1.0).powi(2);
        let on = |(c, r): (Point, f32), x: f32, y: f32| Vector2 { x: c.x + x * r, y: c.y + y * r };
        // SAFETY: called between BeginDraw and EndDraw.
        unsafe {
            let dot = |at: Vector2, r: f32, c: D2D1_COLOR_F| {
                self.ink.SetColor(&c);
                self.dc.FillEllipse(&D2D1_ELLIPSE { point: at, radiusX: r, radiusY: r }, &self.ink);
            };
            let r = torso.1;
            self.ink.SetColor(&WOOD);
            for side in [-1.0, 1.0] {
                let arm = |x: f32, y: f32| on(torso, side * (0.88 + x * g), -0.12 - y * g);
                let line = |a: Vector2, b: Vector2, w: f32| {
                    self.dc.DrawLine(a, b, &self.ink, r * w, &self.round);
                };
                line(arm(0.0, 0.0), arm(0.95, 0.62), 0.085);
                line(arm(0.62, 0.40), arm(0.68, 0.80), 0.055);
                line(arm(0.70, 0.46), arm(1.12, 0.44), 0.055);
            }
            for y in [-0.42, -0.08, 0.26] {
                dot(on(torso, 0.04, y), r * 0.075 * g, COAL);
            }
            let r = head.1;
            for x in [-0.32, 0.36] {
                dot(on(head, x, -0.2), r * 0.115 * g, COAL);
                dot(on(head, x - 0.035, -0.24), r * 0.035 * g, WHITE);
            }
            for (x, y) in [(-0.34, 0.33), (-0.18, 0.44), (0.02, 0.49), (0.22, 0.46), (0.38, 0.36)] {
                dot(on(head, x, y), r * 0.05 * g, COAL);
            }
            // The carrot points a little to the side, as if seen from the front.
            let (root, tip) = (on(head, 0.0, 0.06), on(head, 0.98 * g, 0.20));
            let nose = |top: f32, bottom: f32, c: D2D1_COLOR_F| -> Result<()> {
                let start = Vector2 { x: root.x, y: root.y - r * top * g };
                let shape = self.path(start, true, |sink| {
                    sink.AddLine(tip);
                    sink.AddLine(Vector2 { x: root.x, y: root.y + r * bottom * g });
                    sink.AddArc(&D2D1_ARC_SEGMENT {
                        point: start,
                        size: D2D_SIZE_F { width: r * 0.12 * g + 0.01, height: r * 0.15 * g + 0.01 },
                        rotationAngle: 0.0,
                        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                        arcSize: D2D1_ARC_SIZE_SMALL,
                    });
                })?;
                self.ink.SetColor(&c);
                self.dc.FillGeometry(&shape, &self.ink, None);
                Ok(())
            };
            nose(0.15, 0.15, CARROT_SHADE)?;
            nose(0.15, 0.06, CARROT)
        }
    }
}

/// Keeps the crest from looking like a ruler, without changing the physics.
pub fn bump(i: usize, height: f32) -> f32 {
    let i = i as f32;
    ((i * 0.9).sin() + (i * 0.37 + 1.0).sin() + (i * 2.3).sin() * 0.5) * (height * 0.08).min(0.9)
}

/// `angle` is in radians, like everywhere in the physics.
fn turn_around(angle: f32, center: Vector2) -> Matrix3x2 {
    Matrix3x2::rotation_around(angle.to_degrees(), center)
}

fn rect(left: f32, top: f32, width: f32, height: f32) -> D2D_RECT_F {
    D2D_RECT_F { left, top, right: left + width, bottom: top + height }
}

fn load_atlas(dc: &ID2D1DeviceContext3) -> Result<ID2D1Bitmap1> {
    let mut image = image::load_from_memory(ATLAS).expect("the atlas is part of the program").into_rgba8();
    for p in image.pixels_mut() {
        let [r, g, b, a] = p.0;
        let by_alpha = |c: u8| ((u32::from(c) * u32::from(a) + 127) / 255) as u8;
        p.0 = [by_alpha(b), by_alpha(g), by_alpha(r), a];
    }
    let (width, height) = image.dimensions();
    let properties =
        D2D1_BITMAP_PROPERTIES1 { pixelFormat: PREMULTIPLIED, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
    let pixels = Some(image.as_ptr().cast());
    // SAFETY: `image` holds `height` rows of `width * 4` bytes.
    unsafe { dc.CreateBitmap(D2D_SIZE_U { width, height }, pixels, width * 4, &properties) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(world: &World, scale: f32) -> image::RgbaImage {
        let gpu = Gpu::new().unwrap();
        let size = D2D_SIZE_U { width: (world.width * scale) as u32, height: (world.floor * scale) as u32 };
        let make = |options| D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: PREMULTIPLIED,
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: options,
            ..Default::default()
        };
        // SAFETY: the mapped rows are read before Unmap.
        unsafe {
            let target = gpu.dc.CreateBitmap(size, None, 0, &make(D2D1_BITMAP_OPTIONS_TARGET)).unwrap();
            gpu.paint(&target, world, scale).unwrap();
            let read = D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
            let copy = gpu.dc.CreateBitmap(size, None, 0, &make(read)).unwrap();
            copy.CopyFromBitmap(None, &target, None).unwrap();
            let map = copy.Map(D2D1_MAP_OPTIONS_READ).unwrap();
            let out = image::RgbaImage::from_fn(size.width, size.height, |x, y| {
                let p = map.bits.add((y * map.pitch + x * 4) as usize).cast::<[u8; 4]>().read();
                image::Rgba([p[2], p[1], p[0], p[3]])
            });
            copy.Unmap().unwrap();
            out
        }
    }

    /// Snow, one snowman of each size, a big ball and a small one.
    fn scene() -> World {
        let mut w = World::new(960.0, 420.0, 3);
        for i in 0..4000 {
            w.pile.deposit((i * 53 % 960) as f32, 16.0);
            w.pile.relax();
        }
        for (x, balls) in
            [(230.0, &[46.0, 32.0, 23.0][..]), (560.0, &[40.0, 27.0]), (760.0, &[34.0]), (840.0, &[14.0])]
        {
            for (i, r) in balls.iter().enumerate() {
                w.add_ball(Point { x, y: 250.0 - i as f32 * 90.0 }, *r);
            }
        }
        for _ in 0..240 {
            w.step(1.0 / 60.0);
        }
        w
    }

    #[test]
    fn a_quarter_turn_is_a_quarter_turn() {
        let m = turn_around(std::f32::consts::FRAC_PI_2, Vector2 { x: 0.0, y: 0.0 });
        assert!((m.m12 - 1.0).abs() < 1e-5 && m.m11.abs() < 1e-5, "{m:?}");
    }

    #[test]
    fn the_scene_is_drawn_and_the_sky_stays_clear() {
        let w = scene();
        assert_eq!(w.bodies().iter().filter(|b| b.is_snowman()).count(), 2);
        for scale in [1.0, 1.5] {
            let image = picture(&w, scale);
            let at = |x: f32, y: f32| image.get_pixel((x * scale) as u32, (y * scale) as u32).0;
            let ground = at(400.0, 415.0);
            assert!(ground[3] == 255 && ground[2] > 180, "snow is opaque and white: {ground:?}");
            let (head, r) = w.bodies()[0].balls().last().unwrap();
            assert!(
                at(head.x + r * 0.5, head.y + r * 0.13)[0] > at(head.x + r * 0.5, head.y + r * 0.13)[2] + 80,
                "nose"
            );
            let clear = image.pixels().filter(|p| p.0[3] == 0).count();
            assert!(clear > image.pixels().len() / 2, "most of the desktop shows through");
        }
        if let Some(path) = std::env::var_os("UMT_SNOW_PNG") {
            let mut out = image::RgbaImage::from_pixel(1920, 840, image::Rgba([28, 48, 84, 255]));
            image::imageops::overlay(&mut out, &unmultiply(picture(&w, 2.0)), 0, 0);
            out.save(path).unwrap();
        }
    }

    fn unmultiply(mut image: image::RgbaImage) -> image::RgbaImage {
        for p in image.pixels_mut() {
            let a = u32::from(p.0[3]).max(1);
            for c in &mut p.0[..3] {
                *c = (u32::from(*c) * 255 / a).min(255) as u8;
            }
        }
        image
    }
}
