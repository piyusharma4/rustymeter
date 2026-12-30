#!/usr/bin/env python3
"""Writes made-up Claude Code and Codex logs, to try rustymeter without real ones and to compare it with ccusage.

    python3 tools/make_logs.py FOLDER [--days 30] [--seed 1]

Then point both programs at them (see docs/compare-with-ccusage.md). Every name, path and number is invented.
"""
import argparse, datetime as dt, json, pathlib, random

p = argparse.ArgumentParser()
p.add_argument("folder", type=pathlib.Path)
p.add_argument("--days", type=int, default=30)
p.add_argument("--seed", type=int, default=1)
a = p.parse_args()
r = random.Random(a.seed)
now = dt.datetime.now(dt.timezone.utc).replace(microsecond=0)
stamp = lambda t: t.strftime("%Y-%m-%dT%H:%M:%S.") + f"{r.randrange(1000):03}Z"
dump = lambda path, lines: (path.parent.mkdir(parents=True, exist_ok=True), path.write_text("".join(json.dumps(l, separators=(",", ":")) + "\n" for l in lines)))
hexid = lambda n: "".join(r.choice("0123456789abcdef") for _ in range(n))
uuid = lambda: "-".join(hexid(n) for n in (8, 4, 4, 4, 12))

CLAUDE = ["claude-opus-5-6"] * 5 + ["claude-sonnet-5-6"] * 4 + ["claude-haiku-5-5"] * 2 + ["claude-fable-5-2", "claude-opus-4-5-20251101", "claude-sonnet-4-6"]
FAST = {"claude-opus-5-6", "claude-fable-5-2"}
PROJECTS = ["C:\\Users\\demo\\code\\shop-api", "C:\\Users\\demo\\code\\portfolio", "D:\\work\\rustymeter", "D:\\work\\data-notes", "C:\\Users\\demo\\code\\recipe-app"]


def claude_session(cwd, start):
    sid, t, lines, read = uuid(), start, [], 0
    for _ in range(r.randint(3, 40)):
        t += dt.timedelta(seconds=r.randint(5, 240))
        if t > now:
            break
        model, written = r.choice(CLAUDE), r.randint(200, 12000)
        hour = r.choice([0, written, written // 2])
        usage = {
            "input_tokens": r.randint(1, 900), "output_tokens": r.randint(30, 5000),
            "cache_creation_input_tokens": written, "cache_read_input_tokens": read,
            "cache_creation": {"ephemeral_5m_input_tokens": written - hour, "ephemeral_1h_input_tokens": hour},
            "service_tier": "standard", "speed": "fast" if model in FAST and r.random() < 0.1 else "standard",
        }
        read += written
        mid, req = "msg_" + hexid(20), "req_" + hexid(20)
        lines.append({"type": "user", "timestamp": stamp(t), "sessionId": sid, "cwd": cwd, "message": {"role": "user", "content": 'made-up prompt about "usage"'}})
        parts = r.randint(1, 4)
        for n in range(parts):  # one line for each part of the answer, the first ones with fewer output tokens
            u = dict(usage, output_tokens=usage["output_tokens"] if n == parts - 1 else min(8, usage["output_tokens"]))
            lines.append({"type": "assistant", "timestamp": stamp(t), "sessionId": sid, "requestId": req, "isSidechain": False, "cwd": cwd, "uuid": uuid(),
                          "message": {"id": mid, "type": "message", "role": "assistant", "model": model, "content": [{"type": "text", "text": "made-up answer"}], "usage": u}})
    return sid, lines


def codex_session(cwd, start, parent=None):
    sid, t = uuid(), start
    meta = {"id": sid, "cwd": cwd, "cli_version": "0.170.0", "source": "cli"}
    lines, total = [], {"input_tokens": 0, "cached_input_tokens": 0, "output_tokens": 0, "reasoning_output_tokens": 0, "total_tokens": 0}
    if parent:
        meta["forked_from_id"], total = parent[0], dict(parent[2])
        lines = [l for l in parent[1]]
    lines = [{"timestamp": stamp(t), "type": "session_meta", "payload": meta}] + lines
    model = r.choice(["gpt-6.2-sol", "gpt-6.3-astra", "gpt-6-luna"])
    lines.append({"timestamp": stamp(t), "type": "turn_context", "payload": {"cwd": cwd, "model": model}})
    for _ in range(r.randint(2, 20)):
        t += dt.timedelta(seconds=r.randint(5, 200))
        if t > now:
            break
        inp = r.randint(4000, 180000)
        last = {"input_tokens": inp, "cached_input_tokens": r.randint(0, inp), "output_tokens": r.randint(20, 4000), "reasoning_output_tokens": 10}
        last["total_tokens"] = last["input_tokens"] + last["output_tokens"]
        total = {k: total[k] + last[k] for k in total}
        line = {"timestamp": stamp(t), "type": "event_msg", "payload": {"type": "token_count", "info": {"last_token_usage": last, "total_token_usage": total}}}
        lines += [line] * r.choice([1, 1, 2])
    return sid, lines, total, t


for day in range(a.days):
    start = now - dt.timedelta(days=day, hours=r.randint(1, 10))
    for _ in range(r.randint(0, 3) if day else 3):
        cwd = r.choice(PROJECTS)
        folder = a.folder / "claude" / "projects" / cwd.replace(":", "-").replace("\\", "-")
        sid, lines = claude_session(cwd, start)
        dump(folder / f"{sid}.jsonl", lines)
        if r.random() < 0.3 and lines:  # resumed: a new file that starts with a copy of the old one
            new, more = claude_session(cwd, start + dt.timedelta(hours=1))
            dump(folder / f"{new}.jsonl", [dict(l, sessionId=new) for l in lines] + more)
        if r.random() < 0.3 and lines:  # a side question that repeats the last answer under a request id of its own
            last = dict(lines[-1], isSidechain=True, requestId="req_" + hexid(20))
            _, own = claude_session(cwd, start + dt.timedelta(minutes=5))
            dump(folder / sid / "subagents" / f"agent-{hexid(8)}.jsonl", [last] + [dict(l, isSidechain=True, sessionId=sid) for l in own])
    if r.random() < 0.5 or not day:
        name = lambda t, s: a.folder / "codex" / "sessions" / t.strftime("%Y/%m/%d") / f"rollout-{t.strftime('%Y-%m-%dT%H-%M-%S')}-{s}.jsonl"
        cwd = r.choice(PROJECTS)
        parent = codex_session(cwd, start)
        dump(name(start, parent[0]), parent[1])
        if r.random() < 0.4:
            later = parent[3] + dt.timedelta(minutes=9)
            fork = codex_session(cwd, later, parent)
            dump(name(later, fork[0]), fork[1])
print(f"made-up logs for {a.days} days are in {a.folder}")
