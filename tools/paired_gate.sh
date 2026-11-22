#!/usr/bin/env bash
# Paired policy evaluation on identical deals, both seats.
#
# The old gates used 200 games with a fresh random seed each cycle (+/-3pp),
# which is why 108 cycles of "flat" could not be distinguished from noise.
# This harness uses the arena's --outcomes/--vs facilities: the deal for game N
# is a pure function of (--seed, N), so two runs on one seed are game-for-game
# identical. Running both seats removes the ~8pp first-attacker bias measured
# on this deck. --vs then runs the arena's exact discordant-pair test.
#
# Usage:
#   bash tools/paired_gate.sh <weights.bin> <opponent> [games_per_seat=250] \
#        [seed=777001] [label=cand] [baseline_label=base]
#
# First run the baseline weights with label=base, then candidate weights with
# a different label. Outcome CSVs accumulate under training/logs/.
set -u
WEIGHTS="$1"
OPP="${2:-v7}"
GAMES="${3:-250}"
SEED="${4:-777001}"
LABEL="${5:-cand}"
BASE_LABEL="${6:-base}"
BIN="${BIN:-C:/rust_targets/release}"
# Resolve paths before cd'ing into engine/ below.
case "$WEIGHTS" in
  /*|[A-Za-z]:/*) ;;
  *) WEIGHTS="$(cd "$(dirname "$0")/.." && pwd)/$WEIGHTS" ;;
esac
case "$BIN" in
  /*|[A-Za-z]:/*) ;;
  *) BIN="$(cd "$(dirname "$0")/.." && pwd)/$BIN" ;;
esac
cd "$(dirname "$0")/../engine" || exit 1

echo "=== $LABEL ($WEIGHTS) vs $OPP, seed $SEED, $GAMES games/seat ==="
for seat in p1 p2; do
  out="../training/logs/paired_${LABEL}_${SEED}_${seat}.csv"
  base_out="../training/logs/paired_${BASE_LABEL}_${SEED}_${seat}.csv"
  vs_args=""
  [ -f "$base_out" ] && vs_args="--vs $base_out"

  if [ "$seat" = "p1" ]; then
    ARENA_BRIEF=1 NEURAL_WEIGHTS="$WEIGHTS" "$BIN/bot_arena.exe" neural "$OPP" \
      --games "$GAMES" --jobs 4 --seed "$SEED" --outcomes "$out" $vs_args \
      > "../training/logs/paired_${LABEL}_${SEED}_${seat}.log" 2>&1
  else
    ARENA_BRIEF=1 NEURAL_WEIGHTS="$WEIGHTS" "$BIN/bot_arena.exe" "$OPP" neural \
      --games "$GAMES" --jobs 4 --seed "$SEED" --outcomes "$out" $vs_args \
      > "../training/logs/paired_${LABEL}_${SEED}_${seat}.log" 2>&1
  fi

  echo "--- seat $seat ---"
  res=$(grep '^RESULT' "../training/logs/paired_${LABEL}_${SEED}_${seat}.log" | tail -1)
  echo "$res"
  if [ "$seat" = "p1" ]; then
    cw=$(echo "$res" | sed -E 's/.*\| *([0-9]+) - ([0-9]+).*/\1/')
    cl=$(echo "$res" | sed -E 's/.*\| *([0-9]+) - ([0-9]+).*/\2/')
  else
    cw=$(echo "$res" | sed -E 's/.*\| *([0-9]+) - ([0-9]+).*/\2/')
    cl=$(echo "$res" | sed -E 's/.*\| *([0-9]+) - ([0-9]+).*/\1/')
  fi
  awk -v w="${cw:-0}" -v l="${cl:-0}" -v s="$seat" 'BEGIN{t=w+l; printf "  candidate neural win rate (seat %s): %dW/%dL = %.4f\n", s, w, l, t?w/t:0}'
  if [ "$seat" = "p2" ]; then
    echo "  NOTE: arena P1 / VERDICT refer to the OPPONENT in this seat; invert to read candidate direction."
  fi
  grep -A16 'PAIRED A/B' "../training/logs/paired_${LABEL}_${SEED}_${seat}.log" \
    | grep -E 'joined games|DISCORDANT|McNemar|pace \(|paired win rate|VERDICT' || true
done
