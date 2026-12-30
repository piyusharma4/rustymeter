//! Gemini CLI's chats: `~/.gemini/tmp/<project>/chats/session-*.jsonl`, and one `.json` object for a chat in older versions.
//!
//! A message can be in a file several times: written again when it grew, and once more in a `$set` that replaces the whole list.
//! They have the same id. A rewound message was still paid for, so it stays.

use std::path::Path;

use serde::Deserialize;

use crate::whole::{Log, Record};
use crate::{Names, Tokens, id, millis};

#[derive(Deserialize)]
struct Line {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    timestamp: Option<String>,
    #[serde(default, rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    tokens: Option<Count>,
    /// The whole chat in one object.
    #[serde(default)]
    messages: Option<Vec<Line>>,
    #[serde(default, rename = "$set")]
    set: Option<Box<Line>>,
}

#[derive(Deserialize)]
struct Count {
    #[serde(default)]
    input: u64,
    #[serde(default)]
    output: u64,
    /// Part of `input`.
    #[serde(default)]
    cached: u64,
    /// Thinking, which is paid as output and is not part of `output`.
    #[serde(default)]
    thoughts: u64,
    /// What tools gave back to the model.
    #[serde(default)]
    tool: u64,
}

pub fn read(text: &[u8], names: &mut Names) -> Log {
    let mut log = Log::default();
    match serde_json::from_slice::<Line>(text) {
        Ok(chat) => take(chat, &mut log, names),
        Err(_) => {
            for line in text.split(|b| *b == b'\n').filter(|l| memchr::memmem::find(l, b"\"tokens\"").is_some()) {
                match serde_json::from_slice::<Line>(line) {
                    Ok(line) => take(line, &mut log, names),
                    Err(_) => log.unread += 1,
                }
            }
        }
    }
    log
}

fn take(line: Line, log: &mut Log, names: &mut Names) {
    if let Some(set) = line.set {
        take(*set, log, names);
    }
    for message in line.messages.into_iter().flatten() {
        take(message, log, names);
    }
    let (Some(name), Some(count)) = (line.id, line.tokens) else { return };
    let Some(at) = line.timestamp.as_deref().and_then(millis).filter(|_| line.kind.as_deref() == Some("gemini")) else { return };
    let read = count.cached.min(count.input);
    let tokens = Tokens { input: count.input - read + count.tool, output: count.output.saturating_add(count.thoughts), read, ..Default::default() };
    log.records.push(Record { id: id(&name), at, model: names.get(line.model.as_deref().unwrap_or("unknown")), tokens, cost: None, folder: None });
}

/// The project's folder, which Gemini CLI notes beside `chats`. Older versions named the folder with a number nobody can read back.
pub fn folder(chat: &Path) -> Option<String> {
    let project = chat.ancestors().find(|p| p.file_name().is_some_and(|n| n == "chats"))?.parent()?;
    let noted = std::fs::read_to_string(project.join(".project_root")).ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    noted.or_else(|| project.file_name().map(|n| n.to_string_lossy().chars().take(12).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    // (as Gemini CLI 0.74.1 wrote it, without the texts)
    const MESSAGE: &str = r#"{"id":"1a65","timestamp":"2026-12-30T16:42:47.205Z","type":"gemini","content":"","thoughts":[],"tokens":{"input":10001,"output":500,"cached":4000,"thoughts":70,"tool":0,"total":10571},"model":"gemini-3.1-pro-preview-customtools"}"#;

    #[test]
    fn thinking_is_output_and_cached_tokens_are_part_of_the_input() {
        let text = format!("{}\n{MESSAGE}\n", r#"{"sessionId":"451e","projectHash":"640b","startTime":"2026-12-30T16:42:47.136Z","kind":"main"}"#);
        let log = read(text.as_bytes(), &mut Names::default());
        assert_eq!(log.records.len(), 1);
        assert_eq!(log.records[0].tokens, Tokens { input: 6001, output: 570, read: 4000, ..Default::default() });
    }

    #[test]
    fn a_message_again_in_a_list_or_an_older_file_has_the_same_id() {
        let mut names = Names::default();
        let again = read(format!("{MESSAGE}\n{{\"$set\":{{\"messages\":[{MESSAGE}]}}}}\n").as_bytes(), &mut names);
        assert_eq!((again.records.len(), again.records[0].id), (2, again.records[1].id));
        let old = read(format!(r#"{{"sessionId":"1","messages":[{MESSAGE},{{"id":"u","type":"user","timestamp":"2026-12-30T16:42:47.205Z"}}]}}"#).as_bytes(), &mut names);
        assert_eq!(old.records, again.records[..1]);
    }
}
