# Parity corpus (ENGINE_STRATEGY §5.2)

Scripts and decks for the Rust/C differential oracle. The contract is
`docs/PARITY_HARNESS_DESIGN.md`; the differ is `tools/parity_harness.py`.

```
tools/parity/
  decks/    deck files (QTY CARD_NO; order is the deal order in dump mode)
  scripts/  one action per line: rps, attacker, mulligan skip, play, pass,
            end_turn, set_live, confirm_live, skip_live, answer, skip
            (# comments)
  run_parity.ps1   run one script through both engines and diff
  run_parity.sh    the same, [SCRIPT] [DECK1] [DECK2]
```

Run one script:

```powershell
powershell -File tools/parity/run_parity.ps1 -Script 02_two_plays
```

Gated in CI (must diff identical): `01_ceremony_pass`, `02_two_plays`,
`04_select_card`, `05_stage_position` (the last two on `choice_mirror`).
Recorded open divergences, not gated: `03_live_turn`
(`live_mirror`; waitroom order after a live) and `06_optional_cost`
(`choice_mirror`; an answered optional hand-cost is not paid). See
`docs/PARITY_HARNESS_DESIGN.md` section 10.

Exit code 0 means both dumps are identical (`parity_harness: N records
identical`); 1 prints the first diverging field; 2 means a malformed dump.

Adding a case: drop a new script in `scripts/` (and a deck in `decks/` if it
needs a different one) and run it. Keep the first cases choice-free; choice
answering has no Rust mapping yet (`answer` is C-only).

CI: `.github/workflows/parity-tests.yml` runs both scripts on a
**windows-latest** runner with MSYS2. That is the only configuration this repo
has verified: the C Makefile links with the MinGW-only `-Wl,--stack` flag and
every C sweep so far ran under MSYS2.
