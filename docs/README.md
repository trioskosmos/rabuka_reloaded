# Documentation index

This directory accumulated a lot of audit and experiment history. Use this page
to find the current source of truth; do not delete dated reports just because
their numbers are old — several are the only record of *why* a rule exists.

## Start here

| Need | Go to |
|---|---|
| **ML / GPU Training & Evaluation Handoff** | **[HANDOFF_ML.md](../HANDOFF_ML.md)** — start here for `v15`/`v18`/`v19`, `pair_residual_v2`, benchmarks, and plugging in trained models. |
| Current defect status | [FINDINGS.md](FINDINGS.md) — the canonical ledger. Everything else defers to it for OPEN/FIXED status. |
| Working on tests | [TEST_AUDIT_PLAN.md](TEST_AUDIT_PLAN.md) and [engine/tests/WRITING_TESTS.md](../engine/tests/WRITING_TESTS.md) |
| Working on card data or the parser pipeline | [ADDING_AN_EXPANSION.md](ADDING_AN_EXPANSION.md) and [cards/ABILITY_DOCUMENTATION.md](../cards/ABILITY_DOCUMENTATION.md) |
| Engine performance measurements | [PERF_ENGINE_COMBINED.md](PERF_ENGINE_COMBINED.md) — the single current performance document |
| Bot solver design & active worklist | [MATH_SOLVER_DESIGN.md](MATH_SOLVER_DESIGN.md), [V15_GAP_WORKLIST.md](V15_GAP_WORKLIST.md), [BOT_STRATEGY.md](BOT_STRATEGY.md) |
| Web multiplayer / deck sharing | [WEB_MULTIPLAYER_ARCHITECTURE.md](WEB_MULTIPLAYER_ARCHITECTURE.md), [QR_DECK_SHARING.md](QR_DECK_SHARING.md) |
| Console ports | [3ds/VISUAL_DESIGN.md](3ds/VISUAL_DESIGN.md), `engine/PORTS.md`, `platforms/gba/output/GBA_PORT_NOTES.md` |

## Generated — never hand-edit

Regenerate with `python cards/test_inventory.py` or `python cards/refresh.py`:

- [ABILITY_MATRIX.md](ABILITY_MATRIX.md)
- [ABILITY_FAMILIES.md](ABILITY_FAMILIES.md)
- [GROUP_TREE.md](GROUP_TREE.md)
- `engine/tests/TEST_COVERAGE.md`, `TEST_INVENTORY.md`, `TEST_INVENTORY.json`, `TEST_QUALITY.md`

## Closed audit / evidence archive

These carry measurements, retractions, and the reasoning behind current rules.
They are not status ledgers; check FINDINGS.md first.

- [EDGE_CASE_FINDINGS.md](EDGE_CASE_FINDINGS.md) — weak-assertion and edge-case handover, including S11–S15 closure
- [BP08_STATUS.md](BP08_STATUS.md), [PBLL02_ABILITY_REVIEW.md](PBLL02_ABILITY_REVIEW.md)
- [PARSER_CONSOLIDATION_SWEEP.md](PARSER_CONSOLIDATION_SWEEP.md), [PARSER_ENGINE_COMPARISON.md](PARSER_ENGINE_COMPARISON.md), [PARSER_ENGINE_REWRITE_PLAN.md](PARSER_ENGINE_REWRITE_PLAN.md)
- [ENGINE_AUDIT_FINDINGS.md](ENGINE_AUDIT_FINDINGS.md), [ABILITIES_JSON_ENGINE_AUDIT.md](ABILITIES_JSON_ENGINE_AUDIT.md)
- [FIX_DESIGNS.md](FIX_DESIGNS.md), [EXPERIMENT_ARCHIVE.md](EXPERIMENT_ARCHIVE.md)
- [archive/V7_GUIDE_GAP_ANALYSIS.md](archive/V7_GUIDE_GAP_ANALYSIS.md)
- [PERF_ENGINE_OPTIMIZATION_CATALOG.md](PERF_ENGINE_OPTIMIZATION_CATALOG.md) — explicitly superseded by PERF_ENGINE_COMBINED.md

## Bot research (dated snapshots)

- [BOT_GAP_ANALYSIS.md](BOT_GAP_ANALYSIS.md), [BOT_LADDER.md](BOT_LADDER.md)
- [V8_IMPROVEMENT_LOG.md](V8_IMPROVEMENT_LOG.md), [V8_NEXT_METHODS.md](V8_NEXT_METHODS.md)
- [ALLOCATION_TARGETS.md](ALLOCATION_TARGETS.md), [RESEARCH_TCG_BOT_TECHNIQUES.md](RESEARCH_TCG_BOT_TECHNIQUES.md), [top_bots_gap_analysis.md](top_bots_gap_analysis.md)

## Rule for adding a document

If it reports findings, put the status row in FINDINGS.md and link the detail
from there. If it generates output, mark it "generated" and wire it into
`cards/refresh.py` / `cards/test_inventory.py`. If it is a dated snapshot, put a
status line at the top saying so, and link it from this index.
