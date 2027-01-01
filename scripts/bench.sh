#!/usr/bin/env bash
# Canonical paired both-seats benchmark across the 6-deck core suite.
# Usage: ./scripts/bench.sh [BOT_A] [BOT_B] [GAMES_PER_SEAT] [SEED]
# Example: ./scripts/bench.sh v18 v15 100 11
set -euo pipefail

BOT_A="${1:-v15}"
BOT_B="${2:-v8}"
GAMES="${3:-100}"
SEED="${4:-11}"

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

echo "Building bot_arena (--profile arena)..."
(cd "$ROOT/engine" && cargo test --no-run --profile arena -p rabuka_bins --bin bot_arena >/dev/null)

TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/engine/target}"
BIN="$TARGET_DIR/arena/bot_arena"
[[ -x "$BIN" ]] || BIN="$TARGET_DIR/arena/bot_arena.exe"

DECKS=(
  "aqours_cup"
  "5CP3Z idou"
  "nijigaku_cup"
  "hasunosora_cup"
  "muse_cup"
  "aiscream 37PMZ"
)

echo "Running paired both-seats: $BOT_A vs $BOT_B ($GAMES games/seat = $((GAMES*2))/deck, seed=$SEED)"
idx=0
for deck in "${DECKS[@]}"; do
  idx=$((idx + 1))
  (cd "$ROOT/engine" && "$BIN" "$BOT_A" "$BOT_B" 10 "$deck" --games "$GAMES" --seed "$SEED" --outcomes "$TMP_DIR/d${idx}_p1.csv" >/dev/null 2>&1)
  (cd "$ROOT/engine" && "$BIN" "$BOT_B" "$BOT_A" 10 "$deck" --games "$GAMES" --seed "$SEED" --outcomes "$TMP_DIR/d${idx}_p2.csv" >/dev/null 2>&1)
done

python3 - "$TMP_DIR" "$BOT_A" "$BOT_B" "${DECKS[@]}" <<'PY'
import csv, os, sys

tmp_dir, bot_a, bot_b = sys.argv[1], sys.argv[2], sys.argv[3]
decks = sys.argv[4:]

def score_a(res, a_is_p1):
    r = int(res)
    if r == 0:
        return 0.5
    return (1.0 if r == 1 else 0.0) if a_is_p1 else (1.0 if r == -1 else 0.0)

tot_s = tot_n = tot_d = 0
print(f"\n{'Deck':18s} | {'N':>4s} | {bot_a + ' WR':>8s} | {'Draws':>5s}")
print("-" * 46)
for i, deck in enumerate(decks, 1):
    s = n = d = 0
    for suf, is_p1 in [("p1", True), ("p2", False)]:
        with open(os.path.join(tmp_dir, f"d{i}_{suf}.csv"), encoding="utf-8") as f:
            for row in csv.DictReader(f):
                v = score_a(row["result"], is_p1)
                s += v
                n += 1
                if v == 0.5:
                    d += 1
    tot_s += s; tot_n += n; tot_d += d
    print(f"{deck:18s} | {n:4d} | {100*s/n:7.2f}% | {d:5d}")
print("-" * 46)
print(f"{'POOLED':18s} | {tot_n:4d} | {100*tot_s/tot_n:7.2f}% | {tot_d:5d}")
PY
