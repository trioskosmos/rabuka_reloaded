# Bot game-reading harness

Temporary scripts live in `%TEMP%` (they are analysis tools, not shipped code).
Together they let us go from raw arena output to ranked action values and back
to the exact game decision, without guessing.

## 1. Generate an audit + value trace

The debug binary must be built with the `V15_TRACE_VALUES` diagnostic compiled
in (it is `eprintln!`-gated, so it works even under `SearchQuietGuard`):

```powershell
$exe = "$env:TEMP\rabuka_target_dbg\debug\bot_arena.exe"
Start-Process $exe -ArgumentList 'v15','v15','0','bp8_1YCV04','--games','3','--seed','11','--jobs','2','--audit',"$env:TEMP\va_bp8_1YCV04.jsonl",'--env','V15_TRACE_VALUES' -NoNewWindow -Wait -RedirectStandardOutput "$env:TEMP\va.out" -RedirectStandardError "$env:TEMP\va.err"
```

`--audit` writes decisions (chosen action/card, alternatives, view) to the JSONL;
`V15_TRACE_VALUES` writes up to 8 ranked root candidates with their
`total / live / dev / hand` decomposition to stderr.

## 2. Prefer the value-only blocks (no join needed)

```powershell
py -3 "$env:TEMP\valblocks.py" "$env:TEMP\v1_bp8_1YCV04.err" "$env:TEMP\vb_bp8_1YCV04.jsonl"
py -3 "$env:TEMP\read_vb.py" "$env:TEMP\vb_bp8_1YCV04.jsonl"
```

`valblocks.py` splits the `V15VAL` stream into one block per root decision by
the fact that totals decrease within a block; `top[0]` is the action v15
ranked best. This avoids the audit join entirely.

**Do not match `V15VAL idx=` to `chosen.parameters.card_index`.** The former
indexes `available_actions`, the latter indexes the hand/window — they are not
the same space, and joining on them silently pairs a card with another card's
value. `make_value_audit.py` is kept for provenance only; use `valblocks.py`
for any value claim.

## 3. Join them (provenance only — see warning above)

```powershell
py -3 "$env:TEMP\make_value_audit.py" "$env:TEMP\va_bp8_1YCV04.jsonl" "$env:TEMP\va.err" "$env:TEMP\va_joined.jsonl"
```

Each output line is one Main decision with the chosen action, its value (when
matched), the full ranked top-8, and the prompt state. Alignment is by decision
order and checked against `(turn, seat)`; mismatches are counted, never hidden.

## 4. Read moves and diff two runs

```powershell
py -3 "$env:TEMP\game_reader.py" "$env:TEMP\theft_base.jsonl" --game 5 --turn 5
py -3 "$env:TEMP\game_reader.py" "$env:TEMP\theft_base.jsonl" --diff "$env:TEMP\theft_arm.jsonl"
```

Prints chosen action/card, alternatives, and hand/stage/energy deltas. `--diff`
lines up decisions by `(game, turn, decision)` and prints only changed choices.
Add `--all` to include non-Main phases.

## 5. Cross-deck behaviour summary

```powershell
py -3 "$env:TEMP\deck_behavior.py" @("$env:TEMP\audit_A.jsonl","$env:TEMP\audit_B.jsonl")
py -3 "$env:TEMP\played_curve.py" "$env:TEMP\audit_A.jsonl"
```

`deck_behavior` reports action mix, plays, ability activations, choice/skip
counts and game length. `played_curve` reports the cost distribution of cards
actually played — useful for separating "deck curve" from "bot choice".

## 6. Quantify how close decisions were

```powershell
py -3 "$env:TEMP\value_margins.py" "$env:TEMP\v1_joined_A.jsonl" "$env:TEMP\v1_joined_B.jsonl"
```

Reports the median gap between the best and second-best *distinct* root action
(same type + card collapsed) and the fraction of valued decisions under 0.10.
This is the diagnostic for "is this a flat landscape where generic knobs can
only move noise?".

## 7. Verify an A/B independently

```powershell
py -3 "$env:TEMP\verify_ab.py"
```

Reads `arm_base_<arm>_<deck>.csv` and `.new` pairs, recomputes paired win rates
and exact McNemar p-values. Use it to confirm agent-reported numbers.

## Conventions

- Audit `chosen.parameters.card_index` indexes the hand/window at decision
  time; `resolved_card.card_no` names the card. Use both — a stale
  `resolved_card` can appear on some `SelectLiveCard` rows.
- The audit view exposes `own.hand`, `own.stage_left_center_right`, `own.energy`,
  `own.success`, but **not** the waitroom. Never conclude a recover-from-waitroom
  ability was wasted from an audit alone.
- `debug_note` on decision *N* describes the engine resolution of decision
  *N-1*. Read it as such.
- Diagnostic runs are for reading only. Never quote win rates from a run made
  with `V15_TRACE_VALUES` or `RUST_LOG` on.
