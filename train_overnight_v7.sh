#!/usr/bin/env bash
# Overnight pure-neural RL training loop (v7):
#   - Pure-neural CRN-paired LiveCardSet portfolio search + calibrated Gumbel-PUCT
#     (c_visit=24, c_scale=0.18, AZ_WORLDS=3, AZ_SIMS=12, AZ_TOPK=4)
#   - Zero heuristics in self-play, search, or distillation
#   - Drops aux_head (proven harmful) and BSSD (avoid shrinking strong search targets)
#   - Fixed-seed paired gates (400g greedy + 100g paired search vs v7 and v8)
#     measuring the live learner `policy.bin` so progress is directly comparable.
set -u

MODE="${MODE:-az}"
CYCLES="${CYCLES:-100000}"
LANES="${LANES:-6}"
GATE_EVERY="${GATE_EVERY:-1}"
GATE_GAMES="${GATE_GAMES:-400}"
GATE_OPP="${GATE_OPP:-v7}"
KEEP="${KEEP:-24}"
REPLAY_WINDOW="${REPLAY_WINDOW:-8}"
SEARCH_GATE_EVERY="${SEARCH_GATE_EVERY:-3}"
SEARCH_GATE_GAMES="${SEARCH_GATE_GAMES:-100}"
SEARCH_EVAL_SIMS="${SEARCH_EVAL_SIMS:-16}"
FIXED_GATE_SEED="${FIXED_GATE_SEED:-42001}"
SEED_BASE="${SEED_BASE:-2624123180177}"

GAMES="${GAMES:-60}"
LR="${LR:-2e-4}"
EPOCHS="${EPOCHS:-2}"
LEAGUE_MIX="${LEAGUE_MIX:-0.80,0.20,0.00,0.00}"
AZ_WORLDS="${AZ_WORLDS:-3}"
AZ_SIMS="${AZ_SIMS:-12}"
AZ_TOPK="${AZ_TOPK:-4}"
AZ_MAX_DEPTH="${AZ_MAX_DEPTH:-14}"
AZ_VAL_BLEND="${AZ_VAL_BLEND:-0.35}"
AZ_TARGET_TEMP="${AZ_TARGET_TEMP:-1.0}"
AZ_PG_COEF="${AZ_PG_COEF:-0.10}"
WEIGHT_DECAY="${WEIGHT_DECAY:-1e-4}"
MAX_STEPS_EPOCH="${MAX_STEPS_EPOCH:-65536}"

BIN="${BIN:-C:/Users/trios/AppData/Local/Temp/rabuka_target/release}"
PY="${PY:-C:/Users/trios/.workbuddy-ai/binaries/python/envs/default/Scripts/python.exe}"
REPO="$(cd "$(dirname "$0")" && pwd)"
cd "$REPO/engine" || exit 1
T="../training"
mkdir -p "$T/league" "$T/logs" "$T/replay"

if ! mkdir "$T/.lock" 2>/dev/null; then
  echo "training lock held - refusing to start a second loop" >&2
  exit 1
fi
trap 'rmdir "$T/.lock" 2>/dev/null' EXIT

GATES="$T/logs/gates.csv"
[ -f "$GATES" ] || echo "cycle,win,loss,draw,rate,steps,shaped,best_rate,mix" > "$GATES"
SEARCH_GATES="$T/logs/search_gates.csv"
[ -f "$SEARCH_GATES" ] || echo "cycle,opp,win,loss,draw,rate" > "$SEARCH_GATES"

BEST_RATE="${BEST_RATE_INIT:-0}"
if [ "$BEST_RATE" = "0" ] && [ -s "$GATES" ]; then
  BEST_RATE=$(awk -F, 'NR>1 && ($8+0) > m { m = $8+0 } END { printf "%.4f", m }' "$GATES")
fi
if [ -z "${START:-}" ]; then
  if [ -s "$GATES" ]; then
    last_c=$(awk -F, 'NR>1 && ($1+0) > m { m = $1+0 } END { print m+0 }' "$GATES")
    START=$((last_c + 1))
  else
    START=1
  fi
fi
[ -f "$T/best.bin" ] || BEST_RATE=0

parse_arena_wld() {
  echo "$1" | awk -F'|' '
    {
      split($2, wl, "-")
      gsub(/[^0-9]/, "", wl[1])
      gsub(/[^0-9]/, "", wl[2])
      dr = $3
      gsub(/ draws.*/, "", dr)
      gsub(/[^0-9]/, "", dr)
      printf "%d,%d,%d", wl[1]+0, wl[2]+0, dr+0
    }'
}

echo "=== start $(date) v7 mode=$MODE cycles=$CYCLES from=$START games=$GAMES lanes=$LANES worlds=$AZ_WORLDS sims=$AZ_SIMS topk=$AZ_TOPK lr=$LR best=$BEST_RATE ==="

for j in $(seq 1 "$CYCLES"); do
  i=$((START + j - 1))

  # ── 1. Collect (pure-neural LiveCardSet portfolio + Gumbel-PUCT) ──────────
  per=$((GAMES / LANES))
  [ "$per" -lt 1 ] && per=1
  pids=""
  for k in $(seq 0 $((LANES - 1))); do
    seed=$((SEED_BASE + i * 7919 + k))
    out="$T/cycle_part$k.bin"
    if [ -f "$T/policy.bin" ]; then
      w="$T/policy.bin"
    else
      w=""
    fi
    search_env="PPO_SEARCH_COLLECT=1 PPO_SHAPE_COEF=0 AZ_WORLDS=$AZ_WORLDS AZ_SIMS=$AZ_SIMS AZ_TOPK=$AZ_TOPK AZ_MAX_DEPTH=$AZ_MAX_DEPTH AZ_TARGET_TEMP=$AZ_TARGET_TEMP"
    if [ "$k" -eq 0 ]; then
      env PPO_SAVE_POLICY="$T/cand.bin" PPO_SEED="$seed" \
        $search_env \
        ${LEAGUE_MIX:+PPO_LEAGUE=$T/league PPO_LEAGUE_MIX=$LEAGUE_MIX} \
        "$BIN/ppo_collect.exe" "$per" "$out" $w > "$T/logs/collect_${i}_$k.log" 2>&1 &
    else
      env PPO_SEED="$seed" \
        $search_env \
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
  shaped=$(grep -hoE "mean_shaped=[-+0-9.]+" "$T/logs"/collect_"$i"_*.log |
           awk -F= '{s+=$2; n++} END {printf "%.4f", (n?s/n:0)}')

  # ── 2. Train (clean Gumbel-AZ distillation + AsymCritic PG, no aux/BSSD) ─
  parts=""
  for k in $(seq 0 $((LANES - 1))); do parts="$parts $T/cycle_part$k.bin"; done

  ctag=$(printf '%04d' "$i")
  for k in $(seq 0 $((LANES - 1))); do
    cp "$T/cycle_part$k.bin" "$T/replay/c${ctag}_p${k}.bin"
  done
  min_keep=$((i - REPLAY_WINDOW + 1))
  for rf in "$T"/replay/c*_p*.bin; do
    [ -e "$rf" ] || continue
    base="${rf##*/}"
    cnum=$(echo "$base" | sed -E 's/^c0*([0-9]+)_p.*/\1/')
    if [ -n "$cnum" ] && [ "$cnum" -lt "$min_keep" ]; then
      rm -f "$rf" "${rf}.cache.npz"
    fi
  done

  if ! "$PY" ../tools/train_ppo.py "$T"/replay/c*_p*.bin --az --cache-corpus \
        --parity-corpus $parts \
        --init "$T/cand.bin" --out "$T/policy_next.bin" \
        --epochs "$EPOCHS" --lr "$LR" --ent-coef 0.0 \
        --az-val-blend "$AZ_VAL_BLEND" --weight-decay "$WEIGHT_DECAY" \
        --az-pg-coef "$AZ_PG_COEF" --asym-critic \
        --asym-critic-ckpt "$T/asym_critic.pt" \
        --max-steps-per-epoch "$MAX_STEPS_EPOCH" \
        --metrics-out "$T/logs/metrics_$i.csv" \
        > "$T/logs/learn_$i.log" 2>&1; then
    echo "cycle $i: LEARN FAILED"; grep -E "PARITY|REFUS|Error|error" "$T/logs/learn_$i.log" | head -n 3
    continue
  fi
  pi_ce=$(grep -oE "pi_ce=[0-9.]+" "$T/logs/learn_$i.log" | tr -d '\r' | tail -1)
  tgt_ent=$(grep -oE "tgt_ent=[0-9.]+" "$T/logs/learn_$i.log" | tr -d '\r' | tail -1)
  top1=$(grep -oE "top1_agree=[0-9.]+" "$T/logs/learn_$i.log" | tr -d '\r' | tail -1)
  vcorr=$(grep -oE "v_corr=[-0-9.]+" "$T/logs/learn_$i.log" | tr -d '\r' | tail -1)
  kl="$pi_ce $tgt_ent $top1 $vcorr"

  # ── 3. Promote to league & advance learner ────────────────────────────────
  cp "$T/policy_next.bin" "$T/league/gen_$(printf '%04d' "$i").bin"
  mv "$T/policy_next.bin" "$T/policy.bin"
  ls -1 "$T"/league/gen_*.bin 2>/dev/null | tr -d '\r' | sort | head -n -"$KEEP" | xargs -r rm -f

  # ── 4. Fixed-seed paired gates on the live learner `policy.bin` ───────────
  msg="cycle $i steps=$steps $kl"
  if [ $((i % GATE_EVERY)) -eq 0 ]; then
    gate_jobs="${GATE_JOBS:-6}"
    PPO_GREEDY=1 PPO_REQUIRE_OPP=1 PPO_JOBS="$gate_jobs" PPO_OPP_BOT="$GATE_OPP" PPO_SEED="$FIXED_GATE_SEED" \
      "$BIN/ppo_collect.exe" "$GATE_GAMES" "$T/gate.bin" "$T/policy.bin" > "$T/logs/gate_$i.log" 2>&1
    line=$(grep -E "^Done:" "$T/logs/gate_$i.log" | tr -d '\r')
    rate=$(echo "$line" | grep -oE "net_win_rate=[0-9.]+" | cut -d= -f2 | tr -d '\r')
    w=$(echo "$line" | grep -oE "[0-9]+W" | tr -dc '0-9')
    l=$(echo "$line" | grep -oE "[0-9]+L" | tr -dc '0-9')
    d=$(echo "$line" | grep -oE "draws=[0-9]+" | cut -d= -f2 | tr -dc '0-9')
    if [ -n "${rate:-}" ]; then
      better=$(awk -v a="$rate" -v b="$BEST_RATE" 'BEGIN{print (a>b)?1:0}')
      if [ ! -f "$T/best.bin" ] || [ "$better" = "1" ]; then
        BEST_RATE=$rate
        cp "$T/policy.bin" "$T/best.bin"
        msg="$msg NEW_BEST"
      fi
      echo "$i,$w,$l,$d,$rate,$steps,$shaped,$BEST_RATE,$(echo "$LEAGUE_MIX" | tr ',' '/')" >> "$GATES"
      msg="$msg gate=${w}W/${l}L/${d}D rate=$rate best=$BEST_RATE"
    fi

    if [ "$SEARCH_GATE_EVERY" -gt 0 ] && [ $((i % SEARCH_GATE_EVERY)) -eq 0 ] && [ -x "$BIN/bot_arena.exe" ]; then
      half=$((SEARCH_GATE_GAMES / 2))
      [ "$half" -lt 1 ] && half=1
      for sopp in v7 v8; do
        ARENA_BRIEF=1 NEURAL_WEIGHTS="$T/policy.bin" NEURAL_SEARCH=1 NEURAL_WORLDS=4 NEURAL_SIMS="$SEARCH_EVAL_SIMS" \
          "$BIN/bot_arena.exe" neural "$sopp" --games "$half" --jobs "$gate_jobs" --seed "$FIXED_GATE_SEED" \
          > "$T/logs/search_gate_${i}_${sopp}_1.log" 2>&1
        ARENA_BRIEF=1 NEURAL_WEIGHTS="$T/policy.bin" NEURAL_SEARCH=1 NEURAL_WORLDS=4 NEURAL_SIMS="$SEARCH_EVAL_SIMS" \
          "$BIN/bot_arena.exe" "$sopp" neural --games "$half" --jobs "$gate_jobs" --seed "$FIXED_GATE_SEED" \
          > "$T/logs/search_gate_${i}_${sopp}_2.log" 2>&1
        sl1=$(grep -E "^RESULT " "$T/logs/search_gate_${i}_${sopp}_1.log" | tail -1)
        sl2=$(grep -E "^RESULT " "$T/logs/search_gate_${i}_${sopp}_2.log" | tail -1)
        if [ -n "${sl1:-}" ] && [ -n "${sl2:-}" ]; then
          IFS=, read -r w1 l1 d1 <<< "$(parse_arena_wld "$sl1")"
          IFS=, read -r w2 l2 d2 <<< "$(parse_arena_wld "$sl2")"
          sw=$((w1 + l2))
          sl=$((l1 + w2))
          sd=$((d1 + d2))
          srate=$(awk -v w="$sw" -v l="$sl" 'BEGIN{t=w+l; printf "%.4f", (t>0 ? w/t : 0)}')
          echo "$i,$sopp,$sw,$sl,$sd,$srate" >> "$SEARCH_GATES"
          msg="$msg s_${sopp}=${sw}W/${sl}L/${sd}D($srate)"
        fi
      done
    fi
  fi
  echo "$(date +%H:%M:%S) $msg"
done
echo "=== end $(date) ==="
