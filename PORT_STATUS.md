
# Moved / superseded pointer

This root file was a stale 4-line Dec 20 fragment. It is not a status ledger.

- **Canonical plan and ordered work list:** `docs/C_PORT_MASTER_PLAN.md`
- **C port chronological journal:** `engine_c_wip/PORT_STATUS.md`

Historical lines preserved verbatim below:

### 2026-12-20 (cont. 9): parity_target_player 68 -> 47 result lines

- The c-family walk helper drained the `self_or_opponent` gate it then asserted; it now stops at that gate (the three c-cases were vacuous before).
- choice branch execution ran as `g->active` (pre-flipped by the branch's own target), so Emma's `target=opponent` debut branch granted its blades to P1: [GAIN_WHO] actor=1 target=opponent who=0. The executor seat is now the ABILITY OWNER (entry player_id) and the branch target is resolved only inside the effect. 58 -> 47, no suite regressions.
- The optional-cost refusal latch is now written even when the entry has no card_id (an inline resolution still owns an entry). Neutral in measurement; the e-cluster's conditional_on_optional still reads -2 because the inline path has NO entry at all (n=0) -- the always-an-entry invariant again.
