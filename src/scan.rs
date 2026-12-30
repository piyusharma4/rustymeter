//! Finds the logs and reads them, only what is new each time: they grow by the minute and can be hundreds of megabytes.

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crate::limits::Limits;
use crate::{Event, Names, Project, Speed, Tool, claude, cline, codex, copilot, gemini, opencode, whole};

/// Where the tools keep their logs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Roots {
    /// Folders that hold `projects`.
    pub claude: Vec<PathBuf>,
    /// Folders that hold `sessions`.
    pub codex: Vec<PathBuf>,
    /// The other tools: a folder with logs somewhere below it, or a database.
    pub others: Vec<(Tool, PathBuf)>,
}

/// Editors that Cline's extension can be in.
const EDITORS: [&str; 6] = ["Code", "Code - Insiders", "VSCodium", "Cursor", "Windsurf", "Antigravity"];

impl Roots {
    /// The usual places, or those that the tools' own variables name (several with commas between them).
    pub fn usual() -> Roots {
        let home = std::env::home_dir().unwrap_or_default();
        let from = |variable: &str, usual: &[&str]| match std::env::var(variable) {
            Ok(list) if !list.trim().is_empty() => list.split(',').map(|p| PathBuf::from(p.trim())).collect(),
            _ => usual.iter().map(|p| home.join(p)).collect(),
        };
        let set = |variable: &str| std::env::var_os(variable).filter(|v| !v.is_empty()).map(PathBuf::from);
        // (OpenCode and Kilo use this folder on Windows as well)
        let share = set("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share"));
        let editors = if cfg!(windows) {
            set("APPDATA").unwrap_or_else(|| home.join("AppData/Roaming"))
        } else if cfg!(target_os = "macos") {
            home.join("Library/Application Support")
        } else {
            home.join(".config")
        };
        let cline = set("CLINE_DATA_DIR").or_else(|| Some(set("CLINE_DIR")?.join("data"))).unwrap_or_else(|| home.join(".cline/data"));
        let mut others = vec![
            (Tool::Copilot, set("COPILOT_HOME").unwrap_or_else(|| home.join(".copilot")).join("session-state")),
            (Tool::Gemini, set("GEMINI_CLI_HOME").unwrap_or_else(|| home.clone()).join(".gemini/tmp")),
            (Tool::OpenCode, share.join("opencode/opencode.db")),
            (Tool::Kilo, share.join("kilo/kilo.db")),
            (Tool::Cline, cline.join("sessions")),
            (Tool::Cline, cline.join("tasks")),
        ];
        others.extend(EDITORS.map(|e| (Tool::Cline, editors.join(e).join("User/globalStorage/saoudrizwan.claude-dev/tasks"))));
        Roots { claude: from("CLAUDE_CONFIG_DIR", &[".claude", ".config/claude"]), codex: from("CODEX_HOME", &[".codex"]), others }
    }
}

enum Log {
    Claude(claude::Log),
    Codex(codex::Log),
    Whole(Tool, whole::Log),
}

struct Seen {
    modified: SystemTime,
    len: u64,
    /// Everything before this was read.
    read_to: u64,
    /// The last bytes before `read_to`: when they changed, the file was written anew and is read from its start.
    mark: Vec<u8>,
    log: Log,
}

const MARK: u64 = 64;

pub struct Scanner {
    roots: Roots,
    /// How far back a file must have been written to for it to be read.
    keep: Duration,
    files: BTreeMap<PathBuf, Seen>,
    names: Names,
    /// Files that could not be opened or read the last time.
    pub failed: usize,
    /// When each tool wrote its newest log, however long ago.
    newest: HashMap<Tool, SystemTime>,
}

struct Found {
    path: PathBuf,
    tool: Tool,
    modified: SystemTime,
    len: u64,
}

impl Scanner {
    pub fn new(roots: Roots, days: u32) -> Scanner {
        // (two days more: the first day counts from its midnight, in whatever time zone)
        Scanner { roots, keep: Duration::from_secs(u64::from(days + 2) * 86_400), files: BTreeMap::new(), names: Names::default(), failed: 0, newest: HashMap::new() }
    }

    /// Looks at the folders again. `true` when a file was read, so the numbers can have changed.
    pub fn refresh(&mut self) -> bool {
        let since = SystemTime::now().checked_sub(self.keep).unwrap_or(SystemTime::UNIX_EPOCH);
        let mut all = Vec::new();
        for root in &self.roots.claude {
            find(&root.join("projects"), Tool::Claude, &mut all);
        }
        for root in &self.roots.codex {
            find(&root.join("sessions"), Tool::Codex, &mut all);
            find(&root.join("archived_sessions"), Tool::Codex, &mut all);
        }
        for (tool, place) in &self.roots.others {
            match tool {
                Tool::OpenCode | Tool::Kilo => all.extend(database(place, *tool)),
                _ => find(place, *tool, &mut all),
            }
        }
        self.newest.clear();
        for f in &all {
            let newest = self.newest.entry(f.tool).or_insert(f.modified);
            *newest = f.modified.max(*newest);
        }
        let (recent, older): (Vec<_>, Vec<_>) = all.into_iter().partition(|f| f.modified >= since);
        self.failed = 0;
        let before = self.files.len();
        // A deleted log is not counted any more, nor one that got too old.
        let there: std::collections::HashSet<&PathBuf> = recent.iter().chain(&older).map(|f| &f.path).collect();
        self.files.retain(|path, seen| there.contains(path) && (seen.modified >= since || matches!(seen.log, Log::Codex(_))));
        let mut changed = self.files.len() != before;
        for f in &recent {
            changed |= self.read(f);
        }
        // A fork's copy is told by its parent, however old that is. A parent can be a fork as well.
        while let Some(f) = self.missing_parents().iter().find_map(|id| older.iter().find(|f| !self.files.contains_key(&f.path) && named(&f.path, id))) {
            changed |= self.read(f);
        }
        changed
    }

    fn missing_parents(&self) -> Vec<String> {
        let logs = || self.files.values().filter_map(|s| if let Log::Codex(l) = &s.log { Some(l) } else { None });
        let have: std::collections::HashSet<_> = logs().filter_map(|l| l.id.as_deref()).collect();
        logs().filter_map(|l| l.parent.clone()).filter(|p| !have.contains(p.as_str())).collect()
    }

    fn read(&mut self, f: &Found) -> bool {
        if self.files.get(&f.path).is_some_and(|s| s.modified == f.modified && s.len == f.len) {
            return false;
        }
        if !matches!(f.tool, Tool::Claude | Tool::Codex) {
            return self.read_whole(f);
        }
        let new = || Seen {
            modified: SystemTime::UNIX_EPOCH,
            len: 0,
            read_to: 0,
            mark: Vec::new(),
            log: match f.tool {
                Tool::Claude => Log::Claude(claude::Log::default()),
                _ => Log::Codex(codex::Log::default()),
            },
        };
        let mut seen = self.files.remove(&f.path).unwrap_or_else(new);
        let done = (|| {
            let mut file = File::open(&f.path)?;
            if !same_start(&mut file, &seen)? {
                seen = new();
            }
            read_on(file, &mut seen, &mut self.names)
        })();
        match done {
            Ok(()) => (seen.modified, seen.len) = (f.modified, f.len),
            // Tried again the next time. What was read before still counts.
            Err(_) => self.failed += 1,
        }
        self.files.insert(f.path.clone(), seen);
        done.is_ok()
    }

    fn read_whole(&mut self, f: &Found) -> bool {
        let names = &mut self.names;
        let log = match f.tool {
            Tool::OpenCode | Tool::Kilo => {
                let since = SystemTime::now().checked_sub(self.keep).unwrap_or(SystemTime::UNIX_EPOCH);
                let since = since.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis() as i64;
                opencode::read(&f.path, since, names).ok()
            }
            tool => fs::read(&f.path).ok().map(|text| match tool {
                Tool::Copilot => copilot::read(&text, names),
                Tool::Gemini => whole::Log { folder: gemini::folder(&f.path), ..gemini::read(&text, names) },
                _ => cline::read(&f.path, &text, names),
            }),
        };
        // (a file that is being written or locked is tried again the next time, and what was read before still counts)
        let Some(log) = log else {
            self.failed += 1;
            return false;
        };
        self.files.insert(f.path.clone(), Seen { modified: f.modified, len: f.len, read_to: 0, mark: Vec::new(), log: Log::Whole(f.tool, log) });
        true
    }

    /// Every request in the logs that were read, each once.
    pub fn events(&self) -> Vec<Event> {
        let (mut claude, mut codex, mut others) = (Vec::new(), Vec::new(), Vec::new());
        // Claude Code's folder has the project's path with every other sign turned into a dash. A log can start in a folder below it,
        // so of the paths in the logs the one that fits the folder's name is taken, else the first.
        let mut folders: HashMap<String, &str> = HashMap::new();
        for (path, seen) in &self.files {
            if let Log::Claude(claude::Log { cwd: Some(cwd), .. }) = &seen.log {
                let folder = self.claude_folder(path);
                let fits = cwd.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).eq(folder.chars());
                let known = folders.entry(folder).or_insert(cwd);
                if fits {
                    *known = cwd;
                }
            }
        }
        let mut projects: HashMap<String, Arc<Project>> = HashMap::new();
        let mut project = |path: &str| projects.entry(path.to_string()).or_insert_with(|| Arc::new(Project::new(path))).clone();
        for (path, seen) in &self.files {
            match &seen.log {
                Log::Claude(log) => {
                    let folder = self.claude_folder(path);
                    claude.push((log, project(folders.get(&folder).copied().unwrap_or(&folder))));
                }
                Log::Codex(log) => codex.push((log, project(log.cwd.as_deref().unwrap_or_default()), self.configured_speed(path))),
                Log::Whole(tool, log) => others.push((*tool, log)),
            }
        }
        let mut events = claude::settle(claude);
        events.extend(codex::settle(codex));
        events.extend(whole::settle(others, project));
        events
    }

    /// The first folder under `projects`: Claude Code makes one for each folder it is started in.
    fn claude_folder(&self, path: &Path) -> String {
        let inside = self.roots.claude.iter().find_map(|r| path.strip_prefix(r.join("projects")).ok());
        inside.and_then(|p| p.components().next()).map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default()
    }

    fn configured_speed(&self, path: &Path) -> Speed {
        let home = self.roots.codex.iter().find(|r| path.starts_with(r));
        home.and_then(|h| fs::read_to_string(h.join("config.toml")).ok()).map_or(Speed::Standard, |c| codex::configured_speed(&c))
    }

    pub fn newest(&self, tool: Tool) -> Option<SystemTime> {
        self.newest.get(&tool).copied()
    }

    /// The folders that are looked in for a tool's logs, and whether they exist.
    pub fn folders(&self, tool: Tool) -> Vec<(PathBuf, bool)> {
        let places: Vec<PathBuf> = match tool {
            Tool::Claude => self.roots.claude.iter().map(|r| r.join("projects")).collect(),
            Tool::Codex => self.roots.codex.iter().map(|r| r.join("sessions")).collect(),
            _ => self.roots.others.iter().filter(|o| o.0 == tool).map(|o| o.1.clone()).collect(),
        };
        places.into_iter().map(|p| (p.exists(), p)).map(|(there, p)| (p, there)).collect()
    }

    /// What Codex said last about its plan.
    pub fn codex_limits(&self) -> Option<Limits> {
        let said = self.files.values().filter_map(|s| if let Log::Codex(l) = &s.log { l.limits.as_ref() } else { None });
        said.max_by_key(|l| l.at).cloned()
    }

    pub fn files(&self) -> usize {
        self.files.len()
    }

    /// Lines with token counts that could not be read.
    pub fn unread(&self) -> usize {
        self.files.values().map(|s| match &s.log {
            Log::Claude(l) => l.unread,
            Log::Codex(l) => l.unread,
            Log::Whole(_, l) => l.unread,
        }).sum()
    }
}

/// `rollout-2026-12-30T10-00-00-<id>.jsonl`
fn named(path: &Path, id: &str) -> bool {
    !id.is_empty() && path.file_stem().is_some_and(|s| s.to_string_lossy().ends_with(id))
}

/// Whether a file is one of the tool's logs, by its name.
fn is_log(tool: Tool, path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else { return false };
    match tool {
        Tool::Copilot => name == "events.jsonl",
        Tool::Gemini => name.starts_with("session-") && (name.ends_with(".jsonl") || name.ends_with(".json")),
        Tool::Cline => cline::is_log(name),
        _ => name.ends_with(".jsonl"),
    }
}

/// A database and the file beside it with its latest changes.
fn database(path: &Path, tool: Tool) -> Option<Found> {
    let main = fs::metadata(path).ok().filter(|m| m.is_file())?;
    let changes = fs::metadata(path.with_extension("db-wal")).ok();
    let time = |m: &fs::Metadata| m.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    let modified = changes.as_ref().map_or(time(&main), |c| time(c).max(time(&main)));
    Some(Found { path: path.to_path_buf(), tool, modified, len: main.len() + changes.map_or(0, |c| c.len()) })
}

/// All of a tool's logs under a folder. Links are not followed, so a loop cannot trap the walk.
fn find(folder: &Path, tool: Tool, out: &mut Vec<Found>) {
    let Ok(entries) = fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        let path = entry.path();
        if kind.is_dir() {
            find(&path, tool, out);
        } else if kind.is_file()
            && is_log(tool, &path)
            && let Ok(meta) = fs::metadata(&path)
        {
            // (asked by path: on Windows the folder's own listing can be behind for a file that is still open)
            out.push(Found { path, tool, modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), len: meta.len() });
        }
    }
}

fn same_start(file: &mut File, seen: &Seen) -> io::Result<bool> {
    if file.metadata()?.len() < seen.read_to {
        return Ok(false);
    }
    let mut now = vec![0; seen.mark.len()];
    file.seek(SeekFrom::Start(seen.read_to - seen.mark.len() as u64))?;
    file.read_exact(&mut now)?;
    Ok(now == seen.mark)
}

/// Reads from where the last reading stopped. A last line without its line break may still be being written, so it is taken only
/// when it is a whole JSON object.
fn read_on(file: File, seen: &mut Seen, names: &mut Names) -> io::Result<()> {
    let mut file = BufReader::with_capacity(256 * 1024, file);
    file.seek(SeekFrom::Start(seen.read_to))?;
    let mut line = Vec::new();
    loop {
        line.clear();
        let n = file.read_until(b'\n', &mut line)?;
        if n == 0 {
            break;
        }
        if line.last() != Some(&b'\n') && serde_json::from_slice::<serde::de::IgnoredAny>(&line).is_err() {
            break;
        }
        match &mut seen.log {
            Log::Claude(log) => log.line(&line, names),
            Log::Codex(log) => log.line(&line, names),
            // (never read line by line)
            Log::Whole(..) => {}
        }
        seen.read_to += n as u64;
    }
    let start = seen.read_to.saturating_sub(MARK);
    seen.mark = vec![0; (seen.read_to - start) as usize];
    file.seek(SeekFrom::Start(start))?;
    file.read_exact(&mut seen.mark)
}
