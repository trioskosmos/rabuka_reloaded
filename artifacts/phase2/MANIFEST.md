# Phase 2 continuation-value artifacts

This directory is the durable, **visible** home for the fitted end-of-Main
continuation value. These files are not build targets: only Cargo's
`CARGO_TARGET_DIR` stays in the OS temp directory (required by `AGENTS.md`).
An earlier copy in `%TEMP%` was deleted by a system cleanup, which is why the
artifacts now live here.

## Files

| File | What it is | Tracked? |
|---|---|---|
| `v15_<deck>.bin` | 1,500-game v15-vs-v8 trajectory corpus, Main-phase states only, v15 seat alternating. Decks: `5CP3Z_idou`, `aqours_cup`, `nijigaku_cup`. | No — large and regenerable |
| `v15_<deck>_policy.bin` | Xavier weights written by `ppo_collect` for PPO parity. **Not** the value head; unused by the solver. | No |
| `v15_full_weights.bin` | Trained `PolicyNet` value head consumed by `V15_LEARNED_VALUE`. | No — regenerable from the three corpora |
| `collect_<deck>.log` | Collector output: game counts, seat-independent win rate, steps/s. | No |
| `train_full.log` | Trainer output: sample counts, target balance, holdout MSE/Pearson by epoch. | No |
| `MANIFEST.md` | This file — provenance and regeneration commands. | Yes |

## Regeneration

From `engine/`, with `CARGO_TARGET_DIR` set to a temp path:

```bash
PPO_VALUE_BEHAVIOR=v15 PPO_OPP_BOT=v8 PPO_DRAW_REWARD=0 PPO_SHAPE_COEF=0 \
PPO_DECK='5CP3Z idou' PPO_SEED=20261124 PPO_JOBS=4 \
cargo run --profile arena -p rabuka_bins --bin ppo_collect -- 1500 \
  'C:/Users/trios/OneDrive/Documents/rabuka_reloaded/artifacts/phase2/v15_5CP3Z_idou.bin'
```

Repeat for `aqours_cup` and `nijigaku_cup`. Then:

```bash
VF_PER_GAME=1 VF_EPOCHS=35 VF_BATCH=256 \
cargo run --profile arena -p rabuka_bins --bin value_train -- \
  'C:/.../v15_5CP3Z_idou.bin,C:/.../v15_aqours_cup.bin,C:/.../v15_nijigaku_cup.bin' \
  'C:/.../v15_full_weights.bin'
```

`PPO_DRAW_REWARD=0` and `PPO_SHAPE_COEF=0` are enforced by the collector in
value mode: the target attached to every state must be the raw game outcome,
not a shaped or draw-penalised step reward.
