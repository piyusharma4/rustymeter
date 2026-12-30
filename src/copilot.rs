//! GitHub Copilot CLI's sessions: `~/.copilot/session-state/<session>/events.jsonl`.
//!
//! Copilot writes its token counts when a session ends (`session.shutdown`), for each model. A session that is still open has no cost
//! here yet. A resumed session's counts go on from the older ones, so of each shutdown only what is new is taken.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::Deserialize;

use crate::whole::{Log, Record};
use crate::{Names, Tokens, id, millis};

#[derive(Deserialize)]
struct Line<D> {
    #[serde(default)]
    timestamp: Option<String>,
    #[serde(default)]
    id: Option<String>,
    data: D,
}

#[derive(Deserialize)]
struct Start {
    #[serde(default)]
    context: Option<Context>,
}

#[derive(Deserialize)]
struct Context {
    #[serde(default)]
    cwd: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Shutdown {
    #[serde(default)]
    model_metrics: BTreeMap<String, Metric>,
}

#[derive(Deserialize)]
struct Metric {
    usage: Usage,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Usage {
    /// With the cache's tokens in it.
    input_tokens: u64,
    /// With the thinking in it.
    output_tokens: u64,
    cache_read_tokens: u64,
    cache_write_tokens: u64,
}

impl Usage {
    fn each(self) -> [u64; 4] {
        [self.input_tokens, self.output_tokens, self.cache_read_tokens, self.cache_write_tokens]
    }

    fn tokens([input, output, read, write_5m]: [u64; 4]) -> Tokens {
        Tokens { input: input.saturating_sub(read).saturating_sub(write_5m), output, read, write_5m, ..Default::default() }
    }
}

pub fn read(text: &[u8], names: &mut Names) -> Log {
    let mut log = Log::default();
    let mut last: BTreeMap<Arc<str>, [u64; 4]> = BTreeMap::new();
    for line in text.split(|b| *b == b'\n') {
        let has = |kind: &[u8]| memchr::memmem::find(line, kind).is_some();
        if log.folder.is_none() && (has(b"\"session.start\"") || has(b"\"session.resume\"")) {
            log.folder = serde_json::from_slice::<Line<Start>>(line).ok().and_then(|l| l.data.context?.cwd).filter(|c| !c.is_empty());
        } else if has(b"\"session.shutdown\"") && has(b"\"modelMetrics\"") {
            let Ok(line) = serde_json::from_slice::<Line<Shutdown>>(line) else {
                log.unread += 1;
                continue;
            };
            let Some(at) = line.timestamp.as_deref().and_then(millis) else { continue };
            for (model, metric) in line.data.model_metrics {
                let (model, now) = (names.get(&model), metric.usage.each());
                let before = last.insert(model.clone(), now).unwrap_or_default();
                // Older versions began at zero again after each resume: then all of it is new.
                let goes_on = now.iter().zip(&before).all(|(n, b)| n >= b);
                let new = if goes_on { std::array::from_fn(|i| now[i] - before[i]) } else { now };
                let tokens = Usage::tokens(new);
                if tokens.total() > 0 {
                    let id = id(&format!("{}/{at}/{model}", line.id.as_deref().unwrap_or_default()));
                    log.records.push(Record { id, at, model, tokens, cost: None, folder: None });
                }
            }
        }
    }
    log
}

#[cfg(test)]
mod tests {
    use super::*;

    fn end(minute: u32, input: u64, output: u64) -> String {
        format!(
            r#"{{"type":"session.shutdown","id":"e{minute}","timestamp":"2026-12-30T10:{minute:02}:00.000Z","data":{{"shutdownType":"routine","modelMetrics":{{"claude-sonnet-4.6":{{"requests":{{"count":2,"cost":1}},"usage":{{"inputTokens":{input},"outputTokens":{output},"cacheReadTokens":600,"cacheWriteTokens":100}}}}}}}}}}"#
        )
    }
    fn total(lines: &[String]) -> Vec<Tokens> {
        read(lines.join("\n").as_bytes(), &mut Names::default()).records.iter().map(|r| r.tokens).collect()
    }

    #[test]
    fn a_sessions_end_tells_its_tokens_and_its_start_the_folder() {
        let start = r#"{"type":"session.start","id":"s","timestamp":"2026-12-30T10:00:00.000Z","data":{"sessionId":"x","context":{"cwd":"C:\\work\\api"}}}"#;
        let log = read(format!("{start}\n{}\n", end(9, 1000, 50)).as_bytes(), &mut Names::default());
        assert_eq!(log.folder.as_deref(), Some("C:\\work\\api"));
        assert_eq!(log.records[0].tokens, Tokens { input: 300, output: 50, read: 600, write_5m: 100, ..Default::default() });
    }

    #[test]
    fn a_resumed_session_counts_only_what_is_new() {
        let sum = |t: Vec<Tokens>| t.iter().map(Tokens::total).sum::<u64>();
        assert_eq!(sum(total(&[end(1, 1000, 50), end(2, 1500, 80), end(3, 1500, 80)])), 1580, "the counts go on");
        assert_eq!(sum(total(&[end(1, 1000, 50), end(2, 700, 20)])), 1050 + 720, "the counts began again");
    }
}
