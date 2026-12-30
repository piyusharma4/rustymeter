//! Your accounts: whether Claude Code and Codex are on this PC and signed in, and how much of the plan is used.
//!
//! rustymeter never sees a password or a token. It starts the tools' own programs, as you could in a terminal:
//!
//! | What for | Command | Goes online |
//! |---|---|---|
//! | Signed in? | `claude auth status`, `codex login status` | no |
//! | Sign in, on your click | `claude auth login`, `codex login`, in a window of their own | yes, the tool |
//! | The limits, once you turned them on | `claude -p /usage`, `codex app-server` with `account/rateLimits/read` | yes, the tool |
//!
//! Neither of the last two asks a model anything, so they use no tokens.
//!
//! Asking Claude Code through `/usage` and reading its own note of the answer is how Brimsy does it, another add-on (MIT, see
//! THIRD-PARTY-NOTICES.md); the code here is this program's own.

use std::io::{BufRead, BufReader, Write};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant, SystemTime};

use rustymeter::Tool;
use rustymeter::limits::{Limits, from_claude_notes, from_codex_server, plan};
use serde_json::{Value, json};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Threading::{CREATE_NEW_CONSOLE, CREATE_NO_WINDOW};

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
        let find = |a: &mut [Account; 2]| TOOLS.into_iter().for_each(|t| a[t as usize].here = program(t).is_some());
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
                        if a[i].state != State::SigningIn {
                            a[i].state = state(tool, &mut a[i].limits);
                        }
                        // An old answer is asked for again in the next turn.
                        if a[i].limits.as_ref().is_none_or(|l| now() - l.at > FRESH) && last[i].is_none_or(|t| t.elapsed().as_secs() > FRESH as u64) {
                            last[i] = None;
                        }
                    }
                }
                Ok(Ask::Again(tool)) => last[tool as usize] = None,
                Ok(Ask::SignIn(tool)) => {
                    if let Some(mut window) = program(tool).and_then(|p| Command::new(p).args(sign_in(tool)).creation_flags(CREATE_NEW_CONSOLE.0).spawn().ok()) {
                        a[tool as usize].state = State::SigningIn;
                        let over = again.clone();
                        std::thread::spawn(move || {
                            let _ = window.wait();
                            let _ = over.send(Ask::SignInOver(tool));
                        });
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

const fn sign_in(tool: Tool) -> &'static [&'static str] {
    match tool {
        Tool::Claude => &["auth", "login"],
        Tool::Codex => &["login"],
    }
}

/// The tool's program, from the folders it is usually in. Never from the current folder, and not from the folder of Store apps:
/// what is called `claude.exe` there is the chat app.
pub fn program(tool: Tool) -> Option<PathBuf> {
    let name = match tool {
        Tool::Claude => "claude",
        Tool::Codex => "codex",
    };
    let of = |variable: &str, rest: &str| Some(PathBuf::from(std::env::var_os(variable)?).join(rest));
    let path = std::env::var_os("PATH").unwrap_or_default();
    let store = |d: &PathBuf| d.to_string_lossy().trim_end_matches('\\').to_lowercase().ends_with(r"\microsoft\windowsapps");
    let folders = std::env::split_paths(&path).chain(of("USERPROFILE", r".local\bin")).chain(of("APPDATA", "npm")).filter(|d| d.is_absolute() && !store(d));
    folders.flat_map(|d| [d.join(format!("{name}.exe")), d.join(format!("{name}.cmd"))]).find(|p| p.is_file())
}

/// Who is signed in, as the tool says. Of Claude Code's answer only the way and the plan are read, not the address in it.
fn state(tool: Tool, limits: &mut Option<Limits>) -> State {
    let Some(program) = program(tool) else { return State::Missing };
    let args: &[&str] = match tool {
        Tool::Claude => &["auth", "status"],
        Tool::Codex => &["login", "status"],
    };
    let Some(mut run) = Running::start(Command::new(program).args(args)) else { return State::Unknown };
    let said = run.rest();
    let Some(good) = run.end() else { return State::Unknown };
    match tool {
        Tool::Claude => claude_state(&said, limits),
        Tool::Codex if !good => State::SignedOut,
        Tool::Codex if said.contains("API key") => State::Key,
        Tool::Codex => State::SignedIn,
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
        Tool::Codex => {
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
    fn one_that_never_ends_is_stopped() {
        let mut run = Running::start(cmd("pause").stdin(Stdio::piped())).unwrap();
        run.until = Instant::now() + Duration::from_millis(300);
        assert_eq!(run.end(), None);
        drop(run);
    }
}
