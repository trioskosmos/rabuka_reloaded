#!/usr/bin/env bash
# v17 promotion gate + live-set arm sweep.
#
# For every (deck, seed) cell: play v17 vs v15 with the default live-set, save
# per-game outcomes, then replay the SAME deals with the armed v17 and let the
# arena's --vs join on engine_seed for an exact McNemar test.
#
# Usage: bash tools/v17_gate.sh <tag> <games> "<seeds>" "<env pairs or empty>"
#   bash tools/v17_gate.sh gate 400 "11 23" ""
#   bash tools/v17_gate.sh live4 400 "11 23" "V17_LIVE_MODE=4"
set -u
TAG="${1:?tag}"
GAMES="${2:-400}"
SEEDS="${3:-11}"
ARM_STR="${4:-}"

BIN="${BIN:-C:/Users/trios/AppData/Local/Temp/rabuka_target/release/bot_arena.exe}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/test_output/$TAG"
mkdir -p "$OUT"
cd "$ROOT/engine"

DECKS=("aqours_cup" "5CP3Z idou" "nijigaku_cup" "hasunosora_cup" "muse_cup" "aiscream 37PMZ")

for deck in "${DECKS[@]}"; do
  slug=$(echo "$deck" | tr ' ' '_')
  for seed in $SEEDS; do
    base="$OUT/${slug}_s${seed}_base"
    arm="$OUT/${slug}_s${seed}_arm"
    if [ ! -s "${base}.csv" ]; then
      "$BIN" v17 v15 0 "$deck" --games "$GAMES" --seed "$seed" --jobs 12 \
          --outcomes "${base}.csv" > "${base}.txt" 2>&1
    fi
    if [ -n "$ARM_STR" ]; then
      # shellcheck disable=SC2086
      "$BIN" v17 v15 0 "$deck" --games "$GAMES" --seed "$seed" --jobs 12 \
          --env $ARM_STR --outcomes "${arm}.csv" --vs "${base}.csv" \
          > "${arm}.txt" 2>&1
    fi
    echo "--- $deck seed=$seed"
    grep -hE "^P1\(v17\)|DISCORDANT|exact McNemar|paired win rate|VERDICT" "${base}.txt" "${arm}.txt" 2>/dev/null
  done
done
echo "DONE -> $OUT"
