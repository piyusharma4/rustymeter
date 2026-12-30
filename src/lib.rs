//! rustymeter's counter: what today's AI coding cost, from the logs the tools leave on your own PC.
//!
//! The way of a number, one module each:
//!
//! 1. [`scan`] finds the log files and reads only what is new in them.
//! 2. A reader for each tool turns its logs into token counts, and sees to it that a request logged twice is counted once:
//!    [`claude`], [`codex`], and [`copilot`], [`gemini`], [`cline`] and [`opencode`], which share [`whole`].
//! 3. [`price`] turns tokens into dollars, or says it does not know the model.
//! 4. [`report`] adds it up by day, project, model and tool.
//!
//! Beside it: [`limits`] reads how much of a plan is used, [`settings`] keeps your choices and [`lang`] has the interface's words.
//!
//! Logs hold prompts and code. The structs that read a line name only the fields below, so everything else is skipped while
//! parsing and never reaches a variable, a file or the screen. Nothing here opens a network connection.

pub mod claude;
pub mod cline;
pub mod codex;
pub mod copilot;
pub mod gemini;
pub mod lang;
pub mod limits;
pub mod opencode;
pub mod price;
pub mod report;
pub mod scan;
pub mod settings;
pub mod whole;

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Tool {
    Claude,
    Codex,
    Copilot,
    Gemini,
    OpenCode,
    Cline,
    Kilo,
}

impl Tool {
    pub const ALL: [Tool; 7] = [Tool::Claude, Tool::Codex, Tool::Copilot, Tool::Gemini, Tool::OpenCode, Tool::Cline, Tool::Kilo];


    pub fn name(self) -> &'static str {
        match self {
            Tool::Claude => "Claude Code",
            Tool::Codex => "Codex",
            Tool::Copilot => "Copilot CLI",
            Tool::Gemini => "Gemini CLI",
            Tool::OpenCode => "OpenCode",
            Tool::Cline => "Cline",
            Tool::Kilo => "Kilo",
        }
    }

    /// The program it is started with.
    pub fn command(self) -> &'static str {
        match self {
            Tool::Claude => "claude",
            Tool::Codex => "codex",
            Tool::Copilot => "copilot",
            Tool::Gemini => "gemini",
            Tool::OpenCode => "opencode",
            Tool::Cline => "cline",
            Tool::Kilo => "kilo",
        }
    }
}

/// The five kinds of token that have a price of their own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Tokens {
    /// Read by the model at the full price: not from the cache and not written to it.
    pub input: u64,
    pub output: u64,
    /// Written to the prompt cache for the short time (5 minutes at Anthropic, 30 at OpenAI).
    pub write_5m: u64,
    /// Written to the prompt cache for the long time.
    pub write_1h: u64,
    /// Read from the prompt cache.
    pub read: u64,
}

impl Tokens {
    pub fn total(&self) -> u64 {
        self.prompt().saturating_add(self.output)
    }

    /// Everything that was sent to the model. Long prompts can have a higher price.
    pub fn prompt(&self) -> u64 {
        self.input.saturating_add(self.write_5m).saturating_add(self.write_1h).saturating_add(self.read)
    }
}

/// How fast the request was served, where that changes its price.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Speed {
    #[default]
    Standard,
    Fast,
    /// A tier rustymeter has no price for.
    Other,
}

/// One request to a model, counted once.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// Milliseconds since 1970, UTC.
    pub at: i64,
    pub tool: Tool,
    pub project: Arc<Project>,
    pub model: Arc<str>,
    pub speed: Speed,
    /// Served from the US only, which Anthropic sells at 1.1 times the price.
    pub us_only: bool,
    pub tokens: Tokens,
    /// The cost in dollars by the tool's own account, for a model rustymeter has no price for.
    pub own_cost: Option<f64>,
}

/// A folder the tool worked in.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Project {
    /// The folder's path as the tool logged it.
    path: String,
    /// What tells two projects apart: the same path in one spelling, so that a folder both tools worked in is one project.
    key: String,
}

impl Project {
    pub fn new(path: &str) -> Project {
        let mut key = path.trim_end_matches(['/', '\\']).replace('\\', "/");
        // Windows does not tell c:\Code from C:\code.
        if key.as_bytes().get(1) == Some(&b':') || path.starts_with("\\\\") {
            key = key.to_lowercase();
        }
        Project { path: path.to_string(), key }
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    fn parts(&self) -> Vec<&str> {
        self.path.split(['/', '\\']).filter(|p| !p.is_empty()).collect()
    }

    /// The folder's own name.
    pub fn name(&self) -> String {
        self.parts().last().map_or_else(|| "(no folder)".into(), |p| p.to_string())
    }

    /// With the folder above it, for two projects of the same name.
    pub fn long_name(&self) -> String {
        let parts = self.parts();
        parts[parts.len().saturating_sub(2)..].join("/")
    }
}

/// An id from a log as a number. Ids are only ever compared, so the text itself is not kept.
pub(crate) fn id(text: &str) -> u64 {
    let mut h = DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

/// One copy of each model name, however many requests carry it.
#[derive(Default)]
pub struct Names(HashSet<Arc<str>>);

impl Names {
    pub fn get(&mut self, name: &str) -> Arc<str> {
        if let Some(n) = self.0.get(name) {
            return n.clone();
        }
        let n: Arc<str> = name.into();
        self.0.insert(n.clone());
        n
    }
}

/// `2026-12-30T10:00:00.000Z` as milliseconds since 1970.
pub(crate) fn millis(timestamp: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(timestamp).ok().map(|t| t.timestamp_millis())
}
