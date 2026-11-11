#!/usr/bin/env bash
# Overnight PPO loop: collect -> learn (torch) -> promote -> gate.
#
# One cycle:
#   1. ppo_collect plays GAMES games, the learner seat against a league drawn
#      per game (60% own weights / 25% frozen checkpoint / 10% v7 / 5% random),
#      and saves both the trajectory (v4, raw rewards) and the policy that
#      generated it.
#   2. tools/train_ppo.py (torch, CUDA) warm-starts from EXACTLY that policy
#      (PPO's on-policy requirement: the importance ratio compares the update
#      against the policy that produced the data), runs Adam + clipped
#      surrogate + entropy bonus + GAE-lambda, verifies behaviour-logp parity
#      against the recorded corpus BEFORE updating, and exports schema-v7
#      weights the Rust binaries load unchanged.
#   3. policy_next is promoted into the league archive (bounded to KEEP files)
#      and becomes policy.bin, the collector's weights next cycle.
#   4. Every GATE_EVERY cycles, the current policy plays v7 in the arena and
#      the win rate is appended to gates.log.
#
# Usage: bash train_overnight.sh [cycles=120] [games_per_cycle=200] [gate_every=10]
set -u

CYCLES="${1:-120}"
GAMES="${2:-200}"
GATE_EVERY="${3:-10}"
KEEP=8
# Base RNG seed for collectors; each of the PPO_PARALLEL parts offsets by its
# index. Decimal form of 0x5EED_2026_1031, the collector's default seed.
PPO_SEED_BASE="${PPO_SEED_BASE:-$((16#5EED20261031))}"
BIN="C:/rust_targets/release"
PY="C:/Users/trios/.workbuddy-ai/binaries/python/envs/default/Scripts/python.exe"
REPO="$(cd "$(dirname "$0")" && pwd)"

cd "$(dirname "$0")/engine" || exit 1

# Single-instance guard. Two copies of this loop once ran concurrently and two
# python trainers wrote the same policy_next.bin - every promotion after that
# is suspect. A directory is an atomic, auto-released-on-death lock here.
if ! mkdir "../training/.lock" 2>/dev/null; then
  echo "another instance holds the training lock - refusing to start" >&2
  exit 1
fi
trap 'rmdir "../training/.lock" 2>/dev/null' EXIT
mkdir -p ../training/league ../training/logs
LOG=../training/logs
OVERNIGHT=$LOG/overnight.log
echo "=== overnight start $(date)  cycles=$CYCLES games=$GAMES gate_every=$GATE_EVERY ===" >> "$OVERNIGHT"

for i in $(seq 1 "$CYCLES"); do
  echo "--- cycle $i $(date +%H:%M:%S) ---" >> "$OVERNIGHT"

  # 1. Collect, in PPO_PARALLEL separate PROCESSES. In-process lanes
  #    (PPO_JOBS) cap at ~1.25x on this machine: the lane threads park in
  #    Wait:EventPairLow kernel waits and 8 lanes used only 2.2 of 12 cores,
  #    while separate processes each hold the full ~121 steps/s. So the
  #    parallelism lives here in the shell: each part gets its own PPO_SEED
  #    (per-game seeds are splitmix64(seed, game), so parts are disjoint and
  #    each stays deterministic) and writes cycle_part$k.bin; the trainer
  #    merges all parts. Only part 0 writes cand.bin - K processes racing one
  #    save file can interleave truncate+write and tear it, and in warm start
  #    every part loads the same policy.bin, so part 0's copy is exactly the
  #    weights the trainer's --init needs. Cold start (no policy.bin) stays
  #    single-process: each part would build a DIFFERENT random net, the
  #    trainer warm-starts from exactly one of them, and parts 1..K-1 would
  #    be off-policy against it (parity gate abort).
  rc=0
  K="${PPO_PARALLEL:-6}"
  NPARTS=$K
  if [ -f ../training/policy.bin ]; then
    part_games=$((GAMES / K)); rem=$((GAMES % K))
    pids=""; k=0
    while [ "$k" -lt "$K" ]; do
      if [ "$k" -eq 0 ]; then g=$((part_games + rem)); else g=$part_games; fi
      if [ "$k" -eq 0 ]; then
        PPO_SEED=$((PPO_SEED_BASE + k)) PPO_LEAGUE=../training/league \
          PPO_SAVE_POLICY=../training/league/cand.bin \
          "$BIN/ppo_collect.exe" "$g" ../training/cycle_part$k.bin \
          ../training/policy.bin > "$LOG/collect_${i}_$k.log" 2>&1 &
      else
        PPO_SEED=$((PPO_SEED_BASE + k)) PPO_LEAGUE=../training/league \
          "$BIN/ppo_collect.exe" "$g" ../training/cycle_part$k.bin \
          ../training/policy.bin > "$LOG/collect_${i}_$k.log" 2>&1 &
      fi
      pids="$pids $!"
      k=$((k + 1))
    done
    for p in $pids; do wait "$p" || rc=1; done
  else
    NPARTS=1
    PPO_LEAGUE=../training/league PPO_SAVE_POLICY=../training/league/cand.bin \
      "$BIN/ppo_collect.exe" "$GAMES" ../training/cycle_part0.bin \
      > "$LOG/collect_${i}_0.log" 2>&1 || rc=1
  fi
  if [ "$rc" -ne 0 ]; then
    echo "COLLECT FAILED cycle $i" >> "$OVERNIGHT"
    tail -n 3 "$LOG"/collect_"$i"_*.log >> "$OVERNIGHT" 2>/dev/null
    # Back off: a fast-failing loop would burn the whole cycle budget in
    # minutes and call it a night (this exact shape happened on the first
    # launch). 30s is nothing next to a 4-minute cycle.
    sleep 30
    continue
  fi
  grep -hE "Done:" "$LOG"/collect_"$i"_*.log >> "$OVERNIGHT" 2>/dev/null

  # 2. Learn with the torch trainer (parity-gated, seeded). Any failure here
  #    must stop the cycle: promoting a stale/NaN policy poisons the league.
  #    The subshell runs from the repo root, so its log path is repo-relative.
  #    epochs=10 / lr=5e-4: a ~1000-step corpus yields only 1-2 minibatches
  #    per epoch, so 4 epochs was 4-8 Adam steps per cycle and approx_kl sat
  #    at 2e-4 - the policy was not moving. 10 epochs triples the movement;
  #    the KL early-stop (1.5x target) is the guardrail against repeating the
  #    divergence the hand-rolled trainer produced.
  #    All collector parts are passed; the trainer merges them keeping game
  #    boundaries intact (GAE is computed per seat-run inside each game).
  parts=""
  k=0
  while [ "$k" -lt "$NPARTS" ]; do
    parts="$parts training/cycle_part$k.bin"
    k=$((k + 1))
  done
  ( cd "$REPO" && "$PY" tools/train_ppo.py $parts \
      --init training/league/cand.bin --out training/policy_next.bin \
      --epochs 10 --lr 5e-4 \
      > "training/logs/learn_$i.log" 2>&1 )
  if [ $? -ne 0 ]; then
    echo "LEARN FAILED cycle $i" >> "$OVERNIGHT"
    tail -5 "$LOG/learn_$i.log" >> "$OVERNIGHT"
    continue
  fi
  grep -E "^(parity|trained|GAE|exported|  pg_loss)" "$LOG/learn_$i.log" >> "$OVERNIGHT"

  # 3. Promote. The archive is bounded: the checkpoint slot samples the recent
  # past, and an unbounded directory would load every snapshot ever written.
  cp ../training/policy_next.bin "../training/league/gen_$(printf '%04d' "$i").bin"
  mv ../training/policy_next.bin ../training/policy.bin
  ls -1 ../training/league/gen_*.bin 2>/dev/null | sort | head -n -"$KEEP" | xargs -r rm -f

  # 4. Gate. The number that decides whether any of this is working.
  if [ $((i % GATE_EVERY)) -eq 0 ]; then
    NEURAL_WEIGHTS=../training/policy.bin "$BIN/bot_arena.exe" neural v7 \
      --games 200 --seed "$i" > "$LOG/gate_$i.log" 2>&1
    echo "gate cycle $i: $(grep -E '^P1\(' "$LOG/gate_$i.log")" >> "$OVERNIGHT"
    grep -E "^P1\(" "$LOG/gate_$i.log" >> "$LOG/gates.log"
  fi
done

echo "=== overnight end $(date) ===" >> "$OVERNIGHT"
echo "gate history:" >> "$OVERNIGHT"
cat "$LOG/gates.log" >> "$OVERNIGHT" 2>/dev/null

