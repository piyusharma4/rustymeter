# rustymeter

What today's AI coding cost and how much of your Claude and ChatGPT plan is left, in a small capsule in the
[rustyfiles](https://github.com/gelenmedya/rustyfiles) Dock.

![The panel's four pages: usage, accounts, quick access and settings](assets/panel.png)

![The capsule gets smaller as the Dock fills up, and then moves beside Start](assets/dock.png)

<sub>Made-up numbers, beside stand-ins for the Dock, Claude Code and Codex (`examples/`).</sub>

- **Usage.** The cost of Claude Code and Codex today, in 7 or in 30 days, by project, model or day. It reads the logs on your own PC and
  counts each request once.
- **Accounts.** Your real plan limits for five hours and the week, and when they start again. New here? The page signs you in, with the
  tools' own sign-in.
- **Quick access.** Claude Code and Codex, their usage pages, your own shortcuts, and the projects you worked on last: open the folder, or go
  on with the tool in it.
- **Fits a full Dock.** The capsule has four sizes and uses both free strips of the Dock, by the clock and by Start. With no room at all
  it waits as an icon in the tray and tells you what makes room. It covers nothing.
- **Part of the family.** It follows rustyfiles' theme, accent, font, text size and language as you change them, and makes room for the
  capsules of other add-ons. English, German, Spanish, French, Hindi and Turkish.

**The cost is an estimate at the makers' API prices.** On a subscription it is not your bill. A model without a known price shows its
tokens and no cost, and a sum that leaves tokens out has a + behind it.

rustymeter is not made or endorsed by Anthropic or OpenAI.

## Status

Version 0.2.0 is not released yet. It was built and tried on Linux, with the Windows program running in Wine beside stand-ins for the
Dock and the two tools. 0.1.0 ran on one real Windows PC; what was wrong there (no room in the Dock) is what 0.2.0 fixes. **0.2.0 has not
run on a real Windows PC, beside the real Dock or with a real account yet.**

## Signing in

Anthropic does not let other programs offer a Claude sign-in or touch its session tokens
([its rules](https://code.claude.com/docs/en/legal-and-compliance)). So rustymeter has no sign-in of its own and never sees a password, a
code or a token. On your click it starts the tool you have:

| On the page | What it runs | Goes online |
|---|---|---|
| Is somebody signed in? | `claude auth status`, `codex login status` | no |
| **Sign in** | `claude auth login`, `codex login`, in a window of their own, which opens your browser | the tool |
| **Show my limits**, every 5 minutes while the capsule is on the screen | `claude -p /usage`, `codex app-server` (`account/rateLimits/read`) | the tool |

None of them asks a model anything, so they use no tokens. *Show my limits* is off until you turn it on, for each tool on its own, and
the switch turns it off again. Limits that the tools wrote down by themselves are shown without asking anybody. Nothing in the tools'
own settings is changed.

Without Claude Code or Codex on the PC there are no limits to show: the chat apps do not tell them to other programs. Claude chats do count
in the same limits.

## Privacy

- **rustymeter itself opens no connection**, not even for prices or updates, and does not load Windows' network libraries. Only the tools go
  online, when you sign in or turned on *Show my limits*, and web shortcuts open in your browser.
- **Logs hold your prompts and code. rustymeter does not keep them.** It takes only times, ids, model names, token counts, plan limits and
  the project's folder from a line. The rest is skipped while the line is read.
- **Of your account** it reads whether you are signed in, the plan's name and the limits. Claude Code's answer and its `.claude.json` also hold
  your address; that part is not read.
- **The clipboard** is read only when you choose *Copied https link*, and written only by *Copy today's numbers*.
- **It writes two things:** your settings in `%APPDATA%\rustymeter\settings.json`, and the value `rustymeter` under
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` while you have *Start with Windows* on.

## Use

Turn the Dock on in rustyfiles, then start `rustymeter.exe`. The first time it opens on the accounts, later on the usage.

- **Click** the capsule to open or close the panel. Esc and a click elsewhere close it too.
- **Drop** a file, a folder or a program on the capsule to make it a shortcut. Right click a shortcut to move or remove it.
- **Keys in the panel:** Tab and Enter reach everything, Ctrl+Tab changes the page, Left and Right the period, Up and Down scroll.
- **Right click** for Refresh, Copy today's numbers, Settings, Start with Windows (off until you turn it on) and Quit.
- **Settings:** what the capsule shows (cost, plan limit or tokens), its place, what happens when the Dock is full, always small, a daily budget,
  Ctrl+Alt+U to open the panel (off at first), and the language.
- **Colour:** the capsule turns yellow at 80 % of a plan limit or of your daily budget, and red at 95 % of the limit or 100 % of the budget.

`rustymeter.exe --settings` opens the settings, `--quit` ends the running copy, `--uninstall` ends it and removes the startup value. Your
settings stay.

The same numbers as text, on Windows and Linux:

```
rustymeter-cli today
rustymeter-cli month --json
```

### Other folders

`CLAUDE_CONFIG_DIR` and `CODEX_HOME` are followed, with commas between several folders. To count logs inside WSL, name their
folder there (not tried yet).

### Your own prices

Prices are in [prices.json](prices.json), taken from the pages of
[Anthropic](https://platform.claude.com/docs/en/about-claude/pricing) and [OpenAI](https://developers.openai.com/api/docs/pricing), and
built into the program. To add or change a model, put a file with the same layout at `%APPDATA%\rustymeter\prices.json`, with only
the models you want:

```json
{ "models": { "my-model": { "input": 1, "output": 5, "write_5m": 1.25, "write_1h": 2, "read": 0.1 } } }
```

## Limits

- The main monitor, with the Dock at the bottom or the top. The Dock does not tell add-ons where it is, so rustymeter finds its windows
  from outside. A later rustyfiles may need a later rustymeter.
- The capsule and the panel have a solid background, not HyperGlass.
- 30 days at most in the panel, and only what the logs still hold. Claude Code deletes old ones after a while.
- Only Claude Code and Codex. Chats in the Claude and ChatGPT apps and on the web leave no log on the PC, so they have no cost here.
- The translations were made with an AI tool. Corrections are welcome: they are all in [src/lang.rs](src/lang.rs).
- Codex: compressed logs and the requests that compact a long conversation are not counted yet.
- Tools with a price of their own, like web search, are not in the cost.

[How close the numbers are to ccusage](docs/compare-with-ccusage.md) · [How it works, in plain words](docs/how-it-works.md) ·
[Checks on a real Windows PC](docs/test-on-windows.md)

## Build

[Rust](https://rustup.rs) 1.100 or later, on Windows with the Visual Studio C++ Build Tools.

```
cargo test
cargo build --release
```

To try it without rustyfiles or an account, see [examples/fake_dock.rs](examples/fake_dock.rs) and
[examples/fake_tools.rs](examples/fake_tools.rs). For made-up logs, `tools/make_logs.py`.

## Thanks

[DockPlay](https://github.com/maximemchlt/dockplay) (MIT) showed how an add-on finds its place beside the Dock's clock, and parts of
its code do that here. [ccusage](https://github.com/ccusage/ccusage) (MIT) documents the logs well and is what the numbers are checked
against; none of its code is used. [Brimsy](https://github.com/LucasDelcloo/Brimsy) (MIT) showed that Claude Code can be asked for its limits
with its own `/usage`. [Ripple Dock and Ripple Island](https://github.com/DrQwerciaks) gave the idea of a capsule that shrinks to fit, and of
quick access.

Written with an AI coding tool. MIT licence, see [LICENSE](LICENSE) and [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
