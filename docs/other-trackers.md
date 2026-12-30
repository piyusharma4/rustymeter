# How other trackers get their numbers

Read in December 2026, from their documentation and, for the two Rust libraries, their source. It is why rustymeter counts what it counts.

## Four ways

| Way | What it gives | What it costs |
|---|---|---|
| **1. The logs on the PC** | Tokens of each request, by project and model | Every tool has its own format, and formats change |
| **2. Asking the tool itself** (`claude /usage`, `codex app-server`) | The plan's real limits | The tool must be installed and signed in |
| **3. The tool's stored sign-in token**, sent to the maker's server | Limits, sometimes without a running tool | The token is as good as a password, the addresses are not documented, and Anthropic does not allow it |
| **4. The browser's cookies** | What only a website shows, like Cursor's usage | The same, and it reads the browser's own secrets |

rustymeter takes the first two.

## Who does what

| Tracker | Language, licence | Logs | Limits |
|---|---|---|---|
| [ccusage](https://github.com/ccusage/ccusage) | npm program, MIT | about 20 tools | none, only an estimate of the five-hour block |
| [tokscale](https://github.com/junhoyeo/tokscale) | Rust core, npm, MIT (one badge also says AGPL) | about 68, some through a web sync | not on its page |
| [CodexBar](https://github.com/steipete/CodexBar) | macOS and Linux, MIT | a few | about 90 services: tokens, cookies, API keys |
| [OpenUsage](https://github.com/janekbaraniewski/openusage) | Go, MIT | several | API keys and local files |
| [VibeCodingTracker](https://github.com/Mai0313/VibeCodingTracker) (`vct-core`) | Rust library, MIT | 10 | the tools' stored tokens |
| [llm-tokei](https://github.com/agentic-rs/llm-tokei) | Rust library, MIT | about 8 | none |
| [Brimsy](https://github.com/LucasDelcloo/Brimsy) | rustyfiles add-on, MIT | tokens | asks Claude Code |

## Which tools are worth it

Use at work among professional developers, [JetBrains, May to July 2026](https://blog.jetbrains.com/research/2026/08/ai-coding-agent-adoption-2026/):

| Tool | Share | Here |
|---|---|---|
| Claude Code | 39 % | cost and limits |
| GitHub Copilot | 21 % | cost, for the CLI. In VS Code it keeps no counts unless you turn on its telemetry file |
| Codex | 16 % | cost and limits |
| Cursor | 12 % | no: there are no token counts on the PC, only way 3 or 4 |
| OpenCode | 7 % | cost |
| Google Antigravity | 6 %, 15 % in India | not yet: its counts are in a transcript and the model's name in a binary note beside it |

Gemini CLI, Cline and Kilo came along because their files are easy to read well.

## Why no library

Both Rust libraries work. `vct-core` brings a network client, archives, a self-updater and code that uses stored tokens into a program whose
promise is that it opens no connection. `llm-tokei` is a command line program first. The readers here are about 100 lines each, and each has a
test with the format it was written for. What they learned about the formats is worth more than the code, and they are thanked for it.

## Next

- **Antigravity**, once there is a real log to test with. `agy usage --json` is a clean way to its limits (way 2).
- **Copilot's quota.** Its own SDK has `account.getQuota`, which is way 2 as well.
