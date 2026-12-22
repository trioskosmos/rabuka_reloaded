#!/usr/bin/env python3
"""rust_corpus_coverage.py -- how much of the Rust test corpus does the C
corpus actually reference?

WHY. "181 suites green" says nothing about whether the C corpus exercises the
same behaviours as the 1360 Rust test files. This tool measures the mapping:
every C parity test NAMES the Rust cluster it ports in its header, so the named
paths are the claimed coverage. Each named path is resolved against the real
Rust tree (a directory counts every .rs under it) and the rest is reported as
unreferenced.

WHAT IT IS NOT. Naming a Rust file is NECESSARY, not sufficient: a C port of a
cluster can still assert less than its twin (this session found several that
did, each corrected against the Rust source). So this is an UPPER BOUND on
Rust-corpus coverage, and the unreferenced list is the hard gap.

OUTPUT: counts + the unreferenced files grouped by directory, and --json for a
machine record. Run from engine_c_wip with py -3 tools/rust_corpus_coverage.py
"""
import glob
import json
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
EC = os.path.dirname(HERE)
REPO = os.path.dirname(EC)
RUST_TESTS = os.path.join(REPO, "engine", "tests")

# A Rust test path as written in a C test header/comment.
PATH_RE = re.compile(r"test_modules/[A-Za-z0-9_./-]+")


def c_test_files():
    paths = sorted(glob.glob(os.path.join(EC, "tests", "test_*.c")))
    paths += sorted(glob.glob(os.path.join(EC, "tests", "ported", "*.c")))
    return paths


def match_named(n, rust_all):
    """Resolve one Rust path named by a C test against the real Rust tree.

    Handles the citation formats the corpus actually uses (measured): a full
    .rs path, a directory prefix, an ellipsis-truncated path
    (`effects/.../pb2_`), and a stem prefix (`double_baton_touch_`,
    `ver109_bp08_wave`). The last two are why 4 of 10 "dangling" citations were
    artifacts rather than real staleness.
    """
    n = n.rstrip("/")
    truncated = "..." in n or n.endswith("_")
    n = n.replace("...", "").rstrip(".").rstrip("/")
    exact = [r for r in rust_all if r == n]
    if exact:
        return exact
    pref = [r for r in rust_all if r.startswith(n + "/")]
    if pref:
        return pref
    stem = n.rsplit("/", 1)[-1]
    parent = n.rsplit("/", 1)[0] if "/" in n else ""
    if not stem:
        return []
    out = []
    for r in rust_all:
        if parent and not r.startswith(parent + "/"):
            continue
        if os.path.basename(r).startswith(stem):
            out.append(r)
    return out


def main(argv):
    want_json = None
    if "--json" in argv:
        want_json = argv[argv.index("--json") + 1]
    rust_all = set()
    for dirpath, _dirs, files in os.walk(RUST_TESTS):
        for f in files:
            if f.endswith(".rs"):
                rust_all.add(os.path.relpath(os.path.join(dirpath, f), RUST_TESTS).replace("\\", "/"))
    referenced = set()
    c_authored = []
    dangling = {}
    for p in c_test_files():
        text = open(p, "r", encoding="utf-8", errors="replace").read()
        named = set(PATH_RE.findall(text))
        if not named:
            c_authored.append(os.path.basename(p))
            continue
        for n in named:
            n = n.rstrip("./")
            if n.endswith(".rs"):
                hit = [r for r in rust_all if r == n]
            else:
                hit = [r for r in rust_all if r == n or r.startswith(n + "/")]
            if not hit:
                # The C cites a Rust path that no longer exists: the Rust
                # corpus was split/renamed/edited since the port.
                dangling.setdefault(n, []).append(os.path.basename(p))
            referenced.update(hit)
    missing = sorted(rust_all - referenced)
    print("rust test files                 : %d" % len(rust_all))
    print("referenced from C corpus        : %d (%.1f%%)" % (
        len(referenced), 100.0 * len(referenced) / len(rust_all) if rust_all else 0))
    print("NOT referenced                  : %d" % len(missing))
    print("C test files naming no Rust path: %d (C-authored or unlabelled ports)" % len(c_authored))
    print("DANGLING citations (Rust path gone): %d distinct path(s) from %d C file(s)" % (
        len(dangling), len(set(c for v in dangling.values() for c in v))))
    for n in sorted(dangling)[:15]:
        print("  %-90s cited by %s" % (n, ", ".join(sorted(set(dangling[n]))[:2])))
    by_dir = {}
    for r in missing:
        by_dir.setdefault(r.split("/")[0], 0)
        by_dir[r.split("/")[0]] += 1
    print("unreferenced by top-level dir   : " + ", ".join("%s=%d" % kv for kv in sorted(by_dir.items(), key=lambda kv: -kv[1])[:12]))
    if want_json:
        with open(want_json, "w", encoding="utf-8") as f:
            json.dump({"rust_files": len(rust_all), "referenced": len(referenced),
                       "unreferenced": missing,
                       "dangling": sorted(dangling),
                       "c_files_without_rust_ref": c_authored},
                      f, ensure_ascii=False, indent=1)
        print("wrote %s" % want_json)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
