#!/usr/bin/env bash
# Overnight PPO against v7: collect -> train -> promote -> gate.
#
# One cycle:
#   1. ppo_collect plays GAMES games with the learner alternating seats against
#      v7, in LANES separate processes (each its own PPO_SEED, so the parts are
#      disjoint and every game stays deterministic). Lane 0 saves the weights it
#      played with to league/cand.bin.
#   2. tools/train_ppo.py warm-starts from EXACTLY those weights (PPO's
#      on-policy requirement: the ratio must compare against the policy that
#      produced the data), parity-gates the port, then runs Adam + clipped
#      surrogate + entropy + GAE + KL early-stop.
#   3. The new policy is promoted to policy.bin and archived (bounded to KEEP).
#   4. Every GATE_EVERY cycles it plays GATE_GAMES games against v7 and the
#      result is appended to logs/gates.csv. The best gate so far is copied to
#      best.bin so a regression is always recoverable.
#
# Usage: bash train_overnight.sh
#   env: CYCLES GAMES LANES GATE_EVERY GATE_GAMES LR EPOCHS
set -u

CYCLES="${CYCLES:-100000}"
# 600, not 300: a 300-game corpus is ~13k steps, and one update from the
# plateaued checkpoint moved the policy deterministically DOWNHILL (0.335 ->
# 0.26 on the same gate seed, identical shaped value every cycle). More games
# is the only lever that reduces that bias without changing the objective.
GAMES="${GAMES:-600}"
LANES="${LANES:-3}"
GATE_EVERY="${GATE_EVERY:-1}"
# 400, not 200: measured best.bin at 0.335 on 200 games (seed 777) and 0.255 on
# 600 games (seeds 9101/9102). A 200-game single-seed gate is ~3pp standard
# error and was reporting a lucky peak as a real one.
GATE_GAMES="${GATE_GAMES:-400}"
# lr 1e-4, not 5e-4: the initial policy's logits sit within ~0.02 of each
# other, so the softmax is on a knife edge and a 5e-4 step over ~150
# minibatches reorders the action set wholesale. Measured at 2.5e-4 on a 98k
# step corpus: approx_kl went from <0.075 to 16.8 within two epochs.
LR="${LR:-1e-4}"
# 2, not 4: with 4 epochs one cycle of training from the best checkpoint
# lands at 0.28 against a best of 0.335, so the rollback fires every single
# cycle and the run cannot accumulate. Halving the step lets a cycle move
# partway and be accepted (rollback margin is 4pp).
EPOCHS="${EPOCHS:-2}"
# OPP=empty (default) -> mirror self-play, both seats the learner.
# OPP=v7 -> the learner alternates seats against v7.
#
# Self-play is the default because it is the only setting with a signal: against
# v7 the untrained net loses ~99% of games in ~27 decisions, so every reward in
# the corpus is negative and PPO cannot discriminate between its actions - the
# measured effect was approx_kl 0.001 and a gate that never left 1-3% over four
# cycles. Self-play is 50/50 by construction and each game is ~6x longer.
OPP="${OPP:-}"
GATE_OPP="${GATE_OPP:-v7}"
# LEAGUE_MIX="self,checkpoint,v7,random" turns on the league. The default
# 0,0,0,1 is curriculum stage 1: the opponent seat plays uniformly random
# legal actions. Measured: the untrained net loses that 12W/88L - it is worse
# than random - so this is the only opponent it can currently beat often
# enough to produce a resolvable win rate. Stage 2 swaps the mix toward v7.
LEAGUE_MIX="${LEAGUE_MIX:-}"
# Two-stage curriculum. After STAGE1_CYCLES cycles the opponent mix shifts to
# MIX_STAGE2, which must include v7 or the policy only ever learns to beat a
# random player. The gate uses the CURRENT mix, so the rate is only comparable
# within a stage - the `mix` column in gates.csv marks the boundary.
STAGE1_CYCLES="${STAGE1_CYCLES:-40}"
MIX_STAGE2="${MIX_STAGE2:-0,0,0.5,0.5}"
KEEP=8
SEED_BASE="${SEED_BASE:-2624123180177}"

BIN="${BIN:-C:/Users/trios/AppData/Local/Temp/rabuka_target/release}"
PY="${PY:-C:/Users/trios/.workbuddy-ai/binaries/python/envs/default/Scripts/python.exe}"
REPO="$(cd "$(dirname "$0")" && pwd)"
cd "$REPO/engine" || exit 1
T="../training"
mkdir -p "$T/league" "$T/logs"

# Single-instance guard: two loops once wrote the same policy.bin and every
# promotion after that was suspect. A directory is atomic and auto-released.
if ! mkdir "$T/.lock" 2>/dev/null; then
  echo "training lock held - refusing to start a second loop" >&2
  exit 1
fi
trap 'rmdir "$T/.lock" 2>/dev/null' EXIT

GATES="$T/logs/gates.csv"
[ -f "$GATES" ] || echo "cycle,win,loss,draw,rate,steps,shaped,best_rate,mix" > "$GATES"
# Resume the best-known rate and the cycle counter from the log. Without this a
# restart resets BEST_RATE to 0, so the first gate of the new process becomes
# "best" and the rollback compares against a fresh 0.2 instead of the 0.335 the
# best.bin actually holds - measured, that silently disabled the rollback.
BEST_RATE="${BEST_RATE_INIT:-0}"
if [ "$BEST_RATE" = "0" ] && [ -s "$GATES" ]; then
  BEST_RATE=$(awk -F, 'NR>1 && ($8+0) > m { m = $8+0 } END { printf "%.4f", m }' "$GATES")
fi
START="${START:-1}"
[ -f "$T/best.bin" ] || BEST_RATE=0

echo "=== start $(date) cycles=$CYCLES from=$START games=$GAMES lanes=$LANES lr=$LR best=$BEST_RATE ==="

for j in $(seq 1 "$CYCLES"); do
  i=$((START + j - 1))
  if [ -n "$LEAGUE_MIX" ] && [ "$j" -gt "$STAGE1_CYCLES" ]; then
    LEAGUE_MIX="$MIX_STAGE2"
  fi
  # ── 1. Collect ────────────────────────────────────────────────────────────
  per=$((GAMES / LANES))
  [ "$per" -lt 1 ] && per=1
  pids=""
  for k in $(seq 0 $((LANES - 1))); do
    # Seed varies PER CYCLE. With a fixed seed and the rollback below, every
    # cycle rebuilt a byte-identical corpus from identical weights, produced
    # identical weights, and gated to the identical number - a literal fixed
    # point that can never escape (measured: shaped -0.134 to three decimals
    # on six consecutive cycles). The cycle index is folded in so each cycle
    # sees different deals while staying reproducible from (SEED_BASE, cycle).
    seed=$((SEED_BASE + i * 7919 + k))
    out="$T/cycle_part$k.bin"
    if [ -f "$T/policy.bin" ]; then
      w="$T/policy.bin"
    else
      w=""
    fi
    # `env` rather than bare assignments: a multi-word result of ${VAR:+...}
    # is word-split but NOT re-parsed as assignments, so it was being taken as
    # a command name ("PPO_LEAGUE=...: No such file or directory").
    if [ "$k" -eq 0 ]; then
      env PPO_SAVE_POLICY="$T/league/cand.bin" PPO_SEED="$seed" \
        ${OPP:+PPO_OPPONENT=$OPP} \
        ${LEAGUE_MIX:+PPO_LEAGUE=$T/league PPO_LEAGUE_MIX=$LEAGUE_MIX} \
        "$BIN/ppo_collect.exe" "$per" "$out" $w > "$T/logs/collect_${i}_$k.log" 2>&1 &
    else
      env PPO_SEED="$seed" ${OPP:+PPO_OPPONENT=$OPP} \
        ${LEAGUE_MIX:+PPO_LEAGUE=$T/league PPO_LEAGUE_MIX=$LEAGUE_MIX} \
        "$BIN/ppo_collect.exe" "$per" "$out" $w > "$T/logs/collect_${i}_$k.log" 2>&1 &
    fi
    pids="$pids $!"
  done
  rc=0
  for p in $pids; do wait "$p" || rc=1; done
  if [ "$rc" -ne 0 ]; then
    echo "cycle $i: COLLECT FAILED"; tail -n 3 "$T/logs"/collect_"$i"_*.log
    sleep 20; continue
  fi
  steps=$(grep -hoE "Done: [0-9]+ games, [0-9]+ steps" "$T/logs"/collect_"$i"_*.log |
          awk '{s+=$4} END {print s+0}')
  # Board development: the mean success-zone differential. The v7 win rate
  # cannot resolve small changes (at ~1% a +1pp move is 2 wins in 200), but
  # this one moves continuously and is the actual objective - placing
  # successes. If it does not climb, the policy is not learning to develop.
  shaped=$(grep -hoE "mean_shaped=[-+0-9.]+" "$T/logs"/collect_"$i"_*.log |
           awk -F= '{s+=$2; n++} END {printf "%.4f", (n?s/n:0)}')

  # ── 2. Train ──────────────────────────────────────────────────────────────
  parts=""
  for k in $(seq 0 $((LANES - 1))); do parts="$parts $T/cycle_part$k.bin"; done
  if ! "$PY" ../tools/train_ppo.py $parts --init "$T/league/cand.bin" \
        --out "$T/policy_next.bin" --epochs "$EPOCHS" --lr "$LR" \
        --metrics-out "$T/logs/metrics_$i.csv" \
        > "$T/logs/learn_$i.log" 2>&1; then
    echo "cycle $i: LEARN FAILED"; grep -E "PARITY|REFUS|Error|error" "$T/logs/learn_$i.log" | head -n 3
    continue
  fi
  kl=$(grep -oE "approx_kl=[0-9.]+" "$T/logs/learn_$i.log" | tail -1)

  # ── 3. Promote ────────────────────────────────────────────────────────────
  cp "$T/policy_next.bin" "$T/league/gen_$(printf '%04d' "$i").bin"
  mv "$T/policy_next.bin" "$T/policy.bin"
  ls -1 "$T"/league/gen_*.bin 2>/dev/null | sort | head -n -"$KEEP" | xargs -r rm -f

  # ── 4. Gate ───────────────────────────────────────────────────────────────
  msg="cycle $i steps=$steps shaped=$shaped $kl"
  if [ $((i % GATE_EVERY)) -eq 0 ]; then
    gate_seed=$((SEED_BASE + i * 104729 + 777))
    gate_jobs="${GATE_JOBS:-4}"
    if [ -n "$LEAGUE_MIX" ]; then
      PPO_REQUIRE_OPP=1 PPO_JOBS="$gate_jobs" PPO_LEAGUE="$T/league" PPO_LEAGUE_MIX="$LEAGUE_MIX" PPO_SEED="$gate_seed" \
        "$BIN/ppo_collect.exe" "$GATE_GAMES" "$T/gate.bin" "$T/policy.bin" \
        > "$T/logs/gate_$i.log" 2>&1
    else
      PPO_REQUIRE_OPP=1 PPO_JOBS="$gate_jobs" PPO_OPP_BOT="$GATE_OPP" PPO_SEED="$gate_seed" "$BIN/ppo_collect.exe" "$GATE_GAMES" \
        "$T/gate.bin" "$T/policy.bin" > "$T/logs/gate_$i.log" 2>&1
    fi
    line=$(grep -E "^Done:" "$T/logs/gate_$i.log")
    rate=$(echo "$line" | grep -oE "net_win_rate=[0-9.]+" | cut -d= -f2)
    w=$(echo "$line" | grep -oE "\([0-9]+W" | tr -dc '0-9')
    l=$(echo "$line" | grep -oE "[0-9]+L\)" | tr -dc '0-9')
    d=$(echo "$line" | grep -oE "draws=[0-9]+" | cut -d= -f2)
    if [ -n "${rate:-}" ]; then
      if [ ! -f "$T/best.bin" ]; then
        BEST_RATE=$rate
        cp "$T/policy.bin" "$T/best.bin"
      else
        # Head-to-head against best.bin on fresh seeds with alternating seats:
        # resolves real progress near 50% without winner's-curse bias from
        # comparing against a single lucky fixed-seed peak.
        h2h_seed=$((gate_seed + 31337))
        PPO_REQUIRE_OPP=1 PPO_JOBS="$gate_jobs" PPO_OPP_POLICY="$T/best.bin" PPO_SEED="$h2h_seed" \
          "$BIN/ppo_collect.exe" "$GATE_GAMES" "$T/gate_h2h.bin" "$T/policy.bin" \
          > "$T/logs/gate_h2h_$i.log" 2>&1
        h2h_line=$(grep -E "^Done:" "$T/logs/gate_h2h_$i.log")
        h2h_rate=$(echo "$h2h_line" | grep -oE "net_win_rate=[0-9.]+" | cut -d= -f2)
        if [ -n "${h2h_rate:-}" ]; then
          msg="$msg h2h=$h2h_rate"
          promote=$(awk -v a="$h2h_rate" 'BEGIN{print (a>=0.52)?1:0}')
          rollback=$(awk -v a="$h2h_rate" 'BEGIN{print (a<0.44)?1:0}')
          if [ "$promote" = "1" ]; then
            BEST_RATE=$rate
            cp "$T/policy.bin" "$T/best.bin"
            msg="$msg PROMOTE"
          elif [ "$rollback" = "1" ]; then
            cp "$T/best.bin" "$T/policy.bin"
            msg="$msg ROLLBACK->$BEST_RATE"
          fi
        fi
      fi
      echo "$i,$w,$l,$d,$rate,$steps,$shaped,$BEST_RATE,$(echo "$LEAGUE_MIX" | tr ',' '/')" >> "$GATES"
      msg="$msg gate=${w}W/${l}L/${d}D rate=$rate best=$BEST_RATE"
    fi
  fi
  echo "$(date +%H:%M:%S) $msg"
done
echo "=== end $(date) ==="
