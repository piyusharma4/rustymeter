//! Claude Code's logs: `~/.claude/projects/<project>/**/*.jsonl`, one JSON object per line.
//!
//! The same request is often in the logs several times, and adding the lines up would show far too much:
//! - each part of an answer (thinking, text, a tool call) is a line of its own, all with the request's full token counts;
//! - a resumed or forked session copies the older lines into its new file;
//! - a side question's file repeats the conversation it was asked in.
//!
//! So lines become [`Record`]s, and [`settle`] keeps one per request.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use serde::Deserialize;

use crate::{Event, Names, Project, Speed, Tokens, Tool, id, millis};

// ---- One line, only the fields that are needed. Serde skips the rest, prompts and code included. ----

#[derive(Deserialize)]
struct Line<'a> {
    #[serde(borrow, default)]
    timestamp: Option<Cow<'a, str>>,
    #[serde(borrow, default, rename = "sessionId")]
    session: Option<Cow<'a, str>>,
    #[serde(borrow, default, rename = "requestId")]
    request: Option<Cow<'a, str>>,
    #[serde(default, rename = "isSidechain")]
    sidechain: Option<bool>,
    #[serde(borrow, default)]
    cwd: Option<Cow<'a, str>>,
    #[serde(borrow, default)]
    message: Option<Message<'a>>,
    #[serde(borrow, default, rename = "forkedFrom")]
    forked_from: Option<Fork<'a>>,
    /// Older versions logged a sub-agent's answers inside the parent's file, wrapped in a progress line.
    #[serde(borrow, default)]
    data: Option<Progress<'a>>,
}

#[derive(Deserialize)]
struct Fork<'a> {
    #[serde(borrow, default, rename = "sessionId")]
    session: Option<Cow<'a, str>>,
}

#[derive(Deserialize)]
struct Progress<'a> {
    #[serde(borrow, default)]
    message: Option<Wrapped<'a>>,
}

#[derive(Deserialize)]
struct Wrapped<'a> {
    #[serde(borrow, default)]
    timestamp: Option<Cow<'a, str>>,
    #[serde(borrow, default, rename = "requestId")]
    request: Option<Cow<'a, str>>,
    #[serde(borrow, default)]
    message: Option<Message<'a>>,
}

#[derive(Deserialize)]
struct Message<'a> {
    #[serde(borrow, default)]
    id: Option<Cow<'a, str>>,
    #[serde(borrow, default)]
    model: Option<Cow<'a, str>>,
    #[serde(borrow, default)]
    usage: Option<Usage<'a>>,
}

#[derive(Deserialize)]
struct Usage<'a> {
    #[serde(default)]
    input_tokens: Option<u64>,
    #[serde(default)]
    output_tokens: Option<u64>,
    #[serde(default)]
    cache_creation_input_tokens: Option<u64>,
    #[serde(default)]
    cache_read_input_tokens: Option<u64>,
    #[serde(default)]
    cache_creation: Option<Split>,
    #[serde(borrow, default)]
    speed: Option<Cow<'a, str>>,
    #[serde(borrow, default)]
    inference_geo: Option<Cow<'a, str>>,
    #[serde(borrow, default)]
    iterations: Option<Vec<Iteration<'a>>>,
}

/// How long the cache writes are kept.
#[derive(Clone, Copy, Deserialize)]
struct Split {
    #[serde(default)]
    ephemeral_5m_input_tokens: u64,
    #[serde(default)]
    ephemeral_1h_input_tokens: u64,
}

/// A request can be several calls. An `advisor_message` is a second model's, which the request's own counts leave out.
#[derive(Deserialize)]
struct Iteration<'a> {
    #[serde(borrow, default, rename = "type")]
    kind: Option<Cow<'a, str>>,
    #[serde(borrow, default)]
    model: Option<Cow<'a, str>>,
    #[serde(default)]
    input_tokens: Option<u64>,
    #[serde(default)]
    output_tokens: Option<u64>,
    #[serde(default)]
    cache_creation_input_tokens: Option<u64>,
    #[serde(default)]
    cache_read_input_tokens: Option<u64>,
    #[serde(default)]
    cache_creation: Option<Split>,
}

fn tokens(input: Option<u64>, output: Option<u64>, written: Option<u64>, read: Option<u64>, split: Option<Split>) -> Tokens {
    // The total says how much was written. The split only says how much of it is kept for an hour.
    let hour = split.map_or(0, |s| s.ephemeral_1h_input_tokens);
    let written = written.unwrap_or_else(|| split.map_or(0, |s| s.ephemeral_5m_input_tokens.saturating_add(hour)));
    let write_1h = hour.min(written);
    Tokens { input: input.unwrap_or(0), output: output.unwrap_or(0), write_5m: written - write_1h, write_1h, read: read.unwrap_or(0) }
}

impl Usage<'_> {
    fn tokens(&self) -> Tokens {
        // With several calls the top split is the first call's only: add up what each one says.
        let calls = self.iterations.iter().flatten().filter(|i| i.kind.as_deref() == Some("message")).map(|i| i.cache_creation);
        let sum = calls.reduce(|a, b| {
            let (a, b) = (a?, b?);
            Some(Split {
                ephemeral_5m_input_tokens: a.ephemeral_5m_input_tokens.saturating_add(b.ephemeral_5m_input_tokens),
                ephemeral_1h_input_tokens: a.ephemeral_1h_input_tokens.saturating_add(b.ephemeral_1h_input_tokens),
            })
        });
        let split = sum.flatten().or(self.cache_creation);
        tokens(self.input_tokens, self.output_tokens, self.cache_creation_input_tokens, self.cache_read_input_tokens, split)
    }
}

/// What one line says about one request. Ids are kept as numbers (see [`crate::id`]).
#[derive(Clone, Debug)]
pub struct Record {
    pub at: i64,
    message: Option<u64>,
    request: Option<u64>,
    session: u64,
    sidechain: bool,
    model: Arc<str>,
    speed: Speed,
    us_only: bool,
    tokens: Tokens,
    advisors: Vec<(Arc<str>, Tokens)>,
}

impl Record {
    /// Two copies of one request: the one that saw more of the answer is right (an early line has only its first tokens).
    fn merge(&mut self, other: &Record) {
        let sidechain = self.sidechain && other.sidechain;
        if other.tokens.total() > self.tokens.total() {
            *self = other.clone();
        }
        self.sidechain = sidechain;
    }

    /// The same prompt was sent, as far as the counts can tell.
    fn same_prompt(&self, other: &Record) -> bool {
        let sent = |t: &Tokens| (t.input, t.read, t.write_5m + t.write_1h);
        sent(&self.tokens) == sent(&other.tokens)
    }
}

/// One log file's records.
#[derive(Default)]
pub struct Log {
    pub records: Vec<Record>,
    /// Where the tool ran, from the first line that says so.
    pub cwd: Option<String>,
    /// Lines with token counts that could not be read.
    pub unread: usize,
}

impl Log {
    pub fn line(&mut self, line: &[u8], names: &mut Names) {
        // Most lines are prompts, tool results and file contents. They are passed over without being parsed.
        if memchr::memmem::find(line, b"\"usage\"").is_none() {
            return;
        }
        let Ok(line) = serde_json::from_slice::<Line>(line) else {
            self.unread += 1;
            return;
        };
        if self.cwd.is_none()
            && let Some(cwd) = &line.cwd
        {
            self.cwd = Some(cwd.to_string());
        }
        let session = line.session.as_deref().unwrap_or_default();
        // A fork's copies name the session they come from, where they are counted already.
        if line.forked_from.as_ref().and_then(|f| f.session.as_deref()).is_some_and(|from| from != session) {
            return;
        }
        let wrapped = line.data.and_then(|d| d.message);
        let (message, request, timestamp) = match (line.message, wrapped) {
            (Some(m), _) => (m, line.request, line.timestamp),
            (None, Some(w)) => match w.message {
                Some(m) => (m, w.request, w.timestamp.or(line.timestamp)),
                None => return,
            },
            (None, None) => return,
        };
        let Some(usage) = message.usage else { return };
        let tokens = usage.tokens();
        // Errors and interruptions are logged as an answer of zero tokens.
        if tokens == Tokens::default() {
            return;
        }
        let Some(at) = timestamp.as_deref().and_then(millis) else {
            self.unread += 1;
            return;
        };
        let advisors = usage.iterations.iter().flatten().filter(|i| i.kind.as_deref() == Some("advisor_message")).map(|i| {
            let t = self::tokens(i.input_tokens, i.output_tokens, i.cache_creation_input_tokens, i.cache_read_input_tokens, i.cache_creation);
            (names.get(i.model.as_deref().unwrap_or("unknown")), t)
        });
        let advisors = advisors.collect();
        let record = Record {
            at,
            message: message.id.as_deref().map(id),
            request: request.as_deref().filter(|r| !r.is_empty()).map(id),
            session: id(session),
            sidechain: line.sidechain.unwrap_or(false),
            model: names.get(message.model.as_deref().unwrap_or("unknown")),
            speed: match usage.speed.as_deref() {
                None | Some("standard") => Speed::Standard,
                Some("fast") => Speed::Fast,
                Some(_) => Speed::Other,
            },
            us_only: usage.inference_geo.as_deref() == Some("us"),
            tokens,
            advisors,
        };
        // An answer's lines follow each other: they become one here, which keeps the list short.
        if let Some(last) = self.records.last_mut()
            && record.message.is_some()
            && record.request.is_some()
            && (last.message, last.request) == (record.message, record.request)
        {
            last.merge(&record);
            return;
        }
        self.records.push(record);
    }
}

#[derive(PartialEq, Eq, Hash)]
enum Key {
    /// Claude Code's own ids name a request in whatever file it is.
    Request(u64, u64),
    /// Without a request id (some gateways) the same message id in the same session with the same prompt is one request.
    Prompt { message: u64, session: u64, input: u64, read: u64, written: u64 },
    /// Nothing to compare by.
    Alone(usize),
}

/// Every request once, from all the files together.
pub fn settle<'a>(logs: impl IntoIterator<Item = (&'a Log, Arc<Project>)>) -> Vec<Event> {
    let mut found: Vec<(Record, Arc<Project>)> = Vec::new();
    let mut place: HashMap<Key, usize> = HashMap::new();
    for (log, project) in logs {
        for r in &log.records {
            let key = match (r.message, r.request) {
                (Some(m), Some(q)) => Key::Request(m, q),
                (Some(message), None) => {
                    Key::Prompt { message, session: r.session, input: r.tokens.input, read: r.tokens.read, written: r.tokens.write_5m + r.tokens.write_1h }
                }
                (None, _) => Key::Alone(found.len()),
            };
            match place.get(&key) {
                Some(&i) => found[i].0.merge(r),
                None => {
                    place.insert(key, found.len());
                    found.push((r.clone(), project.clone()));
                }
            }
        }
    }
    let keep = without_replays(&found);
    let mut events = Vec::with_capacity(found.len());
    for ((r, project), _) in found.into_iter().zip(keep).filter(|(_, keep)| *keep) {
        let event = |model, tokens| Event { at: r.at, tool: Tool::Claude, project: project.clone(), model, speed: r.speed, us_only: r.us_only, tokens, own_cost: None };
        events.extend(r.advisors.iter().map(|(model, t)| Event { speed: Speed::Standard, ..event(model.clone(), *t) }));
        events.push(event(r.model.clone(), r.tokens));
    }
    events
}

/// A side question's file repeats the answers of its conversation: the same message id under a new request id. Those are not new
/// requests. `false` for each record that is such a repeat.
fn without_replays(found: &[(Record, Arc<Project>)]) -> Vec<bool> {
    let mut keep = vec![true; found.len()];
    let mut by_message: HashMap<u64, Vec<usize>> = HashMap::new();
    for (i, (r, _)) in found.iter().enumerate() {
        if let Some(m) = r.message {
            by_message.entry(m).or_default().push(i);
        }
    }
    for same in by_message.into_values().filter(|s| s.len() > 1) {
        let record = |i: usize| &found[i].0;
        let (parents, mut sides): (Vec<_>, Vec<_>) = same.into_iter().partition(|&i| !record(i).sidechain);
        // Some gateways give every answer the same message id. Then only an equal prompt makes two of them one.
        let first = parents.iter().find_map(|&i| record(i).request);
        let reused = parents.iter().any(|&i| record(i).request.is_some() && record(i).request != first)
            || parents.iter().any(|&i| record(i).request.is_none() && !record(i).same_prompt(record(parents[0])));
        let repeats = |a: usize, b: usize| !reused || record(a).same_prompt(record(b));

        // The same answer once with a request id and once without.
        for &i in parents.iter().filter(|&&i| record(i).request.is_none()) {
            keep[i] = !parents.iter().any(|&p| record(p).request.is_some() && record(p).session == record(i).session && record(p).same_prompt(record(i)));
        }
        // Side copies go when the conversation itself is here; of copies alone the fullest one stays.
        sides.sort_by_key(|&i| std::cmp::Reverse(record(i).tokens.total()));
        for (n, &i) in sides.iter().enumerate() {
            let shown = parents.iter().any(|&p| repeats(i, p))
                || sides[..n].iter().any(|&s| keep[s] && record(s).session == record(i).session && repeats(i, s));
            keep[i] = !shown;
        }
    }
    keep
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up line with everything around the counts that a real one has, prompt text included.
    fn line(message: &str, request: Option<&str>, usage: &str, extra: &str) -> String {
        let request = request.map_or(String::new(), |r| format!(r#""requestId":"{r}","#));
        format!(
            r#"{{"parentUuid":null,"isSidechain":false,"type":"assistant","timestamp":"2026-12-30T10:00:00.000Z","sessionId":"s1",{request}"cwd":"C:\\Users\\me\\code\\shop","message":{{"id":"{message}","type":"message","role":"assistant","model":"claude-opus-5-6","content":[{{"type":"text","text":"SECRET \"usage\""}}],"usage":{{{usage}}}}}{extra}}}"#
        )
    }

    fn log(lines: &[String]) -> Log {
        let (mut log, mut names) = (Log::default(), Names::default());
        for l in lines {
            log.line(l.as_bytes(), &mut names);
        }
        log
    }

    fn count(logs: &[Log]) -> Vec<Event> {
        let p = Arc::new(Project::new("p"));
        settle(logs.iter().map(|l| (l, p.clone())))
    }

    const USED: &str = r#""input_tokens":10,"output_tokens":20,"cache_read_input_tokens":300,"cache_creation_input_tokens":40"#;

    #[test]
    fn a_line_gives_its_counts_and_folder_and_keeps_no_text() {
        let l = log(&[line("m1", Some("r1"), USED, "")]);
        assert_eq!(l.records[0].tokens, Tokens { input: 10, output: 20, write_5m: 40, write_1h: 0, read: 300 });
        assert_eq!(l.cwd.as_deref(), Some(r"C:\Users\me\code\shop"));
        assert!(!format!("{:?}", l.records).contains("SECRET"));
    }

    #[test]
    fn the_lines_of_one_answer_are_one_request_and_the_fullest_one_counts() {
        let early = USED.replace(r#""output_tokens":20"#, r#""output_tokens":1"#);
        let e = count(&[log(&[line("m1", Some("r1"), &early, ""), line("m1", Some("r1"), USED, ""), line("m1", Some("r1"), USED, "")])]);
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].tokens.output, 20);
    }

    #[test]
    fn a_resumed_session_does_not_count_its_copied_lines_again() {
        let first = line("m1", Some("r1"), USED, "");
        let copy = first.replace(r#""sessionId":"s1""#, r#""sessionId":"s2""#);
        assert_eq!(count(&[log(&[first]), log(&[copy, line("m2", Some("r2"), USED, "")])]).len(), 2);
    }

    #[test]
    fn a_forks_copies_are_left_to_the_session_they_come_from() {
        let copy = line("m9", Some("r9"), USED, r#","forkedFrom":{"sessionId":"older"}"#);
        let own = line("m8", Some("r8"), USED, r#","forkedFrom":{"sessionId":"s1"}"#);
        assert_eq!(count(&[log(&[copy, own])]).len(), 1);
    }

    #[test]
    fn a_side_question_does_not_count_the_conversation_again() {
        let side = |m: &str, r: &str| line(m, Some(r), USED, "").replace(r#""isSidechain":false"#, r#""isSidechain":true"#);
        let e = count(&[log(&[line("m1", Some("r1"), USED, "")]), log(&[side("m1", "r7"), side("m2", "r8")])]);
        assert_eq!(e.len(), 2, "the conversation's answer and the side question's own");
        let e = count(&[log(&[side("m3", "r1")]), log(&[side("m3", "r2")])]);
        assert_eq!(e.len(), 1, "two copies whose conversation is gone");
    }

    #[test]
    fn without_a_request_id_the_same_prompt_is_the_same_request() {
        let other = USED.replace("300", "999");
        let e = count(&[log(&[line("gw", None, USED, ""), line("gw", None, USED, ""), line("gw", None, &other, "")])]);
        assert_eq!(e.len(), 2, "a gateway that reuses one id for every answer");
        let e = count(&[log(&[line("m1", Some("r1"), USED, ""), line("m1", None, USED, "")])]);
        assert_eq!(e.len(), 1, "one answer, logged with and without its request id");
    }

    #[test]
    fn cache_writes_for_an_hour_are_told_apart_and_never_exceed_the_total() {
        let t = |usage: &str| log(&[line("m1", Some("r1"), usage, "")]).records.first().map(|r| r.tokens);
        let split = |total: &str| format!(r#""input_tokens":1,"output_tokens":1{total},"cache_creation":{{"ephemeral_5m_input_tokens":30,"ephemeral_1h_input_tokens":70}}"#);
        let hour = |t: Option<Tokens>| t.map(|t| (t.write_5m, t.write_1h));
        assert_eq!(hour(t(&split(r#","cache_creation_input_tokens":100"#))), Some((30, 70)));
        assert_eq!(hour(t(&split(r#","cache_creation_input_tokens":50"#))), Some((0, 50)));
        assert_eq!(hour(t(&split(""))), Some((30, 70)));
    }

    #[test]
    fn an_advisors_tokens_go_to_the_advisors_model() {
        let usage = r#""input_tokens":4,"output_tokens":50,"cache_creation_input_tokens":1250,"cache_creation":{"ephemeral_1h_input_tokens":1000,"ephemeral_5m_input_tokens":0},"iterations":[{"type":"message","cache_creation":{"ephemeral_1h_input_tokens":1000}},{"type":"advisor_message","model":"claude-fable-5-2","input_tokens":2000,"output_tokens":300},{"type":"message","cache_creation":{"ephemeral_5m_input_tokens":250}}]"#;
        let e = count(&[log(&[line("m1", Some("r1"), usage, ""), line("m1", Some("r1"), usage, "")])]);
        assert_eq!(e.len(), 2);
        assert_eq!((&*e[0].model, e[0].tokens.input, e[0].tokens.output), ("claude-fable-5-2", 2000, 300));
        assert_eq!((e[1].tokens.write_5m, e[1].tokens.write_1h), (250, 1000));
    }

    #[test]
    fn a_sub_agents_answer_inside_a_progress_line_counts() {
        let l = r#"{"type":"progress","sessionId":"s1","timestamp":"2026-12-30T10:00:01.000Z","data":{"type":"agent_progress","message":{"type":"assistant","timestamp":"2026-12-30T10:00:00.000Z","requestId":"r5","message":{"id":"m5","model":"claude-haiku-4-5","usage":{"input_tokens":33,"output_tokens":44}}}}}"#;
        let e = count(&[log(&[l.into()])]);
        assert_eq!((e.len(), e[0].tokens.output), (1, 44));
    }

    #[test]
    fn errors_other_lines_and_broken_ones_add_nothing() {
        let l = log(&[
            line("m1", None, r#""input_tokens":0,"output_tokens":0"#, ""),
            r#"{"type":"user","message":{"role":"user","content":"what is \"usage\"?"}}"#.into(),
            r#"{"type":"user","toolUseResult":{"usage":{"input_tokens":5000}},"message":{"role":"user","content":[]}}"#.into(),
            r#"{"type":"assistant","message":{"usage":{"input_tokens":"#.into(),
        ]);
        assert!(l.records.is_empty());
        assert_eq!(l.unread, 1, "the cut-off line is reported");
    }
}
