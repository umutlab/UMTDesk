//! Snow on the desktop: it falls, piles up on the taskbar and can be made into snowmen.
//!
//! Every monitor gets two windows above the desktop icons and below all programs. One is
//! drawn on and lets every click through. The other is invisible, has the shape of the
//! snow, and catches the mouse. All of them live on one thread, which sleeps while the
//! desktop cannot be seen.

mod flakes;
mod pile;
mod render;
mod world;

use crate::media::Result;
use crate::monitors::Monitor;
pub use flakes::{Flake, Flakes};
pub use pile::{CELL, Pile};
pub use render::ATLAS;
use render::{Gpu, Surface};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Once, PoisonError};
use std::thread::JoinHandle;
use std::time::Instant;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Owned, PCWSTR, w};
use world::{Body, Point, World};

const DRAW_CLASS: PCWSTR = w!("UMTDeskSnow");
const INPUT_CLASS: PCWSTR = w!("UMTDeskSnowInput");
/// Falling snow looks smooth at 30 FPS; things that are thrown need 60.
const CALM_FRAME: f32 = 1.0 / 30.0;
const LIVELY_FRAME: f32 = 1.0 / 60.0;

struct Shared {
    /// One bit for each monitor.
    visible: AtomicU64,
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
    monitors: Vec<Monitor>,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Snow {
    pub fn start(monitors: Vec<Monitor>) -> Self {
        // SAFETY: an unnamed auto-reset event, closed with the last owner.
        let wake = unsafe { CreateEventW(None, false, false, None).map(|h| Owned::new(h)) };
        let wake = wake.expect("out of handles");
        let shared = Arc::new(Shared {
            visible: AtomicU64::new(0),
            clear: AtomicBool::new(false),
            quit: AtomicBool::new(false),
            error: Mutex::new(None),
            wake,
        });
        let (ours, screens) = (Arc::clone(&shared), monitors.clone());
        let thread = std::thread::spawn(move || {
            let run = std::panic::AssertUnwindSafe(|| run(&ours, &screens));
            let error = match std::panic::catch_unwind(run) {
                Ok(Ok(())) => return,
                Ok(Err(e)) => e.to_string(),
                Err(_) => "unexpected failure".into(),
            };
            *ours.error.lock().unwrap_or_else(PoisonError::into_inner) = Some(error);
        });
        Self { monitors, shared, thread: Some(thread) }
    }

    pub fn monitors(&self) -> &[Monitor] {
        &self.monitors
    }

    pub fn take_error(&self) -> Option<String> {
        self.shared.error.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    pub fn set_visible(&self, mask: u64) {
        if self.shared.visible.swap(mask, Ordering::AcqRel) != mask {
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
    // SAFETY: calls on our own window; for WM_WINDOWPOSCHANGING Windows passes a WINDOWPOS.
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
            WM_WINDOWPOSCHANGING => {
                // Whatever happens, stay below every program.
                let place = &mut *(lp.0 as *mut WINDOWPOS);
                place.hwndInsertAfter = HWND_BOTTOM;
            }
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

/// One monitor with its snow. The surface must go before the window it is shown on.
struct Screen {
    surface: Surface,
    draw: Window,
    input: Window,
    world: World,
    scale: f32,
    frames: u32,
}

/// The snow lies on the taskbar, or on the screen's edge when the taskbar is elsewhere.
fn floor_of(m: &Monitor) -> i32 {
    m.work.bottom.clamp(m.rect.top + 1, m.rect.bottom)
}

impl Screen {
    fn new(gpu: &Gpu, m: &Monitor, seed: u32) -> Result<Self> {
        let (width, height) = (m.rect.width(), floor_of(m) - m.rect.top);
        let area = (m.rect.left, m.rect.top, width, height);
        let draw = window(DRAW_CLASS, WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP, area)?;
        let input = window(INPUT_CLASS, WINDOW_EX_STYLE(0), area)?;
        let scale = m.dpi as f32 / 96.0;
        let screen = Self {
            surface: gpu.surface(draw.0, (width as u32, height as u32))?,
            draw,
            input,
            world: World::new(width as f32 / scale, height as f32 / scale, seed),
            scale,
            frames: 0,
        };
        screen.update_region();
        // SAFETY: our own windows.
        unsafe {
            SetLayeredWindowAttributes(screen.draw.0, COLORREF(0), 255, LWA_ALPHA)?;
            // As good as invisible, but unlike 0 it still gets the mouse.
            SetLayeredWindowAttributes(screen.input.0, COLORREF(0), 1, LWA_ALPHA)?;
            for w in [&screen.draw, &screen.input] {
                let _ = ShowWindow(w.0, SW_SHOWNOACTIVATE);
            }
        }
        Ok(screen)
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
                self.update_region();
            }
        }
    }

    fn frame(&mut self, gpu: &Gpu, dt: f32) -> Result<()> {
        // Small steps keep fast balls from passing through others.
        let steps = (dt / LIVELY_FRAME).ceil().clamp(1.0, 6.0);
        for _ in 0..steps as u32 {
            self.world.step(dt / steps);
        }
        self.frames = self.frames.wrapping_add(1);
        if self.frames.is_multiple_of(if self.world.is_lively() { 4 } else { 30 }) {
            self.update_region();
        }
        gpu.draw(&self.surface, &self.world, self.scale)?;
        Ok(())
    }

    /// Gives the input window the shape of the snow, so clicks elsewhere reach the desktop.
    fn update_region(&self) {
        let px = |v: f32| (v * self.scale).round() as i32;
        let floor = px(self.world.floor);
        let mut outline = vec![POINT { x: px(self.world.width), y: floor }, POINT { x: 0, y: floor }];
        for (i, h) in self.world.pile.heights().iter().enumerate() {
            let y = if *h < 2.0 { floor } else { px(self.world.floor - h) - 3 };
            outline.push(POINT { x: px((i as f32 + 0.5) * pile::CELL), y });
        }
        // SAFETY: the ellipses are deleted here; SetWindowRgn takes over the combined region.
        unsafe {
            let region = CreatePolygonRgn(&outline, WINDING);
            for (c, r) in self.world.bodies().iter().flat_map(Body::balls) {
                let ball = CreateEllipticRgn(px(c.x - r), px(c.y - r), px(c.x + r), px(c.y + r));
                CombineRgn(Some(region), Some(region), Some(ball), RGN_OR);
                let _ = DeleteObject(ball.into());
            }
            if SetWindowRgn(self.input.0, Some(region), false) == 0 {
                let _ = DeleteObject(region.into());
            }
        }
    }
}

fn run(shared: &Shared, monitors: &[Monitor]) -> Result<()> {
    register()?;
    let gpu = Gpu::new()?;
    let seed = Instant::now().elapsed().subsec_nanos() ^ std::process::id();
    let mut screens = Vec::new();
    for (i, m) in monitors.iter().enumerate() {
        screens.push(Screen::new(&gpu, m, seed.wrapping_add(i as u32 * 7919))?);
    }
    // SAFETY: an unnamed timer, closed when this function ends.
    let timer = unsafe {
        let access = TIMER_ALL_ACCESS.0;
        Owned::new(CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, access)?)
    };
    let mut last = Instant::now();
    let mut msg = MSG::default();
    loop {
        // SAFETY: standard message loop; both handles outlive the wait.
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
        }
        while let Some((hwnd, input)) = INPUT.with(|q| q.borrow_mut().pop_front()) {
            if let Some(s) = screens.iter_mut().find(|s| s.input.0.0 as isize == hwnd) {
                s.handle(input);
            }
        }
        if shared.quit.load(Ordering::Acquire) {
            return Ok(());
        }
        if shared.clear.swap(false, Ordering::AcqRel) {
            for s in &mut screens {
                s.world.clear();
                s.update_region();
            }
        }
        let visible = shared.visible.load(Ordering::Acquire);
        if visible == 0 {
            // SAFETY: as above.
            unsafe {
                let handles = [*shared.wake];
                MsgWaitForMultipleObjectsEx(Some(&handles), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
            last = Instant::now();
            continue;
        }
        let lively = screens.iter().any(|s| s.world.is_lively());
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
        for (i, s) in screens.iter_mut().enumerate() {
            if visible & (1 << i.min(63)) != 0 {
                s.frame(&gpu, passed.min(0.1))?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Rect;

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

    /// Starts the real thing for a moment.
    #[test]
    #[ignore = "shows windows on the desktop: cargo test -- --ignored"]
    fn starts_and_stops_on_the_real_desktop() {
        let snow = Snow::start(crate::monitors::list());
        snow.set_visible(u64::MAX);
        std::thread::sleep(std::time::Duration::from_millis(1500));
        assert_eq!(snow.take_error(), None);
        drop(snow);
    }
}
