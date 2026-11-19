#!/usr/bin/env bash
# Paired gate for the two v9 leaves.
#
#   base = v9 as shipped: v6 rollout, v7's eval at the horizon, gate 0.25
#   leaf = v9 with NetLeaf: same v6 rollout, same horizon, value head, gate 0.07
#
# Same seeds, same game counts, both orders (P1 is the first attacker and wins
# ~70% on this deck, so a single order measures the seat, not the bot). Games
# are deterministic given (seed, index), so lanes and concurrency change wall
# time only.
set -euo pipefail
cd "$(dirname "$0")/../engine"

BIN=${BIN:-C:/Users/trios/AppData/Local/Temp/rabuka_target/release/bot_arena.exe}
NET=${NET:-C:/Users/trios/OneDrive/Documents/rabuka_reloaded/training/run/sp/policy_10.bin}
OUT=${OUT:-C:/Users/trios/OneDrive/Documents/rabuka_reloaded/training/run/netleaf_gate}
GAMES=${GAMES:-400}
LANES=${LANES:-4}
PARALLEL=${PARALLEL:-3}
SEEDS=${SEEDS:-"11 23 31"}
OPPONENTS=${OPPONENTS:-"v8 v7"}
CONFIGS=${CONFIGS:-"base leaf"}

mkdir -p "$OUT"
export V9_NET="$NET"
export V9_JOBS=2

one() { # config opponent seed order
  local cfg=$1 opp=$2 seed=$3 order=$4
  local name="${cfg}_${opp}_${seed}_${order}"
  local out="$OUT/$name.json"
  if [ -f "$out" ]; then return 0; fi
  local a b
  if [ "$order" = ab ]; then a=$opp; b=v9; else a=v9; b=$opp; fi
  case $cfg in
    base) export V9_ROLLOUT=v6;;
    leaf) export V9_ROLLOUT=netleaf;;
  esac
  "$BIN" "$a" "$b" --games "$GAMES" --seed "$seed" --jobs "$LANES" \
    --outcomes "$out" >"$OUT/$name.log" 2>&1
}

export -f one
export BIN OUT GAMES LANES

for cfg in $CONFIGS; do
  for opp in $OPPONENTS; do
    for seed in $SEEDS; do
      for order in ab ba; do
        echo "$cfg $opp $seed $order"
      done
    done
  done
done | xargs -P "$PARALLEL" -L 1 bash -c 'one "$@"' _

echo "GATE DONE"
