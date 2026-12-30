//! What the smaller readers share: tools whose files are read whole each time they change, because they are rewritten in place or
//! say their totals only at the end. [`crate::claude`] and [`crate::codex`] have large logs that only grow, and rules of their own.

use std::collections::HashMap;
use std::sync::Arc;

use crate::{Event, Project, Speed, Tokens, Tool};

/// One request, or one session's requests to one model where the tool tells no more.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    /// The tool's own id for it (see [`crate::id`]). The same id again is the same request.
    pub id: u64,
    pub at: i64,
    pub model: Arc<str>,
    pub tokens: Tokens,
    /// What the tool itself says it cost, in dollars. Used where rustymeter knows no price for the model.
    pub cost: Option<f64>,
    /// The folder, where the file tells it for each request.
    pub folder: Option<Arc<str>>,
}

/// One file's records.
#[derive(Default)]
pub struct Log {
    pub records: Vec<Record>,
    pub folder: Option<String>,
    /// Entries with token counts that could not be read.
    pub unread: usize,
}

/// Every request once, from all the files together. Of two copies the one that saw more is right.
pub fn settle<'a>(logs: impl IntoIterator<Item = (Tool, &'a Log)>, mut project: impl FnMut(&str) -> Arc<Project>) -> Vec<Event> {
    let mut events: Vec<Event> = Vec::new();
    let mut place: HashMap<(Tool, u64), usize> = HashMap::new();
    for (tool, log) in logs {
        for r in &log.records {
            let folder = r.folder.as_deref().or(log.folder.as_deref()).unwrap_or_default();
            let event = Event { at: r.at, tool, project: project(folder), model: r.model.clone(), speed: Speed::Standard, us_only: false, tokens: r.tokens, own_cost: r.cost };
            match place.get(&(tool, r.id)) {
                Some(&i) if events[i].tokens.total() >= r.tokens.total() => {}
                Some(&i) => events[i] = event,
                None => {
                    place.insert((tool, r.id), events.len());
                    events.push(event);
                }
            }
        }
    }
    events
}

/// A cost that says something. A plan's requests are logged as 0, which is not a price.
pub fn told(cost: Option<f64>) -> Option<f64> {
    cost.filter(|c| c.is_finite() && *c > 0.0)
}
