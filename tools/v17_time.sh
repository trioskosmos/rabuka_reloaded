#!/usr/bin/env bash
# Wall-clock v17 sweep: every cell runs for a fixed number of SECONDS instead of
# a fixed game count, so a pass has a predictable length.
#
# Tradeoff: `--time` cannot emit `--outcomes`/`--vs`, so cells report a raw win
# rate + Wilson interval instead of an exact McNemar test. Both arms still start
# at game 1 on the same --seed, so they cover the same deal prefix.
#
# Usage: bash tools/v17_time.sh <tag> <seconds> "<seeds>" "<env pairs or empty>"
#   bash tools/v17_time.sh gate 120 "11" ""
#   bash tools/v17_time.sh live4 120 "11" "V17_LIVE_MODE=4"
set -u
TAG="${1:?tag}"
SECS="${2:-120}"
SEEDS="${3:-11}"
ARM_STR="${4:-}"

BIN="${BIN:-C:/Users/trios/AppData/Local/Temp/rabuka_target/release/bot_arena.exe}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/test_output/$TAG"
mkdir -p "$OUT"
cd "$ROOT/engine"

DECKS=("aqours_cup" "5CP3Z idou" "nijigaku_cup" "hasunosora_cup" "muse_cup" "aiscream 37PMZ")

run_cell() { # deck slug seed label extra_env...
  local deck="$1" slug="$2" seed="$3" label="$4"; shift 4
  local f="$OUT/${slug}_s${seed}_${label}"
  [ -s "${f}.txt" ] && return 0
  "$BIN" v17 v15 0 "$deck" --time "$SECS" --seed "$seed" --jobs 12 "$@" \
      > "${f}.txt" 2>&1
}

for deck in "${DECKS[@]}"; do
  slug=$(echo "$deck" | tr ' ' '_')
  for seed in $SEEDS; do
    run_cell "$deck" "$slug" "$seed" base
    if [ -n "$ARM_STR" ]; then
      # shellcheck disable=SC2086
      run_cell "$deck" "$slug" "$seed" arm --env $ARM_STR
    fi
    echo "--- $deck seed=$seed"
    for label in base arm; do
      f="$OUT/${slug}_s${seed}_${label}.txt"
      [ -s "$f" ] || continue
      printf '%s: ' "$label"
      grep -hE "^P1\(v17\)" "$f" | tr '\n' ' '
      grep -hoE "E[0-9]+ games" "$f" | tr '\n' ' '
      echo
    done
  done
done
echo "DONE -> $OUT"
