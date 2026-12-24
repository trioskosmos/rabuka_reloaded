# Documentation index

This directory accumulated a lot of audit and experiment history. Use this page
to find the current source of truth; do not delete dated reports just because
their numbers are old — several are the only record of *why* a rule exists.

## Start here

| Need | Go to |
|---|---|
| **Next Work Handoff (step-by-step runbook for Amiga 500, RAM, Trace-v2, and the Shared Rust+C Flat VM)** | **[NEXT_WORK_HANDOFF.md](NEXT_WORK_HANDOFF.md)** — start here to pick up the next task with exact files, commands, and done-criteria. |
| **ML / GPU Training & Evaluation Handoff** | **[HANDOFF_ML.md](../HANDOFF_ML.md)** — start here for `v15`/`v18`, `pair_residual_v2`, benchmarks, and plugging in trained models. |
| Current defect status | [FINDINGS.md](FINDINGS.md) — the canonical ledger. Everything else defers to it for OPEN/FIXED status. |
| **C port master plan (debug feature-gating for low RAM, parity, full conversion — the one ordered path)** | [C_PORT_MASTER_PLAN.md](C_PORT_MASTER_PLAN.md) — canonical work order for the C port, low-RAM compile-time feature profiles, trace-replay oracle, and full C conversion considerations. Rationale/IR worked examples: [ENGINE_STRATEGY.md](ENGINE_STRATEGY.md); oracle contract: [PARITY_HARNESS_DESIGN.md](PARITY_HARNESS_DESIGN.md); RAM measurements: `engine_c_wip/docs/RAM_AUDIT_2026-12-23.md` |
| Technical-debt backlog | [POST_TECH_DEBT.md](POST_TECH_DEBT.md) — the current programme (2026-12-16), successor to [TECH_DEBT.md](TECH_DEBT.md), which is closed at D202. |
| Working on tests | [TEST_AUDIT_PLAN.md](TEST_AUDIT_PLAN.md) (policy) + [TEST_AUDIT_BACKLOG.md](TEST_AUDIT_BACKLOG.md) (gaps/queue/history) and [engine/tests/WRITING_TESTS.md](../engine/tests/WRITING_TESTS.md) |
| Working on card data or the parser pipeline | [ADDING_AN_EXPANSION.md](ADDING_AN_EXPANSION.md) and [cards/ABILITY_DOCUMENTATION.md](../cards/ABILITY_DOCUMENTATION.md) |
| Engine performance measurements | [PERF_ENGINE_COMBINED.md](PERF_ENGINE_COMBINED.md) — the single current performance document |
| Hot-path audit (allocator/choice-cost measurements) | [HOT_PATH_AUDIT.md](HOT_PATH_AUDIT.md) — still cited by TECH_DEBT D38/D70 |
| Perf-review logging runbook | [PERF_REVIEW_LOGGING.md](PERF_REVIEW_LOGGING.md) |
| Ability dials (env-gated bot/choice knobs) | [ABILITY_DIALS.md](ABILITY_DIALS.md) |
| Parser pipeline history | [ABILITY_PIPELINE.md](ABILITY_PIPELINE.md) — historical (pre-parser-split); current structure is in cards/ability_extraction/ module docstrings |
| Jidou event-bus design | [JIDOU_EVENT_BUS.md](JIDOU_EVENT_BUS.md) |
| Trigger-gap worklist | [TRIGGER_GAP_WORKLIST.md](TRIGGER_GAP_WORKLIST.md) |
| QA triage Q349–Q363 | [QA_TRIAGE_Q349_Q363.md](QA_TRIAGE_Q349_Q363.md) |
| Bot solver design & active worklist | [MATH_SOLVER_DESIGN.md](MATH_SOLVER_DESIGN.md), [V15_GAP_WORKLIST.md](V15_GAP_WORKLIST.md), [BOT_STRATEGY.md](BOT_STRATEGY.md) |
| Web multiplayer / deck sharing | [WEB_MULTIPLAYER_ARCHITECTURE.md](WEB_MULTIPLAYER_ARCHITECTURE.md), [QR_DECK_SHARING.md](QR_DECK_SHARING.md) |
| Console ports | [3ds/VISUAL_DESIGN.md](3ds/VISUAL_DESIGN.md), `engine/PORTS.md`, `platforms/gba/output/GBA_PORT_NOTES.md` |
| CD-i port feasibility (2026-12-24 RAM math, emulators, skeleton state, Rust GBA ROM comparison, peer-era disc-console lessons) | [CDI_FEASIBILITY.md](CDI_FEASIBILITY.md) — dated assessment; note [C_PORT_MASTER_PLAN.md](C_PORT_MASTER_PLAN.md) §5.1 still marks CD-i deleted 2026-12-16 |
| **CD-i playable port — current state & blockers** (toolchain, BIOS, emulators, boot-disc blocker, guide inventory) | [CDI_PLAYABLE_STATUS.md](CDI_PLAYABLE_STATUS.md) — start here for the playable-disc effort |
| **Ultra-low-RAM hardware ladder & reality check** (Amiga 500 → 32X → Genesis → GB/NES → 2600, and why naive "1–2 KB" estimates break on full Loveca rules) | [ULTRA_LOW_RAM_LADDER.md](ULTRA_LOW_RAM_LADDER.md) |

## Generated — never hand-edit

Regenerate with `python cards/test_inventory.py` or `python cards/refresh.py`:

- [ABILITY_MATRIX.md](ABILITY_MATRIX.md)
- [ABILITY_FAMILIES.md](ABILITY_FAMILIES.md)
- [GROUP_TREE.md](GROUP_TREE.md)
- `engine/tests/TEST_COVERAGE.md`, `TEST_INVENTORY.md`, `TEST_INVENTORY.json`, `TEST_QUALITY.md`

## Closed audit / evidence archive (`docs/archive/`)

These carry measurements, retractions, and the reasoning behind current rules.
They are not status ledgers; check FINDINGS.md first.

- [archive/FINDINGS_CLOSED.md](archive/FINDINGS_CLOSED.md) — closed-incident long-form history split out of FINDINGS.md (P11, 2026-12-12); status still lives in FINDINGS.md
- [archive/EDGE_CASE_FINDINGS.md](archive/EDGE_CASE_FINDINGS.md) — weak-assertion and edge-case handover, including S11–S15 closure
- [archive/BP08_STATUS.md](archive/BP08_STATUS.md), [archive/PBLL02_ABILITY_REVIEW.md](archive/PBLL02_ABILITY_REVIEW.md), [archive/QA_TRIAGE_Q283_Q347.md](archive/QA_TRIAGE_Q283_Q347.md)
- [archive/PARSER_CONSOLIDATION_SWEEP.md](archive/PARSER_CONSOLIDATION_SWEEP.md), [archive/PARSER_ENGINE_COMPARISON.md](archive/PARSER_ENGINE_COMPARISON.md), [archive/PARSER_ENGINE_REWRITE_PLAN.md](archive/PARSER_ENGINE_REWRITE_PLAN.md)
- [archive/ENGINE_AUDIT_FINDINGS.md](archive/ENGINE_AUDIT_FINDINGS.md), [archive/ABILITIES_JSON_ENGINE_AUDIT.md](archive/ABILITIES_JSON_ENGINE_AUDIT.md)
- [archive/FIX_DESIGNS.md](archive/FIX_DESIGNS.md), [archive/EXPERIMENT_ARCHIVE.md](archive/EXPERIMENT_ARCHIVE.md), [archive/JIDOU_COMBINATION_WORK.md](archive/JIDOU_COMBINATION_WORK.md), [archive/TEST_SUITE_AUDIT_WORKLIST.md](archive/TEST_SUITE_AUDIT_WORKLIST.md)
- [archive/V7_GUIDE_GAP_ANALYSIS.md](archive/V7_GUIDE_GAP_ANALYSIS.md)
- [archive/PERF_ENGINE_OPTIMIZATION_CATALOG.md](archive/PERF_ENGINE_OPTIMIZATION_CATALOG.md) — explicitly superseded by [PERF_ENGINE_COMBINED.md](PERF_ENGINE_COMBINED.md)

## Bot research archive (`docs/archive/`)

- [archive/BOT_GAP_ANALYSIS.md](archive/BOT_GAP_ANALYSIS.md), [archive/BOT_LADDER.md](archive/BOT_LADDER.md), [archive/BOT_IMPROVEMENT_STRATEGY.md](archive/BOT_IMPROVEMENT_STRATEGY.md), [archive/BOT_NEXT_ARCHITECTURE.md](archive/BOT_NEXT_ARCHITECTURE.md)
- [archive/V8_IMPROVEMENT_LOG.md](archive/V8_IMPROVEMENT_LOG.md), [archive/V8_NEXT_METHODS.md](archive/V8_NEXT_METHODS.md)
- [archive/ALLOCATION_TARGETS.md](archive/ALLOCATION_TARGETS.md), [archive/RESEARCH_TCG_BOT_TECHNIQUES.md](archive/RESEARCH_TCG_BOT_TECHNIQUES.md), [archive/top_bots_gap_analysis.md](archive/top_bots_gap_analysis.md)

## Rule for adding a document

If it reports findings, put the status row in FINDINGS.md and link the detail
from there. If it generates output, mark it "generated" and wire it into
`cards/refresh.py` / `cards/test_inventory.py`. If it is a dated snapshot, put a
status line at the top saying so, and link it from this index.
