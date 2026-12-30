# rustymeter

What today's AI coding cost, in a small capsule beside the clock of the [rustyfiles](https://github.com/gelenmedya/rustyfiles) Dock.
Click it for the cost by project, model and day.

![The capsule beside the Dock's clock, and the panel above it](assets/screenshot.png)

<sub>Made-up numbers, beside a stand-in for the Dock (`examples/fake_dock.rs`).</sub>

- Reads the logs of **Claude Code** and **Codex** on your own PC, and counts each request once.
- Shows today, 7 days or 30 days, by project, model or day.
- Follows rustyfiles' theme, accent, font and text size as you change them.
- Makes room for the capsules of other add-ons.

**The cost is an estimate at the makers' API prices.** On a subscription it is not your bill. A model without a known price shows its
tokens and no cost, and a sum that leaves tokens out has a + behind it.

## Status

Version 0.1.0 is not released yet. It was built and tried on Linux, with the Windows program running in Wine beside a stand-in for the
Dock. **It has not run on a real Windows PC or beside the real Dock yet.**

## Privacy

- **No network.** The program opens no connection, not even to look for prices or updates. It does not load Windows' network
  libraries at all.
- **Logs hold your prompts and code. rustymeter does not keep them.** It takes only times, ids, model names, token counts and the
  project's folder from a line. The rest is skipped while the line is read.
- **It writes one thing:** the value `rustymeter` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, only while you have
  *Start with Windows* on.

## Use

Turn the Dock on in rustyfiles, then start `rustymeter.exe`. The panel opens, and the capsule stands beside the clock.

- **Click** the capsule to open or close the panel. Esc and a click elsewhere close it too.
- **In the panel:** Left and Right change the period, Tab changes the list, Up, Down and the wheel scroll.
- **Right click** for Refresh, Start with Windows (off until you turn it on) and Quit.

`rustymeter.exe --uninstall` ends the running copy and removes the startup value. `--quit` only ends it.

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

To try the capsule without rustyfiles, see [examples/fake_dock.rs](examples/fake_dock.rs). For made-up logs, `tools/make_logs.py`.

## Thanks

[DockPlay](https://github.com/maximemchlt/dockplay) (MIT) showed how an add-on finds its place beside the Dock's clock, and parts of
its code do that here. [ccusage](https://github.com/ccusage/ccusage) (MIT) documents the logs well and is what the numbers are checked
against; none of its code is used.

Written with an AI coding tool. MIT licence, see [LICENSE](LICENSE) and [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
