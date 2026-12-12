# Findings ledger (canonical)

**This is the single place to record and track defects.** Do not start a new
numbered family (`D#`, `F#`, `A#`, `PE#`, edge-case handover numbers, …) — add a
row to the **OPEN** table below, or close one. Detail docs are history; **status
lives here.**

Conventions:
- One row per defect. `ID` keeps the legacy label so old references still resolve.
- `Status`: `OPEN` · `MITIGATED` (engine works around a parse/runtime artifact) ·
  `FIXED` (with date) · `NON-DEFECT`/`DATA`/`COVERED` (recorded negative).
- `Where` points at long-form detail when it still exists. Otherwise the write-up
  is in `git log` / the fixing commit.

---

## OPEN

_No open rows._ The Q288/Q289 row that claimed no exercisable card pair was
**wrong and is CLOSED (2026-11-24)** — see the closed block below.

---


### Closed rows

_Closed-incident write-ups were archived to
[archive/FINDINGS_CLOSED.md](archive/FINDINGS_CLOSED.md) on 2026-12-12
(P11) to keep this ledger navigable. Search that file by ID/keyword;
(P11) to keep this ledger navigable. Search that file by ID/keyword;
status remains here. Archived section headings:

- Closed rows
- 「エネルギーカード1枚」 swept EVERY energy under the member (FOUND BY THE TRIGGER-GAP AUDIT, FIXED 2026-12-08)
- 「控え室に置かれるたび」 fired for the OPPONENT's card (FOUND BY THE REAL-DECK ARENA, FIXED 2026-12-08)
- 「控え室に置かれるたび」 accepted a card that never entered the waitroom (FOUND BY THE REAL-DECK ARENA, FIXED 2026-12-08)
- 「公開して手札に加える」 — in-place reveals drained to the waitroom (FOUND BY THE CONSERVATION GATE, FIXED 2026-12-07)
- Arena failure recipes lost `stage_area_index` through serde skip (TOOLING, FIXED 2026-12-07)
- Certification engine hashes were line-ending sensitive (TOOLING, FIXED 2026-12-07)
- `PL!SP-pb2-048-L` Distortion — 「このカード」 heart gate summed the whole zone (FIXED 2026-12-07)
- `PL!N-bp8-030-L` Stay — 「控え室からライブカード置き場に置かれたとき」 lost its destination (FIXED 2026-12-07)
- `PL!SP-pb2-046-L` Butterfly Wing — suppression applied to the whole live-start scan (FIXED 2026-12-07)
- `PL!S-bp5-010-N` / `PL!S-bp5-011-N` — 「相手のライブ開始時」 discarded, modifier applied at debut (FIXED 2026-12-07)
- Q295 / Q304 / Q305 / Q319 — a cost changed by 常時 is what later abilities see (FIXED 2026-11-24)
- Final QA batch — Q287, Q300, Q301, Q311, Q315, Q317, Q318, Q323, Q326, Q327, Q342, Q344, Q347
- Q306–Q308 — 渡辺曜's two-member 起動 (pinned 2026-11-24)
- Q288 / Q289 — trigger window IS exercisable (CLOSED 2026-11-24)
- Q291 — SELF CONTROL!! compared revealed COST, not revealed lives (FIXED 2026-11-24)
- Q312 / Q313 / Q314 / Q331 — DUO cards are ONE name (all FIXED 2026-11-24)
- CLOSED — detailed write-ups (evidence preserved)
- CLOSED
- Closed detail
- OSO — the optional self-to-deck-bottom offer was dropped (FIXED 2026-11-13)
- OZC — a discard-sourced optional cost did not ask, then did not move (FIXED 2026-11-13)
- DCV — an unpayable discard cost passed upfront validation (FIXED 2026-11-15)
- W10L — four 蓮ノ空 lives with dropped printed branches (FIXED 2026-11-15)
- CMC — the choice-delayed move left the 「そうしたとき」 flag false (FIXED 2026-11-15)
- W11 — six wrong BP08 encodings and five shared resolution gaps (FIXED 2026-11-17)
- SOR / DRE — the last two OPEN rows, closed by building the missing engine surface (FIXED 2026-11-18)
- Hardening cleanup (2026-11-20) — no live defect, recorded so it is not re-reported
- Refactoring pass (2026-11-20) — one live name-key defect, one dead API, one rejected claim
- Nuance sweep (2026-11-22) — five test-quality gaps FIXED
- STL — the settle loop spun on a decided game (FIXED 2026-11-22)
- Corpus-wide negative sweep (2026-11-22) — six checks, one defect, five negatives
- Parser semantic gate (FIXED 2026-11-24)
- UWG — an unrun guard: the Python wire-contract tests had no gate (FIXED 2026-11-22)
- DZM — the `drain_zero_may_decline` bucket was 61 rows and 37 of them were done (AUDIT FIXED, BUCKET CLOSED 2026-11-22)
- DRN — the drain-loop ratchet counted the correct sites too (FIXED 2026-11-22)
- DRN-1 — the 98 silent fallbacks: 76 were dead (FIXED 2026-11-22)
- D10 — a value list narrowed by a scalar (FIXED 2026-10-31)
- QA batch Q349–Q353 — baton price, same-cost deploy, empty-zone yell, standing recolour (2026-12-12)
- QA batch Q354–Q358 — surplus snapshot, yell-refresh timing, mutual cover, redebut lock, per-card watcher (2026-12-12)
- QA batch Q359–Q363 — constituent name choice, tie-max look, purged reveals, fixed take (2026-12-12)

_…plus the older closed families in the archive file._
