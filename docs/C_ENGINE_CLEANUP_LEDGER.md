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
| 1 | `cleanup/lane-1-util` | `src/ability/util.c`, `src/ability/util_zone.c` | zone-class strcmp ladder → decoders, warning util.c:2528, 7 `RB_MAX_ZONE` sites | dispatched |
| 2 | `cleanup/lane-2-condition` | `src/ability/condition.c`, `src/ability/condition/*.c` | string tables, `rb_cond_skip_phase_gate_depth`, stack scratch | dispatched |
| 3 | `cleanup/lane-3-move` | `src/ability/effects/move.c`, `move_sources.c`, `move_prompt.c`, `move_execute.c`, `move_stage.c` | warning move.c:1363, string tables, 27 stack sites | dispatched |
| 4 | `cleanup/lane-4-misc` | `src/ability/effects/misc.c`, `misc_both.c`, `misc_formation.c`, `score.c`, `draw.c` | string tables, function statics, stack sites | dispatched |
| 5 | `cleanup/lane-5-state` | `src/ability/effects/state.c`, `effects/look.c`, `per_unit.c` | string tables, function statics, 42 stack sites | dispatched |
| 6 | `cleanup/lane-6-cost` | `src/ability/cost.c`, `cost_reduction.c`, `ability/compound.c`, `ability/vm.c`, `ability/ability_queue.c` | string tables, statics, stack sites | dispatched |
| 7 | — | `src/core/modifiers.c`, `ability/resolver.c`, `turn/phase.c`, `turn/live.c`, `turn/live_success.c`, `ability/choice/*.c` | string tables, statics, stack sites | pending (wave 2) |
| 8 | — | `src/core/card.c`, `core/game_state_core.c`, `core/game_state_queries.c`, `game/match_runner.c`, `engine.c`, `ability/debug.c`, `core/debug.c`, `ability/log.c`, `ability/choice_renderer.c`, `game/console_shell.c`, `test_game.c` | §1 statics → GameState (cross-file signature work, needs header) | pending (wave 2, serial) |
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

Lane A (audit, in flight this session): CR-1 + CR-2 + CR-3 + CR-4 **landed**
(`e264b837`, `bf2e0c97`) — the baton-price single source in `engine.c` /
`game_setup.c`, and the C-only score>=7 victory clause deleted from
`turn/phase.c`. Gate after both: 59 PASSED, 1 RED (`artifacts_consistent`,
pre-existing blob drift 858765 vs 858746 — not this change). Next lanes:
X-4 fail-closed target resolver, CE-4 modify_yell_source duration, X-5
first-attacker re-election, CR-5/CR-6 (shared with Rust), X-1 needs a ruling.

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

## Working-tree note

The main worktree carries 48 uncommitted files from concurrent sessions; the
cleanup lands from lane branches. Merge only after reviewing a lane's diff and
confirming its gate result; if a lane collides with in-flight uncommitted work,
re-apply its diff in a clean worktree instead of merging into a dirty tree.

## Dispatch status (2027-01-02 16:23Z)

Lanes 1-6 were started at 16:12:52Z and are all in `queued (for: worker)`
since then — the platform's worker pool is saturated across the user's threads
(RABU-11 has been queued since 16:01). A `subagent.start` re-issue returned
"already started"; the queue clears by itself. The wait op
`01MB90D5ZACSRQX1WBHH6XCRVR` is still parked on all six.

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
