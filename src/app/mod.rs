//! The add-on: a capsule beside the rustyfiles Dock's clock with today's cost, and a panel that opens with a click.
//!
//! Three threads. This one owns the windows and never reads a log or waits for a program. The [`worker`] reads the logs, leaves the
//! [`Numbers`] in `NUMBERS` and sends `WM_NUMBERS`. [`accounts`] talks to Claude Code and Codex and sends `WM_ACCOUNTS`. Between two
//! changes nothing is drawn.

mod accounts;
mod canvas;
mod capsule;
mod dock;
mod look;
mod panel;
mod quick;
mod startup;
mod tray;
mod worker;

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant, SystemTime};

use rustymeter::Tool;
use rustymeter::lang::Lang;
use rustymeter::limits::Limits;
use rustymeter::report::{Recent, Report, short};
use rustymeter::settings::{self, NoRoom, Settings, Shows};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, UnregisterHotKey, VIRTUAL_KEY, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_LEFT,
    VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::Shell::{DragAcceptFiles, HDROP, NIN_BALLOONUSERCLICK};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result, w};

use accounts::{Account, TOOLS};
use canvas::{Area, Canvas};
use capsule::{Content, Fit, Tone};
use panel::{Choice, Hit, Page, State};
use tray::{Tray, WM_TRAY};

/// The worker has new numbers.
const WM_NUMBERS: u32 = WM_APP + 1;
/// The program was opened again: show the panel, with 1 its settings.
const WM_OPEN: u32 = WM_APP + 2;
/// There is news about the accounts.
const WM_ACCOUNTS: u32 = WM_APP + 3;

/// The number of the Ctrl+Alt+U key.
const HOTKEY: i32 = 1;

/// Looks at the Dock and the look file again, in case an event was missed.
const TICK: usize = 1;
/// A moment after the Dock moved: its many moves in one animation become one look at it.
const FOLLOW: usize = 2;

/// What the logs say.
#[derive(Clone, Debug, Default)]
pub struct Numbers {
    /// Today, 7 days and 30 days.
    pub reports: [Report; 3],
    /// Where the logs are looked for, and whether that folder is there.
    pub folders: Vec<(PathBuf, bool)>,
    /// When a tool last wrote a log, however long ago.
    pub newest: Option<SystemTime>,
    /// The folders worked in last that are still there.
    pub projects: Vec<Recent>,
    pub codex_limits: Option<Limits>,
    /// The day the built-in prices were taken down.
    pub as_of: String,
    pub own_prices_failed: bool,
}

static NUMBERS: Mutex<Option<Numbers>> = Mutex::new(None);
static NEWS: Mutex<Option<[Account; 2]>> = Mutex::new(None);

/// What the capsule showed last.
#[derive(Clone, Debug, PartialEq)]
struct Shown {
    at: RECT,
    content: Content,
    fit: Fit,
    hover: bool,
    /// The Dock's bar is its background.
    joined: bool,
    /// Where the clock was then.
    clock: RECT,
}

struct App {
    capsule: HWND,
    panel: HWND,
    worker: Sender<worker::Ask>,
    ask: Sender<accounts::Ask>,
    capsule_canvas: Canvas,
    panel_canvas: Canvas,
    numbers: Option<Numbers>,
    accounts: [Account; 2],
    settings: Settings,
    look: look::Look,
    look_at: look::Stamp,
    /// What rustyfiles started this program with.
    asked: look::Asked,
    dock: Option<dock::Dock>,
    /// The Dock's process and the hook that hears its windows move.
    hook: Option<(u32, HWINEVENTHOOK)>,
    shown: Option<Shown>,
    /// In the capsule's place while the Dock is full.
    tray: Tray,
    no_room: bool,
    hotkey_taken: bool,
    hover: bool,
    /// While the menu is open the capsule keeps its highlight.
    menu: bool,
    state: State,
    /// Where the panel's parts are, from its last drawing.
    hits: Vec<(Area, Hit)>,
    /// The panel's place while it is open.
    open: Option<RECT>,
    /// A dialog of the panel is open, which must not close it.
    held: bool,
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
    if let Err(e) = run(&args, given("--uninstall"), given("--quit"), given("--autostart"), given("--settings")) {
        let text = HSTRING::from(format!("rustymeter could not start.\n\n{e}"));
        unsafe { MessageBoxW(None, &text, w!("rustymeter"), MB_ICONERROR) };
    }
}

fn run(args: &[String], uninstall: bool, quit: bool, autostart: bool, options: bool) -> Result<()> {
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
            return PostMessageW(Some(old), WM_OPEN, WPARAM(options.into()), LPARAM(0));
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
        // (for the dialogs that choose a file or a folder)
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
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

        let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
        let asked = look::Asked { theme: value("--theme"), lang: value("--lang") };
        let look_at = look::stamp();
        let look = look::read(look_at, &asked).unwrap_or_else(|| look::Look::plain(look_at));
        let to = capsule.0 as isize;
        let worker = worker::start(move |numbers| {
            *NUMBERS.lock().unwrap_or_else(|p| p.into_inner()) = Some(numbers);
            let _ = PostMessageW(Some(HWND(to as _)), WM_NUMBERS, WPARAM(0), LPARAM(0));
        });
        let settings = settings::folder().map(|f| Settings::load(&f.join("settings.json"))).unwrap_or_default();
        for tool in TOOLS {
            accounts::set_live(tool, panel::accounts::live(&settings, tool));
        }
        let ask = accounts::start(move |news| {
            *NEWS.lock().unwrap_or_else(|p| p.into_inner()) = Some(news);
            let _ = PostMessageW(Some(HWND(to as _)), WM_ACCOUNTS, WPARAM(0), LPARAM(0));
        });
        // A file or folder dropped on the capsule becomes a shortcut.
        DragAcceptFiles(capsule, true);
        let first = !settings.welcomed;
        let app = App {
            capsule,
            panel,
            worker,
            ask,
            capsule_canvas: Canvas::new()?,
            panel_canvas: Canvas::new()?,
            numbers: None,
            accounts: Default::default(),
            settings,
            look,
            look_at,
            asked,
            dock: None,
            hook: None,
            shown: None,
            tray: Tray::new(capsule, icon),
            no_room: false,
            hotkey_taken: false,
            hover: false,
            menu: false,
            state: State::default(),
            hits: Vec::new(),
            open: None,
            held: false,
            closed: None,
            click_closes: false,
        };
        APP.with(|a| *a.borrow_mut() = Some(app));
        with(App::follow_dock);
        with(App::set_hotkey);
        SetTimer(Some(capsule), TICK, 1000, None);
        // At sign-in the capsule comes quietly. Opened by hand, the panel shows that it runs, also without a Dock. The first time it
        // opens on the accounts, which is where a new user begins.
        if !autostart {
            let page = if options { panel::OPTIONS } else if first { panel::ACCOUNTS } else { panel::USAGE };
            with(|a| {
                a.open_page(page);
                a.change(|s| s.welcomed = true);
            });
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        // Direct2D's objects go now, and the icon in the tray with them. Left to the end of the thread they are released while the process is being taken down, which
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
            && let Some(look) = look::read(now, &self.asked)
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
        self.join_codex();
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

    fn new_accounts(&mut self) {
        let Some(news) = NEWS.lock().unwrap_or_else(|p| p.into_inner()).clone() else { return };
        let done = (0..2).any(|i| {
            let window = matches!(self.accounts[i].state, accounts::State::SigningIn | accounts::State::Installing);
            window && !matches!(news[i].state, accounts::State::SigningIn | accounts::State::Installing)
        });
        self.accounts = news;
        self.join_codex();
        self.place_capsule();
        self.paint_panel();
        // The tool's window took the panel's place. Now that it is done, the panel shows what comes next.
        if done {
            self.open_page(panel::ACCOUNTS);
        }
    }

    /// Codex says its limits in its logs too, and the later word counts.
    fn join_codex(&mut self) {
        if let Some(l) = self.numbers.as_ref().and_then(|n| n.codex_limits.clone()) {
            self.accounts[Tool::Codex as usize].learn(l);
        }
    }

    fn lang(&self) -> Lang {
        if self.settings.language.is_empty() { self.look.lang } else { Lang::of(&self.settings.language) }
    }

    /// Changes a setting, saves it and shows what follows from it.
    fn change(&mut self, f: impl FnOnce(&mut Settings)) {
        let before = self.settings.clone();
        f(&mut self.settings);
        if self.settings == before {
            return;
        }
        if let Some(folder) = settings::folder() {
            let _ = self.settings.save(&folder.join("settings.json"));
        }
        self.place_capsule();
        self.paint_panel();
    }

    fn set_hotkey(&mut self) {
        unsafe {
            let _ = UnregisterHotKey(Some(self.capsule), HOTKEY);
            self.hotkey_taken = self.settings.hotkey && RegisterHotKey(Some(self.capsule), HOTKEY, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, u32::from(b'U')).is_err();
        }
        if self.hotkey_taken {
            self.change(|s| s.hotkey = false);
        }
    }

    /// The capsule's words, and its colour when a plan or the budget is nearly used up.
    fn content(&self, n: &Numbers) -> Content {
        let (l, now, today) = (self.lang(), accounts::now(), &n.reports[0].total);
        let fullest = self.accounts.iter().filter_map(|a| a.limits.as_ref()?.fullest(now)).max_by(|a, b| a.used.total_cmp(&b.used));
        let budget = f64::from(self.settings.budget);
        let spent = if budget > 0.0 && today.cost >= budget { Tone::Full } else if budget > 0.0 && today.cost >= 0.8 * budget { Tone::Near } else { Tone::Calm };
        let used = fullest.map_or(Tone::Calm, |f| panel::accounts::tone(f.used));
        let (value, label) = match self.settings.shows {
            Shows::Cost => (today.cost_text(), l.t("AI today").into()),
            Shows::Tokens => (short(today.tokens), l.t("tokens today").into()),
            Shows::Limit => match fullest {
                Some(f) => (format!("{:.0}%", f.used), panel::accounts::window_name(l, f.minutes)),
                None => ("?".into(), l.t("no limit yet").into()),
            },
        };
        Content { value, label, tone: if spent > used { spent } else { used } }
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
        let next = here.zip(self.numbers.as_ref()).and_then(|(dock, n)| {
            let content = self.content(n);
            let (at, fit) = self.spot(dock, &content)?;
            Some(Shown { at, content, fit, hover: self.hover, joined: dock.joined(at), clock: dock.clock })
        });
        self.no_room = next.is_none() && here.is_some() && self.numbers.is_some();
        self.mind_the_tray();
        let Some(next) = next else {
            if self.shown.take().is_some() {
                self.hover = false;
                let _ = unsafe { ShowWindow(self.capsule, SW_HIDE) };
            }
            worker::set_watched(self.open.is_some() || self.no_room);
            return;
        };
        if self.shown.as_ref() != Some(&next) {
            let size = ((next.at.right - next.at.left) as f32, (next.at.bottom - next.at.top) as f32);
            let look = &self.look;
            if self.capsule_canvas.show(self.capsule, next.at, |c| capsule::draw(c, look, &next.content, next.fit, size, next.hover, next.joined)).is_ok() {
                if self.shown.is_none() {
                    let _ = unsafe { ShowWindow(self.capsule, SW_SHOWNOACTIVATE) };
                }
                let moved = self.shown.as_ref().is_none_or(|s| s.at != next.at);
                self.shown = Some(next);
                if moved {
                    self.move_panel();
                }
            }
        }
        self.stay_below_the_icons();
        worker::set_watched(true);
    }

    /// Where the capsule goes and how much of it, or `None` when the Dock has no room.
    fn spot(&self, dock: &dock::Dock, content: &Content) -> Option<(RECT, Fit)> {
        // Under the pointer the Dock's icons grow and its island with them. That passes, so the capsule waits where it is.
        let mut pointer = POINT::default();
        if let Some(s) = self.shown.as_ref().filter(|s| s.content == *content && s.clock == dock.clock)
            && unsafe { GetCursorPos(&mut pointer) }.is_ok()
            && dock.grows_under(pointer)
        {
            return Some((s.at, s.fit));
        }
        let fits = if self.settings.small { &Fit::ALL[1..] } else { &Fit::ALL[..] };
        let widths = capsule::widths(&self.capsule_canvas, &self.look, content, dock.height(), fits);
        match dock.place(&widths, self.settings.place) {
            Some((size, at)) => Some((at, fits[size])),
            None if self.settings.no_room == NoRoom::Above => Some((dock.above(widths[0]), fits[0])),
            None => None,
        }
    }

    /// Icons that grow, and an island that grows with a new app, pass over the capsule and never under it.
    fn stay_below_the_icons(&self) {
        let Some(dock) = &self.dock else { return };
        let bar = dock.backdrop.map(|(bar, _)| bar).filter(|_| self.shown.as_ref().is_some_and(|s| s.joined));
        // (the Dock can bring its bar to the front again, over the capsule)
        let covered = bar.is_some_and(|bar| is_above(bar, self.capsule));
        // Below a window that does not float, the capsule would not float either.
        let apps = dock.apps().filter(|h| unsafe { GetWindowLongPtrW(*h, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0 != 0);
        let after = match apps {
            Some(apps) if covered || is_above(self.capsule, apps) => apps,
            None if covered => HWND_TOPMOST,
            _ => return,
        };
        let _ = unsafe { SetWindowPos(self.capsule, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    }

    /// The tray has an icon while there is no capsule to click: the Dock is full, or not there.
    fn mind_the_tray(&mut self) {
        let Some(n) = self.numbers.as_ref().filter(|_| self.no_room || self.dock.is_none()) else { return self.tray.hide() };
        let l = self.lang();
        let content = self.content(n);
        let tip = format!("rustymeter: {} {}", content.value, content.label);
        let hint = self.no_room.then(|| (l.t("The Dock has no room for the meter"), l.t("No room in the Dock. Make some?")));
        self.tray.show(&tip, hint);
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
        let wanted = unsafe { GetDpiForWindow(window) }.max(96) as f32 / 96.0 * self.look.text;
        // On a small screen it leaves a part of what is behind it to be seen.
        let screen = screen();
        wanted.min((screen.rcWork.bottom - screen.rcWork.top) as f32 * 0.85 / panel::HEIGHT)
    }

    fn open_page(&mut self, page: usize) {
        self.state.press(Hit::Tab(page));
        self.open_panel();
    }

    fn open_panel(&mut self) {
        let was_open = self.open.is_some();
        (self.state.hover, self.state.focus) = (None, None);
        self.look_at_accounts();
        self.move_panel_to(self.panel_place());
        if !was_open && self.open.is_some() {
            let _ = unsafe { ShowWindow(self.panel, SW_SHOW) };
            // (drawn again now that it is there: in Wine a window that was only drawn while hidden can miss the clicks on it)
            self.paint_panel();
            let _ = self.worker.send(worker::Ask::Look);
        }
        let _ = unsafe { SetForegroundWindow(self.panel) };
        worker::set_watched(true);
    }

    /// Who is signed in is looked up when that page is seen.
    fn look_at_accounts(&self) {
        if self.state.tab == panel::ACCOUNTS {
            let _ = self.ask.send(accounts::Ask::Look);
        }
    }

    fn close_panel(&mut self) {
        if self.held {
            return;
        }
        if self.open.take().is_some() {
            self.state.make_room = false;
            self.closed = Some(Instant::now());
            let _ = unsafe { ShowWindow(self.panel, SW_HIDE) };
            worker::set_watched(self.shown.is_some() || self.no_room);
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
        let info = screen();
        let screen = info.rcMonitor;
        // (before the first numbers there is no capsule yet, only the Dock)
        let beside = self.shown.as_ref().map(|s| s.at).or(self.dock.as_ref().filter(|d| d.visible).map(|d| d.clock));
        let (right, top) = match beside {
            Some(at) if self.dock.as_ref().is_some_and(|d| d.at_top) => (at.right, at.bottom + gap),
            Some(at) => (at.right, at.top - gap - height),
            None => (info.rcWork.right - gap, info.rcWork.bottom - gap - height),
        };
        // (a capsule by Start has the panel to its right)
        let left = beside.filter(|at| at.right < (screen.left + screen.right) / 2).map_or(right - width, |at| at.left);
        let left = left.min(screen.right - width).max(screen.left);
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
        let page = Page {
            numbers: self.numbers.as_ref(),
            accounts: &self.accounts,
            settings: &self.settings,
            lang: self.lang(),
            no_room: self.no_room,
            autostart: startup::is_on(),
            hotkey_taken: self.hotkey_taken,
        };
        let (look, state, mut hits) = (&self.look, &self.state, Vec::new());
        let drawn = self.panel_canvas.show(self.panel, at, |c| {
            hits = panel::draw(c, look, state, &page, unit)?;
            Ok(())
        });
        if drawn.is_ok() {
            self.hits = hits;
        }
    }

    fn panel_hit(&self, lp: LPARAM) -> Option<Hit> {
        let at = self.open?;
        let unit = (at.right - at.left) as f32 / panel::WIDTH;
        panel::at(&self.hits, x_of(lp) as f32 / unit, y_of(lp) as f32 / unit)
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

    /// What a key does on its own. A key that presses the part it is on gives that part back.
    fn key(&mut self, key: u16) -> Option<Hit> {
        let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0.into()) } < 0;
        let turn = |now: usize, by: usize, of: usize| (now + by) % of;
        let back = down(VK_SHIFT);
        let on_usage = self.state.tab == panel::USAGE && !self.state.make_room;
        match VIRTUAL_KEY(key) {
            VK_ESCAPE => self.close_panel(),
            VK_TAB if down(VK_CONTROL) => return Some(Hit::Tab(turn(self.state.tab, if back { 3 } else { 1 }, 4))),
            VK_TAB => {
                self.state.step(&self.hits, back);
                self.paint_panel();
            }
            VK_RETURN | VK_SPACE => return self.state.focus,
            VK_LEFT if on_usage => return Some(Hit::Period(turn(self.state.period, 2, 3))),
            VK_RIGHT if on_usage => return Some(Hit::Period(turn(self.state.period, 1, 3))),
            VK_UP => self.scroll(-1),
            VK_DOWN => self.scroll(1),
            _ => {}
        }
        None
    }

    fn choose(&mut self, choice: Choice) {
        match choice {
            Choice::Shows => self.change(|s| s.shows = s.shows.next()),
            Choice::Place => self.change(|s| s.place = s.place.next()),
            Choice::NoRoom => self.change(|s| s.no_room = s.no_room.next()),
            Choice::Small => self.change(|s| s.small = !s.small),
            Choice::Budget => self.change(|s| s.budget = s.next_budget()),
            Choice::Hotkey => {
                self.change(|s| s.hotkey = !s.hotkey);
                self.set_hotkey();
            }
            Choice::Autostart => drop(startup::set(!startup::is_on())),
            Choice::Language => self.change(|s| {
                // As in rustyfiles, then each language by its name.
                let at = Lang::ALL.iter().position(|l| l.1 == s.language).map_or(0, |i| i + 1);
                s.language = Lang::ALL.get(at).map_or(String::new(), |l| l.1.into());
            }),
        }
        self.paint_panel();
    }

    fn set_live(&mut self, tool: Tool, on: bool) {
        self.change(|s| match tool {
            Tool::Claude => s.live_claude = on,
            Tool::Codex => s.live_codex = on,
        });
        accounts::set_live(tool, on);
        if on {
            let _ = self.ask.send(accounts::Ask::Again(tool));
        }
    }
}

/// Does what a press on one of the panel's parts is for. The app is borrowed only for a moment at a time, because what opens a window
/// or a dialog has messages of its own.
fn press(hit: Hit) {
    let inside = with(|a| {
        let inside = a.state.press(hit);
        if inside {
            if matches!(hit, Hit::Tab(_)) {
                a.look_at_accounts();
            }
            a.paint_panel();
        }
        inside
    });
    if inside != Some(false) {
        return;
    }
    let project = |i: usize| with(|a| a.numbers.as_ref()?.projects.get(i).cloned()).flatten();
    match hit {
        Hit::Above => drop(with(|a| {
            a.state.make_room = false;
            a.change(|s| s.no_room = NoRoom::Above);
        })),
        Hit::Install(tool) => drop(with(|a| a.ask.send(accounts::Ask::Install(tool)))),
        Hit::Site(tool) => quick::open(quick::home(tool)),
        Hit::SignIn(tool) => drop(with(|a| a.ask.send(accounts::Ask::SignIn(tool)))),
        Hit::Again(tool) => drop(with(|a| a.ask.send(accounts::Ask::Again(tool)))),
        Hit::Live(tool) => drop(with(|a| a.set_live(tool, !panel::accounts::live(&a.settings, tool)))),
        Hit::Start(tool) => quick::start(tool, None),
        Hit::Page(Tool::Claude) => quick::open(quick::CLAUDE_USAGE),
        Hit::Page(Tool::Codex) => quick::open(quick::CHATGPT_USAGE),
        Hit::Shortcut(i) => {
            if let Some(target) = with(|a| a.settings.shortcuts.get(i).map(|s| s.target.clone())).flatten() {
                quick::open(&target);
            }
        }
        Hit::Folder(i) => drop(project(i).map(|p| quick::open(&p.path))),
        Hit::Resume(i) => drop(project(i).map(|p| quick::start(p.tool, Some(&p.path)))),
        Hit::Add => add_menu(),
        Hit::Choice(choice) => drop(with(|a| a.choose(choice))),
        Hit::Tab(_) | Hit::Period(_) | Hit::View(_) | Hit::Row(_) | Hit::MakeRoom(_) => {}
    }
}

fn screen() -> MONITORINFO {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = unsafe { GetMonitorInfoW(MonitorFromWindow(HWND::default(), MONITOR_DEFAULTTOPRIMARY), &mut info) };
    info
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

/// A menu at the pointer. The app is not borrowed while it is open, so its messages go on. The number of the chosen line comes back,
/// counted from 1, or 0. An empty text is a line between two groups.
fn popup(window: HWND, lines: &[(&str, bool)]) -> usize {
    let Ok(m) = (unsafe { CreatePopupMenu() }) else { return 0 };
    unsafe {
        for (i, (text, checked)) in lines.iter().enumerate() {
            let kind = if text.is_empty() { MF_SEPARATOR } else if *checked { MF_CHECKED } else { MF_STRING };
            let _ = AppendMenuW(m, kind, i + 1, &HSTRING::from(*text));
        }
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        // (without this a click elsewhere does not close the menu)
        let _ = SetForegroundWindow(window);
        let choice = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_BOTTOMALIGN, at.x, at.y, None, window, None);
        let _ = DestroyMenu(m);
        choice.0 as usize
    }
}

/// The menu of a right click.
fn menu(window: HWND) {
    let on = startup::is_on();
    let Some(l) = with(|a| {
        a.menu = true;
        a.lang()
    }) else { return };
    let lines = [
        (l.t("Open"), false),
        (l.t("Refresh now"), false),
        (l.t("Copy today's numbers"), false),
        (l.t("Settings"), false),
        ("", false),
        (l.t("Start with Windows"), on),
        (l.t("Quit rustymeter"), false),
    ];
    let choice = popup(window, &lines);
    with(|a| {
        a.menu = false;
        a.set_hover(false);
    });
    match choice {
        1 => drop(with(App::open_panel)),
        2 => drop(with(|a| {
            let _ = a.worker.send(worker::Ask::Look);
            for tool in TOOLS.into_iter().filter(|t| panel::accounts::live(&a.settings, *t)) {
                let _ = a.ask.send(accounts::Ask::Again(tool));
            }
        })),
        3 => {
            if let Some(text) = with(|a| a.numbers.as_ref().map(panel::usage::as_text)).flatten() {
                let _ = quick::copy(window, &text);
            }
        }
        4 => drop(with(|a| a.open_page(panel::OPTIONS))),
        6 => drop(startup::set(!on)),
        7 => drop(with(|a| a.capsule).map(|h| unsafe { DestroyWindow(h) })),
        _ => {}
    }
}

fn add_menu() {
    let Some((panel, l)) = with(|a| (a.panel, a.lang())) else { return };
    let choice = popup(panel, &[(l.t("File or program..."), false), (l.t("Folder..."), false), (l.t("Copied https link"), false)]);
    let target = match choice {
        1 | 2 => {
            with(|a| a.held = true);
            let target = quick::choose(panel, choice == 2);
            with(|a| a.held = false);
            let _ = unsafe { SetForegroundWindow(panel) };
            target
        }
        3 => quick::copied(panel).filter(|t| t.trim().starts_with("https://")),
        _ => None,
    };
    if let Some(target) = target {
        with(|a| a.change(|s| _ = s.add_shortcut(&target)));
    }
}

/// A right click in the panel: on a shortcut of your own its menu, elsewhere the usual one.
fn panel_menu(panel: HWND, hit: Option<Hit>) {
    let Some(Hit::Shortcut(i)) = hit else { return menu(panel) };
    let Some(l) = with(|a| a.lang()) else { return };
    let choice = popup(panel, &[(l.t("Open"), false), (l.t("Move to the front"), false), (l.t("Remove"), false)]);
    match choice {
        1 => press(Hit::Shortcut(i)),
        2 => drop(with(|a| a.change(|s| if i < s.shortcuts.len() { s.shortcuts[..=i].rotate_right(1) }))),
        3 => drop(with(|a| a.change(|s| if i < s.shortcuts.len() { drop(s.shortcuts.remove(i)) }))),
        _ => {}
    }
}

/// The taskbar's message when it was made anew.
fn taskbar_created() -> u32 {
    static MESSAGE: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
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
        WM_OPEN if wp.0 == 1 => drop(with(|a| a.open_page(panel::OPTIONS))),
        WM_OPEN => drop(with(App::open_panel)),
        WM_ACCOUNTS => drop(with(App::new_accounts)),
        WM_HOTKEY => drop(with(|a| if a.open.is_some() { a.close_panel() } else { a.open_panel() })),
        WM_TRAY if lp.0 as u32 & 0xFFFF == WM_LBUTTONUP => drop(with(App::open_panel)),
        WM_TRAY if lp.0 as u32 & 0xFFFF == WM_RBUTTONUP => menu(hwnd),
        // A click on the notification that the Dock is full.
        WM_TRAY if lp.0 as u32 & 0xFFFF == NIN_BALLOONUSERCLICK => drop(with(|a| {
            a.open_page(panel::USAGE);
            a.state.make_room = true;
            a.paint_panel();
        })),
        WM_DROPFILES => {
            let files = quick::dropped(HDROP(wp.0 as _));
            with(|a| {
                a.change(|s| files.iter().for_each(|f| _ = s.add_shortcut(f)));
                a.open_page(panel::QUICK);
            });
        }
        WM_MOUSEMOVE => drop(with(|a| a.set_hover(true))),
        WM_MOUSELEAVE => drop(with(|a| a.set_hover(false))),
        WM_LBUTTONDOWN => drop(with(App::capsule_pressed)),
        WM_LBUTTONUP => drop(with(App::capsule_released)),
        WM_RBUTTONUP => menu(hwnd),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        // (an open menu has a message loop of its own, which would keep the program)
        WM_CLOSE => unsafe {
            let _ = EndMenu();
            let _ = DestroyWindow(hwnd);
        },
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        m if m == taskbar_created() => drop(with(|a| {
            a.tray.lost();
            a.mind_the_tray();
        })),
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
        WM_LBUTTONUP => {
            if let Some(hit) = with(|a| a.panel_hit(lp)).flatten() {
                with(|a| a.state.focus = None);
                press(hit);
            }
        }
        WM_MOUSEWHEEL => drop(with(|a| a.scroll(if (wp.0 >> 16) as i16 > 0 { -1 } else { 1 }))),
        WM_KEYDOWN => {
            if let Some(hit) = with(|a| a.key(wp.0 as u16)).flatten() {
                press(hit);
            }
        }
        WM_RBUTTONUP => panel_menu(hwnd, with(|a| a.panel_hit(lp)).flatten()),
        WM_CLOSE => drop(with(App::close_panel)),
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}
