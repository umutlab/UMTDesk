//! Draws a snowy world with Direct2D into a transparent window.

use super::flakes::SPRITES;
use super::pile::CELL;
use super::world::{Body, Crumb, LITTER, Ledge, Point, Stuff, World};
use std::cell::RefCell;
use std::collections::HashMap;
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

/// See `assets/snow/make_atlas.py` for what is where.
pub const ATLAS: &[u8] = include_bytes!("../../assets/snow/atlas.png");
/// Side of a flake's cell in the first row.
pub const FLAKE: u32 = 16;
const ROW: f32 = 32.0;
const BALL: f32 = 192.0;
/// The ball's radius inside its cell.
const BALL_RADIUS: f32 = 88.0;
const SHADE: f32 = 3.0 * BALL;
const UNDER: f32 = 4.0 * BALL;
const TILE: (u32, u32, u32) = (0, 256, 256);
/// Windows have corners this round, and the snow follows them.
const CORNER: f32 = 8.0;

pub struct Gpu {
    device: ID3D11Device,
    dxgi: IDXGIFactory2,
    composition: IDCompositionDevice,
    factory: ID2D1Factory1,
    dc: ID2D1DeviceContext3,
    atlas: ID2D1Bitmap1,
    batch: ID2D1SpriteBatch,
    snow: ID2D1BitmapBrush1,
    ink: ID2D1SolidColorBrush,
    round: ID2D1StrokeStyle1,
}

/// The snow of a ledge, ready to be drawn. Working out its outline costs far more than
/// drawing it, and it changes slowly.
struct Shape {
    width: f32,
    /// For how many pictures it has been used.
    age: u32,
    /// The snow, and then the layers of shade on it.
    layers: Vec<ID2D1GeometryRealization>,
}

/// By the ledge's id, or `GROUND`. Only for one surface, because each monitor has its own part of a window.
type Shapes = RefCell<HashMap<isize, Shape>>;

/// No window has this handle.
const GROUND: isize = 0;

pub struct Surface {
    swapchain: IDXGISwapChain1,
    bitmap: ID2D1Bitmap1,
    shapes: Shapes,
    /// Keep the swap chain connected to the window.
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual,
}

const PREMULTIPLIED: D2D1_PIXEL_FORMAT =
    D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };

const fn color(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

const COAL: D2D1_COLOR_F = color(0.20, 0.20, 0.20, 1.0);
const CARROT: D2D1_COLOR_F = color(0.87, 0.45, 0.31, 1.0);
const SCARF: D2D1_COLOR_F = color(0.86, 0.44, 0.30, 1.0);
const SCARF_SHADE: D2D1_COLOR_F = color(0.78, 0.37, 0.25, 1.0);
const WOOD: D2D1_COLOR_F = color(0.29, 0.28, 0.26, 1.0);
const SLOPE_SHADE: D2D1_COLOR_F = color(0.42, 0.44, 0.48, 0.04);
const WHITE: D2D1_COLOR_F = color(1.0, 1.0, 1.0, 1.0);

/// What to paint: the ground lies behind all windows, the rest in front of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Ground { flakes: bool },
    Front,
}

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
            let pixels = atlas_pixels();
            let (x, y, side) = TILE;
            let tile = image::imageops::crop_imm(&pixels, x, y, side, side).to_image();
            let wrap = D2D1_BITMAP_BRUSH_PROPERTIES1 {
                extendModeX: D2D1_EXTEND_MODE_WRAP,
                extendModeY: D2D1_EXTEND_MODE_WRAP,
                interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR,
            };
            let snow = dc.CreateBitmapBrush(&upload(&dc, &tile)?, Some(&wrap), None)?;
            Ok(Self {
                atlas: upload(&dc, &pixels)?,
                batch: dc.CreateSpriteBatch()?,
                ink: dc.CreateSolidColorBrush(&WHITE, None)?,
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
            Ok(Surface { swapchain, bitmap, shapes: Shapes::default(), _target: target, _visual: visual })
        }
    }

    pub fn draw(&self, surface: &Surface, world: &World, scale: f32, part: Part) -> Result<()> {
        self.paint(&surface.bitmap, &surface.shapes, world, scale, &[part])?;
        // SAFETY: plain COM call on a live swap chain.
        unsafe { surface.swapchain.Present(0, DXGI_PRESENT(0)).ok() }
    }

    fn paint(
        &self,
        target: &ID2D1Bitmap1,
        shapes: &Shapes,
        world: &World,
        scale: f32,
        parts: &[Part],
    ) -> Result<()> {
        // SAFETY: all resources belong to `self.dc`; BeginDraw is always paired with EndDraw.
        unsafe {
            self.dc.SetTarget(target);
            self.dc.BeginDraw();
            self.dc.Clear(None);
            let painted = parts.iter().try_for_each(|part| self.scene(shapes, world, scale, *part));
            let ended = self.dc.EndDraw(None, None);
            self.dc.SetTarget(None);
            painted.and(ended)
        }
    }

    unsafe fn scene(&self, shapes: &Shapes, world: &World, scale: f32, part: Part) -> Result<()> {
        // SAFETY: called between BeginDraw and EndDraw.
        unsafe {
            if part != (Part::Ground { flakes: false }) {
                self.flakes(world, scale)?;
            }
            let base = Matrix3x2::scale(scale, scale);
            let front = part == Part::Front;
            // Without a front layer the ground has to show everything.
            let alone = part == (Part::Ground { flakes: true });
            for (i, body) in world.bodies().iter().enumerate() {
                if alone || world.is_behind(i) != front {
                    self.body(body, base)?;
                }
            }
            self.dc.SetTransform(&base);
            let mut shapes = shapes.borrow_mut();
            // Often enough for a ball that takes the snow with it.
            let lasts = if world.is_lively() { 2 } else { 10 };
            if front {
                shapes.retain(|id, _| *id == GROUND || world.ledges().iter().any(|l| l.id == *id));
                for ledge in world.ledges() {
                    self.ledge(ledge, &mut shapes, lasts, base)?;
                }
            } else {
                self.pile(world, &mut shapes, lasts, base)?;
            }
            if front || alone {
                for crumb in world.crumbs() {
                    self.crumb(crumb, base)?;
                }
            }
            self.dc.SetTransform(&base);
            Ok(())
        }
    }

    unsafe fn crumb(&self, c: &Crumb, base: Matrix3x2) -> Result<()> {
        let at = Vector2 { x: c.at.x, y: c.at.y };
        // SAFETY: called between BeginDraw and EndDraw.
        unsafe {
            self.dc.SetTransform(&(turn_around(c.angle, at) * base));
            if c.stuff == Stuff::Snow {
                let side = BALL * c.r / BALL_RADIUS;
                let to = rect(at.x - side / 2.0, at.y - side / 2.0, side, side);
                self.sprite(&to, 0.0, 1.0);
                return Ok(());
            }
            // What is left of a snowman fades away in the last second.
            let alpha = c.rest.map_or(1.0, |t| (LITTER - t).clamp(0.0, 1.0));
            let ink = |c: D2D1_COLOR_F| self.ink.SetColor(&D2D1_COLOR_F { a: alpha, ..c });
            let line = |x0: f32, y0: f32, x1: f32, y1: f32, w: f32| {
                let to = |x: f32, y: f32| Vector2 { x: at.x + x * c.r, y: at.y - w * c.r / 2.0 + y * c.r };
                self.dc.DrawLine(to(x0, y0), to(x1, y1), &self.ink, w * c.r, &self.round);
            };
            match c.stuff {
                Stuff::Snow => {}
                Stuff::Coal => {
                    ink(COAL);
                    line(0.0, 0.0, 0.01, 0.0, 0.17);
                }
                Stuff::Carrot => {
                    ink(CARROT);
                    line(-0.25, 0.0, 0.25, -0.03, 0.16);
                }
                Stuff::Twig => {
                    ink(WOOD);
                    line(-0.5, 0.0, 0.4, -0.04, 0.09);
                    line(0.05, -0.02, 0.35, -0.25, 0.07);
                }
                Stuff::Scarf => {
                    ink(SCARF);
                    line(-0.8, 0.0, 0.8, 0.0, 0.26);
                }
            }
        }
        Ok(())
    }

    /// Draws the cell of the ball row that starts at `left`.
    unsafe fn sprite(&self, to: &D2D_RECT_F, left: f32, alpha: f32) {
        // SAFETY: called between BeginDraw and EndDraw.
        unsafe {
            let from = rect(left, ROW, BALL, BALL);
            self.dc.DrawBitmap(
                &self.atlas,
                Some(to),
                alpha,
                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                Some(&from),
                None,
            );
        }
    }

    unsafe fn flakes(&self, world: &World, scale: f32) -> Result<()> {
        let all = &world.flakes.all;
        let (mut to, mut from, mut tint, mut turn) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for f in all {
            let size = f.size * scale;
            let (x, y) = (f.x * scale, f.y * scale);
            to.push(rect(x - size / 2.0, y - size / 2.0, size, size));
            let left = f.sprite.min(SPRITES - 1) as u32 * FLAKE;
            from.push(D2D_RECT_U { left, top: 0, right: left + FLAKE, bottom: FLAKE });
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

    unsafe fn pile(
        &self,
        world: &World,
        shapes: &mut HashMap<isize, Shape>,
        lasts: u32,
        base: Matrix3x2,
    ) -> Result<()> {
        if world.pile.heights().iter().all(|h| *h < 0.3) {
            shapes.remove(&GROUND);
            return Ok(());
        }
        let shape = Self::kept(shapes, GROUND, world.width, lasts, || {
            // From one edge of the screen exactly to the other.
            let last = (world.pile.heights().len() - 1).max(1) as f32;
            let top: Vec<Vector2> = (world.pile.surface().enumerate())
                .map(|(i, h)| Vector2 { x: world.width * i as f32 / last, y: -h - bump(i, h) })
                .collect();
            self.realize(&top, &vec![2.0; top.len()], base.m11)
        })?;
        // SAFETY: called between BeginDraw and EndDraw.
        unsafe {
            self.dc.SetTransform(&(Matrix3x2::translation(0.0, world.floor) * base));
            self.layers(shape);
        }
        Ok(())
    }

    /// The shape with this id, made anew when it is too old or no longer fits.
    fn kept(
        shapes: &mut HashMap<isize, Shape>,
        id: isize,
        width: f32,
        lasts: u32,
        make: impl FnOnce() -> Result<Vec<ID2D1GeometryRealization>>,
    ) -> Result<&Shape> {
        if shapes.get(&id).is_none_or(|s| s.width != width || s.age >= lasts) {
            shapes.insert(id, Shape { width, age: 0, layers: make()? });
        }
        let shape = shapes.get_mut(&id).ok_or(E_POINTER)?;
        shape.age += 1;
        Ok(shape)
    }

    unsafe fn layers(&self, shape: &Shape) {
        for (i, layer) in shape.layers.iter().enumerate() {
            // SAFETY: called between BeginDraw and EndDraw.
            unsafe { self.dc.DrawGeometryRealization(layer, &self.paint_of(i)) };
        }
    }

    fn realize(&self, top: &[Vector2], bottom: &[f32], scale: f32) -> Result<Vec<ID2D1GeometryRealization>> {
        // A quarter of a pixel off cannot be seen.
        let tolerance = 0.25 / scale.max(0.1);
        let layers = self.blanket(top, bottom)?;
        // SAFETY: plain creation from geometry that is closed.
        layers.iter().map(|g| unsafe { self.dc.CreateFilledGeometryRealization(g, tolerance) }).collect()
    }

    /// What the layers of a blanket are painted with, the first being the snow.
    fn paint_of(&self, layer: usize) -> ID2D1Brush {
        if layer == 0 {
            return self.snow.clone().into();
        }
        // SAFETY: a plain setter.
        unsafe { self.ink.SetColor(&SLOPE_SHADE) };
        self.ink.clone().into()
    }

    /// Snow between the line `top` and the height `bottom` below each of its points, and
    /// the shade on it.
    fn blanket(&self, top: &[Vector2], bottom: &[f32]) -> Result<Vec<ID2D1PathGeometry1>> {
        let Some(&first) = top.first() else { return Ok(Vec::new()) };
        let under: Vec<Vector2> =
            top.iter().zip(bottom).rev().map(|(p, y)| Vector2 { x: p.x, y: *y }).collect();
        // SAFETY: geometry calls in the documented order.
        unsafe {
            let shape = self.path(first, |sink| {
                sink.AddBeziers(&smooth(top));
                sink.AddLine(under[0]);
                sink.AddBeziers(&smooth(&under));
            })?;
            let mut layers = vec![shape];
            // The light comes from the left, so slopes to the right are a little darker.
            let mut dark = 0.0;
            let shade: Vec<f32> = (0..top.len())
                .map(|i| {
                    let ahead = top[(i + 3).min(top.len() - 1)].y - top[i.saturating_sub(3)].y;
                    let wanted = ((ahead / (6.0 * CELL) - 0.08) * 3.0).clamp(0.0, 1.0);
                    dark += (wanted - dark) * 0.3;
                    dark
                })
                .collect();
            // Several faint layers make a soft end.
            for layer in 0..4 {
                let part = |s: f32| (s * 1.5 - layer as f32 * 0.25).clamp(0.0, 1.0);
                if shade.iter().all(|s| part(*s) < 0.05) {
                    break;
                }
                let lower = |i: usize| top[i].y + (bottom[i] - top[i].y) * part(shade[i]);
                let lower: Vec<Vector2> =
                    (0..top.len()).rev().map(|i| Vector2 { x: top[i].x, y: lower(i) }).collect();
                let shape = self.path(first, |sink| {
                    sink.AddBeziers(&smooth(top));
                    sink.AddLine(lower[0]);
                    sink.AddBeziers(&smooth(&lower));
                })?;
                layers.push(shape);
            }
            Ok(layers)
        }
    }

    unsafe fn ledge(
        &self,
        l: &Ledge,
        shapes: &mut HashMap<isize, Shape>,
        lasts: u32,
        base: Matrix3x2,
    ) -> Result<()> {
        if l.open.is_empty() || l.pile.heights().iter().all(|h| *h < 0.3) {
            shapes.remove(&l.id);
            return Ok(());
        }
        let shape = Self::kept(shapes, l.id, l.width, lasts, || self.ledge_layers(l, base.m11))?;
        // SAFETY: every clip that is pushed is popped.
        unsafe {
            for &(from, to) in &l.open {
                self.dc.SetTransform(&base);
                self.dc.PushAxisAlignedClip(
                    &rect(from - 1.0, l.top - 100.0, to - from + 2.0, 130.0),
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
                self.dc.SetTransform(&(Matrix3x2::translation(l.left, l.top) * base));
                self.layers(shape);
                self.dc.PopAxisAlignedClip();
            }
        }
        Ok(())
    }

    /// The snow on a ledge that starts at 0, 0.
    fn ledge_layers(&self, l: &Ledge, scale: f32) -> Result<Vec<ID2D1GeometryRealization>> {
        let (mut top, mut bottom) = (Vec::new(), Vec::new());
        for (i, h) in l.pile.surface().enumerate() {
            // From one end exactly to the other, where the snow runs out in a curve.
            let x = l.width * i as f32 / (l.pile.heights().len() - 1).max(1) as f32;
            let end = (x.min(l.width - x) / 14.0).clamp(0.0, 1.0);
            let h = h * (1.0 - (1.0 - end).powi(2)).sqrt();
            // Follow the round corner of the window.
            let into = (CORNER - x.min(l.width - x)).clamp(0.0, CORNER);
            let edge = (CORNER - (CORNER * CORNER - into * into).sqrt()) * 0.7;
            // It hangs over the edge a little, more in some places than in others.
            let wave = 2.0 + 1.3 * (i as f32 * 0.16).sin() + 0.7 * (i as f32 * 0.41 + 2.0).sin();
            top.push(Vector2 { x, y: edge - h - bump(i, h) * 0.6 });
            bottom.push(edge + wave * (h / 5.0).min(1.0) * end);
        }
        self.realize(&top, &bottom, scale)
    }

    /// A closed shape.
    fn path(&self, start: Vector2, add: impl FnOnce(&ID2D1GeometrySink)) -> Result<ID2D1PathGeometry1> {
        // SAFETY: the sink is opened, filled and closed in order.
        unsafe {
            let path = self.factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.SetFillMode(D2D1_FILL_MODE_WINDING);
            sink.BeginFigure(start, D2D1_FIGURE_BEGIN_FILLED);
            add(&sink);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            Ok(path)
        }
    }

    unsafe fn body(&self, body: &Body, base: Matrix3x2) -> Result<()> {
        let balls: Vec<(Point, f32)> = body.balls().collect();
        let man = body.is_snowman();
        // A landing presses it flat for a moment, from the ground up.
        let foot = Vector2 { x: body.at.x, y: body.at.y + body.parts[0] };
        let base = Matrix3x2 {
            m11: 1.0 + body.squash * 0.6,
            m12: 0.0,
            m21: 0.0,
            m22: 1.0 - body.squash,
            m31: -foot.x * body.squash * 0.6,
            m32: foot.y * body.squash,
        } * base;
        // SAFETY: called between BeginDraw and EndDraw.
        unsafe {
            for (i, &(c, r)) in balls.iter().enumerate() {
                // A little deeper, so that the ball sits in the snow instead of on it.
                let c = Vector2 { x: c.x, y: c.y + if man { 0.0 } else { r * 0.06 } };
                let side = BALL * r / BALL_RADIUS;
                self.dc.SetTransform(&base);
                if i > 0 {
                    // The shadow on the ball below.
                    self.sprite(&rect(c.x - r * 0.95, c.y + r * 0.45, r * 1.9, r * 0.95), UNDER, 1.0);
                }
                let to = rect(c.x - side / 2.0, c.y - side / 2.0, side, side);
                // The light stays where it is; only the ball turns.
                let angle = if man { (i + body.shape) as f32 * 2.1 } else { body.angle };
                self.dc.SetTransform(&(turn_around(angle, c) * base));
                self.sprite(&to, ((body.shape + i) % 3) as f32 * BALL, 1.0);
                self.dc.SetTransform(&base);
                self.sprite(&to, SHADE, 1.0);
            }
            if let [.., torso, head] = balls[..] {
                self.dress(body, head, torso, (body.age / 0.6).clamp(0.0, 1.0))?;
            }
        }
        Ok(())
    }

    /// Arms, scarf and face. `grown` goes from 0 to 1 while they pop out.
    unsafe fn dress(&self, body: &Body, head: (Point, f32), torso: (Point, f32), grown: f32) -> Result<()> {
        // Overshoots a little and settles.
        let g = 1.0 + 2.2 * (grown - 1.0).powi(3) + 1.2 * (grown - 1.0).powi(2);
        let on = |(c, r): (Point, f32), x: f32, y: f32| Vector2 { x: c.x + x * r, y: c.y + y * r };
        // SAFETY: called between BeginDraw and EndDraw.
        unsafe {
            let r = torso.1;
            self.ink.SetColor(&WOOD);
            for side in [-1.0, 1.0] {
                let arm = |x: f32, y: f32| on(torso, side * (0.80 + x * g), -0.22 - y * g);
                let line = |a: Vector2, b: Vector2, w: f32| {
                    self.dc.DrawLine(a, b, &self.ink, r * w, &self.round);
                };
                line(arm(0.0, 0.0), arm(0.36, 0.20), 0.075);
                line(arm(0.36, 0.20), arm(0.52, 0.40), 0.06);
                line(arm(0.34, 0.19), arm(0.62, 0.27), 0.055);
                line(arm(0.36, 0.20), arm(0.33, 0.42), 0.05);
            }
            if body.parts.len() > 2 {
                self.scarf(head, torso, g, body.look)?;
            }
            // The face is on a sphere that turns: right is `yaw`, down is `pitch`.
            let r = head.1;
            let (yaw, pitch) = (body.look.x * 0.62, body.look.y * 0.8);
            let place = |turn: f32, up: f32, out: f32| {
                let (yaw, pitch) = (yaw + turn, pitch - up);
                on(head, out * yaw.sin() * pitch.cos(), out * pitch.sin())
            };
            for turn in [-0.36, 0.36] {
                // Narrower the farther it is turned away, and gone behind the head.
                let width = (yaw + turn).cos();
                if width > 0.12 {
                    self.ink.SetColor(&COAL);
                    let (point, size) = (place(turn, 0.24, 0.94), r * 0.082 * g);
                    let eye = D2D1_ELLIPSE { point, radiusX: size * width.powf(0.6), radiusY: size };
                    self.dc.FillEllipse(&eye, &self.ink);
                }
            }
            // Seen from the front the carrot is short; looking sideways shows its length.
            let (root, tip) = (place(0.05, 0.02, 0.92), place(0.22, 0.05, 0.92 + 0.62 * g));
            let (dx, dy) = (tip.x - root.x, tip.y - root.y);
            let long = dx.hypot(dy).max(0.01);
            let (nx, ny) = (-dy / long * r * 0.115 * g, dx / long * r * 0.115 * g);
            let shape = self.path(Vector2 { x: root.x + nx, y: root.y + ny }, |sink| {
                let round = |x: f32, y: f32, size: f32| D2D1_ARC_SEGMENT {
                    point: Vector2 { x, y },
                    size: D2D_SIZE_F { width: size, height: size },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                };
                sink.AddArc(&round(root.x - nx, root.y - ny, r * 0.1 * g + 0.01));
                sink.AddLine(Vector2 { x: tip.x - nx * 0.45, y: tip.y - ny * 0.45 });
                sink.AddArc(&round(tip.x + nx * 0.45, tip.y + ny * 0.45, r * 0.05 * g + 0.01));
            })?;
            self.ink.SetColor(&CARROT);
            self.dc.FillGeometry(&shape, &self.ink, None);
        }
        Ok(())
    }

    /// A band around the neck with one end hanging down.
    unsafe fn scarf(&self, head: (Point, f32), torso: (Point, f32), g: f32, look: Point) -> Result<()> {
        let (r, x) = (head.1, head.0.x);
        let y = head.0.y + r * 0.62;
        let (wide, high) = (r * 0.90 * g, r * 0.42 * g);
        let at = |x: f32, y: f32| Vector2 { x, y };
        let bend = |a: Vector2, b: Vector2| D2D1_QUADRATIC_BEZIER_SEGMENT { point1: a, point2: b };
        // SAFETY: called between BeginDraw and EndDraw.
        unsafe {
            // It hangs a little to the side the head turns away from.
            let hang = x + r * (0.34 - look.x * 0.12);
            let end = y + high * 0.6 + torso.1 * 0.62 * g;
            let tail = self.path(at(hang - r * 0.17, y + high * 0.5), |sink| {
                sink.AddLine(at(hang + r * 0.20, y + high * 0.4));
                sink.AddLine(at(hang + r * 0.36, end - r * 0.05));
                sink.AddLine(at(hang - r * 0.04, end + r * 0.04));
            })?;
            self.ink.SetColor(&SCARF_SHADE);
            self.dc.FillGeometry(&tail, &self.ink, None);
            let band = self.path(at(x - wide, y - high * 0.42), |sink| {
                sink.AddQuadraticBezier(&bend(at(x, y + high * 0.12), at(x + wide, y - high * 0.42)));
                sink.AddLine(at(x + wide * 0.98, y + high * 0.50));
                sink.AddQuadraticBezier(&bend(at(x, y + high * 1.12), at(x - wide * 0.98, y + high * 0.50)));
            })?;
            self.ink.SetColor(&SCARF);
            self.dc.FillGeometry(&band, &self.ink, None);
        }
        Ok(())
    }
}

/// A smooth curve through all points, the first of which is where the pen already is.
fn smooth(points: &[Vector2]) -> Vec<D2D1_BEZIER_SEGMENT> {
    let at = |i: usize| points[i.min(points.len() - 1)];
    let mix = |a: Vector2, b: Vector2, c: Vector2, k: f32| Vector2 {
        x: a.x + (c.x - b.x) * k,
        y: a.y + (c.y - b.y) * k,
    };
    (1..points.len())
        .map(|i| D2D1_BEZIER_SEGMENT {
            point1: mix(at(i - 1), at(i.saturating_sub(2)), at(i), 1.0 / 6.0),
            point2: mix(at(i), at(i - 1), at(i + 1), -1.0 / 6.0),
            point3: at(i),
        })
        .collect()
}

/// Keeps the crest from looking like a ruler, without changing the physics.
pub fn bump(i: usize, height: f32) -> f32 {
    let i = i as f32;
    ((i * 0.31).sin() + (i * 0.17 + 1.0).sin()) * (height * 0.06).min(0.8)
}

/// `angle` is in radians, like everywhere in the physics.
fn turn_around(angle: f32, center: Vector2) -> Matrix3x2 {
    Matrix3x2::rotation_around(angle.to_degrees(), center)
}

fn rect(left: f32, top: f32, width: f32, height: f32) -> D2D_RECT_F {
    D2D_RECT_F { left, top, right: left + width, bottom: top + height }
}

/// Blue first and multiplied by alpha, as Direct2D wants it.
fn atlas_pixels() -> image::RgbaImage {
    let mut image = image::load_from_memory(ATLAS).expect("the atlas is part of the program").into_rgba8();
    for p in image.pixels_mut() {
        let [r, g, b, a] = p.0;
        let by_alpha = |c: u8| ((u32::from(c) * u32::from(a) + 127) / 255) as u8;
        p.0 = [by_alpha(b), by_alpha(g), by_alpha(r), a];
    }
    image
}

fn upload(dc: &ID2D1DeviceContext3, image: &image::RgbaImage) -> Result<ID2D1Bitmap1> {
    let (width, height) = image.dimensions();
    let properties =
        D2D1_BITMAP_PROPERTIES1 { pixelFormat: PREMULTIPLIED, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
    let pixels = Some(image.as_ptr().cast());
    // SAFETY: `image` holds `height` rows of `width * 4` bytes.
    unsafe { dc.CreateBitmap(D2D_SIZE_U { width, height }, pixels, width * 4, &properties) }
}

#[cfg(test)]
mod tests {
    use super::super::ledges::Edge;
    use super::*;

    fn picture(world: &World, scale: f32) -> image::RgbaImage {
        next_picture(&Gpu::new().unwrap(), &Shapes::default(), world, scale)
    }

    fn next_picture(gpu: &Gpu, shapes: &Shapes, world: &World, scale: f32) -> image::RgbaImage {
        paint_parts(gpu, shapes, world, scale, &[Part::Ground { flakes: false }, Part::Front])
    }

    fn paint_parts(
        gpu: &Gpu,
        shapes: &Shapes,
        world: &World,
        scale: f32,
        parts: &[Part],
    ) -> image::RgbaImage {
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
            gpu.paint(&target, shapes, world, scale, parts).unwrap();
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

    /// Two snowmen, balls, a ball that just burst, a window and a text box.
    fn scene() -> World {
        let mut w = World::new(960.0, 420.0, 3);
        let edge =
            |id, left, right, top, field| Edge { id, left, right, top, field, open: vec![(left, right)] };
        w.set_edges(&[edge(1, 640.0, 930.0, 130.0, false), edge(2, 60.0, 330.0, 90.0, true)], 0.016);
        for i in 0..9000 {
            w.pile.snow((i * 53 % 960) as f32, 26.0, 32.0);
            w.pile.relax();
        }
        for (x, balls) in
            [(130.0, &[46.0, 32.0, 23.0][..]), (330.0, &[40.0, 27.0]), (450.0, &[34.0]), (510.0, &[14.0])]
        {
            for (i, r) in balls.iter().enumerate() {
                w.add_ball(Point { x, y: 340.0 - i as f32 * 78.0 }, *r);
            }
        }
        for _ in 0..1800 {
            w.step(1.0 / 60.0, Some(Point { x: 600.0, y: 200.0 }));
        }
        w.add_ball(Point { x: 760.0, y: 128.0 }, 20.0);
        for _ in 0..30 {
            w.step(1.0 / 60.0, Some(Point { x: 600.0, y: 200.0 }));
        }
        w.add_ball(Point { x: 600.0, y: 140.0 }, 26.0);
        for _ in 0..41 {
            w.step(1.0 / 60.0, Some(Point { x: 600.0, y: 200.0 }));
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
            let ground = at(420.0, 415.0);
            assert!(ground[3] == 255 && ground[2] > 180, "snow is opaque and white: {ground:?}");
            let carrots =
                image.pixels().filter(|p| p.0[3] == 255 && p.0[0] > p.0[2].saturating_add(100)).count();
            assert!(carrots > 200, "noses and a scarf: {carrots}");
            assert!(at(200.0, 86.0)[3] == 255, "snow on the text box");
            let clear = image.pixels().filter(|p| p.0[3] == 0).count();
            assert!(clear > image.pixels().len() / 2, "most of the desktop shows through");
        }
        if let Some(path) = std::env::var_os("UMT_SNOW_PNG") {
            let mut out = image::RgbaImage::from_pixel(1920, 840, image::Rgba([26, 26, 26, 255]));
            image::imageops::overlay(&mut out, &unmultiply(picture(&w, 2.0)), 0, 0);
            out.save(path).unwrap();
        }
    }

    fn snowy_world() -> World {
        let mut w = World::new(600.0, 400.0, 3);
        for i in 0..6000 {
            w.pile.snow((i * 53 % 600) as f32, 26.0, 32.0);
            w.pile.relax();
        }
        w
    }

    #[test]
    fn without_a_front_the_ground_shows_everything() {
        let (gpu, mut w) = (Gpu::new().unwrap(), snowy_world());
        let draw =
            |w: &World| paint_parts(&gpu, &Shapes::default(), w, 1.0, &[Part::Ground { flakes: true }]);
        let solid = |image: &image::RgbaImage, p: Point| image.get_pixel(p.x as u32, p.y as u32).0[3] > 200;
        assert!(w.press(Point { x: 100.0, y: 395.0 }));
        for i in 0..60 {
            w.drag(Point { x: 100.0 + i as f32 * 5.0, y: 395.0 - i as f32 * 5.0 });
            w.step(1.0 / 60.0, None);
        }
        assert!(solid(&draw(&w), w.bodies()[0].at), "the ball in the hand");
        w.release();
        w.clear();
        w.add_ball(Point { x: 300.0, y: 60.0 }, 30.0);
        while w.crumbs().is_empty() {
            w.step(1.0 / 60.0, None);
        }
        w.step(1.0 / 60.0, None);
        let big = w.crumbs().iter().max_by(|a, b| a.r.total_cmp(&b.r)).unwrap();
        assert!(solid(&draw(&w), big.at), "the pieces");
    }

    #[test]
    fn cleared_snow_does_not_come_back() {
        let (gpu, shapes, mut w) = (Gpu::new().unwrap(), Shapes::default(), snowy_world());
        let draw = |w: &World| paint_parts(&gpu, &shapes, w, 1.0, &[Part::Ground { flakes: false }]);
        assert_eq!(draw(&w).get_pixel(300, 390).0[3], 255);
        w.clear();
        draw(&w);
        w.pile.heap(300.0, 100.0, 200.0);
        assert_eq!(draw(&w).get_pixel(300, 388).0[3], 0);
    }

    #[test]
    fn kept_shapes_follow_their_window() {
        let (gpu, shapes) = (Gpu::new().unwrap(), Shapes::default());
        let mut w = World::new(900.0, 400.0, 3);
        let edge = |left: f32, right: f32, top| {
            [Edge { id: 1, left, right, top, field: false, open: vec![(left, right)] }]
        };
        w.set_edges(&edge(100.0, 400.0, 200.0), 0.016);
        for _ in 0..3600 {
            w.step(1.0 / 60.0, None);
        }
        // Flakes are never this solid over a whole row.
        let snowy = |image: &image::RgbaImage, from: u32, to: u32, y: u32| {
            (from..to).filter(|x| image.get_pixel(*x, y).0[3] == 255).count() as u32 * 10 > (to - from) * 8
        };
        let first = next_picture(&gpu, &shapes, &w, 1.0);
        assert!(snowy(&first, 120, 380, 199));
        w.set_edges(&edge(130.0, 430.0, 210.0), 0.1);
        let moved = next_picture(&gpu, &shapes, &w, 1.0);
        assert!(snowy(&moved, 150, 410, 209), "moved with the window");
        w.set_edges(&edge(130.0, 330.0, 210.0), 0.1);
        let narrow = next_picture(&gpu, &shapes, &w, 1.0);
        assert!(snowy(&narrow, 150, 310, 209) && !snowy(&narrow, 340, 420, 209), "and shrinks with it");
        w.set_edges(&[], 0.1);
        next_picture(&gpu, &shapes, &w, 1.0);
        assert!(shapes.borrow().keys().all(|id| *id == GROUND), "nothing is kept for a closed window");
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
