//! Your accounts: whether Claude Code and Codex are on this PC and signed in, and how much of the plan is used.
//!
//! rustymeter never sees a password or a token. It starts the tools' own programs, as you could in a terminal:
//!
//! | What for | Command | Goes online |
//! |---|---|---|
//! | Signed in? | `claude auth status`, `codex login status` | no |
//! | Install the tool, on your click | `winget install`, in a window of its own | yes, Windows' package manager |
//! | Sign in, on your click | `claude auth login`, `codex login`, in a window of their own | yes, the tool |
//! | The limits, once you turned them on | `claude -p /usage`, `codex app-server` with `account/rateLimits/read` | yes, the tool |
//!
//! `winget` is part of Windows 11. It checks what it downloads, and it asks you itself where something is to be agreed to. The makers'
//! own install scripts are not run from here: a program that feeds a downloaded script to PowerShell looks like malware, and should.
//!
//! Neither of the last two asks a model anything, so they use no tokens.
//!
//! Asking Claude Code through `/usage` and reading its own note of the answer is how Brimsy does it, another add-on (MIT, see
//! THIRD-PARTY-NOTICES.md); the code here is this program's own.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant, SystemTime};

use rustymeter::Tool;
use rustymeter::limits::{Limits, from_claude_notes, from_codex_server, plan};
use serde_json::{Value, json};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::System::Threading::{CREATE_NEW_CONSOLE, CREATE_NO_WINDOW};
use windows::core::{PCWSTR, w};

/// The tools with an account here. The others are only counted: they never come to the functions below.
pub const TOOLS: [Tool; 2] = [Tool::Claude, Tool::Codex];

/// How often the limits are asked for while you can see them, in seconds.
const EVERY: u64 = 300;
/// An open panel asks sooner when the answer is this old.
const FRESH: i64 = 60;
const PATIENCE: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum State {
    /// Not looked yet.
    #[default]
    Unknown,
    /// The program is not here.
    Missing,
    /// Its installer's window is open. The sign-in comes after it.
    Installing,
    SignedOut,
    /// The tool's own window is open for it.
    SigningIn,
    /// With an API key, which has no plan.
    Key,
    SignedIn,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Account {
    /// The program is on this PC.
    pub here: bool,
    /// It can be installed from here.
    pub installer: bool,
    /// It was tried, and the program is still not here.
    pub not_installed: bool,
    pub state: State,
    pub limits: Option<Limits>,
    /// The last try to get the limits gave none.
    pub failed: bool,
    pub asking: bool,
}

impl Account {
    pub fn learn(&mut self, limits: Limits) {
        self.limits = Some(match self.limits.take() {
            Some(old) => old.newer(limits),
            None => limits,
        });
    }
}

pub enum Ask {
    /// The panel is open: look who is signed in.
    Look,
    /// Ask for the limits now, whatever their age.
    Again(Tool),
    /// Install the tool, then sign in.
    Install(Tool),
    /// The installer's window is closed.
    InstallOver(Tool),
    SignIn(Tool),
    /// The tool's sign-in window is closed.
    SignInOver(Tool),
}

/// Which tools you allowed to be asked for their limits.
static LIVE: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];

pub fn set_live(tool: Tool, on: bool) {
    LIVE[tool as usize].store(on, Relaxed);
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// `tell` gets both accounts each time something changed. The thread ends when the sender is dropped.
pub fn start(tell: impl Fn([Account; 2]) + Send + 'static) -> Sender<Ask> {
    let (ask, asked) = channel();
    let again = ask.clone();
    std::thread::spawn(move || {
        let mut a: [Account; 2] = Default::default();
        let mut told = a.clone();
        let find = |a: &mut [Account; 2]| {
            let installer = winget().is_some();
            TOOLS.into_iter().for_each(|t| (a[t as usize].here, a[t as usize].installer) = (program(t).is_some(), installer));
        };
        find(&mut a);
        let mut notes: Option<SystemTime> = None;
        let mut last = [None::<Instant>; 2];
        loop {
            // Claude Code writes its limits down also when somebody else asked for them.
            read_notes(&mut a[0], &mut notes);
            for (i, tool) in TOOLS.into_iter().enumerate() {
                let due = last[i].is_none_or(|t| t.elapsed().as_secs() >= EVERY);
                if LIVE[i].load(Relaxed) && super::worker::watched() && due {
                    last[i] = Some(Instant::now());
                    ask_limits(tool, &mut a, &tell, &mut notes);
                }
            }
            if a != told {
                told = a.clone();
                tell(a.clone());
            }
            match asked.recv_timeout(Duration::from_secs(15)) {
                Ok(Ask::Look) => {
                    find(&mut a);
                    for (i, tool) in TOOLS.into_iter().enumerate() {
                        if !matches!(a[i].state, State::SigningIn | State::Installing) {
                            a[i].state = state(tool, &mut a[i].limits);
                        }
                        // An old answer is asked for again in the next turn.
                        if a[i].limits.as_ref().is_none_or(|l| now() - l.at > FRESH) && last[i].is_none_or(|t| t.elapsed().as_secs() > FRESH as u64) {
                            last[i] = None;
                        }
                    }
                }
                Ok(Ask::Again(tool)) => last[tool as usize] = None,
                Ok(Ask::Install(tool)) => {
                    if let Some(order) = install(tool)
                        && in_a_window(order, &again, Ask::InstallOver(tool))
                    {
                        (a[tool as usize].state, a[tool as usize].not_installed) = (State::Installing, false);
                    }
                }
                Ok(Ask::InstallOver(tool)) => {
                    find(&mut a);
                    let one = &mut a[tool as usize];
                    one.not_installed = !one.here;
                    // (somebody who uses the maker's desktop app can be signed in already)
                    one.state = state(tool, &mut one.limits);
                    if one.state == State::SignedOut && sign_in(tool, &again) {
                        one.state = State::SigningIn;
                    }
                }
                Ok(Ask::SignIn(tool)) => {
                    if sign_in(tool, &again) {
                        a[tool as usize].state = State::SigningIn;
                    }
                }
                Ok(Ask::SignInOver(tool)) => {
                    let one = &mut a[tool as usize];
                    one.state = state(tool, &mut one.limits);
                    last[tool as usize] = None;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
    ask
}

/// Runs a program in a console window of its own and tells `then` when it is closed.
fn in_a_window(mut order: Command, tell: &Sender<Ask>, then: Ask) -> bool {
    let Ok(mut window) = order.creation_flags(CREATE_NEW_CONSOLE.0).spawn() else { return false };
    let tell = tell.clone();
    std::thread::spawn(move || {
        let _ = window.wait();
        let _ = tell.send(then);
    });
    true
}

fn sign_in(tool: Tool, tell: &Sender<Ask>) -> bool {
    let args: &[&str] = match tool {
        Tool::Claude => &["auth", "login"],
        _ => &["login"],
    };
    let Some(program) = program(tool) else { return false };
    let mut order = Command::new(program);
    order.args(args);
    in_a_window(order, tell, Ask::SignInOver(tool))
}

/// The tools' names in Windows' package manager, for the two with an account here.
const fn package(tool: Tool) -> Option<&'static str> {
    match tool {
        Tool::Claude => Some("Anthropic.ClaudeCode"),
        Tool::Codex => Some("OpenAI.Codex"),
        _ => None,
    }
}

fn winget() -> Option<PathBuf> {
    let path = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\WindowsApps\winget.exe");
    // (an alias of a Store app is no usual file, so only whether it is there is asked)
    std::fs::symlink_metadata(&path).is_ok().then_some(path)
}

/// `winget install`. After an error the window waits for a key, so that it can be read.
fn install(tool: Tool) -> Option<Command> {
    // (by its full path, so that no other cmd.exe can stand in)
    let mut order = Command::new(PathBuf::from(std::env::var_os("SystemRoot")?).join(r"System32\cmd.exe"));
    order.args(["/d", "/c"]).raw_arg(format!("\"\"{}\" install --id {} --exact --source winget || pause\"", winget()?.display(), package(tool)?));
    Some(order)
}

/// The tool's program, from the folders its installers use and those of the PATH. Never from the current folder, and not from the
/// folder of Store apps: what is called `claude.exe` there is the chat app.
pub fn program(tool: Tool) -> Option<PathBuf> {
    let of = |variable: &str, rest: &str| Some(PathBuf::from(std::env::var_os(variable)?).join(rest));
    let name = tool.command();
    let own = match tool {
        Tool::Claude => of("USERPROFILE", r".local\bin"),
        Tool::Codex => of("LOCALAPPDATA", r"Programs\OpenAI\Codex\bin"),
        _ => None,
    };
    // This program's own PATH is from when it was started. A tool installed since then is only in the registry's.
    let path = [std::env::var_os("PATH").unwrap_or_default(), registry_path(HKEY_CURRENT_USER, w!("Environment")), registry_path(HKEY_LOCAL_MACHINE, w!(r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment"))];
    let store = |d: &PathBuf| d.to_string_lossy().trim_end_matches('\\').to_lowercase().ends_with(r"\microsoft\windowsapps");
    let folders = path.iter().flat_map(std::env::split_paths).chain(own).chain(of("APPDATA", "npm")).chain(of("LOCALAPPDATA", r"Microsoft\WinGet\Links"));
    let found = folders.filter(|d| d.is_absolute() && !store(d)).flat_map(|d| [d.join(format!("{name}.exe")), d.join(format!("{name}.cmd"))]).find(|p| p.is_file());
    found.or_else(|| in_package(&of("LOCALAPPDATA", r"Microsoft\WinGet\Packages")?, package(tool)?, name))
}

/// Where Windows allows no links, winget leaves a program in its package's folder, under the name it was published with.
fn in_package(packages: &Path, package: &str, name: &str) -> Option<PathBuf> {
    let files = |folder: &Path| std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), e.path())).collect::<Vec<_>>();
    let folder = files(packages).into_iter().find(|(n, _)| n.strip_prefix(package).is_some_and(|rest| rest.starts_with('_')))?.1;
    // `codex.exe` or `codex-x86_64-pc-windows-msvc.exe`, but not the helpers beside it
    files(&folder).into_iter().find(|(n, _)| n.strip_suffix(".exe").is_some_and(|n| n == name || (n.starts_with(name) && n.ends_with("-pc-windows-msvc")))).map(|f| f.1)
}

/// A PATH as it stands in the registry, with its variables filled in.
fn registry_path(root: HKEY, key: PCWSTR) -> OsString {
    let mut text = vec![0u16; 32 * 1024];
    let mut size = size_of_val(&text[..]) as u32;
    let read = unsafe { RegGetValueW(root, key, w!("Path"), RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut size)) };
    if read.is_err() {
        return OsString::new();
    }
    let end = text.iter().position(|u| *u == 0).unwrap_or(0);
    OsString::from_wide(&text[..end])
}

/// Who is signed in, as the tool says. Of Claude Code's answer only the way and the plan are read, not the address in it.
fn state(tool: Tool, limits: &mut Option<Limits>) -> State {
    let Some(program) = program(tool) else { return State::Missing };
    let args: &[&str] = match tool {
        Tool::Claude => &["auth", "status"],
        _ => &["login", "status"],
    };
    let Some(mut run) = Running::start(Command::new(program).args(args)) else { return State::Unknown };
    let said = run.rest();
    let Some(good) = run.end() else { return State::Unknown };
    match tool {
        Tool::Claude => claude_state(&said, limits),
        Tool::Codex if !good => State::SignedOut,
        Tool::Codex if said.contains("API key") => State::Key,
        _ => State::SignedIn,
    }
}

fn claude_state(said: &str, limits: &mut Option<Limits>) -> State {
    let v: Value = serde_json::from_str(said).unwrap_or_default();
    match (v["loggedIn"].as_bool(), v["authMethod"].as_str()) {
        (None, _) => State::Unknown,
        (Some(false), _) => State::SignedOut,
        (_, Some("api_key" | "api_key_helper" | "third_party")) => State::Key,
        _ => {
            if let (Some(name), Some(l)) = (v["subscriptionType"].as_str().and_then(plan), limits) {
                l.plan = Some(name);
            }
            State::SignedIn
        }
    }
}

/// `.claude.json`, where Claude Code notes its limits. The file holds more; `from_claude_notes` skips it.
fn read_notes(claude: &mut Account, seen: &mut Option<SystemTime>) {
    let of = |variable: &str| std::env::var_os(variable).filter(|v| !v.is_empty()).map(PathBuf::from);
    let Some(file) = of("CLAUDE_CONFIG_DIR").or_else(|| of("USERPROFILE")).map(|d| d.join(".claude.json")) else { return };
    let changed = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
    if changed.is_some() && changed != *seen {
        *seen = changed;
        if let Some(limits) = std::fs::read(&file).ok().and_then(|t| from_claude_notes(&t)) {
            claude.learn(limits);
        }
    }
}

fn ask_limits(tool: Tool, a: &mut [Account; 2], tell: &impl Fn([Account; 2]), notes: &mut Option<SystemTime>) {
    let i = tool as usize;
    if a[i].state == State::Unknown {
        a[i].state = state(tool, &mut a[i].limits);
    }
    if a[i].state != State::SignedIn {
        return;
    }
    a[i].asking = true;
    tell(a.clone());
    let began = now();
    match tool {
        Tool::Claude => {
            if let Some(mut run) = program(tool).and_then(|p| Running::start(Command::new(p).args(CLAUDE_USAGE))) {
                run.rest();
                run.end();
            }
            read_notes(&mut a[i], notes);
        }
        _ => {
            if let Some(limits) = codex_limits() {
                a[i].learn(limits);
            }
        }
    }
    a[i].asking = false;
    // (a tool can give an answer it got a moment before instead of asking twice)
    a[i].failed = a[i].limits.as_ref().is_none_or(|l| l.at < began - 2 * EVERY as i64);
}

/// `--safe-mode` leaves out your hooks, servers and instructions. A Claude Code too old to know it refuses to start, which is what is
/// wanted: it could take `/usage` for a question and spend tokens on it.
const CLAUDE_USAGE: [&str; 6] = ["-p", "/usage", "--safe-mode", "--no-session-persistence", "--output-format", "json"];

/// A talk with Codex's app server: one JSON object per line, first who is there, then the question.
fn codex_limits() -> Option<Limits> {
    let mut run = Running::start(Command::new(program(Tool::Codex)?).arg("app-server").stdin(Stdio::piped()))?;
    run.say(&json!({"id": 1, "method": "initialize", "params": {"clientInfo": {"name": "rustymeter", "title": "rustymeter", "version": env!("CARGO_PKG_VERSION")}}}))?;
    run.answer(1)?;
    run.say(&json!({"method": "initialized"}))?;
    run.say(&json!({"id": 2, "method": "account/rateLimits/read"}))?;
    let limits = from_codex_server(&run.answer(2)?, now());
    // (without its input it ends by itself)
    drop(run.child.stdin.take());
    run.end();
    limits
}

/// A tool's program, running without a window. Dropped, it ends, and with it whatever it started.
struct Running {
    child: Child,
    job: Option<HANDLE>,
    lines: Receiver<String>,
    until: Instant,
}

impl Running {
    fn start(order: &mut Command) -> Option<Running> {
        // (not the current folder, which can be a project with settings of its own)
        order.current_dir(std::env::temp_dir()).creation_flags(CREATE_NO_WINDOW.0).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = order.spawn().ok()?;
        let job = job_of(&child);
        let (put, lines) = channel();
        let out = child.stdout.take().map(|o| Box::new(o) as Box<dyn std::io::Read + Send>);
        let err = child.stderr.take().map(|e| Box::new(e) as Box<dyn std::io::Read + Send>);
        for pipe in [out, err].into_iter().flatten() {
            let put = put.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                    if put.send(line).is_err() {
                        break;
                    }
                }
            });
        }
        Some(Running { child, job, lines, until: Instant::now() + PATIENCE })
    }

    fn line(&self) -> Option<String> {
        self.lines.recv_timeout(self.until.saturating_duration_since(Instant::now())).ok()
    }

    /// Everything it still says.
    fn rest(&mut self) -> String {
        std::iter::from_fn(|| self.line()).collect::<Vec<_>>().join("\n")
    }

    fn say(&mut self, message: &Value) -> Option<()> {
        writeln!(self.child.stdin.as_mut()?, "{message}").ok()
    }

    /// The `result` for the question with this number.
    fn answer(&self, id: u64) -> Option<Value> {
        std::iter::from_fn(|| self.line()).filter_map(|l| serde_json::from_str::<Value>(&l).ok()).find(|v| v["id"] == id && v["method"].is_null())?.get("result").cloned()
    }

    /// Whether it ended well. `None` when it did not end in time.
    fn end(&mut self) -> Option<bool> {
        while Instant::now() < self.until {
            match self.child.try_wait() {
                Ok(Some(status)) => return Some(status.success()),
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(_) => break,
            }
        }
        None
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        match self.job.take() {
            Some(job) => drop(unsafe { CloseHandle(job) }),
            None => drop(self.child.kill()),
        }
        let _ = self.child.wait();
    }
}

/// Puts the program into a job that ends with its last handle. An npm install runs a script that starts node, and ending only the
/// script would leave node behind.
fn job_of(child: &Child) -> Option<HANDLE> {
    unsafe {
        let job = CreateJobObjectW(None, None).ok()?;
        let mut rules = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        rules.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let set = SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const rules).cast(), size_of_val(&rules) as u32);
        if set.and_then(|()| AssignProcessToJobObject(job, HANDLE(child.as_raw_handle()))).is_err() {
            let _ = CloseHandle(job);
            return None;
        }
        Some(job)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(line: &str) -> Command {
        let mut c = Command::new("cmd.exe");
        c.args(["/d", "/c"]).raw_arg(line);
        c
    }

    #[test]
    fn claude_codes_status_is_read_without_the_address_in_it() {
        let mut limits = Some(Limits::default());
        let on = r#"{"loggedIn":true,"authMethod":"claude.ai","email":"x","subscriptionType":"pro"}"#;
        assert_eq!(claude_state(on, &mut limits), State::SignedIn);
        assert_eq!(limits.unwrap().plan.as_deref(), Some("Pro"));
        assert_eq!(claude_state(r#"{"loggedIn":false,"authMethod":"none"}"#, &mut None), State::SignedOut);
        assert_eq!(claude_state(r#"{"loggedIn":true,"authMethod":"api_key"}"#, &mut None), State::Key);
        assert_eq!(claude_state("error: unknown command", &mut None), State::Unknown);
    }

    #[test]
    fn a_program_is_heard_to_its_end_and_its_result_is_known() {
        let mut run = Running::start(&mut cmd("echo one& echo two 1>&2& exit 3")).unwrap();
        let said = run.rest();
        assert!(said.contains("one") && said.contains("two"), "{said}");
        assert_eq!(run.end(), Some(false));
        assert!(Running::start(&mut Command::new(r"C:\there is\no such.exe")).is_none());
    }

    #[test]
    fn a_program_that_winget_could_not_link_is_found_in_its_package() {
        let all = tempfile::tempdir().unwrap();
        let put = |file: &str| {
            let path = all.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        };
        put(r"OpenAI.CodexOther_Source\codex.exe");
        assert_eq!(in_package(all.path(), "OpenAI.Codex", "codex"), None);
        put(r"OpenAI.Codex_Source_8wek\codex-command-runner.exe");
        put(r"OpenAI.Codex_Source_8wek\codex-windows-sandbox-setup.exe");
        assert_eq!(in_package(all.path(), "OpenAI.Codex", "codex"), None);
        put(r"OpenAI.Codex_Source_8wek\codex-x86_64-pc-windows-msvc.exe");
        assert!(in_package(all.path(), "OpenAI.Codex", "codex").unwrap().ends_with("codex-x86_64-pc-windows-msvc.exe"));
        put(r"Anthropic.ClaudeCode_S\claude.exe");
        assert!(in_package(all.path(), "Anthropic.ClaudeCode", "claude").is_some());
    }

    #[test]
    fn the_registrys_path_has_its_variables_filled_in() {
        let path = registry_path(HKEY_LOCAL_MACHINE, w!(r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment"));
        assert!(!path.is_empty() && !path.to_string_lossy().contains('%'), "{path:?}");
        assert!(registry_path(HKEY_CURRENT_USER, w!("no such key")).is_empty());
    }

    #[test]
    fn one_that_never_ends_is_stopped() {
        let mut run = Running::start(cmd("pause").stdin(Stdio::piped())).unwrap();
        run.until = Instant::now() + Duration::from_millis(300);
        assert_eq!(run.end(), None);
        drop(run);
    }
}
