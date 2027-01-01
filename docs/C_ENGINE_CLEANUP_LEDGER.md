# C engine cleanup — overnight ledger

Owner is asleep; this runs unattended. Scope is
`docs/C_ENGINE_SHIT_IMPLEMENTATIONS.md` and its "Scope for the cleanup
programme" section. Started 2027-01-02 ~03:15 local.

RESUME PROTOCOL (any wake reads this first):
1. Read this ledger top to bottom.
2. For each lane in `Dispatched` state, check its status/branch from the
   subagent report or `git log` on its branch.
3. Review completed branches (diff + gate evidence), merge in the order below,
   re-run the gate on the merged tree, update this ledger.
4. Dispatch the next pending lane. Do not ask the owner anything; take the
   conservative option and record it here.

## Lane table

| Lane | Branch | Owns (files) | Scope | Status |
|---|---|---|---|---|
| 1 | — | `src/ability/util.c`, `src/ability/util_zone.c` | zone-class strcmp ladder → decoders, warning util.c:2528, 7 `RB_MAX_ZONE` sites | warning DONE (`b1c929b7`); rest stopped — do directly |
| 2 | — | `src/ability/condition.c`, `src/ability/condition/*.c` | string tables, `rb_cond_skip_phase_gate_depth`, stack scratch | stopped (queue) — do directly |
| 3 | — | `src/ability/effects/move.c`, `move_sources.c`, `move_prompt.c`, `move_execute.c`, `move_stage.c` | warning move.c:1363, string tables, 27 stack sites | warning DONE (`b1c929b7`); rest stopped — do directly |
| 4 | — | `src/ability/effects/misc.c`, `misc_both.c`, `misc_formation.c`, `score.c`, `draw.c` | string tables, function statics, stack sites | stopped (queue) — do directly |
| 5 | `cleanup/lane-5-state` | `src/ability/effects/state.c`, `effects/look.c`, `per_unit.c` | string tables, function statics, 42 stack sites | **LANDED** (`105eb0a1`, from `c3bd004c`) |
| 6 | — | `src/ability/cost.c`, `cost_reduction.c`, `ability/compound.c`, `ability/vm.c`, `ability/ability_queue.c` | string tables, statics, stack sites | stopped (queue) — do directly |
| 7 | — | `src/core/modifiers.c`, `ability/resolver.c`, `turn/phase.c`, `turn/live.c`, `turn/live_success.c`, `ability/choice/*.c` | string tables, statics, stack sites | pending (wave 2) |
| 8 | — | `src/core/card.c`, `core/game_state_core.c`, `core/game_state_queries.c`, `game/match_runner.c`, `engine.c`, `ability/debug.c`, `core/debug.c`, `ability/log.c`, `ability/choice_renderer.c`, `game/console_shell.c`, `test_game.c` | §1 statics → GameState (cross-file signature work, needs header) | in progress directly (perf_nhm ×3 moved to GameState 2027-01-02) |
| 9 | — | mega-files + `include/rabuka.h` | §4 decomposition after 1-8 | pending (wave 3) |
| J | — | `src/core/game_state_abilities.c`, `src/turn/triggers.c` | jidou event-bus C port — blocked on Rust gate 4b (old scanners still present) | blocked |

## Wave 4 — ultra-low-RAM programme (NOT before wave 1-3)

Source: `docs/archive/ULTRA_LOW_RAM_LADDER.md` (§3, §4, §6) and
`docs/archive/LOWRAM_PROFILE.md`. Genesis 64 KB is already met (48,784 B `.bss`,
7 KB stack headroom, canary guard); the remaining "ultra-low" step is the
orthogonal suspendable bytecode VM (Path B): ~25-30 opcodes compiled from
`abilities.json`, ~30-45 KB `.text` + 4-8 KB RAM, which is what the 8-bit
targets require. Its own precondition (§3.2) is rules parity before the IR
rewrite, and the 自動 event bus changes the trigger/IR surface, so it waits on:

1. cleanup waves 1-3 landed (this ledger);
2. C jidou port (lane J) landed, after Rust gate 4b deletes the old scanners;
3. parity closed from the current 19 DIVERGED to 0.

Safe RAM sub-items already folded into the lane work: `[RB_MAX_ZONE]` stack
sites get per-site decisions from the TIGHT-perspective (true rules bounds /
caller-owned) and `RB_MAX_ZONE` is never raised. No ground-up VM work starts
until the three gates above are green.

## Audit stream: `docs/ABILITY_RULE_EXECUTION_AUDIT.md` (2027-01-02)

43 findings across both engines; seven were fixed in that pass (RR-1, RC-3,
CE-1, CE-2, CE-3, CE-5, X-3). The remaining **OPEN C rows** are now part of
this programme — do these alongside/after the cleanup lanes, by file:

| ID | Sev | Where | Finding |
|---|---|---|---|
| CR-1 | high | `engine_c_wip/src/engine.c` (`rb_play_double_baton_ex`) | double-baton charge used the removed hand-rolled reduction formula instead of `rb_compute_play_cost` |
| CR-2 | medium | `engine.c`, `game_setup.c` | Q326 μ's baton-discount bonus applied in only 1 of 3 price sites |
| CR-3 | low | `engine.c` | single-baton replaced-member cost not floored to 1 |
| CR-4 | low | `turn/phase.c` | C-only "score >= 7 wins the game" clause in the victory arm |
| CR-5 | low | `game/game_setup.c` | mulligan replacement order (shared with Rust; fix both together) |
| CR-6 | low | `turn/phase.c` | live-set limit reduction dropped at the live-card confirmation (shared with Rust) |
| CE-4 | medium | `ability/effects/executor.c` | `modify_yell_source` ignores its duration and accepts any source spelling |
| X-1 | high | `turn/live.c` / Rust | both-win placement skip reads the success zone instead of the live zone (needs ruling; bots encode the same reading) |
| X-2 | medium | `engine.c` / Rust | baton touch allowed when nothing is left to pay (9.6.2.3.3) — shared |
| X-4 | medium | `core/game_state_queries.c` | `rb_resolve_target_player_mut` silently defaults an unrecognised target to player 1 |
| X-5 | medium | `turn/live.c` | 8.4.13 first-attacker re-election skipped on the C success-zone-choice re-entry |

Audit stream landed so far (all in the main tree, gate 59 PASSED / 1 RED
`artifacts_consistent` after each):
- `e264b837` CR-1 + CR-2 + CR-3 (baton price single source, `engine.c` / `game_setup.c`)
- `bf2e0c97` CR-4 (C-only score>=7 victory clause deleted, `turn/phase.c`)
- `eb3c2734` X-5 (8.4.13 first-attacker re-election snapshot fallback, `turn/live.c`)
  and CR-6 (live-set cap honours `live_set_limit_reduction`, `turn/phase.c`)
- `3db60e55` CR-5 (mulligan draws from the untouched deck before the set-aside
  cards return, `game/game_setup.c`)

All of it is landed now (2027-01-02 17:26Z): X-4 `43d86a21`, CE-4 `592e6164`,
X-2 `fdea6fc9`, X-1 `46634276`, and the Rust twins of X-1/X-2/CR-5/CR-6
`0f11a772`. C gate 60 PASSED / 0 RED, Rust cargo test 4299 passed with 10
pre-existing failures in live-success/like-a-treasure tests (they fail with
the twin edits stashed as well).
Warnings: 0 (a full `make -B all` is silent, `b1c929b7`).
Next: the remaining lanes — §1 statics → GameState (34 file-scope + 12
function-scope), §3 RB_MAX_ZONE scratch (144 sites), §4 mega-file splits.
Lane 5 is in (`105eb0a1`); lanes 1, 2, 3, 4, 6 were stopped and are now
done directly in the main tree.

## Fixed constraints for every lane

- Build/test only through devkitPro MSYS2 (`C:/devkitPro/msys2/usr/bin/bash.exe -lc "cd <msys worktree>/engine_c_wip && ..."`).
- Each lane exports its own `RB_TEST_CACHE=/tmp/rb_test_cache_<lane>` so
  parallel lanes do not collide.
- Gate: `make -j6 all` then `bash tools/run_all_parallel.sh 4` (max 4 workers),
  and `make regen-check --verify` before a final commit.
- Do not edit `include/*.h` or any file outside the lane; do not touch
  `src/core/game_state_abilities.c` or `src/turn/triggers.c` (jidou lane).
- Every commit stays green; two-strikes on an identical failure → revert that
  step inside the lane's own files and record the blocker.
- Never weaken or delete tests. Never raise `RB_MAX_ZONE`.

## Working-tree note (changed 2027-01-02 17:05Z)

**No more worktrees / no crew threads for coding.** The owner's instruction: do
the actual coding directly in the main tree from the Captain thread; subagents
are for research and admin only. The shared device worker is single-slot, so
queued crew threads sit idle behind whatever else is running — that is why lanes
1, 2, 3, 4 and 6 were stopped and RABU-15 was archived on 17:05Z.

The main tree also carries uncommitted C edits from another session
(`include/rabuka.h`, `src/turn/triggers.c`, `src/ability/compound.c`,
`dynamic_count.c`, `effects/draw.c`, `misc_both.c`, `src/core/modifiers.c`).
Commit only my own files; if my change needs the same file, include their hunk
and say so in the commit message (as `105eb0a1` did for `state.c`).

## Dispatch status (2027-01-02 17:05Z)

Lane 5 **done** (`c3bd004c`, applied to the main tree as `105eb0a1`: state.c /
look.c / per_unit.c). Lanes 1, 2, 3, 4, 6 were **stopped** at 17:05Z after
sitting in `queued (for: worker)` for 15-50 minutes, and crew thread RABU-15
(X-4) was archived. Remaining lanes are now done directly in the main tree by
the Captain (see the working-tree note).

Docs updated from the same session:
- `docs/C_ENGINE_SHIT_IMPLEMENTATIONS.md` §7 (over-wide types / 64-bit state)
  and the lane table now matches this ledger.
- `docs/archive/ULTRA_LOW_RAM_LADDER.md` §7 addendum (what is truly required
  vs implementation artefact; corrected working-state floor ~1-2 KB; SNES
  toolchain note; dead links noted).

## Decisions taken without the owner

- `src/core/game_state_abilities.c` and `src/turn/triggers.c` are held back from
  generic cleanup for the 自動 (jidou) C port (`docs/JIDOU_EVENT_REDESIGN.md` §8).
- `RB_MAX_ZONE` stays 128; stack arrays get per-site decisions, not a global
  raise.
