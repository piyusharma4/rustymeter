//! The add-on: a capsule beside the rustyfiles Dock's clock with today's cost, and a panel that opens with a click.
//!
//! Two threads. This one owns the windows and never reads a log. The [`worker`] reads them, leaves the [`Numbers`] in `NUMBERS` and
//! sends `WM_NUMBERS`. Between two changes neither draws nor computes.

mod canvas;
mod capsule;
mod dock;
mod look;
mod panel;
mod startup;
mod worker;

use std::cell::RefCell;
use std::sync::Mutex;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use rustymeter::report::Report;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RIGHT, VK_TAB, VK_UP};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result, w};

use canvas::Canvas;
use panel::{Hit, State};

/// The worker has new numbers.
const WM_NUMBERS: u32 = WM_APP + 1;
/// The program was opened again: show the panel.
const WM_OPEN: u32 = WM_APP + 2;

/// Looks at the Dock and the look file again, in case an event was missed.
const TICK: usize = 1;
/// A moment after the Dock moved: its many moves in one animation become one look at it.
const FOLLOW: usize = 2;

/// What the windows show.
#[derive(Clone, Debug)]
pub struct Numbers {
    /// Today, 7 days and 30 days.
    pub reports: [Report; 3],
    pub files: usize,
    /// The day the built-in prices were taken down.
    pub as_of: String,
    pub own_prices_failed: bool,
}

static NUMBERS: Mutex<Option<Numbers>> = Mutex::new(None);

struct App {
    capsule: HWND,
    panel: HWND,
    worker: Sender<worker::Ask>,
    capsule_canvas: Canvas,
    panel_canvas: Canvas,
    numbers: Option<Numbers>,
    look: look::Look,
    look_at: look::Stamp,
    /// The `--theme` rustyfiles started this program with.
    asked_theme: Option<String>,
    dock: Option<dock::Dock>,
    /// The Dock's process and the hook that hears its windows move.
    hook: Option<(u32, HWINEVENTHOOK)>,
    /// What the capsule showed last: place, text, pointer over it, joined with the Dock's bar.
    shown: Option<(RECT, String, bool, bool)>,
    hover: bool,
    /// While the menu is open the capsule keeps its highlight.
    menu: bool,
    state: State,
    /// The panel's place while it is open.
    open: Option<RECT>,
    /// When it was closed, and whether the click that is under way on the capsule found it open.
    closed: Option<Instant>,
    click_closes: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Runs `f` on the app. Windows can send a message while another one is being worked on; that one is left out, and the next tick
/// looks at everything again.
fn with<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

pub fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let given = |name: &str| args.iter().any(|a| a == name);
    if let Err(e) = run(&args, given("--uninstall"), given("--quit"), given("--autostart")) {
        let text = HSTRING::from(format!("rustymeter could not start.\n\n{e}"));
        unsafe { MessageBoxW(None, &text, w!("rustymeter"), MB_ICONERROR) };
    }
}

fn run(args: &[String], uninstall: bool, quit: bool, autostart: bool) -> Result<()> {
    // A copy that rustyfiles runs with its own settings folder (for a test) does not meet the usual one.
    let test = if std::env::var_os("RUSTYFILES_CONFIG_DIR").is_some() { ".test" } else { "" };
    let (class, panel_class) = (HSTRING::from(format!("rustymeter.Capsule{test}")), HSTRING::from(format!("rustymeter.Panel{test}")));
    unsafe {
        let leave = uninstall || quit;
        if !leave
            && let Ok(old) = FindWindowW(&class, None)
            && let Some(pid) = same_program(old)
        {
            let _ = AllowSetForegroundWindow(pid);
            return PostMessageW(Some(old), WM_OPEN, WPARAM(0), LPARAM(0));
        }
        // Another version runs (an update): it makes room for this one.
        for _ in 0..100 {
            let Ok(old) = FindWindowW(&class, None) else { break };
            let _ = PostMessageW(Some(old), WM_CLOSE, WPARAM(0), LPARAM(0));
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if uninstall {
            startup::set(false)?;
        }
        if leave || FindWindowW(&class, None).is_ok() {
            return Ok(());
        }
        // An update moved the program, so its line in the registry has to move too.
        if startup::is_on() {
            let _ = startup::set(true);
        }

        // (an old Windows without it shows the windows a little blurred, which is no reason to stop)
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        // (Windows takes a resource's number in place of its name: build.rs gives the icon number 1)
        #[allow(clippy::manual_dangling_ptr)]
        let icon = LoadIconW(Some(instance), PCWSTR(1 as *const u16)).unwrap_or_default();
        let wc = WNDCLASSW { lpfnWndProc: Some(capsule_proc), hInstance: instance, hIcon: icon, lpszClassName: PCWSTR(class.as_ptr()), hCursor: LoadCursorW(None, IDC_HAND)?, ..Default::default() };
        RegisterClassW(&wc);
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(panel_proc), lpszClassName: PCWSTR(panel_class.as_ptr()), hCursor: LoadCursorW(None, IDC_ARROW)?, ..wc });
        let floating = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        let capsule = CreateWindowExW(floating | WS_EX_NOACTIVATE, &class, w!("AI coding cost"), WS_POPUP, 0, 0, 1, 1, None, None, Some(instance), None)?;
        let panel = CreateWindowExW(floating, &panel_class, w!("AI coding cost"), WS_POPUP, 0, 0, 1, 1, None, None, Some(instance), None)?;

        let asked_theme = args.iter().position(|a| a == "--theme").and_then(|i| args.get(i + 1)).cloned();
        let look_at = look::stamp();
        let look = look::read(look_at, asked_theme.as_deref()).unwrap_or_else(|| look::Look::plain(look_at));
        let to = capsule.0 as isize;
        let worker = worker::start(move |numbers| {
            *NUMBERS.lock().unwrap_or_else(|p| p.into_inner()) = Some(numbers);
            let _ = PostMessageW(Some(HWND(to as _)), WM_NUMBERS, WPARAM(0), LPARAM(0));
        });
        let app = App {
            capsule,
            panel,
            worker,
            capsule_canvas: Canvas::new()?,
            panel_canvas: Canvas::new()?,
            numbers: None,
            look,
            look_at,
            asked_theme,
            dock: None,
            hook: None,
            shown: None,
            hover: false,
            menu: false,
            state: State::default(),
            open: None,
            closed: None,
            click_closes: false,
        };
        APP.with(|a| *a.borrow_mut() = Some(app));
        with(App::follow_dock);
        SetTimer(Some(capsule), TICK, 1000, None);
        // At sign-in the capsule comes quietly. Opened by hand, the panel shows that it runs, also without a Dock.
        if !autostart {
            with(App::open_panel);
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        // Direct2D's objects go now. Left to the end of the thread they are released while the process is being taken down, which
        // can hang it.
        if let Some(app) = APP.with(|a| a.borrow_mut().take())
            && let Some((_, hook)) = app.hook
        {
            let _ = UnhookWinEvent(hook);
        }
    }
    Ok(())
}

/// The process of a window, when it runs the same file as this one.
fn same_program(window: HWND) -> Option<u32> {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    let theirs = dock::program(pid)?;
    (theirs.eq_ignore_ascii_case(&dock::program(unsafe { GetCurrentProcessId() })?)).then_some(pid)
}

impl App {
    fn tick(&mut self) {
        let now = look::stamp();
        if now != self.look_at
            && let Some(look) = look::read(now, self.asked_theme.as_deref())
        {
            self.look_at = now;
            if look != self.look {
                self.look = look;
                self.shown = None;
                self.move_panel();
            }
        }
        self.follow_dock();
    }

    fn new_numbers(&mut self) {
        self.numbers = NUMBERS.lock().unwrap_or_else(|p| p.into_inner()).clone();
        if let Some(n) = &self.numbers {
            // (what a screen reader calls the capsule)
            let name = HSTRING::from(format!("AI coding cost today: {}", n.reports[0].total.cost_text()));
            let _ = unsafe { SetWindowTextW(self.capsule, &name) };
            self.state.scroll(0, n);
        }
        self.place_capsule();
        // (the capsule may have just come, and the panel belongs beside it)
        self.move_panel();
    }

    // ---- The capsule ----

    fn follow_dock(&mut self) {
        // While one of the Dock's panels is open its islands can lose their shape for a moment: then the last place holds.
        let alive = |d: &dock::Dock| dock::program(d.pid).is_some();
        self.dock = dock::find().or_else(|| self.dock.take().filter(alive));
        self.listen();
        self.place_capsule();
    }

    /// Hears at once when the Dock shows, hides or moves. The tick is the net under it.
    fn listen(&mut self) {
        let pid = self.dock.as_ref().map(|d| d.pid);
        if self.hook.map(|h| h.0) == pid {
            return;
        }
        unsafe {
            if let Some((_, h)) = self.hook.take() {
                let _ = UnhookWinEvent(h);
            }
            if let Some(pid) = pid {
                self.hook = Some((pid, SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_LOCATIONCHANGE, None, Some(dock_moved), pid, 0, WINEVENT_OUTOFCONTEXT)));
            }
        }
    }

    fn place_capsule(&mut self) {
        // A Dock that hides itself does not take the capsule from under the pointer.
        let here = self.dock.as_ref().filter(|d| d.visible || (self.shown.is_some() && self.hover));
        let (Some(dock), Some(n)) = (here, &self.numbers) else {
            if self.shown.take().is_some() {
                self.hover = false;
                let _ = unsafe { ShowWindow(self.capsule, SW_HIDE) };
            }
            worker::set_watched(self.open.is_some());
            return;
        };
        let cost = n.reports[0].total.cost_text();
        let at = dock.place(capsule::width(&self.capsule_canvas, &self.look, &cost, dock.height()));
        let joined = dock.joined(at);
        let bar = dock.backdrop.map(|(bar, _)| bar).filter(|_| joined);
        let next = (at, cost, self.hover, joined);
        if self.shown.as_ref() != Some(&next) {
            let size = ((at.right - at.left) as f32, (at.bottom - at.top) as f32);
            let look = &self.look;
            if self.capsule_canvas.show(self.capsule, at, |c| capsule::draw(c, look, &next.1, size, next.2, next.3)).is_ok() {
                if self.shown.is_none() {
                    let _ = unsafe { ShowWindow(self.capsule, SW_SHOWNOACTIVATE) };
                }
                let moved = self.shown.as_ref().is_some_and(|s| s.0 != next.0);
                self.shown = Some(next);
                if moved {
                    self.move_panel();
                }
            }
        }
        // The Dock can bring its bar to the front again, over the capsule.
        if bar.is_some_and(|bar| is_above(bar, self.capsule)) {
            let _ = unsafe { SetWindowPos(self.capsule, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        }
        worker::set_watched(true);
    }

    fn set_hover(&mut self, on: bool) {
        if on != self.hover && !self.menu {
            self.hover = on;
            if on {
                hear_leaving(self.capsule);
            }
            self.place_capsule();
        }
    }

    // ---- The panel ----

    /// Pixels for one of the panel's lengths.
    fn unit(&self) -> f32 {
        let window = if self.shown.is_some() { self.capsule } else { self.panel };
        unsafe { GetDpiForWindow(window) }.max(96) as f32 / 96.0 * self.look.text
    }

    fn open_panel(&mut self) {
        let was_open = self.open.is_some();
        self.state.hover = None;
        self.move_panel_to(self.panel_place());
        if !was_open && self.open.is_some() {
            let _ = unsafe { ShowWindow(self.panel, SW_SHOW) };
            let _ = self.worker.send(worker::Ask::Look);
        }
        let _ = unsafe { SetForegroundWindow(self.panel) };
        worker::set_watched(true);
    }

    fn close_panel(&mut self) {
        if self.open.take().is_some() {
            self.closed = Some(Instant::now());
            let _ = unsafe { ShowWindow(self.panel, SW_HIDE) };
            worker::set_watched(self.shown.is_some());
        }
    }

    /// A click on the capsule opens the panel or closes it. Pressing the button can already have closed it, as a click anywhere
    /// else does; letting go must not open it again.
    fn capsule_pressed(&mut self) {
        self.click_closes = self.open.is_some() || self.closed.is_some_and(|t| t.elapsed() < Duration::from_millis(250));
    }

    fn capsule_released(&mut self) {
        if self.click_closes { self.close_panel() } else { self.open_panel() }
    }

    /// By the capsule, on the side away from the screen's edge. Without a Dock in the corner by the clock.
    fn panel_place(&self) -> RECT {
        let unit = self.unit();
        let (width, height, gap) = ((panel::WIDTH * unit).round() as i32, (panel::HEIGHT * unit).round() as i32, (10.0 * unit).round() as i32);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = unsafe { GetMonitorInfoW(MonitorFromWindow(HWND::default(), MONITOR_DEFAULTTOPRIMARY), &mut info) };
        let screen = info.rcMonitor;
        // (before the first numbers there is no capsule yet, only the Dock)
        let beside = self.shown.as_ref().map(|s| s.0).or(self.dock.as_ref().filter(|d| d.visible).map(|d| d.clock));
        let (right, top) = match beside {
            Some(at) if self.dock.as_ref().is_some_and(|d| d.at_top) => (at.right, at.bottom + gap),
            Some(at) => (at.right, at.top - gap - height),
            None => (info.rcWork.right - gap, info.rcWork.bottom - gap - height),
        };
        let left = (right - width).min(screen.right - width).max(screen.left);
        let top = top.min(screen.bottom - height).max(screen.top);
        RECT { left, top, right: left + width, bottom: top + height }
    }

    fn move_panel(&mut self) {
        if self.open.is_some() {
            self.move_panel_to(self.panel_place());
        }
    }

    fn move_panel_to(&mut self, at: RECT) {
        self.open = Some(at);
        self.paint_panel();
    }

    fn paint_panel(&mut self) {
        let Some(at) = self.open else { return };
        let unit = (at.right - at.left) as f32 / panel::WIDTH;
        let (look, state, numbers) = (&self.look, &self.state, self.numbers.as_ref());
        let _ = self.panel_canvas.show(self.panel, at, |c| panel::draw(c, look, state, numbers, unit));
    }

    fn panel_hit(&self, lp: LPARAM) -> Option<Hit> {
        let at = self.open?;
        let unit = (at.right - at.left) as f32 / panel::WIDTH;
        panel::hit(x_of(lp) as f32 / unit, y_of(lp) as f32 / unit)
    }

    fn panel_hover(&mut self, hit: Option<Hit>) {
        if hit != self.state.hover {
            if self.state.hover.is_none() {
                hear_leaving(self.panel);
            }
            self.state.hover = hit;
            self.paint_panel();
        }
    }

    fn scroll(&mut self, rows: isize) {
        if let Some(n) = &self.numbers {
            self.state.scroll(rows, n);
            self.paint_panel();
        }
    }

    fn key(&mut self, key: u16) {
        let turn = |now: usize, by: usize| (now + by) % 3;
        match key {
            k if k == VK_ESCAPE.0 => self.close_panel(),
            k if k == VK_LEFT.0 => self.press(Hit::Period(turn(self.state.period, 2))),
            k if k == VK_RIGHT.0 => self.press(Hit::Period(turn(self.state.period, 1))),
            k if k == VK_TAB.0 => self.press(Hit::View(turn(self.state.view, 1))),
            k if k == VK_UP.0 => self.scroll(-1),
            k if k == VK_DOWN.0 => self.scroll(1),
            _ => {}
        }
    }

    fn press(&mut self, hit: Hit) {
        self.state.press(hit);
        self.paint_panel();
    }
}

fn x_of(lp: LPARAM) -> i32 {
    lp.0 as i16 as i32
}

fn y_of(lp: LPARAM) -> i32 {
    (lp.0 >> 16) as i16 as i32
}

/// Asks for a WM_MOUSELEAVE when the pointer goes.
fn hear_leaving(window: HWND) {
    let mut ask = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: window, dwHoverTime: 0 };
    let _ = unsafe { TrackMouseEvent(&mut ask) };
}

fn is_above(one: HWND, other: HWND) -> bool {
    let mut window = other;
    // (the order can change during the walk, which would then never end)
    for _ in 0..2000 {
        match unsafe { GetWindow(window, GW_HWNDPREV) } {
            Ok(above) if above == one => return true,
            Ok(above) => window = above,
            Err(_) => break,
        }
    }
    false
}

/// The menu of a right click. The app is not borrowed while it is open, so its messages go on.
fn menu(window: HWND) {
    let on = startup::is_on();
    let Ok(m) = (unsafe { CreatePopupMenu() }) else { return };
    with(|a| a.menu = true);
    let choice = unsafe {
        let _ = AppendMenuW(m, MF_STRING, 1, w!("Open"));
        let _ = AppendMenuW(m, MF_STRING, 2, w!("Refresh now"));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(m, if on { MF_CHECKED } else { MF_UNCHECKED }, 3, w!("Start with Windows"));
        let _ = AppendMenuW(m, MF_STRING, 4, w!("Quit rustymeter"));
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        // (without this a click elsewhere does not close the menu)
        let _ = SetForegroundWindow(window);
        let choice = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_BOTTOMALIGN, at.x, at.y, None, window, None);
        let _ = DestroyMenu(m);
        choice.0
    };
    with(|a| {
        a.menu = false;
        a.set_hover(false);
    });
    match choice {
        1 => drop(with(App::open_panel)),
        2 => drop(with(|a| a.worker.send(worker::Ask::Look))),
        3 => drop(startup::set(!on)),
        4 => drop(with(|a| a.capsule).map(|h| unsafe { DestroyWindow(h) })),
        _ => {}
    }
}

unsafe extern "system" fn dock_moved(_: HWINEVENTHOOK, _: u32, _: HWND, object: i32, _: i32, _: u32, _: u32) {
    // (carets and pointers move too)
    if object == OBJID_WINDOW.0 {
        with(|a| unsafe { SetTimer(Some(a.capsule), FOLLOW, 15, None) });
    }
}

unsafe extern "system" fn capsule_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER if wp.0 == FOLLOW => {
            let _ = unsafe { KillTimer(Some(hwnd), FOLLOW) };
            with(App::follow_dock);
        }
        WM_TIMER => drop(with(App::tick)),
        WM_NUMBERS => drop(with(App::new_numbers)),
        WM_OPEN => drop(with(App::open_panel)),
        WM_MOUSEMOVE => drop(with(|a| a.set_hover(true))),
        WM_MOUSELEAVE => drop(with(|a| a.set_hover(false))),
        WM_LBUTTONDOWN => drop(with(App::capsule_pressed)),
        WM_LBUTTONUP => drop(with(App::capsule_released)),
        WM_RBUTTONUP => menu(hwnd),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

unsafe extern "system" fn panel_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        // A click anywhere else closes it.
        WM_ACTIVATE if wp.0 as u32 & 0xFFFF == WA_INACTIVE => drop(with(App::close_panel)),
        WM_MOUSEMOVE => drop(with(|a| a.panel_hover(a.panel_hit(lp)))),
        WM_MOUSELEAVE => drop(with(|a| a.panel_hover(None))),
        WM_LBUTTONUP => drop(with(|a| if let Some(hit) = a.panel_hit(lp) { a.press(hit) })),
        WM_MOUSEWHEEL => drop(with(|a| a.scroll(if (wp.0 >> 16) as i16 > 0 { -1 } else { 1 }))),
        WM_KEYDOWN => drop(with(|a| a.key(wp.0 as u16))),
        WM_RBUTTONUP => menu(hwnd),
        WM_CLOSE => drop(with(App::close_panel)),
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}
