# How close the numbers are to ccusage

[ccusage](https://github.com/ccusage/ccusage) is the best known counter for these logs, so rustymeter is checked against it.

## Result

Six sets of made-up logs of 30 days each, with ccusage 20.1.7 and its built-in prices, on 30 December 2026:

| | Tokens | Cost |
|---|---|---|
| Claude Code | the same in all six | $4 to $9 more in rustymeter, of $111 to $185 |
| Codex | the same in all six | the same in all six |

**The whole difference is Claude Opus 5.6 in fast mode.** Anthropic's price page lists it at $8 and $40 per million, twice the normal
price. ccusage 20.1.7 counts it at the normal price. With the fast price turned off for that model here, all six costs agree to four
decimals.

The made-up logs have what makes counting hard: answers over several lines, resumed sessions, side questions, forked Codex sessions,
counts logged twice, both kinds of cache write, long prompts and fast mode.

## Do it yourself

```
python3 tools/make_logs.py /tmp/logs --seed 1
cargo build --release
tools/compare.sh /tmp/logs
```

For your own logs, compare the last days (`--mode calculate`, because old logs can hold a cost of their own):

```
rustymeter-cli --days 7
npx ccusage claude daily --mode calculate
npx ccusage codex daily
```

## Where they can differ on real logs

- ccusage counts Codex's requests that compact a long conversation, and compressed Codex logs. rustymeter does not yet.
- ccusage guesses a price from a similar model name in some cases. rustymeter shows "no price".
- For fast mode with GPT-5.6 and older, and for flex and ultrafast, rustymeter shows "no price".
- US-only processing costs 1.1 times at Anthropic. rustymeter counts that when the log says so.
- ccusage reads the logs of many more tools. Compare `ccusage claude` and `ccusage codex`, not the sum of everything.
