//! Snow on the desktop: it falls, piles up on the taskbar, on windows and on the box being
//! typed in, and can be made into snowmen.
//!
//! Every monitor has two layers. The ground lies above the desktop icons and below all
//! programs. The front, with falling snow and the snow on windows, is above everything.
//! Each layer is a window that is drawn on and lets every click through, and an invisible
//! one that has the shape of what can be grabbed and catches the mouse. All of them live on
//! one thread, which sleeps while there is nothing to see.

mod flakes;
mod ledges;
mod pile;
mod render;
mod scan;
mod world;

use crate::geometry::{Rect, is_hidden};
use crate::media::Result;
use crate::monitors::Monitor;
pub use flakes::{Flake, Flakes, LANDED};
use ledges::{Edge, Field, Seen};
pub use pile::{CELL, Pile};
pub use render::{ATLAS, FLAKE};
use render::{Gpu, Part, Surface};
use scan::{Answers, Scout};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Once, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Owned, PCWSTR, w};
use world::{Point, World};

const DRAW_CLASS: PCWSTR = w!("UMTDeskSnow");
const INPUT_CLASS: PCWSTR = w!("UMTDeskSnowInput");
/// Falling snow looks smooth at 30 FPS; things that are thrown need 60.
const CALM_FRAME: f32 = 1.0 / 30.0;
const LIVELY_FRAME: f32 = 1.0 / 60.0;
/// How often to look for new windows, and to draw a ground that hardly changes.
const SCAN: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Snow falls in front of windows and stays on them, not only on the desktop.
    pub windows: bool,
    /// And on the text box being typed in.
    pub fields: bool,
}

struct Wanted {
    monitors: Vec<Monitor>,
    options: Options,
}

struct Shared {
    /// Set when it changed.
    wanted: Mutex<Option<Wanted>>,
    resting: AtomicBool,
    clear: AtomicBool,
    quit: AtomicBool,
    error: Mutex<Option<String>>,
    wake: Owned<HANDLE>,
}

// SAFETY: the only member that is not already shareable is an event handle, and event
// handles may be used from any thread.
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

pub struct Snow {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Snow {
    /// Rests until told otherwise.
    pub fn start(monitors: Vec<Monitor>, options: Options) -> Self {
        // SAFETY: an unnamed auto-reset event, closed with the last owner.
        let wake = unsafe { CreateEventW(None, false, false, None).map(|h| Owned::new(h)) };
        let wake = wake.expect("out of handles");
        let shared = Arc::new(Shared {
            wanted: Mutex::new(Some(Wanted { monitors, options })),
            resting: AtomicBool::new(true),
            clear: AtomicBool::new(false),
            quit: AtomicBool::new(false),
            error: Mutex::new(None),
            wake,
        });
        let ours = Arc::clone(&shared);
        let thread = std::thread::spawn(move || {
            let run = std::panic::AssertUnwindSafe(|| run(&ours));
            let error = match std::panic::catch_unwind(run) {
                Ok(Ok(())) => return,
                Ok(Err(e)) => e.to_string(),
                Err(_) => "unexpected failure".into(),
            };
            *ours.error.lock().unwrap_or_else(PoisonError::into_inner) = Some(error);
        });
        Self { shared, thread: Some(thread) }
    }

    /// Snow and snowmen stay on every monitor that is still there.
    pub fn change(&self, monitors: Vec<Monitor>, options: Options) {
        let wanted = Some(Wanted { monitors, options });
        *self.shared.wanted.lock().unwrap_or_else(PoisonError::into_inner) = wanted;
        self.wake();
    }

    pub fn take_error(&self) -> Option<String> {
        self.shared.error.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    /// Hides everything and stops, or goes on.
    pub fn set_resting(&self, resting: bool) {
        if self.shared.resting.swap(resting, Ordering::AcqRel) != resting {
            self.wake();
        }
    }

    pub fn clear(&self) {
        self.shared.clear.store(true, Ordering::Release);
        self.wake();
    }

    fn wake(&self) {
        // SAFETY: the event lives as long as `shared`.
        unsafe {
            let _ = SetEvent(*self.shared.wake);
        }
    }
}

impl Drop for Snow {
    fn drop(&mut self) {
        self.shared.quit.store(true, Ordering::Release);
        self.wake();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[derive(Clone, Copy)]
enum Input {
    Press(i32, i32),
    Move(i32, i32),
    Release,
}

thread_local! {
    /// The window procedure only records, so it can be re-entered safely.
    static INPUT: RefCell<VecDeque<(isize, Input)>> = const { RefCell::new(VecDeque::new()) };
}

unsafe extern "system" fn snow_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let push = |input| INPUT.with(|q| q.borrow_mut().push_back((hwnd.0 as isize, input)));
    let (x, y) = (i32::from(lp.0 as i16), i32::from((lp.0 >> 16) as i16));
    // SAFETY: calls on our own window.
    unsafe {
        match msg {
            WM_LBUTTONDOWN => {
                SetCapture(hwnd);
                push(Input::Press(x, y));
            }
            WM_MOUSEMOVE if wp.0 & 1 != 0 => push(Input::Move(x, y)),
            WM_LBUTTONUP => {
                let _ = ReleaseCapture();
            }
            WM_CAPTURECHANGED => push(Input::Release),
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
    LRESULT(0)
}

fn register() -> Result<()> {
    static ONCE: Once = Once::new();
    let mut result = Ok(());
    ONCE.call_once(|| {
        // SAFETY: static names and a procedure that lives forever.
        result = (|| unsafe {
            let instance = GetModuleHandleW(None)?.into();
            for name in [DRAW_CLASS, INPUT_CLASS] {
                let class = WNDCLASSW {
                    lpfnWndProc: Some(snow_proc),
                    hInstance: instance,
                    hCursor: LoadCursorW(None, IDC_HAND)?,
                    hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                    lpszClassName: name,
                    ..Default::default()
                };
                if RegisterClassW(&class) == 0 {
                    return Err(windows::core::Error::from_thread().into());
                }
            }
            Ok(())
        })();
    });
    result
}

struct Window(HWND);

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: created on this thread by `window`.
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

fn window(class: PCWSTR, style: WINDOW_EX_STYLE, area: (i32, i32, i32, i32)) -> Result<Window> {
    let (x, y, w, h) = area;
    let style = style | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED;
    // SAFETY: the class is registered; the window is destroyed by its owner.
    unsafe { Ok(Window(CreateWindowExW(style, class, None, WS_POPUP, x, y, w, h, None, None, None, None)?)) }
}

/// What is drawn and what can be grabbed. The surface must go before its window.
struct Layer {
    surface: Surface,
    draw: Window,
    input: Window,
    shown: bool,
    /// Whether the input window has any shape; without one it stays hidden.
    solid: bool,
}

impl Layer {
    fn new(gpu: &Gpu, area: Rect, front: bool) -> Result<Self> {
        // One line short of the monitor, or Windows takes it for a full screen program.
        let (width, height) = (area.width().max(1), (area.height() - 1).max(1));
        let place = (area.left, area.top, width, height);
        let level = if front { WS_EX_TOPMOST } else { WINDOW_EX_STYLE(0) };
        let draw = window(DRAW_CLASS, WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP | level, place)?;
        let input = window(INPUT_CLASS, level, place)?;
        // SAFETY: our own windows.
        unsafe {
            SetLayeredWindowAttributes(draw.0, COLORREF(0), 255, LWA_ALPHA)?;
            // As good as invisible, but unlike 0 it still gets the mouse.
            SetLayeredWindowAttributes(input.0, COLORREF(0), 1, LWA_ALPHA)?;
        }
        let surface = gpu.surface(draw.0, (width as u32, height as u32))?;
        Ok(Self { surface, draw, input, shown: false, solid: false })
    }

    fn show(&mut self, shown: bool) {
        if self.shown != shown {
            self.shown = shown;
            show(&self.draw, shown);
            show(&self.input, shown && self.solid);
        }
    }

    /// Gives the input window its shape, so that clicks elsewhere go through. Takes over
    /// `region`.
    fn set_region(&mut self, region: Region, solid: bool) {
        // SAFETY: SetWindowRgn owns the region from here on, unless it fails.
        let shaped = !region.0.is_invalid()
            && unsafe {
                let done = SetWindowRgn(self.input.0, Some(region.0), false) != 0;
                if !done {
                    let _ = DeleteObject(region.0.into());
                }
                done
            };
        // Without a shape it would catch every click on the screen.
        let solid = solid && shaped;
        if self.solid != solid {
            self.solid = solid;
            show(&self.input, self.shown && solid);
        }
    }
}

fn show(window: &Window, shown: bool) {
    // SAFETY: our own window.
    unsafe {
        let _ = ShowWindow(window.0, if shown { SW_SHOWNOACTIVATE } else { SW_HIDE });
    }
}

/// Not freed when dropped, because it ends up belonging to a window.
struct Region(HRGN);

impl Region {
    fn polygon(outline: &[POINT]) -> Self {
        // SAFETY: the points are only read during the call.
        Self(unsafe { CreatePolygonRgn(outline, WINDING) })
    }

    fn combine(&self, other: HRGN, how: RGN_COMBINE_MODE) {
        // SAFETY: both regions are alive, and `other` ends here.
        unsafe {
            CombineRgn(Some(self.0), Some(self.0), Some(other), how);
            let _ = DeleteObject(other.into());
        }
    }
}

/// One monitor with its snow.
struct Screen {
    monitor: Monitor,
    ground: Layer,
    front: Option<Layer>,
    world: World,
    scale: f32,
    frames: u32,
    /// The input windows no longer fit what is drawn.
    reshape: bool,
}

/// The snow lies on the taskbar, or on the screen's edge when the taskbar is elsewhere.
fn floor_of(m: &Monitor) -> i32 {
    m.work.bottom.clamp(m.rect.top + 1, m.rect.bottom)
}

fn scale_of(m: &Monitor) -> f32 {
    m.dpi as f32 / 96.0
}

fn new_world(m: &Monitor, seed: u32) -> World {
    let scale = scale_of(m);
    World::new(m.rect.width() as f32 / scale, (floor_of(m) - m.rect.top) as f32 / scale, seed)
}

/// Whether the snow of `old` fits on `new`, which may have moved or have another taskbar.
fn same_size(old: &Monitor, new: &Monitor) -> bool {
    old.id == new.id
        && old.dpi == new.dpi
        && (old.rect.width(), old.rect.height()) == (new.rect.width(), new.rect.height())
}

impl Screen {
    fn new(gpu: &Gpu, monitor: Monitor, world: World, options: Options) -> Result<Self> {
        let ground = Layer::new(gpu, monitor.rect, false)?;
        let mut screen =
            Self { scale: scale_of(&monitor), ground, front: None, world, frames: 0, reshape: true, monitor };
        screen.set_front(gpu, options)?;
        screen.adjust();
        Ok(screen)
    }

    fn set_front(&mut self, gpu: &Gpu, options: Options) -> Result<()> {
        if options.windows != self.front.is_some() {
            self.front = if options.windows { Some(Layer::new(gpu, self.monitor.rect, true)?) } else { None };
            self.reshape = true;
        }
        Ok(())
    }

    /// Adapts to where the monitor and its taskbar are now.
    fn adjust(&mut self) {
        let m = &self.monitor;
        self.world.set_floor((floor_of(m) - m.rect.top) as f32 / self.scale);
        self.reshape = true;
        for layer in [Some(&self.ground), self.front.as_ref()].into_iter().flatten() {
            for w in [&layer.draw, &layer.input] {
                let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
                // SAFETY: our own window.
                unsafe {
                    let _ = SetWindowPos(w.0, None, m.rect.left, m.rect.top, 0, 0, flags);
                }
            }
        }
    }

    fn owns(&self, hwnd: isize) -> bool {
        let layers = [Some(&self.ground), self.front.as_ref()];
        layers.into_iter().flatten().any(|l| l.input.0.0 as isize == hwnd)
    }

    fn handle(&mut self, input: Input) {
        let at = |x: i32, y: i32| Point { x: x as f32 / self.scale, y: y as f32 / self.scale };
        match input {
            Input::Press(x, y) => {
                self.world.press(at(x, y));
            }
            Input::Move(x, y) => self.world.drag(at(x, y)),
            Input::Release => {
                self.world.release();
                self.reshape = true;
            }
        }
    }

    fn frame(&mut self, gpu: &Gpu, dt: f32, pointer: POINT, icons: &[Rect]) -> Result<()> {
        // Small steps keep fast balls from passing through others.
        let steps = (dt / LIVELY_FRAME).ceil().clamp(1.0, 6.0);
        let local = |v: i32, from: i32| (v - from) as f32 / self.scale;
        let pointer =
            Point { x: local(pointer.x, self.monitor.rect.left), y: local(pointer.y, self.monitor.rect.top) };
        for _ in 0..steps as u32 {
            self.world.step(dt / steps, Some(pointer));
        }
        self.frames = self.frames.wrapping_add(1);
        let lively = self.world.is_lively();
        // While something is held, its window has the mouse and the shape does not matter.
        let due = self.frames.is_multiple_of(if lively { 6 } else { 30 }) && !self.world.is_holding();
        if due || self.reshape {
            self.reshape = false;
            self.update_regions(icons);
        }
        if let Some(front) = self.front.as_ref().filter(|l| l.shown) {
            gpu.draw(&front.surface, &self.world, self.scale, Part::Front)?;
        }
        let flakes = self.front.is_none();
        // Without flakes the ground changes so slowly that a few pictures a second do.
        if self.ground.shown && (flakes || lively || self.world.is_turning() || self.frames.is_multiple_of(8))
        {
            gpu.draw(&self.ground.surface, &self.world, self.scale, Part::Ground { flakes })?;
        }
        Ok(())
    }

    fn update_regions(&mut self, icons: &[Rect]) {
        let px = |v: f32| (v * self.scale).round() as i32;
        let floor = px(self.world.floor);
        let mut outline = vec![POINT { x: px(self.world.width), y: floor }, POINT { x: 0, y: floor }];
        for (i, h) in self.world.pile.heights().iter().enumerate() {
            let y = if *h < 2.0 { floor } else { px(self.world.floor - h) - 3 };
            outline.push(POINT { x: px((i as f32 + 0.5) * pile::CELL), y });
        }
        let ground = Region::polygon(&outline);
        let origin = self.monitor.rect;
        for icon in icons {
            let (x, y) = (icon.left - origin.left, icon.top - origin.top);
            // SAFETY: a new region, freed by `combine`.
            let hole = unsafe { CreateRectRgn(x, y, x + icon.width(), y + icon.height()) };
            ground.combine(hole, RGN_DIFF);
        }
        // SAFETY: an empty region.
        let front = Region(unsafe { CreateRectRgn(0, 0, 0, 0) });
        let mut any = false;
        for (i, body) in self.world.bodies().iter().enumerate() {
            let behind = self.world.is_behind(i) || self.front.is_none();
            any |= !behind;
            for (c, r) in body.balls() {
                // SAFETY: a new region, freed by `combine`.
                let ball = unsafe { CreateEllipticRgn(px(c.x - r), px(c.y - r), px(c.x + r), px(c.y + r)) };
                (if behind { &ground } else { &front }).combine(ball, RGN_OR);
            }
        }
        self.ground.set_region(ground, true);
        match &mut self.front {
            Some(layer) => layer.set_region(front, any),
            // SAFETY: nobody else has it.
            None => unsafe {
                let _ = DeleteObject(front.0.into());
            },
        }
    }
}

/// Everything that is known about the screens at the moment.
struct Scene {
    screens: Vec<Screen>,
    /// The snow of monitors that are switched off, until they come back.
    away: Vec<(Monitor, World)>,
    options: Options,
    seen: Vec<Seen>,
    answers: Answers,
    seed: u32,
}

impl Scene {
    fn change(&mut self, gpu: &Gpu, wanted: Wanted) -> Result<()> {
        self.options = wanted.options;
        let mut old: Vec<Option<Screen>> = self.screens.drain(..).map(Some).collect();
        for m in wanted.monitors {
            let same = old.iter_mut().find(|s| s.as_ref().is_some_and(|s| same_size(&s.monitor, &m)));
            let screen = if let Some(mut screen) = same.and_then(Option::take) {
                screen.monitor = m;
                screen.set_front(gpu, self.options)?;
                screen.adjust();
                screen
            } else {
                let world = match self.away.iter().position(|(a, _)| same_size(a, &m)) {
                    Some(i) => self.away.remove(i).1,
                    None => {
                        self.seed = self.seed.wrapping_add(7919);
                        new_world(&m, self.seed)
                    }
                };
                Screen::new(gpu, m, world, self.options)?
            };
            self.screens.push(screen);
        }
        for s in old.into_iter().flatten() {
            self.away.retain(|(m, _)| m.id != s.monitor.id);
            self.away.push((s.monitor, s.world));
        }
        Ok(())
    }

    /// Looks at all windows, and decides which layers can be seen at all.
    fn scan(&mut self, scout: &Scout, resting: bool) {
        if resting {
            self.screens.iter_mut().for_each(|s| s.show(false, false));
            scout.ask(false, false);
            return;
        }
        let ground: Vec<HWND> =
            self.screens.iter().flat_map(|s| [s.ground.draw.0, s.ground.input.0]).collect();
        let found = scan::screenful(&ground);
        self.seen = found.seen;
        for s in &mut self.screens {
            let (ground, front) = visible_layers(&s.monitor, &self.seen);
            s.show(ground, front);
        }
        if found.too_low || found.too_high {
            // Input goes last and so in front; both keep clear of the programs.
            let place = if found.too_low { HWND_TOP } else { HWND_BOTTOM };
            for hwnd in ground {
                // SAFETY: our own windows.
                unsafe {
                    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
                    let _ = SetWindowPos(hwnd, Some(place), 0, 0, 0, 0, flags);
                }
            }
        }
        let front = self.screens.iter().any(|s| s.front.as_ref().is_some_and(|l| l.shown));
        let ground = self.screens.iter().any(|s| s.ground.shown);
        // A game in front is not asked about text boxes, even if it snows on another screen.
        let playing = self.seen.first().is_some_and(|top| {
            self.screens.iter().any(|s| !visible_layers(&s.monitor, std::slice::from_ref(top)).1)
        });
        scout.ask(front && self.options.fields && !playing, ground);
        self.answers = scout.answers();
    }

    /// Moves the ledges to where their windows are now. Returns whether any moved.
    fn follow_windows(&mut self, dt: f32) -> bool {
        let mut moved = false;
        for s in &mut self.seen {
            // Asking about a few windows costs next to nothing.
            let known = s.framed || self.answers.field.is_some_and(|f| f.window == s.id);
            if known && let Some(now) = scan::bounds(s.id).filter(|now| *now != s.rect) {
                s.rect = now;
                moved = true;
            }
        }
        let field = self.answers.field.filter(|_| self.options.fields).and_then(|f| {
            let window = self.seen.iter().find(|s| s.id == f.window)?.rect;
            let (x, y, r) = (window.left, window.top, f.rect);
            Some(Field { rect: Rect::new(r.left + x, r.top + y, r.right + x, r.bottom + y), ..f })
        });
        for s in &mut self.screens {
            let edges: Vec<Edge> = if s.front.is_some() {
                ledges::edges(&self.seen, field, s.monitor.rect, floor_of(&s.monitor), s.scale)
            } else {
                Vec::new()
            };
            s.world.set_edges(&edges, dt);
        }
        moved
    }
}

impl Screen {
    fn show(&mut self, ground: bool, front: bool) {
        self.ground.show(ground);
        if let Some(layer) = &mut self.front {
            layer.show(front);
        }
    }

    fn is_shown(&self) -> bool {
        self.ground.shown || self.front.as_ref().is_some_and(|l| l.shown)
    }
}

/// Whether the ground and the front of a monitor can be seen with these windows on it.
fn visible_layers(m: &Monitor, seen: &[Seen]) -> (bool, bool) {
    // A maximised window leaves the taskbar free, if there is one. A film or a game does not.
    let full_screen = seen.iter().any(|s| {
        let (c, all) = (s.rect, m.rect);
        let whole = c.left <= all.left && c.top <= all.top && c.right >= all.right && c.bottom >= all.bottom;
        whole && !(s.zoomed && m.work == m.rect)
    });
    let covers: Vec<Rect> = seen.iter().map(|s| s.rect).collect();
    (!full_screen && !is_hidden(m.work, &covers), !full_screen)
}

fn run(shared: &Shared) -> Result<()> {
    register()?;
    let gpu = Gpu::new()?;
    let mut scene = Scene {
        screens: Vec::new(),
        away: Vec::new(),
        options: Options { windows: false, fields: false },
        seen: Vec::new(),
        answers: Answers::default(),
        seed: std::process::id() ^ std::time::UNIX_EPOCH.elapsed().map_or(1, |t| t.subsec_nanos()),
    };
    let scout = Scout::start();
    // SAFETY: an unnamed timer, closed when this function ends.
    let timer = unsafe {
        let access = TIMER_ALL_ACCESS.0;
        Owned::new(CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, access)?)
    };
    let (mut last, mut scanned) = (Instant::now(), None::<Instant>);
    let mut moving = false;
    let mut msg = MSG::default();
    loop {
        // SAFETY: standard message loop; both handles outlive the wait.
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
        }
        while let Some((hwnd, input)) = INPUT.with(|q| q.borrow_mut().pop_front()) {
            if let Some(s) = scene.screens.iter_mut().find(|s| s.owns(hwnd)) {
                s.handle(input);
            }
        }
        if shared.quit.load(Ordering::Acquire) {
            return Ok(());
        }
        let wanted = shared.wanted.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(wanted) = wanted {
            scene.change(&gpu, wanted)?;
            scanned = None;
        }
        if shared.clear.swap(false, Ordering::AcqRel) {
            scene.away.clear();
            for s in &mut scene.screens {
                s.world.clear();
                s.reshape = true;
            }
        }
        let resting = shared.resting.load(Ordering::Acquire);
        if resting || scanned.is_none_or(|t| t.elapsed() >= SCAN) {
            scene.scan(&scout, resting);
            scanned = (!resting).then(Instant::now);
        }
        if !scene.screens.iter().any(Screen::is_shown) {
            // Nothing to see: look again now and then, or when told.
            let pause = if resting { INFINITE } else { SCAN.as_millis() as u32 * 2 };
            // SAFETY: as above.
            unsafe {
                let handles = [*shared.wake];
                MsgWaitForMultipleObjectsEx(Some(&handles), pause, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
            last = Instant::now();
            continue;
        }
        let lively = moving || scene.screens.iter().any(|s| s.world.is_lively());
        let period = if lively { LIVELY_FRAME } else { CALM_FRAME };
        let passed = last.elapsed().as_secs_f32();
        if passed + 0.001 < period {
            // SAFETY: as above; a negative time is relative, in units of 100 ns.
            unsafe {
                let due = -((period - passed) * 1e7) as i64;
                SetWaitableTimer(*timer, &due, 0, None, None, false)?;
                let handles = [*timer, *shared.wake];
                MsgWaitForMultipleObjectsEx(Some(&handles), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
            continue;
        }
        last = Instant::now();
        let dt = passed.min(0.1);
        moving = scene.follow_windows(dt);
        let mut pointer = POINT::default();
        // SAFETY: a plain out parameter; on failure the snowmen look at the corner.
        unsafe {
            let _ = GetCursorPos(&mut pointer);
        }
        for s in scene.screens.iter_mut().filter(|s| s.is_shown()) {
            s.frame(&gpu, dt, pointer, &scene.answers.icons)?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snow_lies_on_the_taskbar_or_the_screen_edge() {
        let floor = |work: Rect| {
            let rect = Rect::new(-1920, 100, 0, 1180);
            floor_of(&Monitor { id: String::new(), rect, work, primary: false, dpi: 96 })
        };
        assert_eq!(floor(Rect::new(-1920, 100, 0, 1132)), 1132, "taskbar at the bottom");
        assert_eq!(floor(Rect::new(-1920, 148, 0, 1180)), 1180, "at the top");
        assert_eq!(floor(Rect::new(-1860, 100, 0, 1180)), 1180, "at the side");
        assert_eq!(floor(Rect::new(0, 0, 0, 0)), 101, "nonsense stays on the screen");
    }

    fn monitor(id: &str, rect: Rect, work: Rect) -> Monitor {
        Monitor { id: id.into(), rect, work, primary: true, dpi: 96 }
    }

    #[test]
    fn a_moved_taskbar_or_monitor_keeps_its_snow() {
        let m = monitor("a", Rect::new(0, 0, 1920, 1080), Rect::new(0, 0, 1920, 1032));
        let other_work = Monitor { work: Rect::new(0, 0, 1920, 1000), primary: false, ..m.clone() };
        let moved = Monitor { rect: Rect::new(1920, 0, 3840, 1080), ..m.clone() };
        assert!(same_size(&m, &other_work) && same_size(&m, &moved));
        assert!(!same_size(&m, &Monitor { dpi: 144, ..m.clone() }));
        assert!(!same_size(&m, &Monitor { id: "b".into(), ..m.clone() }));
        assert!(!same_size(&m, &Monitor { rect: Rect::new(0, 0, 1280, 720), ..m.clone() }));
    }

    #[test]
    fn maximised_windows_hide_the_ground_and_full_screen_hides_all() {
        let m = monitor("a", Rect::new(0, 0, 1920, 1080), Rect::new(0, 0, 1920, 1032));
        let with =
            |m: &Monitor, rect, zoomed| visible_layers(m, &[Seen { id: 1, rect, framed: false, zoomed }]);
        assert_eq!(visible_layers(&m, &[]), (true, true));
        assert_eq!(with(&m, Rect::new(300, 200, 900, 800), false), (true, true));
        assert_eq!(with(&m, m.work, true), (false, true));
        assert_eq!(with(&m, m.rect, false), (false, false));
        assert_eq!(with(&m, Rect::new(-8, -8, 1928, 1088), true), (false, false));
        let bare = Monitor { work: m.rect, ..m };
        assert_eq!(with(&bare, bare.rect, true), (false, true), "maximised where no taskbar is");
        assert_eq!(with(&bare, bare.rect, false), (false, false));
    }

    /// Starts the real thing for a moment.
    #[test]
    #[ignore = "shows windows on the desktop: cargo test -- --ignored"]
    fn starts_and_stops_on_the_real_desktop() {
        let snow = Snow::start(crate::monitors::list(), Options { windows: true, fields: true });
        snow.set_resting(false);
        std::thread::sleep(std::time::Duration::from_millis(1500));
        assert_eq!(snow.take_error(), None);
        drop(snow);
    }
}
