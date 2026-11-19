#!/usr/bin/env bash
# Threshold sweep for the learned-value leaf.
#
# `min_gain` is in LEAF UNITS and the net leaf's units are ~4x smaller than the
# v7 leaf's (median paired gain 0.068 vs a 0.25 default that produced zero
# overrides). This finds where the gate should sit: one seed, one opponent,
# both seats, then the chosen value is confirmed on seeds it was not tuned on.
set -euo pipefail

cd "$(dirname "$0")/../engine"

BIN=${BIN:-C:/Users/trios/AppData/Local/Temp/rabuka_target/release/bot_arena.exe}
NET=${NET:-C:/Users/trios/OneDrive/Documents/rabuka_reloaded/training/run/sp/policy_10.bin}
OUT=${OUT:-C:/Users/trios/OneDrive/Documents/rabuka_reloaded/training/run/netleaf_sweep}
GAMES=${GAMES:-200}
JOBS=${JOBS:-4}
SEED=${SEED:-11}
OPP=${OPP:-v8}
GAINS=${GAINS:-"0.03 0.07 0.15"}
PLIES=${PLIES:-16}

mkdir -p "$OUT"
export V9_NET="$NET"
export V9_JOBS=2
export V9_LEAF_PLIES="$PLIES"

for gain in $GAINS; do
  for order in ab ba; do
    if [ "$order" = ab ]; then a=$OPP; b=v9; else a=v9; b=$OPP; fi
    name="g${gain}_${order}"
    out="$OUT/$name.json"
    if [ -f "$out" ]; then echo "skip $name"; continue; fi
    V9_ROLLOUT=netleaf V9_MINGAIN="$gain" "$BIN" "$a" "$b" \
      --games "$GAMES" --seed "$SEED" --jobs "$JOBS" --outcomes "$out" \
      >"$OUT/$name.log" 2>&1
    echo "done $name"
  done
done
echo "SWEEP DONE"
