#!/usr/bin/env bash
# Paired v17 arm sweep: baseline v17 (default live mode) vs an armed v17, same
# binary, same seeds, both seats. Writes per-game outcomes so `--vs` can run the
# exact McNemar test.
#
# Usage:
#   bash tools/v17_live_sweep.sh <tag> <games_per_run> <seed> <arm_env...>
# e.g.
#   bash tools/v17_live_sweep.sh live3 200 11 V17_LIVE_MODE=3
#
# Decks: the 6 benchmark decks from docs/MATH_SOLVER_DESIGN.md.
set -u
TAG="${1:?tag}"
GAMES="${2:-200}"
SEED="${3:-11}"
shift 3 || true
ARM=("$@")

BIN="${BIN:-C:/Users/trios/AppData/Local/Temp/rabuka_target/release/bot_arena.exe}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/test_output/$TAG"
mkdir -p "$OUT"
cd "$ROOT/engine"

DECKS=("aqours_cup" "5CP3Z idou" "nijigaku_cup" "hasunosora_cup" "muse_cup" "aiscream 37PMZ")

for deck in "${DECKS[@]}"; do
  slug=$(echo "$deck" | tr ' ' '_')
  echo "=== $deck : baseline (default) ==="
  "$BIN" v17 v15 0 "$deck" --games "$GAMES" --seed "$SEED" --jobs "${JOBS:-12}" \
      --outcomes "$OUT/${slug}_base.csv" > "$OUT/${slug}_base.txt" 2>&1
  tail -12 "$OUT/${slug}_base.txt"

  echo "=== $deck : arm ${ARM[*]:-} ==="
  if [ ${#ARM[@]} -gt 0 ]; then
    "$BIN" v17 v15 0 "$deck" --games "$GAMES" --seed "$SEED" --jobs "${JOBS:-12}" \
        --env "${ARM[@]}" \
        --outcomes "$OUT/${slug}_arm.csv" --vs "$OUT/${slug}_base.csv" \
        > "$OUT/${slug}_arm.txt" 2>&1
  else
    cp "$OUT/${slug}_base.txt" "$OUT/${slug}_arm.txt"
  fi
  tail -20 "$OUT/${slug}_arm.txt"
done
echo "DONE -> $OUT"
