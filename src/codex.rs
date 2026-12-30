//! Codex's logs: `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl` (and `archived_sessions`), one JSON object per line.
//!
//! Three things differ from Claude Code. The model is named on a line of its own and holds for what follows. Each count comes with a
//! running total, and the same count can be logged twice, which shows in a total that did not move. And a forked session starts with
//! a copy of its parent's lines, counts included.
//!
//! Left out for now: compressed logs (`.jsonl.zst`) and the requests Codex makes to compact a long conversation.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde::Deserialize;

use crate::limits::{Limits, Logged};
use crate::{Event, Names, Project, Speed, Tokens, Tool, millis};

#[derive(Deserialize)]
struct Line<'a> {
    #[serde(borrow, default)]
    timestamp: Option<Cow<'a, str>>,
    #[serde(borrow, default, rename = "type")]
    kind: Option<Cow<'a, str>>,
    #[serde(borrow, default)]
    payload: Option<Payload<'a>>,
}

#[derive(Deserialize)]
struct Payload<'a> {
    #[serde(borrow, default, rename = "type")]
    kind: Option<Cow<'a, str>>,
    // session_meta
    #[serde(borrow, default)]
    id: Option<Cow<'a, str>>,
    #[serde(borrow, default)]
    forked_from_id: Option<Cow<'a, str>>,
    /// Text for a session a person started, an object for a sub-agent's.
    #[serde(default)]
    source: Option<serde_json::Value>,
    // session_meta and turn_context
    #[serde(borrow, default)]
    cwd: Option<Cow<'a, str>>,
    // turn_context
    #[serde(borrow, default)]
    model: Option<Cow<'a, str>>,
    // token_count
    #[serde(default)]
    info: Option<Info>,
    /// How much of the plan is used. A shape this version does not know must not cost the token count beside it.
    #[serde(default)]
    rate_limits: Option<serde_json::Value>,
    // thread_settings_applied
    #[serde(borrow, default)]
    thread_settings: Option<Settings<'a>>,
}

#[derive(Deserialize)]
struct Settings<'a> {
    #[serde(borrow, default)]
    service_tier: Option<Cow<'a, str>>,
}

#[derive(Deserialize)]
struct Info {
    #[serde(default)]
    total_token_usage: Option<Count>,
    #[serde(default)]
    last_token_usage: Option<Count>,
}

/// `input_tokens` holds the cached ones too, and `output_tokens` the reasoning.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Hash)]
struct Count {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    cached_input_tokens: u64,
    #[serde(default)]
    cache_write_input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
}

impl Count {
    fn since(self, before: Count) -> Count {
        Count {
            input_tokens: self.input_tokens.saturating_sub(before.input_tokens),
            cached_input_tokens: self.cached_input_tokens.saturating_sub(before.cached_input_tokens),
            cache_write_input_tokens: self.cache_write_input_tokens.saturating_sub(before.cache_write_input_tokens),
            output_tokens: self.output_tokens.saturating_sub(before.output_tokens),
        }
    }

    fn tokens(self) -> Tokens {
        let read = self.cached_input_tokens.min(self.input_tokens);
        let write_5m = self.cache_write_input_tokens.min(self.input_tokens - read);
        Tokens { input: self.input_tokens - read - write_5m, output: self.output_tokens, write_5m, write_1h: 0, read }
    }
}

#[derive(Clone, Debug)]
pub struct Record {
    pub at: i64,
    model: Arc<str>,
    /// `None` when the log does not say: then the home's config.toml decides.
    speed: Option<Speed>,
    count: Count,
}

/// One session's file. Reading goes on where it stopped, so what holds for the next line is kept here.
#[derive(Default)]
pub struct Log {
    pub records: Vec<Record>,
    pub cwd: Option<String>,
    pub unread: usize,
    pub id: Option<String>,
    /// The session this one was forked from.
    pub parent: Option<String>,
    model: Option<Arc<str>>,
    speed: Option<Speed>,
    total: Option<Count>,
    /// The last word on the plan's limits.
    pub limits: Option<Limits>,
}

pub(crate) fn speed(tier: &str) -> Speed {
    match tier {
        "default" | "standard" => Speed::Standard,
        "priority" | "fast" => Speed::Fast,
        _ => Speed::Other,
    }
}

/// `service_tier = "..."` in the main part of config.toml.
pub(crate) fn configured_speed(config: &str) -> Speed {
    let main = config.lines().map(str::trim).take_while(|l| !l.starts_with('['));
    let tier = main.filter_map(|l| l.strip_prefix("service_tier")?.trim_start().strip_prefix('=')).next();
    tier.map_or(Speed::Standard, |t| speed(t.split('#').next().unwrap_or_default().trim().trim_matches(['"', '\''])))
}

impl Log {
    pub fn line(&mut self, line: &[u8], names: &mut Names) {
        let wanted = [&b"\"token_count\""[..], b"\"turn_context\"", b"\"session_meta\"", b"\"thread_settings_applied\""];
        // (a line's kind is near its start; what follows can be a whole file)
        let start = &line[..line.len().min(400)];
        if !wanted.iter().any(|w| memchr::memmem::find(start, w).is_some()) {
            return;
        }
        let Ok(line) = serde_json::from_slice::<Line>(line) else {
            self.unread += 1;
            return;
        };
        let Some(p) = line.payload else { return };
        match (line.kind.as_deref(), p.kind.as_deref()) {
            // Only the first one is this session's: a fork copies its parent's too.
            (Some("session_meta"), _) if self.id.is_none() => {
                self.id = p.id.map(|i| i.into_owned());
                let spawned = p.source.as_ref().and_then(|s| s["subagent"]["thread_spawn"]["parent_thread_id"].as_str());
                self.parent = p.forked_from_id.as_deref().or(spawned).map(str::to_string);
                self.cwd = p.cwd.map(|c| c.into_owned());
            }
            (Some("turn_context"), _) => {
                if let Some(m) = &p.model {
                    self.model = Some(names.get(m));
                }
                if self.cwd.is_none() {
                    self.cwd = p.cwd.map(|c| c.into_owned());
                }
            }
            (Some("event_msg"), Some("thread_settings_applied")) => {
                if let Some(tier) = p.thread_settings.and_then(|s| s.service_tier) {
                    self.speed = Some(speed(&tier));
                }
            }
            (Some("event_msg"), Some("token_count")) => {
                let at = line.timestamp.as_deref().and_then(millis);
                if let Some(said) = p.rate_limits.filter(|r| !r.is_null())
                    && let Some(limits) = at.and_then(|at| serde_json::from_value::<Logged>(said).ok()?.limits(at / 1000))
                {
                    self.limits = Some(limits);
                }
                let Some(info) = p.info else { return };
                let before = self.total;
                if info.total_token_usage.is_some() {
                    self.total = info.total_token_usage;
                }
                let count = match (info.last_token_usage, info.total_token_usage) {
                    // the total did not move: the same count again
                    (_, Some(total)) if before == Some(total) => return,
                    (Some(last), _) => last,
                    (None, Some(total)) => total.since(before.unwrap_or_default()),
                    (None, None) => return,
                };
                if count.tokens() == Tokens::default() {
                    return;
                }
                let Some(at) = at else {
                    self.unread += 1;
                    return;
                };
                let model = self.model.clone().unwrap_or_else(|| names.get("unknown"));
                self.records.push(Record { at, model, speed: self.speed, count });
            }
            _ => {}
        }
    }
}

/// How many of a fork's first counts are its parent's: the longest start of `child` that is somewhere in `parent` in one piece.
/// (Not always at its start, because a parent that was compacted hands on only its later lines.)
fn copied(child: &[Record], parent: &[Record]) -> usize {
    let same = |from: usize| child.iter().zip(&parent[from..]).take_while(|(c, p)| c.count == p.count).count();
    (0..parent.len()).map(same).max().unwrap_or(0)
}

/// Every request once, from all the files together. `configured` is the speed of a request whose log names none.
pub fn settle<'a>(logs: impl IntoIterator<Item = (&'a Log, Arc<Project>, Speed)>) -> Vec<Event> {
    let logs: Vec<_> = logs.into_iter().collect();
    let by_id: HashMap<&str, &Log> = logs.iter().filter_map(|(l, ..)| Some((l.id.as_deref()?, *l))).collect();
    let mut seen = HashSet::new();
    let mut events = Vec::new();
    for (log, project, configured) in &logs {
        let parent = log.parent.as_deref().filter(|p| log.id.as_deref() != Some(*p)).and_then(|p| by_id.get(p));
        let skip = parent.map_or(0, |p| copied(&log.records, &p.records));
        // The same session can lie in two folders (archived, or a second home). Two equal requests within one file are two requests.
        let mut within: HashMap<(i64, &str, Count), usize> = HashMap::new();
        for r in &log.records[skip..] {
            let nth = within.entry((r.at, &r.model, r.count)).and_modify(|n| *n += 1).or_insert(0);
            if !seen.insert((r.at, r.model.clone(), r.count, *nth)) {
                continue;
            }
            events.push(Event {
                at: r.at,
                tool: Tool::Codex,
                project: project.clone(),
                model: r.model.clone(),
                speed: r.speed.unwrap_or(*configured),
                us_only: false,
                tokens: r.count.tokens(),
                own_cost: None,
            });
        }
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(input: u64, cached: u64, output: u64) -> String {
        format!(r#"{{"input_tokens":{input},"cached_input_tokens":{cached},"output_tokens":{output},"reasoning_output_tokens":1,"total_tokens":{}}}"#, input + output)
    }
    fn meta(id: &str, extra: &str) -> String {
        format!(r#"{{"timestamp":"2026-12-30T10:00:00.000Z","type":"session_meta","payload":{{"id":"{id}","cwd":"/home/me/api"{extra}}}}}"#)
    }
    fn turn(model: &str) -> String {
        format!(r#"{{"timestamp":"2026-12-30T10:00:01.000Z","type":"turn_context","payload":{{"cwd":"/home/me/api","model":"{model}"}}}}"#)
    }
    fn count_line(second: u32, last: Option<&str>, total: &str) -> String {
        let last = last.map_or(String::new(), |l| format!(r#""last_token_usage":{l},"#));
        format!(r#"{{"timestamp":"2026-12-30T10:01:{second:02}.000Z","type":"event_msg","payload":{{"type":"token_count","info":{{{last}"total_token_usage":{total}}}}}}}"#)
    }
    fn log(lines: &[String]) -> Log {
        let (mut log, mut names) = (Log::default(), Names::default());
        lines.iter().for_each(|l| log.line(l.as_bytes(), &mut names));
        log
    }
    fn count(logs: &[Log]) -> Vec<Event> {
        let p = Arc::new(Project::new("p"));
        settle(logs.iter().map(|l| (l, p.clone(), Speed::Standard)))
    }

    #[test]
    fn cached_tokens_are_part_of_the_input_and_are_taken_out_of_it() {
        let l = log(&[meta("a", ""), turn("gpt-6.2-sol"), count_line(1, Some(&usage(1000, 600, 50)), &usage(1000, 600, 50))]);
        let e = count(&[l]);
        assert_eq!(e[0].tokens, Tokens { input: 400, output: 50, read: 600, ..Default::default() });
        assert_eq!(&*e[0].model, "gpt-6.2-sol");
    }

    #[test]
    fn a_count_logged_twice_is_one_and_a_total_alone_is_enough() {
        let one = count_line(1, Some(&usage(1000, 600, 50)), &usage(1000, 600, 50));
        let l = log(&[meta("a", ""), turn("m"), one.clone(), one, count_line(9, None, &usage(1500, 900, 70))]);
        let e = count(&[l]);
        assert_eq!(e.len(), 2);
        assert_eq!(e[1].tokens, Tokens { input: 200, output: 20, read: 300, ..Default::default() });
    }

    #[test]
    fn the_plans_limits_are_kept_also_from_a_line_without_a_count() {
        let said = |limits: &str| format!(r#"{{"timestamp":"2026-12-30T10:02:00.000Z","type":"event_msg","payload":{{"type":"token_count","info":null,"rate_limits":{limits}}}}}"#);
        let good = said(r#"{"primary":{"used_percent":40,"window_minutes":300,"resets_at":1798900000}}"#);
        let l = log(&[meta("a", ""), good, said("null"), said(r#"{"primary":"new shape"}"#)]);
        assert_eq!((l.limits.unwrap().list[0].used, l.unread, l.records.len()), (40.0, 0, 0));
    }

    #[test]
    fn a_fork_counts_only_what_came_after_the_copy() {
        let lines = |from: u32| vec![turn("m"), count_line(from, Some(&usage(100, 0, 10)), &usage(100, 0, 10)), count_line(from + 1, Some(&usage(200, 0, 20)), &usage(300, 0, 30))];
        let parent = log(&[vec![meta("a", "")], lines(1), vec![count_line(3, Some(&usage(400, 0, 40)), &usage(700, 0, 70))]].concat());
        // the copy carries new times
        let own = count_line(33, Some(&usage(5, 0, 5)), &usage(305, 0, 35));
        let fork = log(&[vec![meta("b", r#","forked_from_id":"a""#), meta("a", "")], lines(30), vec![own]].concat());
        assert_eq!(fork.id.as_deref(), Some("b"));
        let agent = log(&[meta("c", r#","source":{"subagent":{"thread_spawn":{"parent_thread_id":"a"}}}"#), turn("m"), count_line(50, Some(&usage(7, 0, 7)), &usage(7, 0, 7))]);
        let e = count(&[fork, parent, agent]);
        assert_eq!(e.iter().map(|e| e.tokens.output).sum::<u64>(), 5 + 70 + 7);
    }

    #[test]
    fn an_archived_copy_of_a_session_is_not_counted_again() {
        let one = || log(&[meta("a", ""), turn("m"), count_line(1, Some(&usage(9, 0, 9)), &usage(9, 0, 9)), count_line(1, Some(&usage(9, 0, 9)), &usage(18, 0, 18))]);
        assert_eq!(count(&[one(), one()]).len(), 2);
    }

    #[test]
    fn the_speed_comes_from_the_log_or_else_from_the_config() {
        let set = r#"{"timestamp":"2026-12-30T10:00:02.000Z","type":"event_msg","payload":{"type":"thread_settings_applied","thread_settings":{"service_tier":"priority"}}}"#;
        let l = log(&[meta("a", ""), turn("m"), set.into(), count_line(1, None, &usage(9, 0, 9))]);
        assert_eq!(count(&[l])[0].speed, Speed::Fast);
        assert_eq!(configured_speed("model = \"x\"\nservice_tier = \"fast\" # quick\n[profiles.a]\nservice_tier = \"flex\""), Speed::Fast);
        assert_eq!(configured_speed("[profiles.a]\nservice_tier = \"fast\""), Speed::Standard);
    }
}
