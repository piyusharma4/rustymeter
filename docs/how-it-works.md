# How rustymeter works

In plain words, for anyone who wants to change it or explain it.

## The way of one number

1. You ask Claude Code something. It writes a line of JSON into `~/.claude/projects/<project>/<session>.jsonl` with the model's name
   and how many tokens went in and out.
2. [`scan.rs`](../src/scan.rs) looks at the folders every 15 seconds. A file that grew is read from where the last reading stopped.
3. [`claude.rs`](../src/claude.rs) takes the counts out of the line. [`codex.rs`](../src/codex.rs) does the same for Codex.
   The other tools have smaller files, which are read whole when they change: [`copilot.rs`](../src/copilot.rs), [`gemini.rs`](../src/gemini.rs),
   [`cline.rs`](../src/cline.rs) and [`opencode.rs`](../src/opencode.rs), which reads a database.
4. The same file throws out repeats, so each request counts once.
5. [`price.rs`](../src/price.rs) turns tokens into dollars with the table in `prices.json`.
6. [`report.rs`](../src/report.rs) adds up by day, project, model and tool.
7. The capsule shows today's sum.

## What a request costs

There are five kinds of token, and each has its own price:

| Kind | What it is | Price for Claude Opus 5.6, per million |
|---|---|---|
| Input | New text the model reads | $4 |
| Cache write, 5 minutes | Text it reads and keeps for the next request | $5 |
| Cache write, 1 hour | The same, kept longer | $8 |
| Cache read | Text it kept from before | $0.20 |
| Output | What it writes | $20 |

A coding tool sends the whole conversation again with each request. Nearly all of that is a cache read, at a twentieth of the input
price here. So a count of tokens alone says little about cost: 40 million tokens can cost less than 5 million.

Three things change a price: fast mode, a very long prompt with some models, and US-only processing at Anthropic (1.1 times).

## The same words, another meaning

Each tool names its counts alike and means something else. Taking them at their word gives a wrong sum:

| Tool | Is the cache part of "input"? | Is thinking part of "output"? |
|---|---|---|
| Claude Code | no | yes |
| Codex | yes | yes |
| Copilot CLI | yes | yes |
| Gemini CLI | yes | no, it is a count of its own and paid as output |
| OpenCode, Kilo | no | no, the same |
| Cline, sessions | yes | yes, as far as it logs it |
| Cline, older tasks | no | yes |

So each reader turns them into the same five kinds, which are apart from each other. To be sure of the meaning, OpenCode, Gemini CLI and Cline
were run against a small stand-in for a model server that answers with known counts, and the logs they wrote are what the tests are made of.

## Why repeats are the hard part

Adding up all lines gives a number that is far too high:

- **One answer is several lines.** Thinking, text and each tool call get a line, all with the counts of the whole request. The first
  ones can have fewer output tokens, because the answer was not finished. So the line with the most tokens is kept.
- **Resumed sessions copy old lines** into the new file.
- **Side questions copy the conversation** they were asked in, under a new request id.
- **Codex forks copy their parent's counts**, sometimes with new times.

Claude Code gives each request a message id and a request id. Two lines with the same pair are the same request, whatever file they are
in. For the other cases, read the comments in `claude::without_replays` and `codex::copied`.

## The windows

- **Three threads.** One owns the windows. One reads the logs, one talks to Claude Code and Codex, and both send a message when something
  changed. A slow disk or a slow answer never freezes the capsule.
- **Finding the Dock.** rustyfiles does not say where its Dock is. [`dock.rs`](../src/app/dock.rs) goes through all windows and picks
  those of `rustyfiles.exe` that are low, rounded and at the edge of the screen. The one furthest right has the clock. Windows then
  tells the program when they move, show or hide.
- **Fitting in.** [`capsule.rs`](../src/app/capsule.rs) says how wide each of its four sizes is, and `Dock::place` tries them from the largest
  on: first by the clock, then by Start. A bare sign comes last, because a number by Start is worth more. If nothing fits, the program
  shows an icon in the tray. The capsule always lies below the Dock's own icons, so when they grow under the pointer they pass over it.
- **Drawing.** [`canvas.rs`](../src/app/canvas.rs) draws into a bitmap in memory with Direct2D and gives it to Windows with its
  transparency (a "layered window"). It draws only when something changed.
- **The panel.** Each page in [`panel/`](../src/app/panel/mod.rs) draws itself and notes each part that can be pressed while it draws it. A click only
  looks up what was noted, so the picture and the clicks cannot disagree.
- **The look.** rustyfiles writes `look.json` for add-ons. [`look.rs`](../src/app/look.rs) checks its time once a second and reads it
  again after a change.
- **One copy.** A second start finds the first one's window and tells it to open the panel. A start from another folder is an update:
  the old copy is asked to close first.

## The plan's limits

How much of a plan is used is known only to Anthropic and OpenAI. The straight way would be to take the tool's stored token and ask their
servers. Anthropic forbids that to other programs, and a token is as good as a password. So [`accounts.rs`](../src/app/accounts.rs) asks the
tools, which are allowed to know:

- When the tool is missing, the page installs it with `winget`, Windows' own package manager, in a window you see. The makers offer a shorter way, a
  script piped into PowerShell. A program that does that looks like malware to a virus scanner, and rightly so.
- Claude Code has a command `/usage`. Run without a window, it asks Anthropic and notes the answer in `.claude.json`. rustymeter reads the
  note, and nothing else of that file.
- Codex has an "app server" for other programs: they write a line of JSON to it and get a line back. OpenAI documents it, and
  `account/rateLimits/read` is one of its questions. Codex also writes its limits into its logs beside the token counts.

A program that hangs is stopped after 30 seconds, together with everything it started (a Windows "job object" does that).

## Choices, and why

- **An unknown model has no cost.** A guess from a model with a similar name looks right and can be five times off.
- **Another maker's model has the tool's own cost.** OpenCode and Cline log one. It is used only where `prices.json` has no price.
- **SQLite is built in.** OpenCode and Kilo keep their messages in a database. It adds 2 MB to the program, and reading the file any other way
  would be guesswork.
- **Prices are built in.** Fetching them would need the network, and "opens no connection itself" is a promise that is easy to check in
  the source.
- **Live limits are off at first.** The tools go online for them, so that is your decision.
- **A shortcut opens a path or an https address and nothing else.** Other kinds of address can start programs with arguments.
- **A layered window instead of HyperGlass.** It has no graphics device that can get lost, and it can be tried in Wine. HyperGlass
  is the next step for the look.
- **Ids are kept as numbers.** They are only compared. A 64-bit hash is enough: with a million requests, the chance that any two get
  the same number is about 1 in 37 million.

## A bug worth telling

The first version never ended after Quit. The windows were gone, but the process ran on at full speed. The app was stored in a
thread-local variable, which Rust drops at the end of the thread, when Windows is already taking the process down. Releasing Direct2D
at that moment hung. The fix is to drop the app right after the message loop (`run` in [`mod.rs`](../src/app/mod.rs)).
