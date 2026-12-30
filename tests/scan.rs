//! Whole folders of made-up logs, read the way the program reads them.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::{Duration, SystemTime};

use rustymeter::scan::{Roots, Scanner};
use rustymeter::{Speed, Tool};

fn answer(message: &str, output: u64) -> String {
    format!(
        "{{\"type\":\"assistant\",\"timestamp\":\"2026-12-30T10:00:00.000Z\",\"sessionId\":\"s\",\"requestId\":\"r-{message}\",\"cwd\":\"/home/me/shop\",\"message\":{{\"id\":\"{message}\",\"model\":\"claude-opus-5-6\",\"usage\":{{\"input_tokens\":1,\"output_tokens\":{output}}}}}}}\n"
    )
}

fn put(root: &Path, file: &str, text: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn append(root: &Path, file: &str, text: &str) {
    OpenOptions::new().append(true).open(root.join(file)).unwrap().write_all(text.as_bytes()).unwrap();
}

fn scanner(root: &Path) -> Scanner {
    Scanner::new(Roots { claude: vec![root.join("claude"), root.join("none")], codex: vec![root.join("codex")], others: vec![(Tool::Gemini, root.join("gemini/tmp")), (Tool::Copilot, root.join("copilot/session-state")), (Tool::Cline, root.join("cline/sessions"))] }, 30)
}

fn output(s: &Scanner) -> u64 {
    s.events().iter().map(|e| e.tokens.output).sum()
}

#[test]
fn files_in_folders_of_folders_are_found_and_belong_to_the_project_above() {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "claude/projects/-home-me-shop/a.jsonl", &answer("x", 0).replace("/home/me/shop", "/home/me/shop/src"));
    put(dir.path(), "claude/projects/-home-me-shop/s.jsonl", &answer("a", 1));
    put(dir.path(), "claude/projects/-home-me-shop/s/subagents/agent-1.jsonl", &answer("b", 2));
    put(dir.path(), "claude/projects/-home-me-shop/notes.txt", &answer("c", 4));
    let mut s = scanner(dir.path());
    assert!(s.refresh());
    let e = s.events();
    assert_eq!((s.files(), e.len()), (3, 3));
    assert!(e.iter().all(|e| e.project.name() == "shop" && e.tool == Tool::Claude));
}

#[test]
fn only_the_new_part_of_a_file_is_read_and_a_half_written_line_waits() {
    let dir = tempfile::tempdir().unwrap();
    let file = "claude/projects/p/s.jsonl";
    put(dir.path(), file, &answer("a", 1));
    let mut s = scanner(dir.path());
    s.refresh();
    assert!(!s.refresh(), "nothing changed");

    let next = answer("b", 2);
    let (half, rest) = next.split_at(60);
    append(dir.path(), file, half);
    s.refresh();
    assert_eq!((output(&s), s.unread()), (1, 0));
    append(dir.path(), file, rest);
    append(dir.path(), file, answer("c", 4).trim_end());
    s.refresh();
    assert_eq!(output(&s), 7, "a whole last line counts without its line break");
    append(dir.path(), file, &format!("\n{}", answer("d", 8)));
    s.refresh();
    assert_eq!((output(&s), s.unread()), (15, 0));
}

#[test]
fn a_file_that_was_written_anew_is_read_from_its_start() {
    let dir = tempfile::tempdir().unwrap();
    let file = "claude/projects/p/s.jsonl";
    put(dir.path(), file, &(answer("a", 1) + &answer("b", 2)));
    let mut s = scanner(dir.path());
    s.refresh();
    put(dir.path(), file, &answer("c", 4));
    s.refresh();
    assert_eq!(output(&s), 4, "shorter");
    put(dir.path(), file, &(answer("d", 8) + &answer("e", 16)));
    s.refresh();
    assert_eq!(output(&s), 24, "longer, with another start");
    fs::remove_file(dir.path().join(file)).unwrap();
    assert!(s.refresh());
    assert_eq!(output(&s), 0, "deleted");
}

#[test]
fn old_files_are_left_alone_unless_a_newer_fork_needs_them() {
    let dir = tempfile::tempdir().unwrap();
    let count = |input: u64| format!("{{\"timestamp\":\"2026-12-30T10:00:00.000Z\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\",\"info\":{{\"last_token_usage\":{{\"input_tokens\":{input},\"output_tokens\":{input}}}}}}}}}\n");
    let meta = |id: &str, more: &str| format!("{{\"timestamp\":\"2026-12-30T10:00:00.000Z\",\"type\":\"session_meta\",\"payload\":{{\"id\":\"{id}\",\"cwd\":\"C:\\\\work\\\\api\"{more}}}}}\n");
    let old = |file: &str| {
        let f = OpenOptions::new().write(true).open(dir.path().join(file)).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(90 * 86_400)).unwrap();
    };
    put(dir.path(), "claude/projects/p/s.jsonl", &answer("a", 1000));
    old("claude/projects/p/s.jsonl");
    put(dir.path(), "codex/sessions/2026/09/01/rollout-x-parent.jsonl", &(meta("parent", "") + &count(3) + &count(5)));
    old("codex/sessions/2026/09/01/rollout-x-parent.jsonl");
    put(dir.path(), "codex/sessions/2026/12/30/rollout-y-child.jsonl", &(meta("child", ",\"forked_from_id\":\"parent\"") + &count(3) + &count(5) + &count(7)));
    put(dir.path(), "codex/config.toml", "service_tier = \"fast\"\n");
    let mut s = scanner(dir.path());
    s.refresh();
    let e = s.events();
    assert_eq!(s.files(), 2);
    let child: Vec<_> = e.iter().filter(|e| e.tokens.output == 7).collect();
    assert_eq!((child.len(), child[0].project.name(), child[0].speed), (1, "api".into(), Speed::Fast));
    assert_eq!(output(&s), 3 + 5 + 7, "the parent's two once, and the child's own");
    assert!(!s.refresh());
}

#[test]
fn the_other_tools_are_read_again_when_their_files_change() {
    let dir = tempfile::tempdir().unwrap();
    let message = |id: u32, output: u32| format!("{{\"id\":\"{id}\",\"timestamp\":\"2026-12-30T10:00:00.000Z\",\"type\":\"gemini\",\"tokens\":{{\"input\":0,\"output\":{output}}},\"model\":\"gemini-3.1-pro-preview\"}}\n");
    let chat = "gemini/tmp/shop/chats/session-1.jsonl";
    put(dir.path(), chat, &message(1, 1));
    put(dir.path(), "gemini/tmp/shop/logs.json", "[{\"tokens\":1}]");
    put(dir.path(), "gemini/tmp/shop/.project_root", "C:\\work\\shop\n");
    put(dir.path(), "copilot/session-state/a/events.jsonl", "{\"type\":\"session.shutdown\",\"timestamp\":\"2026-12-30T10:00:00.000Z\",\"data\":{\"modelMetrics\":{\"gpt-5.5\":{\"usage\":{\"inputTokens\":0,\"outputTokens\":2}}}}}\n");
    put(dir.path(), "cline/sessions/b/b.messages.json", "{\"messages\":[{\"id\":\"m\",\"ts\":1798649045020,\"metrics\":{\"inputTokens\":0,\"outputTokens\":4}}]}");
    let mut s = scanner(dir.path());
    s.refresh();
    assert_eq!((output(&s), s.files(), s.unread()), (7, 3, 0));
    let e = s.events();
    let gemini = e.iter().find(|e| e.tool == Tool::Gemini).unwrap();
    assert_eq!(gemini.project.path(), "C:\\work\\shop");
    // the same message grew, and another came
    put(dir.path(), chat, &(message(1, 1) + &message(1, 8) + &message(2, 16)));
    assert!(s.refresh() && !s.refresh());
    assert_eq!(output(&s), 24 + 6);
}
