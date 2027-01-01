#!/usr/bin/env python3
"""Run existing Rust tests with RABUKA_TRACE_DIR set and replay their traces in C.

No Rust test files are edited: TestGame's tracer (engine/tests/helpers/trace.rs)
records pre-action SYNC snapshots (fixture/direct state pokes) and engine action
ops (`A ...`) with post-action expected state blocks. C (`tools/trace_replay.c`)
executes the action ops on live C state and compares its own live canonical dump
against Rust's expected state WITHOUT importing it (except explicit `SYNC`
blocks, and counted resyncs after a recorded divergence so later steps still run).

Typical usage (from repo root or engine_c_wip):
    py -3 engine_c_wip/tools/run_rust_trace_parity.py --filter ability_ --limit 200
    py -3 engine_c_wip/tools/run_rust_trace_parity.py --filter llcg_bridge --limit 100
    py -3 engine_c_wip/tools/run_rust_trace_parity.py --skip-cargo --trace-dir C:/... --out C:/...

Statuses reported per trace file:
    PASS       >=1 verified action block, zero state/AR/check diffs, zero skipped ops.
    DIVERGED   >=1 live C post-action state diff, AR mismatch, sync round-trip diff, or check diff.
    PARTIAL    no diffs, but some ops could not be executed by C (or cards failed to load).
    SETUP_ONLY trace contained fixture setup / syncs only (no verified engine transition).
    CRASH      C crashed (or failed to open) replaying this trace.

Outputs <out>/summary.json and <out>/report.md and prints a compact summary.
"""
from __future__ import annotations

import argparse
import collections
import json
import os
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
ENGINE_DIR = REPO / "engine"
C_DIR = REPO / "engine_c_wip"
MSYS_BASH = Path(r"C:\devkitPro\msys2\usr\bin\bash.exe")
MSYS_BIN = Path(r"C:\devkitPro\msys2\usr\bin")
MSYS_TMP_CACHE = Path(r"C:\devkitPro\msys2\tmp\rb_test_cache")


def _cache_dir() -> Path:
    """Cache directory for the shared test DLL + trace_replay.exe.

    Honors the same ``RB_TEST_CACHE`` contract as tools/run_one_suite.sh and
    tools/run_all_parallel.sh so parallel crew threads can each point at their
    own cache (an MSYS path like /tmp/rb_test_cache_DIVA maps to
    C:\\devkitPro\\msys2\\tmp\\rb_test_cache_DIVA).
    """
    raw = os.environ.get("RB_TEST_CACHE", "").strip()
    if not raw:
        return MSYS_TMP_CACHE
    p = raw.replace("\\", "/")
    if len(p) >= 2 and p[1] == ":":
        return Path(p)
    if p.startswith("/tmp/"):
        return Path(r"C:\devkitPro\msys2\tmp") / p[len("/tmp/"):]
    return Path(p)


DEFAULT_CARGO_TARGET = Path(os.environ.get("TEMP", r"C:\Users\trios\AppData\Local\Temp")) / "rabuka_target"


def win_to_msys(p: Path) -> str:
    s = str(p.resolve()).replace("\\", "/")
    if len(s) >= 2 and s[1] == ":":
        s = "/" + s[0].lower() + s[2:]
    return s


def run_c_build(log_path: Path) -> None:
    """Build C library + shared DLL + trace_replay inside MSYS2 login shell.

    The engine has a single native AST executor (flat_isa retired).
    """
    cache = _cache_dir()
    objs = (
        'OBJS=$(ls src/ability/*.o src/ability/condition/*.o src/ability/choice/*.o '
        'src/ability/effects/*.o src/core/*.o src/core/generated/*.o '
        'src/game/*.o src/turn/*.o src/*.o 2>/dev/null | grep -v "src/main\\.o$"); '
    )
    dll = (
        'cc -shared -o "$CACHE_WIN/rabuka.dll" $OBJS '
        '-Wl,--out-implib,"$CACHE_WIN/librabuka.a" -Wl,--export-all-symbols'
    )
    replay = (
        'cc -std=c11 -O1 -Wall -Iinclude -Isrc -Isrc/core/generated tools/trace_replay.c '
        '-Wl,--stack,33554432 -o "$CACHE_WIN/trace_replay.exe" "$CACHE_WIN/librabuka.a"'
    )
    cache_setup = (
        f'CACHE_DIR="{win_to_msys(cache)}"; CACHE_WIN=$(cygpath -m "$CACHE_DIR"); '
        'mkdir -p "$CACHE_DIR"; '
    )
    cmd = (
        "set -e; "
        f"cd {win_to_msys(C_DIR)}; "
        "make -j6 all; "
        + cache_setup + objs +
        'need=0; if [ ! -f "$CACHE_DIR/rabuka.dll" ] || [ ! -f "$CACHE_DIR/librabuka.a" ]; then need=1; '
        'else for o in $OBJS; do if [ "$o" -nt "$CACHE_DIR/rabuka.dll" ]; then need=1; break; fi; done; fi; '
        f'if [ "$need" = "1" ]; then {dll}; fi; '
            + replay
        )
    with log_path.open("wb") as f:
        r = subprocess.run([str(MSYS_BASH), "-lc", cmd], stdout=f, stderr=subprocess.STDOUT)
    if r.returncode != 0:
        tail = log_path.read_text(encoding="utf-8", errors="replace")[-6000:]
        raise RuntimeError(f"C build failed (exit {r.returncode}):\n{tail}")


def parse_kv(s: str) -> dict[str, int]:
    out = {}
    for m in re.finditer(r"(\w+)=(-?\d+)", s):
        out[m.group(1)] = int(m.group(2))
    return out


def invoke_replay(exe: Path, files: list[Path], work_dir: Path, tag: str, extra: list[str]):
    """Run one C replay process on `files`. Returns (results_by_path, diffs_by_path, proc_rc)."""
    manifest = work_dir / f"manifest_{tag}.txt"
    manifest.write_text("\n".join(str(p.resolve()) for p in files) + "\n", encoding="utf-8")
    out_f = work_dir / f"replay_{tag}.out"
    err_f = work_dir / f"replay_{tag}.err"
    env = os.environ.copy()
    env["PATH"] = str(MSYS_BIN) + os.pathsep + env.get("PATH", "")
    cmd = [str(exe), "--manifest", str(manifest)] + extra
    with out_f.open("wb") as fo, err_f.open("wb") as fe:
        try:
            r = subprocess.run(cmd, cwd=str(C_DIR), stdout=fo, stderr=fe, env=env, timeout=600)
            rc = r.returncode
        except subprocess.TimeoutExpired:
            rc = -9999
    results: dict[str, dict] = {}
    diffs: dict[str, list[str]] = collections.defaultdict(list)
    for line in out_f.read_text(encoding="utf-8", errors="replace").splitlines():
        if line.startswith("RESULT\t"):
            parts = line.split("\t")
            if len(parts) >= 4:
                results[parts[1]] = {"status": parts[2], **parse_kv(parts[3])}
        elif line.startswith("DIFF\t"):
            parts = line.split("\t", 2)
            if len(parts) == 3 and len(diffs[parts[1]]) < 50:
                diffs[parts[1]].append(parts[2])
    for p in files:
        k = str(p.resolve())
        # C prints the manifest path string verbatim; index by resolved equivalence too.
        if k not in results:
            for rk, rv in list(results.items()):
                if Path(rk).resolve() == p.resolve():
                    results[k] = rv
                    if rk in diffs:
                        diffs[k].extend(diffs.pop(rk))
                    break
    return results, diffs, rc


def replay_batch(exe: Path, files: list[Path], work_dir: Path, extra: list[str],
                 chunk_size: int = 50):
    """Replay all `files` with recursive crash isolation. Returns (results, diffs, crashes)."""
    results: dict[str, dict] = {}
    diffs: dict[str, list[str]] = collections.defaultdict(list)
    crashes: dict[str, int] = {}
    counter = [0]

    def rec(chunk: list[Path]):
        counter[0] += 1
        tag = f"{counter[0]}_{len(chunk)}"
        res, dif, rc = invoke_replay(exe, chunk, work_dir, tag, extra)
        got_keys = set()
        for p in chunk:
            k = str(p.resolve())
            if k in res:
                results[k] = res[k]
                if k in dif:
                    diffs[k].extend(dif[k])
                got_keys.add(k)
        missing = [p for p in chunk if str(p.resolve()) not in got_keys]
        if not missing:
            return
        if len(chunk) == 1:
            crashes[str(missing[0].resolve())] = rc
            return
        mid = len(chunk) // 2
        rec(chunk[:mid])
        rec(chunk[mid:])

    chunk_size = max(1, chunk_size)
    for i in range(0, len(files), chunk_size):
        rec(files[i : i + chunk_size])
    return results, diffs, crashes


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--filter", action="append", dest="filters", default=[],
                    help="cargo test filter substring (repeatable). Default: none (whole suite -- can be slow).")
    ap.add_argument("--limit", type=int, default=0, help="Max trace files to replay (0 = all).")
    ap.add_argument("--trace-list", default="",
                    help="Replay only traces whose stem matches a line/glob in this file (one per line, "
                         "# comments allowed). Use with --skip-cargo for fast family iteration.")
    ap.add_argument("--threads", type=int, default=8, help="Rust libtest --test-threads value.")
    ap.add_argument("--trace-dir", default="", help="Directory for .trace files (fresh by default).")
    ap.add_argument("--out", default="", help="Directory for summary.json and report.md.")
    ap.add_argument("--skip-cargo", action="store_true", help="Replay existing traces in --trace-dir.")
    ap.add_argument("--build-c", action="store_true", help="Force rebuild of C lib/DLL/trace_replay.")
    ap.add_argument("--no-resync", action="store_true", help="Do not resync C after a failed action block.")
    ap.add_argument("--no-flat-isa", action="store_true",
                    help="Deprecated no-op: the engine has only the native AST executor.")
    ap.add_argument("--cargo-timeout", type=int, default=3600)
    ap.add_argument("--chunk-size", type=int, default=50,
                    help="Traces per replay process (default 50; 1 isolates each trace — order-leak diagnosis).")
    args = ap.parse_args()

    stamp = time.strftime("%Y%m%d_%H%M%S")
    base_tmp = Path(os.environ.get("TEMP", r"C:\Users\trios\AppData\Local\Temp")) / "rb_trace_parity"
    base_tmp.mkdir(parents=True, exist_ok=True)

    trace_dir = Path(args.trace_dir) if args.trace_dir else (base_tmp / f"traces_{stamp}_{os.getpid()}")
    out_dir = Path(args.out) if args.out else (base_tmp / f"report_{stamp}")
    out_dir.mkdir(parents=True, exist_ok=True)
    trace_dir.mkdir(parents=True, exist_ok=True)
    work_dir = out_dir / "work"
    work_dir.mkdir(parents=True, exist_ok=True)

    # 1. Build C replayer (always build on first run so source edits take effect).
    cache = _cache_dir()
    exe = cache / "trace_replay.exe"
    def newest_engine_source() -> float:
        newest = 0.0
        for sub in ("src", "include", "tools"):
            for p in (C_DIR / sub).rglob("*"):
                if p.suffix in (".c", ".h") and p.is_file():
                    newest = max(newest, p.stat().st_mtime)
        return newest
    if (args.build_c or not exe.exists()
            or not (cache / "rabuka.dll").exists()
            or newest_engine_source() > exe.stat().st_mtime):
        print("Building C library/DLL/trace_replay in MSYS2...", flush=True)
        run_c_build(work_dir / "c_build.log")
    exe = cache / "trace_replay.exe"
    if not exe.exists():
        raise SystemExit(f"trace_replay.exe not found at {exe}")

    rust_summary = {"passed": 0, "failed": 0, "exit_code": None, "commands": []}
    rust_failed_names: set[str] = set()

    # 2. Generate traces with Rust tests (unmodified test bodies).
    if not args.skip_cargo:
        for old in trace_dir.glob("*.trace"):
            old.unlink()
        env = os.environ.copy()
        env["CARGO_TARGET_DIR"] = env.get("CARGO_TARGET_DIR") or str(DEFAULT_CARGO_TARGET)
        # Force the known-good temp target dir unless user explicitly set one outside OneDrive/root.
        env["CARGO_TARGET_DIR"] = str(DEFAULT_CARGO_TARGET)
        env["RABUKA_TRACE_DIR"] = str(trace_dir.resolve())
        env.pop("RUST_LOG", None)
        filters = args.filters or []
        cmds = []
        if filters:
            for f in filters:
                cmds.append(["cargo", "test", "--tests", f, "--", f"--test-threads={args.threads}"])
        else:
            cmds.append(["cargo", "test", "--tests", "--", f"--test-threads={args.threads}"])
        rust_summary["commands"] = [" ".join(c) for c in cmds]
        for ci, cmd in enumerate(cmds):
            log_p = out_dir / f"cargo_{ci}.log"
            print(f"Running trace generation: {cmd} (log: {log_p})", flush=True)
            t0 = time.time()
            with log_p.open("wb") as f:
                r = subprocess.run(cmd, cwd=str(ENGINE_DIR), env=env, stdout=f, stderr=subprocess.STDOUT,
                                   timeout=args.cargo_timeout)
            dt = time.time() - t0
            rust_summary["exit_code"] = r.returncode
            txt = log_p.read_text(encoding="utf-8", errors="replace")
            for m in re.finditer(r"test result:\s+\w+\.\s+(\d+) passed;\s+(\d+) failed", txt):
                rust_summary["passed"] += int(m.group(1))
                rust_summary["failed"] += int(m.group(2))
            for m in re.finditer(r"^\s*(\S+)\s+\.\.\.\s+FAILED\s*$", txt, re.M):
                rust_failed_names.add(m.group(1))
            print(f"  finished in {dt:.1f}s exit={r.returncode}; "
                  f"passed={rust_summary['passed']} failed={rust_summary['failed']}", flush=True)

    # 3. Replay traces in C.
    files = sorted(trace_dir.glob("*.trace"))
    total_files = len(files)
    if args.trace_list:
        import fnmatch
        pats = []
        for ln in Path(args.trace_list).read_text(encoding="utf-8").splitlines():
            ln = ln.strip()
            if ln and not ln.startswith("#"):
                pats.append(ln[:-6] if ln.endswith(".trace") else ln)
        if not pats:
            raise SystemExit(f"--trace-list {args.trace_list} has no entries")
        files = [p for p in files if any(fnmatch.fnmatch(p.stem, pat) for pat in pats)]
        print(f"Trace list {args.trace_list}: {len(files)} matching trace files of {total_files}", flush=True)
    if args.limit > 0:
        files = files[: args.limit]
    print(f"Replaying {len(files)} trace files (of {total_files} produced) in C...", flush=True)
    extra = ["--verbose"] if os.environ.get("TR2_VERBOSE") == "1" else []
    if args.no_resync:
        extra.append("--no-resync")
    results, diffs, crashes = replay_batch(exe, files, work_dir, extra, args.chunk_size)
    print(f"Replay done: {len(results)} results, {len(crashes)} crashes.", flush=True)

    # 4. Aggregate.
    by_status: dict[str, list[dict]] = collections.defaultdict(list)
    totals = collections.Counter()
    rows = []
    for p in files:
        k = str(p.resolve())
        test_name = p.stem
        try:
            with p.open("r", encoding="utf-8", errors="replace") as tf:
                for _ in range(5):
                    ln = tf.readline()
                    if ln.startswith("# test "):
                        test_name = ln[7:].strip()
                        break
        except OSError:
            pass
        rust_failed = any(test_name == fn or test_name.endswith("::" + fn) or test_name in fn for fn in rust_failed_names)
        if k in crashes:
            row = {"file": k, "test": test_name, "status": "CRASH", "crash_rc": crashes[k], "rust_failed": rust_failed}
        elif k in results:
            row = {"file": k, "test": test_name, "rust_failed": rust_failed, **results[k]}
        else:
            row = {"file": k, "test": test_name, "status": "MISSING_RESULT", "rust_failed": rust_failed}
        row["diffs"] = diffs.get(k, [])
        by_status[row["status"]].append(row)
        for mk in ("actions_ok", "actions_fail", "ar_mismatch", "sync_ok", "sync_bad",
                   "checks_ok", "checks_fail", "ops", "ops_skipped", "blocked_steps", "resyncs"):
            totals[mk] += int(row.get(mk, 0))
        rows.append(row)

    # Root-cause clusters among DIVERGED traces: normalize first diff signature.
    clusters: dict[str, int] = collections.Counter()
    for r in by_status.get("DIVERGED", []):
        sig = "no-diff-detail"
        for d in r["diffs"]:
            if d.startswith("state MISMATCH") or d.startswith("SYNC round-trip FAIL"):
                sig = d.split(" after ")[0]
                # find first expected: line for field tag
                for d2 in r["diffs"]:
                    if d2.strip().startswith("expected:"):
                        tag = d2.split("expected:", 1)[1].strip()[:60]
                        sig += " | first field: " + re.sub(r"\d+", "N", tag, count=3)
                        break
                break
            if d.startswith("AR mismatch"):
                sig = "AR (action accept/refuse mismatch)"
                break
            if d.startswith("CHECK "):
                sig = "CHECK " + d.split(" spec=")[-1][:40]
                break
        clusters[sig] += 1

    summary = {
        "c_profile": "host (single native AST executor)",
        "trace_dir": str(trace_dir),
        "total_trace_files_produced": total_files,
        "replayed": len(files),
        "by_status_counts": {k: len(v) for k, v in sorted(by_status.items())},
        "metric_totals": dict(totals),
        "rust_summary": rust_summary,
        "rust_tests_failed_in_trace": sum(1 for r in rows if r["rust_failed"]),
        "diverged_also_rust_failed": sum(1 for r in by_status.get("DIVERGED", []) if r["rust_failed"]),
        "diverged_but_rust_passed": sum(1 for r in by_status.get("DIVERGED", []) if not r["rust_failed"]),
        "top_divergence_clusters": clusters.most_common(25),
    }
    (out_dir / "summary.json").write_text(
        json.dumps({"summary": summary, "rows": rows}, indent=2), encoding="utf-8"
    )

    lines = [
        "# Rust-vs-C trace parity report",
        "",
        f"- Trace dir: `{trace_dir}`",
        f"- Trace files produced: {total_files}; replayed: {len(files)}",
        f"- Rust run: passed={rust_summary['passed']} failed={rust_summary['failed']} exit={rust_summary['exit_code']}",
        f"- Rust test failures represented in traces: {summary['rust_tests_failed_in_trace']}",
        f"- C `DIVERGED` traces that ALSO failed in Rust: {summary['diverged_also_rust_failed']}",
        f"- C `DIVERGED` traces that PASSED in Rust: **{summary['diverged_but_rust_passed']}**",
        "",
        "## Status counts",
        "",
        "| Status | Traces | Meaning |",
        "|---|---|---|",
    ]
    descs = {
        "PASS": ">=1 verified engine action block matched live C state, 0 skipped ops, 0 diffs",
        "DIVERGED": "Live C state after a replayed action differed from Rust (or AR/CHECK/sync-round-trip failed)",
        "PARTIAL": "No diffs on executed steps, but some steps were blocked (unexecutable op or prompt context missing after fixture SYNC)",
        "SETUP_ONLY": "Only fixture setup / untracked state imports (0 verified engine transitions)",
        "CRASH": "C process crashed replaying this trace (isolated via bisection)",
        "MISSING_RESULT": "No C result produced",
    }
    for st, n in sorted(summary["by_status_counts"].items(), key=lambda kv: -kv[1]):
        lines.append(f"| {st} | {n} | {descs.get(st, '')} |")
    lines += [
        "",
        "## Metric totals",
        "",
        f"- Verified action blocks passed (`actions_ok`): {totals['actions_ok']}",
        f"- Action blocks diverged (`actions_fail`): {totals['actions_fail']}",
        f"- Action accept/refuse mismatches (`ar_mismatch` of `ar_checks`): {totals['ar_mismatch']}",
        f"- Fixture/untracked syncs (`sync_ok` / `sync_bad`): {totals['sync_ok']} / {totals['sync_bad']}",
        f"- Skipped ops (`ops_skipped` of `ops`): {totals['ops_skipped']} of {totals['ops']}",
        f"- Blocked steps (`blocked_steps`, of which unimported-prompt-blocked `prompt_blocked`): {totals['blocked_steps']} ({totals.get('prompt_blocked', 0)})",
        f"- Post-action blocks resynced after failure (`resyncs`): {totals['resyncs']}",
        f"- C-side CHECKs (`checks_ok` / `checks_fail`): {totals['checks_ok']} / {totals['checks_fail']}",
        "",
        "## Divergence clusters",
        "",
        "See `## Semantic divergence analysis` below (keyed diffs grouped by "
        "triggering op and semantic diff class) and `semantic_report.md`.",
        "",
    ]
    (out_dir / "report.md").write_text("\n".join(lines) + "\n", encoding="utf-8")

    # Semantic analysis: keyed diffs, AST feature fail rates, op/class grouping,
    # and card + ability-index clusters (see trace_parity_analysis.py).
    from trace_parity_analysis import write_outputs
    analysis = write_outputs({"summary": summary, "rows": rows}, out_dir / "summary.json", out_dir)
    summary["semantic_highlights"] = {
        "op_counts": analysis["op_counts"],
        "top_semantic_classes": sorted(analysis["semantic_class_counts"].items(), key=lambda kv: -kv[1])[:15],
        "top_card_ability_clusters": [
            [c["card_no"], c["ab_idx"], c["diverged"]]
            for c in analysis["card_ability_clusters"][:15]
        ],
        "positional_shift_pairs": analysis["positional_shift_noise"]["shift_pairs"],
    }
    (out_dir / "summary.json").write_text(
        json.dumps({"summary": summary, "rows": rows}, indent=2), encoding="utf-8"
    )

    print(json.dumps(summary, indent=2), flush=True)
    print(f"Report: {out_dir / 'report.md'}", flush=True)
    print(f"Semantic report: {out_dir / 'semantic_report.md'}", flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
