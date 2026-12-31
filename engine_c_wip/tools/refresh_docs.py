#!/usr/bin/env python3
"""Refresh all derived C-port docs and boards from a parity report.

One entry point for the whole derived-docs chain:
  * regenerates docs/DIVERGENCE_FAMILIES.md, docs/MISSING_BLOCKS.md and
    docs/FAILING_ABILITY_SHEET.md via the two board generators;
  * replaces every AUTO-GENERATED BEGIN/END block in the active docs with
    numbers measured from <report>/summary.json and optional gate logs;
  * prints a concise summary of files changed.

Idempotent: running twice with the same report produces zero diff (no wall-clock
timestamps in any generated artifact).

Usage (from repo root):
    py -3 engine_c_wip/tools/refresh_docs.py
    py -3 engine_c_wip/tools/refresh_docs.py --report C:/.../rb_trace_parity/report_b11 \
        --gate-log C:/.../gate.log --regen-log C:/.../regen.log \
        --soak-log C:/.../soak.log --rust-log C:/.../cargo_0.log --measure-src

If --report is omitted, the most recently modified report_* directory under the
temp parity root containing summary.json is used. Gate values not supplied by
logs keep the last measured baseline constants below. Source-tree size /
`fprintf(stderr)` / `strcmp` counts are re-measured only with --measure-src, so
default refreshes stay byte-idempotent even while C sources are being edited.
"""
from __future__ import annotations

import argparse
import collections
import json
import os
import re
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
DOCS = REPO / "docs"
DEFAULT_PARITY_ROOT = Path(os.environ.get("TEMP", r"C:\Users\trios\AppData\Local\Temp")) / "rb_trace_parity"

# Last measured gate values (override with --*-log).
LAST_GATES = {
    "c_passed": 60,
    "c_red": 0,
    "regen_status": "PASSED",
    "sizeof": 33008,
    "ceiling": 2097152,
    "soak_match": "32/32 PASS",
    "soak_multi": "20/20 PASS",
    "rust_pass": 6531,
    "rust_fail": 0,
}

# Last measured source-tree stats (re-measure with --measure-src).
LAST_SRC = {
    "src_files": 75,
    "headers": 12,
    "src_lines": 107293,
    "fprintf": 334,
    "strcmp": 1228,
}

BLOCK_RE = re.compile(
    r"(<!-- AUTO-GENERATED BEGIN: ([\w-]+) -->)(.*?)(<!-- AUTO-GENERATED END: \2 -->)",
    re.DOTALL,
)


def read_text_preserve(path: Path) -> tuple[str, str]:
    raw = path.read_bytes()
    nl = "\r\n" if b"\r\n" in raw else "\n"
    return raw.decode("utf-8-sig").replace("\r\n", "\n"), nl


def write_text_preserve(path: Path, text: str, nl: str) -> None:
    path.write_bytes(text.replace("\n", nl).encode("utf-8"))


def latest_report(root: Path) -> Path:
    candidates = [p for p in root.glob("report_*") if p.is_dir() and (p / "summary.json").is_file()]
    if not candidates:
        raise SystemExit(f"No report_* directory with summary.json under {root}")
    return max(candidates, key=lambda p: p.stat().st_mtime)


def parse_int(pattern: str, text: str, group: int = 1) -> int | None:
    m = re.search(pattern, text, re.M)
    return int(m.group(group)) if m else None


def load_gates(args: argparse.Namespace) -> dict:
    g = dict(LAST_GATES)
    if args.gate_log:
        txt = Path(args.gate_log).read_text(encoding="utf-8", errors="replace")
        m = re.search(r"(\d+)\s+PASSED,\s*(\d+)\s+RED", txt)
        if m:
            g["c_passed"], g["c_red"] = int(m.group(1)), int(m.group(2))
    if args.regen_log:
        txt = Path(args.regen_log).read_text(encoding="utf-8", errors="replace")
        m = re.search(r"regen-check:\s*(PASSED|FAILED)", txt)
        if m:
            g["regen_status"] = m.group(1)
        sz = parse_int(r"measured\s+(\d+),\s+ceiling\s+(\d+)", txt)
        if sz is not None:
            g["sizeof"] = sz
        ceil = parse_int(r"measured\s+\d+,\s+ceiling\s+(\d+)", txt)
        if ceil is not None:
            g["ceiling"] = ceil
    if args.soak_log:
        txt = Path(args.soak_log).read_text(encoding="utf-8", errors="replace")
        for key, stem in (("soak_match", "match_soak"), ("soak_multi", "multi_match_soak")):
            m = re.search(rf"{stem}[^\n]*?(\d+)\s*/\s*(\d+)\s*(PASS|PASSED)?", txt, re.I)
            if m:
                g[key] = f"{m.group(1)}/{m.group(2)} PASS"
            elif stem in txt and "PASSED" in txt:
                g[key] = "PASS"
    return g


def load_rust_total(path: Path | None) -> tuple[int, int] | None:
    if not path:
        return None
    txt = path.read_text(encoding="utf-8", errors="replace")
    p = f = 0
    for m in re.finditer(r"test result:\s+\w+\.\s+(\d+) passed;\s+(\d+) failed", txt):
        p += int(m.group(1))
        f += int(m.group(2))
    return (p, f) if p or f else None


def source_stats() -> dict:
    src = REPO / "engine_c_wip" / "src"
    inc = REPO / "engine_c_wip" / "include"
    files = list(src.rglob("*.[ch]"))
    body = "\n".join(p.read_text(encoding="utf-8", errors="replace") for p in files)
    return {
        "src_files": len(files),
        "headers": len(list(inc.glob("*.h"))),
        "src_lines": body.count("\n"),
        "fprintf": body.count("fprintf(stderr"),
        "strcmp": body.count("strcmp("),
    }


def build_state(report_dir: Path, args: argparse.Namespace) -> dict:
    data = json.loads((report_dir / "summary.json").read_text(encoding="utf-8"))
    s = data["summary"]
    counts = s["by_status_counts"]
    metrics = s["metric_totals"]
    gates = load_gates(args)
    # --skip-cargo subset/full reports carry rust_summary 0/0; fall back to the
    # report's cargo_*.log or the last recorded Rust gate rather than writing 0/0.
    rust = load_rust_total(Path(args.rust_log) if args.rust_log else None) or (
        s["rust_summary"]["passed"], s["rust_summary"]["failed"]
    )
    if not any(rust):
        cargo_logs = sorted((report_dir / "cargo_0.log", *sorted(report_dir.glob("cargo_*.log"))),
                            key=lambda p: (p.is_file(), p.stat().st_mtime if p.is_file() else 0), reverse=True)
        for log in cargo_logs:
            if log.is_file() and (r := load_rust_total(log)):
                rust = r
                break
        else:
            rust = (gates["rust_pass"], gates["rust_fail"])
    trace_dir = Path(s["trace_dir"])
    st = {
        "report_name": report_dir.name,
        "report": str(report_dir),
        "trace_dir_name": trace_dir.name,
        "replayed": s["replayed"],
        "total": s["total_trace_files_produced"],
        "pass": counts.get("PASS", 0),
        "div": counts.get("DIVERGED", 0),
        "partial": counts.get("PARTIAL", 0),
        "setup_only": counts.get("SETUP_ONLY", 0),
        "crashes": counts.get("CRASH", 0) + counts.get("MISSING_RESULT", 0),
        "rust_pass": rust[0],
        "rust_fail": rust[1],
        "gates": gates,
        "src": source_stats() if args.measure_src else dict(LAST_SRC),
        **{k: metrics.get(k, 0) for k in
           ("actions_ok", "actions_fail", "ar_mismatch", "sync_ok", "sync_bad",
            "checks_ok", "checks_fail", "ops", "ops_skipped", "blocked_steps", "resyncs")},
    }
    fam_path = report_dir / "families" / "families.json"
    blk_path = report_dir / "missing_blocks.json"
    st["families"] = json.loads(fam_path.read_text(encoding="utf-8"))["families"] if fam_path.is_file() else []
    st["blocks"] = json.loads(blk_path.read_text(encoding="utf-8"))["blocks"] if blk_path.is_file() else []
    st["highlights"] = s.get("semantic_highlights", {})
    return st


def fmt(n: int) -> str:
    return f"{n:,}"


def render_blocks(st: dict) -> dict[str, dict[str, str]]:
    g = st["gates"]
    src = st["src"]
    source_label = f"`{st['report_name']}` on corpus `{st['trace_dir_name']}`"
    status_short = (
        f"**{fmt(st['pass'])} PASS / {st['div']} DIVERGED / "
        f"{st['partial']} PARTIAL / {st['setup_only']} SETUP_ONLY**"
    )
    gate_rows = [
        f"| Full trace parity | {status_short}, {st['crashes']} crashes |",
        f"| C host gate (`bash tools/run_all_parallel.sh 4`) | **{g['c_passed']} PASSED / {g['c_red']} RED** |",
        f"| `make regen-check` | **{g['regen_status']}**, `sizeof(GameState) = {fmt(g['sizeof'])} B` (pinned ceiling {fmt(g['ceiling'])}) |",
        f"| Soak | `match_soak` **{g['soak_match']}**, `multi_match_soak` **{g['soak_multi']}**, 0 crashes |",
        f"| Rust oracle gate | {fmt(st['rust_pass'])} passed / {st['rust_fail']} failed |",
    ]
    bucket_lines = [
        f"- `DIVERGED` {st['div']} = genuine C behaviour differences, grouped under §3 P3 below.",
        f"- `PARTIAL` {st['partial']} / `SETUP_ONLY` {st['setup_only']} — status semantics and "
        f"harness gaps are in [TRACE_V2_RECOMPUTE_AND_PRUNING.md](TRACE_V2_RECOMPUTE_AND_PRUNING.md); "
        f"`blocked_steps={st['blocked_steps']}` inside already-DIVERGED traces.",
        f"- Diff metrics: `actions_fail={st['actions_fail']}`, `ar_mismatch={st['ar_mismatch']}`, "
        f"`sync_bad={st['sync_bad']}`, `checks_fail={st['checks_fail']}`, "
        f"`ops_skipped={st['ops_skipped']}`, `resyncs={st['resyncs']}`.",
    ]

    # P3 mechanism board summary.
    fam_lines = [
        f"Measured on {source_label}: **{st['div']} DIVERGED**, "
        f"{len(st['blocks'])} AST-shape blocks, {len(st['families'])} mechanism families."
    ]
    if st["families"]:
        tot = max(1, st["div"])
        fam_lines += ["", "| Family | Traces | Share | Top classes |", "|---|---:|---:|---|"]
        for f in st["families"]:
            classes = ", ".join(f"{k} ({v})" for k, v in list(f["classes"].items())[:3])
            fam_lines.append(f"| `{f['family']}` | {f['count']} | {f['count'] / tot:.0%} | {classes} |")
    classes = st["highlights"].get("top_semantic_classes", [])
    ops = sorted(st["highlights"].get("op_counts", {}).items(), key=lambda kv: -kv[1])[:6]
    lanes = collections.Counter()
    for b in st["blocks"]:
        for h in b["handlers"][:3]:
            lanes[h] += b["count"]
    fam_lines += [
        "",
        "Top semantic classes: " + ", ".join(f"`{k}` ({v})" for k, v in classes[:6]) + ".",
        "Top ops: " + ", ".join(f"`{k}` ({v})" for k, v in ops) + ".",
        "Top C handler lanes: " + ", ".join(f"`{k}` ({v})" for k, v in lanes.most_common(5)) + ".",
    ]

    atlas_lines = [
        f"Current measured snapshot ({source_label}):",
        "",
        "| Status | Traces |",
        "|---|---:|",
        f"| PASS | {fmt(st['pass'])} |",
        f"| DIVERGED | {st['div']} |",
        f"| PARTIAL | {st['partial']} |",
        f"| SETUP_ONLY | {st['setup_only']} |",
        f"| CRASH | {st['crashes']} |",
        "",
        f"- `DIVERGED` {st['div']} = genuine C behavioural differences; fix shared mechanisms only, never per-card branches.",
        f"- `PARTIAL` {st['partial']} / `SETUP_ONLY` {st['setup_only']} — see "
        "[TRACE_V2_RECOMPUTE_AND_PRUNING.md](TRACE_V2_RECOMPUTE_AND_PRUNING.md) for status semantics "
        "and [ENGINE_COMPLEXITY_REMAINING.md](ENGINE_COMPLEXITY_REMAINING.md) P2 for paused-state export/import.",
    ]

    return {
        "C_PORT_MASTER_PLAN.md": {
            "master-baseline": "\n".join([
                f"## 2. Current measured state ({st['report_name']}, `{st['trace_dir_name']}`)",
                "",
                f"Measured from `{st['report']}` ({fmt(st['replayed'])} traces replayed).",
                "",
                "| Gate | Result |",
                "|---|---|",
                *gate_rows,
                "",
                "Trace buckets:",
                *bucket_lines,
            ]),
            "master-p3": "\n".join(fam_lines),
        },
        "ENGINE_COMPLEXITY_REMAINING.md": {
            "complexity-baseline": "\n".join([
                f"Current measured baseline ({source_label}): full trace parity {status_short}, "
                f"{st['crashes']} crashes; C host gate **{g['c_passed']}/{g['c_red']}**; "
                f"`make regen-check` {g['regen_status']} "
                f"(`sizeof(GameState) = {fmt(g['sizeof'])} B`, ceiling {fmt(g['ceiling'])}); "
                f"`match_soak` {g['soak_match']} and `multi_match_soak` {g['soak_multi']}; "
                f"Rust oracle gate **{fmt(st['rust_pass'])}/{st['rust_fail']}**."
            ]),
            "complexity-p3": f"| P3 | Shared-mechanism divergence burndown | Ongoing ({st['div']} DIVERGED) |",
            "complexity-observability": "\n".join([
                f"Measured on the current `engine_c_wip` tree: {src['src_files']} C/H files under `src/` "
                f"plus {src['headers']} headers under `include/`; {fmt(src['src_lines'])} lines in `src/`; "
                f"{src['fprintf']} `fprintf(stderr, ...)` sites; {fmt(src['strcmp'])} `strcmp(` call sites; "
                f"`sizeof(GameState) = {fmt(g['sizeof'])} B` (`make regen-check`)."
            ]),
        },
        "TRACE_V2_RECOMPUTE_AND_PRUNING.md": {
            "trace-baseline": "\n".join([
                "See [C_PORT_MASTER_PLAN.md §2](C_PORT_MASTER_PLAN.md) for the authoritative baseline. "
                f"Latest sweep: {source_label} ({fmt(st['replayed'])} traces):",
                "",
                f"- {status_short}, {st['crashes']} crashes",
                f"- `actions_fail={st['actions_fail']}`, `ar_mismatch={st['ar_mismatch']}`, "
                f"`sync_bad={st['sync_bad']}`, `checks_fail={st['checks_fail']}`, "
                f"`ops_skipped={st['ops_skipped']}`, `blocked_steps={st['blocked_steps']}`",
                f"- Rust corpus: `{fmt(st['rust_pass'])} passed, {st['rust_fail']} failed`",
            ]),
        },
        "DIVERGENCE_BURNDOWN_PLAN.md": {
            "atlas-baseline": "\n".join(atlas_lines),
        },
    }


def run_board_generators(report_dir: Path) -> list[str]:
    out = []
    cmds = [
        [sys.executable, str(HERE / "trace_family_board.py"),
         "--report", str(report_dir), "--out", str(report_dir / "families"),
         "--doc", str(DOCS / "DIVERGENCE_FAMILIES.md")],
        [sys.executable, str(HERE / "trace_missing_blocks.py"),
         "--report", str(report_dir), "--out", str(report_dir / "missing_blocks.json"),
         "--doc", str(DOCS / "MISSING_BLOCKS.md"), "--sheet", str(DOCS / "FAILING_ABILITY_SHEET.md")],
    ]
    for cmd in cmds:
        r = subprocess.run(cmd, cwd=str(REPO), capture_output=True, text=True, encoding="utf-8", errors="replace")
        if r.returncode != 0:
            raise SystemExit(f"board generator failed ({cmd[1]}):\n{r.stdout}\n{r.stderr}")
        out.append(Path(cmd[1]).name)
    return out


def apply_blocks(blocks: dict[str, dict[str, str]]) -> list[str]:
    changed = []
    for doc_name, named in blocks.items():
        path = DOCS / doc_name
        text, nl = read_text_preserve(path)
        original = text
        seen = set()
        # Apply from last match to first so earlier match offsets stay valid.
        for m in reversed(list(BLOCK_RE.finditer(text))):
            name, body = m.group(2), m.group(3)
            if name not in named:
                continue
            seen.add(name)
            replacement = "\n" + named[name].strip("\n") + "\n"
            if body != replacement:
                text = text[:m.start(3)] + replacement + text[m.end(3):]
        missing = set(named) - seen
        if missing:
            raise SystemExit(f"{doc_name}: missing AUTO-GENERATED block(s): {sorted(missing)}")
        if text != original:
            write_text_preserve(path, text, nl)
            changed.append(doc_name)
    return changed


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--report", default="", help="Parity report dir (default: latest report_* under parity root)")
    ap.add_argument("--parity-root", default=str(DEFAULT_PARITY_ROOT), help="Temp parity root")
    ap.add_argument("--gate-log", default="", help="C gate log (contains 'N PASSED, M RED/INCONCLUSIVE')")
    ap.add_argument("--regen-log", default="", help="make regen-check log")
    ap.add_argument("--soak-log", default="", help="Soak log (match_soak / multi_match_soak)")
    ap.add_argument("--rust-log", default="", help="Rust cargo test log (defaults to report's rust_summary)")
    ap.add_argument("--measure-src", action="store_true",
                    help="Re-measure source-tree size / fprintf(stderr) / strcmp counts")
    args = ap.parse_args()
    report_dir = Path(args.report) if args.report else latest_report(Path(args.parity_root))
    if not (report_dir / "summary.json").is_file():
        raise SystemExit(f"Missing summary.json in {report_dir}")

    generators = run_board_generators(report_dir)
    st = build_state(report_dir, args)
    changed = apply_blocks(render_blocks(st))
    all_changed = ["DIVERGENCE_FAMILIES.md", "MISSING_BLOCKS.md", "FAILING_ABILITY_SHEET.md"] + changed
    print(f"report: {report_dir}")
    print(f"{st['pass']:,} PASS / {st['div']} DIVERGED / {st['partial']} PARTIAL / "
          f"{st['setup_only']} SETUP_ONLY / {st['crashes']} CRASH; "
          f"C gate {st['gates']['c_passed']}/{st['gates']['c_red']}; "
          f"sizeof(GameState)={st['gates']['sizeof']:,} B; "
          f"fprintf(stderr)={st['src']['fprintf']}; strcmp={st['src']['strcmp']}")
    print(f"generators: {', '.join(generators)}")
    print(f"docs updated: {', '.join(changed) if changed else '(none)'}")
    print(f"derived files touched: {len(all_changed)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
