#!/usr/bin/env bash
# Evaluate a policy against v7 with enough games for the answer to be real.
# 200-game gates have sigma ~5 wins; policy comparisons need 1000+ games
# (sigma ~1.5 at a 20% rate, so a 5-point gap is ~3 sigma).
#
# Usage: bash tools/eval_policy.sh <weights.bin> [games=1000] [label]
set -u
W="$1"
GAMES="${2:-1000}"
LABEL="${3:-$(basename "$W")}"
BIN="C:/rust_targets/release"
cd "$(dirname "$0")/../engine" || exit 1
NEURAL_WEIGHTS="$(cygpath -m "$W" 2>/dev/null || echo "$W")" "$BIN/bot_arena.exe" neural v7 \
  --games "$GAMES" --seed 20261101 2>&1 | tee "../training/eval_${LABEL}.log" | \
  grep -E "^P1\(|DRAW TYPES"
echo "eval of $LABEL ($GAMES games) -> training/eval_${LABEL}.log"
