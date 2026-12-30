#!/bin/sh
# Compares rustymeter-cli with ccusage (npx ccusage, or $CCUSAGE) on the logs in $1, both by UTC days and at built-in prices.
set -eu
logs=$1; days=${2:-30}
export CLAUDE_CONFIG_DIR="$logs/claude" CODEX_HOME="$logs/codex" LOG_LEVEL=0
ours=${RUSTYMETER:-target/release/rustymeter-cli}; theirs=${CCUSAGE:-npx ccusage}
since=$(date -u -d "$((days - 1)) days ago" +%Y%m%d)
out=$(mktemp -d); trap 'rm -r "$out"' EXIT
"$ours" --days "$days" --utc --json > "$out/ours.json"
CODEX_HOME=/nonexistent "$ours" --days "$days" --utc --json > "$out/ours-claude.json"
$theirs claude daily --mode calculate --offline -z UTC --since "$since" --breakdown --json > "$out/claude.json"
$theirs codex daily --offline --timezone UTC --since "$since" --json > "$out/codex.json"
python3 -I - "$out" <<'P'
import json, sys, collections
d = sys.argv[1]
load = lambda n: json.load(open(f"{d}/{n}.json"))
ours, only, claude, codex = load("ours"), load("ours-claude"), load("claude"), load("codex")
pairs = [("Claude Code", only["total"], claude["totals"]),
         ("Codex", {k: ours["total"][k] - only["total"][k] for k in ("costUSD", "tokens")}, codex["totals"])]
cost = lambda t: t.get("totalCost", t.get("costUSD", 0))
print(f"{'':<14}{'rustymeter':>16}{'ccusage':>16}{'difference':>14}")
for name, a, b in pairs:
    print(f"{name + ' tokens':<20}{a['tokens']:>16,}{b['totalTokens']:>16,}{a['tokens'] - b['totalTokens']:>14,}")
    print(f"{name + ' cost':<20}{a['costUSD']:>16.4f}{cost(b):>16.4f}{a['costUSD'] - cost(b):>14.4f}")
models = collections.defaultdict(float)
for day in claude["daily"]:
    for m in day.get("modelBreakdowns", []):
        models[m["modelName"]] += m["cost"]
mine = {m["name"]: m["costUSD"] for m in only["models"]}
for name in sorted(models):
    short = name.replace("-20251101", "").replace("-fast", "")
    print(f"  {name:<30}{mine.get(short, 0):>12.4f}{models[name]:>12.4f}")
P
