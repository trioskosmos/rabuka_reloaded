#!/usr/bin/env bash
# Overnight pure-neural RL training loop: collect -> train -> promote -> gate.
# Supports MODE=az (default: Gumbel-PUCT Search-in-the-Loop + Replay Buffer)
# and MODE=ppo (legacy on-policy PPO).
# v6: v5 plus BSSD-style search-target shrinkage and an opponent-next-action
# auxiliary head. Both are training-only; the exported schema-v11 policy is
# unchanged. BSSD keeps a persistent pooled-advantage checkpoint across cycles.
# v5: v4 plus privileged-information critic and outcome PPO surrogate.
# Search target temperature is reverted to 1.0 by the launch env; the new
# learning signal comes from GAE advantages computed with V(s, opponent hand).
# v4: v3 plus AlphaZero-style visit-count distillation target (T<1 sharpens
# the search conclusion instead of re-encoding the policy's own prior).
# v3: v2 plus configurable promotion thresholds. With a frozen best.bin this
# gives a clean, comparable search-gate curve against the cycle-86 reference.
# v2: collect search budget matched to eval, AZ_VAL_BLEND for search-root value,
#     search-based promotion gate, uniform league sampling (PFSP weights off).
set -u

MODE="${MODE:-az}"
CYCLES="${CYCLES:-100000}"
LANES="${LANES:-6}"
GATE_EVERY="${GATE_EVERY:-1}"
GATE_GAMES="${GATE_GAMES:-200}"
GATE_OPP="${GATE_OPP:-v7}"
KEEP="${KEEP:-24}"
REPLAY_WINDOW="${REPLAY_WINDOW:-8}"
SEARCH_GATE_EVERY="${SEARCH_GATE_EVERY:-3}"
SEARCH_GATE_GAMES="${SEARCH_GATE_GAMES:-60}"
SEARCH_EVAL_SIMS="${SEARCH_EVAL_SIMS:-16}"
PROMOTE_GAMES="${PROMOTE_GAMES:-200}"
PROMOTE_WORLDS="${PROMOTE_WORLDS:-4}"
PROMOTE_SIMS="${PROMOTE_SIMS:-16}"
PROMOTE_TOPK="${PROMOTE_TOPK:-4}"
PROMOTE_THRESHOLD="${PROMOTE_THRESHOLD:-0.52}"
ROLLBACK_THRESHOLD="${ROLLBACK_THRESHOLD:-0.44}"
SEED_BASE="${SEED_BASE:-2624123180177}"

if [ "$MODE" = "az" ]; then
  GAMES="${GAMES:-60}"
  LR="${LR:-2e-4}"
  EPOCHS="${EPOCHS:-2}"
  LEAGUE_MIX="${LEAGUE_MIX:-0.80,0.20,0.00,0.00}"
  AZ_WORLDS="${AZ_WORLDS:-2}"
  AZ_SIMS="${AZ_SIMS:-6}"
  AZ_TOPK="${AZ_TOPK:-3}"
  AZ_MAX_DEPTH="${AZ_MAX_DEPTH:-14}"
  AZ_VAL_BLEND="${AZ_VAL_BLEND:-0.4}"
  AZ_TARGET_TEMP="${AZ_TARGET_TEMP:-1.0}"
  AZ_PG_COEF="${AZ_PG_COEF:-0.2}"
  AZ_BSSD="${AZ_BSSD:-1}"
  BSSD_ETA="${BSSD_ETA:-0.5}"
  BSSD_NOISE_SCALE="${BSSD_NOISE_SCALE:-1.0}"
  BSSD_EMA="${BSSD_EMA:-0.95}"
  BSSD_MIX="${BSSD_MIX:-1.0}"
  AZ_OPP_AUX_COEF="${AZ_OPP_AUX_COEF:-0.1}"
  WEIGHT_DECAY="${WEIGHT_DECAY:-1e-4}"
  MAX_STEPS_EPOCH="${MAX_STEPS_EPOCH:-65536}"
else
  GAMES="${GAMES:-600}"
  LR="${LR:-2e-4}"
  EPOCHS="${EPOCHS:-4}"
  LEAGUE_MIX="${LEAGUE_MIX:-0.50,0.50,0.00,0.00}"
fi

OPP="${OPP:-}"
STAGE1_CYCLES="${STAGE1_CYCLES:-0}"
MIX_STAGE2="${MIX_STAGE2:-0.80,0.20,0.00,0.00}"
RNAD_ETA="${RNAD_ETA:-0.02}"
RNAD_EVERY="${RNAD_EVERY:-10}"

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

echo "=== start $(date) mode=$MODE cycles=$CYCLES from=$START games=$GAMES lanes=$LANES lr=$LR best=$BEST_RATE ==="

for j in $(seq 1 "$CYCLES"); do
  i=$((START + j - 1))
  if [ -n "$LEAGUE_MIX" ] && [ "$STAGE1_CYCLES" -gt 0 ] && [ "$j" -gt "$STAGE1_CYCLES" ]; then
    LEAGUE_MIX="$MIX_STAGE2"
  fi

  # ── 1. Collect ────────────────────────────────────────────────────────────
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
    pfsp_file=""
    if [ "$MODE" = "az" ]; then
      search_env="PPO_SEARCH_COLLECT=1 PPO_SHAPE_COEF=0 AZ_WORLDS=$AZ_WORLDS AZ_SIMS=$AZ_SIMS AZ_TOPK=$AZ_TOPK AZ_MAX_DEPTH=$AZ_MAX_DEPTH AZ_TARGET_TEMP=$AZ_TARGET_TEMP"
    else
      search_env=""
    fi
    if [ "$k" -eq 0 ]; then
      env PPO_SAVE_POLICY="$T/cand.bin" PPO_SEED="$seed" \
        $search_env \
        ${OPP:+PPO_OPPONENT=$OPP} \
        ${LEAGUE_MIX:+PPO_LEAGUE=$T/league PPO_LEAGUE_MIX=$LEAGUE_MIX} \
        ${pfsp_file:+PPO_LEAGUE_WEIGHTS=$pfsp_file} \
        "$BIN/ppo_collect.exe" "$per" "$out" $w > "$T/logs/collect_${i}_$k.log" 2>&1 &
    else
      env PPO_SEED="$seed" \
        $search_env \
        ${OPP:+PPO_OPPONENT=$OPP} \
        ${LEAGUE_MIX:+PPO_LEAGUE=$T/league PPO_LEAGUE_MIX=$LEAGUE_MIX} \
        ${pfsp_file:+PPO_LEAGUE_WEIGHTS=$pfsp_file} \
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

  # Update PFSP win-rate EMA and opponent sampling weights w = (1 - p)^2 + 0.05.
  if [ -n "$LEAGUE_MIX" ]; then
    grep -h "^LEAGUE_MEMBER " "$T/logs"/collect_"$i"_*.log 2>/dev/null | \
      awk -v stats="$T/pfsp_stats.tsv" -v stmp="$T/pfsp_stats.tmp" -v wtmp="$T/pfsp_weights.tmp" '
        BEGIN {
          while ((getline line < stats) > 0) {
            split(line, f, "\t")
            if (f[1] != "") ema[f[1]] = f[2] + 0.0
          }
          close(stats)
        }
        {
          name = $2; wins[name] += $3; games[name] += $4
        }
        END {
          for (n in games) {
            wr = (games[n] > 0) ? (wins[n] / games[n]) : 0.5
            prev = (n in ema) ? ema[n] : 0.5
            ema[n] = 0.75 * prev + 0.25 * wr
          }
          for (n in ema) {
            printf "%s\t%.6f\n", n, ema[n] > stmp
            w = (1.0 - ema[n]) * (1.0 - ema[n]) + 0.05
            printf "%s\t%.6f\n", n, w > wtmp
          }
          close(stmp); close(wtmp)
        }'
    [ -s "$T/pfsp_stats.tmp" ] && mv "$T/pfsp_stats.tmp" "$T/pfsp_stats.tsv"
    [ -s "$T/pfsp_weights.tmp" ] && mv "$T/pfsp_weights.tmp" "$T/pfsp_weights.tsv"
  fi

  # ── 2. Train ──────────────────────────────────────────────────────────────
  parts=""
  for k in $(seq 0 $((LANES - 1))); do parts="$parts $T/cycle_part$k.bin"; done

  if [ "$MODE" = "az" ]; then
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
    bssd_args=""
    if [ "$AZ_BSSD" != "0" ]; then
      bssd_args="--az-bssd --bssd-ckpt $T/bssd.pt --bssd-eta $BSSD_ETA \
        --bssd-noise-scale $BSSD_NOISE_SCALE --bssd-ema $BSSD_EMA \
        --bssd-mix $BSSD_MIX --az-opp-aux-coef $AZ_OPP_AUX_COEF"
    fi
    if ! "$PY" ../tools/train_ppo.py "$T"/replay/c*_p*.bin --az --cache-corpus \
          --parity-corpus $parts \
          --init "$T/cand.bin" --out "$T/policy_next.bin" \
          --epochs "$EPOCHS" --lr "$LR" --ent-coef 0.0 \
          --az-val-blend "$AZ_VAL_BLEND" --weight-decay "$WEIGHT_DECAY" \
          --az-pg-coef "$AZ_PG_COEF" --asym-critic \
          --asym-critic-ckpt "$T/asym_critic.pt" \
          $bssd_args \
          --max-steps-per-epoch "$MAX_STEPS_EPOCH" \
          --metrics-out "$T/logs/metrics_$i.csv" \
          > "$T/logs/learn_$i.log" 2>&1; then
      echo "cycle $i: LEARN FAILED"; grep -E "PARITY|REFUS|Error|error" "$T/logs/learn_$i.log" | head -n 3
      continue
    fi
    kl=$(grep -oE "top1_agree=[0-9.]+" "$T/logs/learn_$i.log" | tr -d '\r' | tail -1)
    pi_ce=$(grep -oE "pi_ce=[0-9.]+" "$T/logs/learn_$i.log" | tr -d '\r' | tail -1)
    [ -n "${pi_ce:-}" ] && kl="$pi_ce $kl"
  else
    rnad_args=""
    if [ -f "$T/rnad_ref.bin" ]; then
      rnad_args="--rnad-ref $T/rnad_ref.bin --rnad-eta $RNAD_ETA"
    fi
    if ! "$PY" ../tools/train_ppo.py $parts --init "$T/cand.bin" \
          --out "$T/policy_next.bin" --epochs "$EPOCHS" --lr "$LR" \
          --opp-aux --asym-critic --asym-critic-ckpt "$T/asym_critic.pt" \
          $rnad_args --metrics-out "$T/logs/metrics_$i.csv" \
          > "$T/logs/learn_$i.log" 2>&1; then
      echo "cycle $i: LEARN FAILED"; grep -E "PARITY|REFUS|Error|error" "$T/logs/learn_$i.log" | head -n 3
      continue
    fi
    kl=$(grep -oE "approx_kl=[0-9.]+" "$T/logs/learn_$i.log" | tr -d '\r' | tail -1)
  fi

  # ── 3. Promote ────────────────────────────────────────────────────────────
  cp "$T/policy_next.bin" "$T/league/gen_$(printf '%04d' "$i").bin"
  mv "$T/policy_next.bin" "$T/policy.bin"
  ls -1 "$T"/league/gen_*.bin 2>/dev/null | tr -d '\r' | sort | head -n -"$KEEP" | xargs -r rm -f
  if [ "$MODE" != "az" ] && [ $((i % RNAD_EVERY)) -eq 0 ] && [ -f "$T/best.bin" ]; then
    cp "$T/best.bin" "$T/rnad_ref.bin"
  fi

  # ── 4. Gate ───────────────────────────────────────────────────────────────
  msg="cycle $i steps=$steps shaped=$shaped $kl"
  if [ $((i % GATE_EVERY)) -eq 0 ]; then
    gate_seed=$((SEED_BASE + i * 104729 + 777))
    gate_jobs="${GATE_JOBS:-4}"
    PPO_GREEDY=1 PPO_REQUIRE_OPP=1 PPO_JOBS="$gate_jobs" PPO_OPP_BOT="$GATE_OPP" PPO_SEED="$gate_seed" \
      "$BIN/ppo_collect.exe" "$GATE_GAMES" "$T/gate.bin" "$T/policy.bin" > "$T/logs/gate_$i.log" 2>&1
    line=$(grep -E "^Done:" "$T/logs/gate_$i.log" | tr -d '\r')
    rate=$(echo "$line" | grep -oE "net_win_rate=[0-9.]+" | cut -d= -f2 | tr -d '\r')
    w=$(echo "$line" | grep -oE "[0-9]+W" | tr -dc '0-9')
    l=$(echo "$line" | grep -oE "[0-9]+L" | tr -dc '0-9')
    d=$(echo "$line" | grep -oE "draws=[0-9]+" | cut -d= -f2 | tr -dc '0-9')
    if [ -n "${rate:-}" ]; then
      if [ ! -f "$T/best.bin" ]; then
        BEST_RATE=$rate
        cp "$T/policy.bin" "$T/best.bin"
      else
        h2h_seed=$((gate_seed + 31337))
        PPO_SEARCH_COLLECT=1 PPO_REQUIRE_OPP=1 PPO_JOBS="$gate_jobs" \
          AZ_WORLDS="$PROMOTE_WORLDS" AZ_SIMS="$PROMOTE_SIMS" AZ_TOPK="$PROMOTE_TOPK" \
          PPO_OPP_POLICY="$T/best.bin" PPO_SEED="$h2h_seed" \
          "$BIN/ppo_collect.exe" "$PROMOTE_GAMES" "$T/gate_h2h.bin" "$T/policy.bin" \
          > "$T/logs/gate_h2h_$i.log" 2>&1
        h2h_line=$(grep -E "^Done:" "$T/logs/gate_h2h_$i.log" | tr -d '\r')
        h2h_rate=$(echo "$h2h_line" | grep -oE "net_win_rate=[0-9.]+" | cut -d= -f2 | tr -d '\r')
        if [ -n "${h2h_rate:-}" ]; then
          msg="$msg search_h2h=$h2h_rate"
          promote=$(awk -v a="$h2h_rate" -v t="$PROMOTE_THRESHOLD" 'BEGIN{print (a>=t)?1:0}')
          rollback=$(awk -v a="$h2h_rate" -v t="$ROLLBACK_THRESHOLD" 'BEGIN{print (a>0 && a<t)?1:0}')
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

    if [ "$SEARCH_GATE_EVERY" -gt 0 ] && [ $((i % SEARCH_GATE_EVERY)) -eq 0 ] && [ -f "$T/best.bin" ] && [ -x "$BIN/bot_arena.exe" ]; then
      search_seed=$(( (gate_seed % 2147483647) + 1 ))
      half=$((SEARCH_GATE_GAMES / 2))
      [ "$half" -lt 1 ] && half=1
      for sopp in v7 v8; do
        ARENA_BRIEF=1 NEURAL_WEIGHTS="$T/best.bin" NEURAL_SEARCH=1 NEURAL_WORLDS=4 NEURAL_SIMS="$SEARCH_EVAL_SIMS" \
          "$BIN/bot_arena.exe" neural "$sopp" --games "$half" --jobs "$gate_jobs" --seed "$search_seed" \
          > "$T/logs/search_gate_${i}_${sopp}_1.log" 2>&1
        ARENA_BRIEF=1 NEURAL_WEIGHTS="$T/best.bin" NEURAL_SEARCH=1 NEURAL_WORLDS=4 NEURAL_SIMS="$SEARCH_EVAL_SIMS" \
          "$BIN/bot_arena.exe" "$sopp" neural --games "$half" --jobs "$gate_jobs" --seed "$search_seed" \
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
