//! Cline's sessions, in two shapes:
//! - `~/.cline/data/sessions/<id>/<id>.messages.json`, with the folder in `<id>.json` beside it;
//! - `tasks/<id>/ui_messages.json` in the editor's storage, where each request is a text that holds JSON again.
//!
//! Cline can work through Claude Code. Those requests are in Claude Code's own logs too, so they are left out here.

use std::path::Path;

use serde::Deserialize;

use crate::whole::{Log, Record, told};
use crate::{Names, Tokens, id};

#[derive(Deserialize)]
struct Session {
    #[serde(default)]
    messages: Vec<Message>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Message {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    ts: i64,
    #[serde(default)]
    model_info: Option<Model>,
    #[serde(default)]
    metrics: Option<Metrics>,
    /// In the older shape: what kind of line it is, and the request's counts as JSON in a text.
    #[serde(default)]
    say: Option<String>,
    #[serde(default)]
    text: Option<String>,
}

#[derive(Deserialize)]
struct Model {
    #[serde(default, alias = "modelId")]
    id: Option<String>,
    #[serde(default, alias = "providerId")]
    provider: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Metrics {
    /// With the cache's tokens in it.
    input_tokens: u64,
    output_tokens: u64,
    cache_read_tokens: u64,
    cache_write_tokens: u64,
    cost: Option<f64>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Request {
    /// Without the cache's tokens.
    tokens_in: u64,
    tokens_out: u64,
    cache_reads: u64,
    cache_writes: u64,
    cost: Option<f64>,
}

/// `<id>.messages.json` of the newer shape, `ui_messages.json` of the older one.
pub fn is_log(file: &str) -> bool {
    file == "ui_messages.json" || file.ends_with(".messages.json")
}

pub fn read(path: &Path, text: &[u8], names: &mut Names) -> Log {
    let mut log = if path.file_name().is_some_and(|n| n == "ui_messages.json") { task(path, text, names) } else { session(text, names) };
    log.folder = folder(path);
    log
}

fn session(text: &[u8], names: &mut Names) -> Log {
    let Ok(session) = serde_json::from_slice::<Session>(text) else { return Log { unread: 1, ..Default::default() } };
    let mut log = Log::default();
    for m in session.messages {
        let (Some(name), Some(n), model) = (m.id, m.metrics, m.model_info.as_ref()) else { continue };
        if model.and_then(|m| m.provider.as_deref()) == Some("claude-code") {
            continue;
        }
        let tokens = Tokens {
            input: n.input_tokens.saturating_sub(n.cache_read_tokens).saturating_sub(n.cache_write_tokens),
            output: n.output_tokens,
            read: n.cache_read_tokens,
            write_5m: n.cache_write_tokens,
            ..Default::default()
        };
        let model = names.get(model.and_then(|m| m.id.as_deref()).unwrap_or("unknown"));
        log.records.push(Record { id: id(&name), at: m.ts, model, tokens, cost: told(n.cost), folder: None });
    }
    log
}

fn task(path: &Path, text: &[u8], names: &mut Names) -> Log {
    let Ok(messages) = serde_json::from_slice::<Vec<Message>>(text) else { return Log { unread: 1, ..Default::default() } };
    let name = path.parent().and_then(|p| p.file_name()).unwrap_or_default().to_string_lossy();
    let mut log = Log::default();
    let mut used: Option<Vec<Used>> = None;
    for m in messages.into_iter().filter(|m| m.say.as_deref() == Some("api_req_started")) {
        // (a request that was just sent has no counts yet)
        let Some(r) = m.text.as_deref().and_then(|t| serde_json::from_str::<Request>(t).ok()) else { continue };
        let tokens = Tokens { input: r.tokens_in, output: r.tokens_out, read: r.cache_reads, write_5m: r.cache_writes, ..Default::default() };
        if tokens.total() == 0 {
            continue;
        }
        let (model, provider) = match m.model_info {
            Some(Model { id: Some(model), provider }) => (Some(model), provider),
            // Older versions note beside it which model was used from when on.
            _ => {
                let used = used.get_or_insert_with(|| path.parent().map(used_models).unwrap_or_default());
                let then = used.iter().rev().find(|u| u.ts <= m.ts).or(used.first());
                (then.map(|u| u.model_id.clone()), then.and_then(|u| u.model_provider_id.clone()))
            }
        };
        if provider.as_deref() == Some("claude-code") {
            continue;
        }
        let model = names.get(model.as_deref().unwrap_or("unknown"));
        log.records.push(Record { id: id(&format!("{name}/{}", m.ts)), at: m.ts, model, tokens, cost: told(r.cost), folder: None });
    }
    log
}

#[derive(Deserialize)]
struct Used {
    #[serde(default)]
    ts: i64,
    model_id: String,
    #[serde(default)]
    model_provider_id: Option<String>,
}

fn used_models(task: &Path) -> Vec<Used> {
    #[derive(Deserialize)]
    struct Notes {
        #[serde(default)]
        model_usage: Vec<Used>,
    }
    let notes = std::fs::read(task.join("task_metadata.json")).ok().and_then(|t| serde_json::from_slice::<Notes>(&t).ok());
    notes.map(|n| n.model_usage).unwrap_or_default()
}

/// From the session's own notes, or from the list of tasks.
fn folder(path: &Path) -> Option<String> {
    #[derive(Deserialize)]
    struct About {
        #[serde(default)]
        cwd: Option<String>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Item {
        id: String,
        #[serde(default)]
        cwd_on_task_initialization: Option<String>,
    }
    let name = path.file_name()?.to_string_lossy();
    if let Some(session) = name.strip_suffix(".messages.json") {
        let about = std::fs::read(path.with_file_name(format!("{session}.json"))).ok()?;
        return serde_json::from_slice::<About>(&about).ok()?.cwd;
    }
    let task = path.parent()?;
    let list = std::fs::read(task.parent()?.parent()?.join("state").join("taskHistory.json")).ok()?;
    let id = task.file_name()?.to_string_lossy();
    serde_json::from_slice::<Vec<Item>>(&list).ok()?.into_iter().find(|i| i.id == id)?.cwd_on_task_initialization
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    // (as Cline CLI 3.0.77 wrote it, without the texts)
    #[test]
    fn a_sessions_messages_tell_tokens_with_the_cache_in_them() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sessions/7_m0/7_m0.messages.json");
        put(&file.with_file_name("7_m0.json"), r#"{"version":1,"session_id":"7_m0","model":"gpt-5.5","cwd":"/work/shop-api"}"#);
        let text = r#"{"version":1,"messages":[{"id":"u","role":"user","ts":1},
            {"id":"m","role":"assistant","ts":1798649045020,"modelInfo":{"id":"gpt-5.5","provider":"openai-compatible"},"metrics":{"inputTokens":10004,"outputTokens":430,"cacheReadTokens":4000,"cacheWriteTokens":0}},
            {"id":"n","role":"assistant","ts":1798649045021,"modelInfo":{"id":"claude-opus-5-6","provider":"claude-code"},"metrics":{"inputTokens":5,"outputTokens":5}}]}"#;
        let log = read(&file, text.as_bytes(), &mut Names::default());
        assert_eq!((log.records.len(), log.folder.as_deref()), (1, Some("/work/shop-api")), "Claude Code logs its own");
        assert_eq!(log.records[0].tokens, Tokens { input: 6004, output: 430, read: 4000, ..Default::default() });
    }

    #[test]
    fn a_tasks_requests_are_json_in_a_text_with_the_model_noted_beside_them() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("tasks/171/ui_messages.json");
        put(&dir.path().join("state/taskHistory.json"), r#"[{"id":"9"},{"id":"171","cwdOnTaskInitialization":"C:\\work\\api"}]"#);
        put(&file.with_file_name("task_metadata.json"), r#"{"files_in_context":[],"model_usage":[{"ts":10,"model_id":"a","model_provider_id":"x","mode":"act"},{"ts":50,"model_id":"b"}]}"#);
        let request = |ts: i64, text: &str, more: &str| format!(r#"{{"ts":{ts},"type":"say","say":"api_req_started","text":{}{more}}}"#, serde_json::json!(text));
        let counts = r#"{"request":"...","tokensIn":100,"tokensOut":20,"cacheWrites":5,"cacheReads":7,"cost":0.25}"#;
        let all = [request(12, counts, ""), request(60, counts, ""), request(70, counts, r#","modelInfo":{"providerId":"y","modelId":"c","mode":"act"}"#), request(80, r#"{"request":"..."}"#, "")];
        let log = read(&file, format!("[{}]", all.join(",")).as_bytes(), &mut Names::default());
        assert_eq!(log.records.iter().map(|r| &*r.model).collect::<Vec<_>>(), ["a", "b", "c"]);
        assert_eq!((log.records[0].tokens.total(), log.records[0].cost, log.folder.as_deref()), (132, Some(0.25), Some("C:\\work\\api")));
    }
}
