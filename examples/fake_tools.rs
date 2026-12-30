//! Stand-ins for Claude Code and Codex, to try the accounts page without an account: build it, then copy it as `claude.exe` and
//! `codex.exe` into a folder of the PATH (of a test account, not over the real ones). As `winget.exe` it "installs" itself as the tool.
//!
//! `auth login` and `login` make a file in the home folder that means "signed in"; delete it to be signed out. The numbers are made up.

use std::io::{BufRead, Write};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let all = args.join(" ");
    let codex = std::env::current_exe().is_ok_and(|e| e.to_string_lossy().contains("codex"));
    let home = std::env::home_dir().unwrap_or_default();
    let mark = home.join(if codex { "fake-codex-signed-in" } else { "fake-claude-signed-in" });
    let signed_in = mark.exists();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    match all.as_str() {
        a if a.starts_with("install --id ") => {
            let (package, name) = if a.contains("OpenAI.Codex") { ("OpenAI.Codex", "codex-x86_64-pc-windows-msvc.exe") } else { ("Anthropic.ClaudeCode", "claude.exe") };
            println!("A stand-in for winget: {a}");
            std::thread::sleep(std::time::Duration::from_secs(3));
            if std::env::var_os("FAKE_WINGET_FAILS").is_some() {
                println!("made to fail");
                std::process::exit(1);
            }
            let folder = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(r"Microsoft\WinGet\Packages").join(format!("{package}_stand-in"));
            let done = std::fs::create_dir_all(&folder).and_then(|()| std::fs::copy(std::env::current_exe()?, folder.join(name)));
            std::process::exit(i32::from(done.is_err()));
        }
        "auth login" | "login" => {
            println!("A stand-in: signed in 3 seconds from now.");
            std::thread::sleep(std::time::Duration::from_secs(3));
            let _ = std::fs::write(mark, "");
        }
        "auth status" => {
            println!("{{\"loggedIn\": {signed_in}, \"authMethod\": \"{}\", \"subscriptionType\": \"pro\"}}", if signed_in { "claude.ai" } else { "none" });
            std::process::exit(i32::from(!signed_in));
        }
        "login status" => {
            eprintln!("{}", if signed_in { "Logged in using ChatGPT" } else { "Not logged in" });
            std::process::exit(i32::from(!signed_in));
        }
        a if a.starts_with("-p /usage --safe-mode") => {
            let at = |s: u64| chrono::DateTime::from_timestamp((now + s) as i64, 0).unwrap_or_default().to_rfc3339();
            let notes = format!(
                "{{\"cachedUsageUtilization\":{{\"fetchedAtMs\":{}000,\"utilization\":{{\"five_hour\":{{\"utilization\":34,\"resets_at\":\"{}\"}},\"seven_day\":{{\"utilization\":61,\"resets_at\":\"{}\"}}}}}}}}",
                now, at(7800), at(200_000)
            );
            let _ = std::fs::write(home.join(".claude.json"), notes);
            println!("{{\"type\":\"result\"}}");
        }
        "app-server" => {
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                let answer = if line.contains("\"initialize\"") {
                    "{\"id\":1,\"result\":{\"userAgent\":\"stand-in\"}}".into()
                } else if line.contains("account/rateLimits/read") {
                    format!("{{\"id\":2,\"result\":{{\"rateLimits\":{{\"planType\":\"plus\",\"primary\":{{\"usedPercent\":83,\"windowDurationMins\":300,\"resetsAt\":{}}},\"secondary\":{{\"usedPercent\":22,\"windowDurationMins\":10080,\"resetsAt\":{}}}}}}}}}", now + 4000, now + 400_000)
                } else {
                    continue;
                };
                println!("{{\"method\":\"a/notification\",\"params\":{{}}}}");
                println!("{answer}");
                let _ = std::io::stdout().flush();
            }
        }
        _ => {
            println!("A stand-in for {}, in {}", if codex { "Codex" } else { "Claude Code" }, std::env::current_dir().unwrap_or_default().display());
            let _ = std::io::stdin().read_line(&mut String::new());
        }
    }
}
