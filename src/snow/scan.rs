//! Looks at the screen for the snow: windows, the text box being typed in, desktop icons.
//!
//! Asking other programs can take long when they are busy, so the last two are done on a
//! thread of their own. Only places and sizes are read, never any text.

use super::ledges::{Field, Seen, around_field};
use crate::desktop::{is_desktop, opaque_bounds};
use crate::geometry::Rect;
use crate::monitors::from_win;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::*;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, Interface, Result};

pub fn hwnd(id: isize) -> HWND {
    HWND(id as *mut _)
}

/// What is on the screen, from front to back.
#[derive(Default)]
pub struct Screenful {
    pub seen: Vec<Seen>,
    /// Our ground windows are in front of a program.
    pub too_high: bool,
    /// The desktop is in front of our ground windows, as after Win+D.
    pub too_low: bool,
}

/// `ground` are our windows that belong between the desktop and all programs.
pub fn screenful(ground: &[HWND]) -> Screenful {
    struct Search<'a> {
        found: Screenful,
        ground: &'a [HWND],
        ours: usize,
        desktop: bool,
    }
    unsafe extern "system" fn add(hwnd: HWND, search: LPARAM) -> BOOL {
        // SAFETY: the `Search` passed below, used only during the enumeration.
        let s = unsafe { &mut *(search.0 as *mut Search) };
        if s.ground.contains(&hwnd) {
            s.ours += 1;
            s.found.too_low |= s.desktop;
        } else if is_desktop(hwnd) {
            s.desktop = true;
        } else if let Some(rect) = opaque_bounds(hwnd) {
            s.found.too_high |= s.ours > 0 && !s.desktop;
            // SAFETY: read-only queries.
            let (style, zoomed) = unsafe {
                (WINDOW_STYLE(GetWindowLongPtrW(hwnd, GWL_STYLE) as u32), IsZoomed(hwnd).as_bool())
            };
            let framed = (style.contains(WS_THICKFRAME) || style.contains(WS_CAPTION)) && !zoomed;
            s.found.seen.push(Seen { id: hwnd.0 as isize, rect, framed, zoomed });
        }
        true.into()
    }
    let mut search = Search { found: Screenful::default(), ground, ours: 0, desktop: false };
    // SAFETY: the callback only runs inside this call.
    unsafe {
        let _ = EnumWindows(Some(add), LPARAM(&raw mut search as isize));
    }
    search.found
}

/// Where a window is right now, unless it is gone, minimised or maximised.
pub fn bounds(id: isize) -> Option<Rect> {
    let hwnd = hwnd(id);
    let mut r = RECT::default();
    // SAFETY: read-only queries; a stale handle only causes errors.
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return None;
        }
        let size = size_of::<RECT>() as u32;
        DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size).ok()?;
    }
    Some(from_win(r))
}

/// The answers of the slow questions.
#[derive(Clone, Debug, Default)]
pub struct Answers {
    /// Relative to the top left corner of its window, so that it moves along.
    pub field: Option<Field>,
    pub icons: Vec<Rect>,
}

#[derive(Default)]
struct Shared {
    answers: Mutex<Answers>,
    fields: AtomicBool,
    icons: AtomicBool,
    quit: AtomicBool,
}

pub struct Scout {
    shared: Arc<Shared>,
    thread: thread::Thread,
}

impl Scout {
    pub fn start() -> Self {
        let shared = Arc::new(Shared::default());
        let ours = Arc::clone(&shared);
        let handle = thread::spawn(move || {
            // SAFETY: balanced by CoUninitialize after everything from COM is gone.
            unsafe {
                if CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() {
                    look_around(&ours);
                    CoUninitialize();
                }
            }
        });
        // Not joined: a program that hangs must not hold up the snow.
        Self { shared, thread: handle.thread().clone() }
    }

    /// Which questions are worth asking now.
    pub fn ask(&self, fields: bool, icons: bool) {
        let before = self.shared.fields.swap(fields, Ordering::AcqRel);
        let icons_before = self.shared.icons.swap(icons, Ordering::AcqRel);
        if (fields && !before) || (icons && !icons_before) {
            self.thread.unpark();
        }
    }

    pub fn answers(&self) -> Answers {
        self.shared.answers.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl Drop for Scout {
    fn drop(&mut self) {
        self.shared.quit.store(true, Ordering::Release);
        self.thread.unpark();
    }
}

fn look_around(shared: &Shared) {
    const FIELDS: Duration = Duration::from_millis(400);
    const ICONS: Duration = Duration::from_secs(10);
    let mut pending: Option<Receiver<Vec<Rect>>> = None;
    let mut automation = None;
    let mut icons_at: Option<Instant> = None;
    let mut front = (HWND::default(), Instant::now());
    while !shared.quit.load(Ordering::Acquire) {
        let (fields, icons) = (shared.fields.load(Ordering::Acquire), shared.icons.load(Ordering::Acquire));
        // SAFETY: a plain query.
        let now = unsafe { GetForegroundWindow() };
        if now != front.0 {
            front = (now, Instant::now());
        }
        let set = |change: &dyn Fn(&mut Answers)| {
            change(&mut shared.answers.lock().unwrap_or_else(PoisonError::into_inner));
        };
        if !fields {
            automation = None;
            set(&|a| a.field = None);
        } else if recently_used() || front.1.elapsed() < Duration::from_secs(4) {
            // Otherwise nobody types or clicks: the box stays where it is, and nobody is
            // asked. Browsers know their boxes only some time after the first question.
            if automation.is_none() {
                automation = automation_client().ok();
            }
            let field = automation.as_ref().and_then(focused_field);
            set(&|a| a.field = field);
        }
        if icons && icons_at.is_none_or(|t| t.elapsed() >= ICONS) {
            // One question at a time, however long Explorer needs.
            pending = pending.or_else(|| Some(icons_from_explorer()));
            icons_at = Some(Instant::now());
        }
        match pending.as_ref().map(Receiver::try_recv) {
            Some(Ok(found)) => {
                set(&|a| a.icons.clone_from(&found));
                pending = None;
            }
            // No answer: the icons are probably where they were.
            Some(Err(TryRecvError::Disconnected)) => pending = None,
            Some(Err(TryRecvError::Empty)) | None => {}
        }
        match (fields, icons) {
            (true, _) | (false, true) if fields || pending.is_some() => thread::park_timeout(FIELDS),
            (_, true) => thread::park_timeout(ICONS),
            _ => thread::park(),
        }
    }
}

fn recently_used() -> bool {
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: the struct carries its size; the tick count wraps like `dwTime`.
    unsafe { !GetLastInputInfo(&mut last).as_bool() || GetTickCount().wrapping_sub(last.dwTime) < 1500 }
}

fn automation_client() -> Result<IUIAutomation> {
    // SAFETY: COM is initialised on this thread.
    unsafe {
        let client: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
        // The defaults are up to 20 seconds, which is far too long for snow.
        client.SetConnectionTimeout(500)?;
        client.SetTransactionTimeout(500)?;
        client.cast()
    }
}

/// The box that has the keyboard, if text can be typed in it.
fn focused_field(client: &IUIAutomation) -> Option<Field> {
    // SAFETY: COM calls; elements that vanish meanwhile only cause errors.
    unsafe {
        let window = GetForegroundWindow();
        let origin = bounds(window.0 as isize)?;
        let focused = client.GetFocusedElement().ok()?;
        let kind = focused.CurrentControlType().ok()?;
        // Boxes made of a web page often call themselves something else, but take text.
        let text = [UIA_EditControlTypeId, UIA_DocumentControlTypeId, UIA_ComboBoxControlTypeId]
            .contains(&kind)
            || focused.GetCurrentPattern(UIA_TextEditPatternId).is_ok();
        if !text {
            return None;
        }
        let framework =
            focused.CurrentFrameworkId().map(|f| String::from_utf16_lossy(&f)).unwrap_or_default();
        let web = (framework == "Chrome" || framework == "Gecko")
            .then(|| GetDpiForWindow(window).max(96) as f32 / 96.0);
        let mut chain = vec![from_win(focused.CurrentBoundingRectangle().ok()?)];
        let walker = client.ControlViewWalker().ok()?;
        let mut element = focused;
        for _ in 0..3 {
            let Ok(parent) = walker.GetParentElement(&element) else { break };
            let Ok(rect) = parent.CurrentBoundingRectangle() else { break };
            chain.push(from_win(rect));
            element = parent;
        }
        let r = around_field(&chain, web)?;
        let (x, y) = (origin.left, origin.top);
        let rect = Rect::new(r.left - x, r.top - y, r.right - x, r.bottom - y);
        Some(Field { window: window.0 as isize, rect })
    }
}

/// Explorer answers only callers in a single-threaded apartment, unlike UI Automation,
/// which wants the opposite. So this gets a thread for a moment. It sends nothing when it
/// fails.
fn icons_from_explorer() -> Receiver<Vec<Rect>> {
    let (answer, answers) = channel();
    let ask = || {
        // SAFETY: balanced, and nothing from COM leaves `desktop_icons`.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let icons = desktop_icons();
            CoUninitialize();
            icons
        }
    };
    thread::spawn(move || {
        if let Ok(icons) = ask() {
            let _ = answer.send(icons);
        }
    });
    answers
}

/// Where the icons of the desktop are, so that the snow does not catch their clicks.
fn desktop_icons() -> Result<Vec<Rect>> {
    // SAFETY: COM calls on this thread; every item id is freed.
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
        let (here, root, mut found) = (VARIANT::from(0i32), VARIANT::default(), 0);
        let desktop = windows.FindWindowSW(&here, &root, SWC_DESKTOP, &mut found, SWFO_NEEDDISPATCH)?;
        let browser: IShellBrowser =
            desktop.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?;
        let view = browser.QueryActiveShellView()?;
        let parent = view.GetWindow()?;
        let list =
            FindWindowExW(Some(parent), None, windows::core::w!("SysListView32"), None).unwrap_or(parent);
        if !IsWindowVisible(list).as_bool() {
            return Ok(Vec::new()); // the user hides the icons
        }
        let mut origin = POINT::default();
        let _ = ClientToScreen(list, &mut origin);
        let folder: IFolderView = view.cast()?;
        let mut size = POINT::default();
        folder.GetSpacing(&mut size)?;
        let count = folder.ItemCount(SVGIO_ALLVIEW)?.clamp(0, 1000);
        let mut icons = Vec::new();
        for i in 0..count {
            // An id also holds the name of the file, which is never looked at.
            let Ok(item) = folder.Item(i) else { continue };
            let at = folder.GetItemPosition(item);
            CoTaskMemFree(Some(item.cast()));
            let Ok(POINT { x, y }) = at else { continue };
            let (x, y) = (x + origin.x, y + origin.y);
            icons.push(Rect::new(x, y, x + size.x, y + size.y));
        }
        Ok(icons)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "asks the running desktop: cargo test -- --ignored --nocapture"]
    fn the_real_desktop_answers() {
        // SAFETY: a test thread of its own.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap() };
        let icons = icons_from_explorer().recv().unwrap();
        assert!(!icons.is_empty(), "this fails when the desktop has no icons");
        println!("{} icons, first {:?}", icons.len(), icons.first());
        let client = automation_client().unwrap();
        println!("focused box: {:?}", focused_field(&client));
        assert!(!screenful(&[]).seen.is_empty());
    }
}
