#!/usr/bin/env python3
"""corpus_drift_check.py -- the RATCHET against test-corpus drift.

WHY. The Rust test corpus is a moving target: it is edited, split and renamed
constantly (judge J3 measured 188 uncommitted changes under engine/tests while
the C corpus was static). C tests cite Rust paths and name cards by hand, so
they go stale with ZERO C changes. Nothing in the gate would notice.

WHAT IT DOES. Runs the two census tools (subprocess, --json), compares their
metrics against COVERAGE_BASELINE.json, and fails when things get WORSE:

  referenced_rust     must not DECREASE  (a C citation stopped resolving)
  dangling_citations  must not INCREASE  (a cited Rust path no longer exists)
  uncovered_cards     must not INCREASE  (a card lost its only C test)

Improvements are allowed and do NOT fail (a wave that covers more cards keeps
the gate green). Re-record the baseline when a change is accepted:

    py -3 tools/corpus_drift_check.py --record

RUN (from engine_c_wip):  py -3 tools/corpus_drift_check.py
Exit 0 = no drift worse than the baseline; 1 = regression (message per metric).

DELIBERATELY NOT INCLUDED: "C files naming no Rust path". New C test files
legitimately start without a citation (harness suites never have one), so
ratcheting it would block agents mid-wave; it is reported, not gated.
"""
import json
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
EC = os.path.dirname(HERE)
BASELINE = os.path.join(EC, "COVERAGE_BASELINE.json")


def census():
    tmp = tempfile.mkdtemp(prefix="rbdrift")
    rust_json = os.path.join(tmp, "rust.json")
    card_json = os.path.join(tmp, "cards.json")
    subprocess.run([sys.executable, os.path.join(HERE, "rust_corpus_coverage.py"),
                    "--json", rust_json], cwd=EC, check=False,
                   stdout=subprocess.DEVNULL)
    subprocess.run([sys.executable, os.path.join(HERE, "ability_coverage.py"),
                    "--json", card_json], cwd=EC, check=False,
                   stdout=subprocess.DEVNULL)
    rust = json.load(open(rust_json, encoding="utf-8"))
    cards = json.load(open(card_json, encoding="utf-8"))
    return {
        "referenced_rust": rust["referenced"],
        "dangling_citations": len(rust["dangling"]),
        "uncovered_cards": len(cards["uncovered"]),
        "c_files_without_rust_ref": len(rust["c_files_without_rust_ref"]),
        "rust_files": rust["rust_files"],
        "ability_cards": cards["ability_cards"],
    }


def main(argv):
    now = census()
    for k, v in now.items():
        print("%-26s %d" % (k, v))
    if "--record" in argv:
        with open(BASELINE, "w", encoding="utf-8") as f:
            json.dump(now, f, indent=1)
        print("baseline recorded -> %s" % BASELINE)
        return 0
    if not os.path.exists(BASELINE):
        print("NO BASELINE at %s -- run with --record first" % BASELINE)
        return 1
    base = json.load(open(BASELINE, encoding="utf-8"))
    worse = []
    if now["referenced_rust"] < base["referenced_rust"]:
        worse.append("referenced_rust %d -> %d (a C citation stopped resolving)"
                     % (base["referenced_rust"], now["referenced_rust"]))
    if now["dangling_citations"] > base["dangling_citations"]:
        worse.append("dangling_citations %d -> %d (a cited Rust path no longer exists)"
                     % (base["dangling_citations"], now["dangling_citations"]))
    if now["uncovered_cards"] > base["uncovered_cards"]:
        worse.append("uncovered_cards %d -> %d (a card lost its only C test)"
                     % (base["uncovered_cards"], now["uncovered_cards"]))
    if worse:
        for w in worse:
            print("DRIFT REGRESSION: " + w)
        print("Fix the citation/card or re-record with --record after review.")
        return 1
    print("corpus drift: OK (no metric worse than the baseline)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
