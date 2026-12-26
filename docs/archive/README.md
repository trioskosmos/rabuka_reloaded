# Archived engineering documents

Superseded / dated documents kept only for historical evidence and line-number
citations from `COMPLAINTS.md`. **Do not use these as a work order.** Status and
the active path forward live in:

- [NEXT_WORK_HANDOFF.md](../NEXT_WORK_HANDOFF.md) — active biggest-targets-first roadmap
- [C_PORT_MASTER_PLAN.md](../C_PORT_MASTER_PLAN.md) — canonical C-port RAM plan
- [TRACE_V2_RECOMPUTE_AND_PRUNING.md](../TRACE_V2_RECOMPUTE_AND_PRUNING.md) — Trace-v2 oracle & semantic analysis
- [FINDINGS.md](../FINDINGS.md) — Rust defect ledger; `COMPLAINTS.md` — C/architecture complaint ledger

| Archived file | Why retired |
|---|---|
| `PORT_STATUS.md` | Chronological 2026-12-16..24 journal; newer entries are at the bottom and many "still open" lines were later fixed. 216 KB of superseded status. |
| `LOWRAM_PROFILE.md` | Historical low-RAM census / knob reference; stale claims already corrected inline; forward gating is `include/rb_features.h`. |
| `DESIGN_AUDIT.md` | Complexity audit and J1–J4 judge verdicts; adopted sequence folded into `C_PORT_MASTER_PLAN.md`. |
| `PARITY_HARNESS_DESIGN.md` | Legacy 8-script parity harness contract; Trace-v2 (`engine_c_wip/tools/run_rust_trace_parity.py`) is the behavioral oracle. |
| `ULTRA_LOW_RAM_LADDER.md` | Dated hardware feasibility assessment; measured Genesis facts are in `NEXT_WORK_HANDOFF.md`. |
| `C_PORT_DESIGN_HISTORY.md` | Full 2026-12-26 design rationale for R0–R7 ("Rust truth / Verified C confusion / Target C shape / Strangler steps"), moved verbatim out of the active master plan so active status has one source of truth. |
| `HANDOFF_20261226.md` | Dated 2026-12-26 work order with the 4,662/332 and 4,619/375 epoch numbers and T0–T5 ranking; superseded by `../NEXT_WORK_HANDOFF.md`. |
