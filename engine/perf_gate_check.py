#!/usr/bin/env python3
"""Pre-measurement preconditions for the engine perf gate.

ENGINE_AUDIT_FINDINGS.md F8/PEP: an allocation-count (or `total_actions`)
before/after comparison is attributable only if

  (a) no commit landed since the baseline, and
  (b) the diff does not touch rules code.

Both checks are cheap and, per the audit, were not being made "until it
mattered" — four commits landed mid-session once and moved `total_actions`
29,182 -> 29,521, silently invalidating the delta.

Usage:
    py -3 engine/perf_gate_check.py --baseline <commit-ish>

Exit codes:
    0  both preconditions hold — compare away
    1  a precondition failed — read the printed reason and remedy
    2  usage/environment error

Remedy for (a): re-measure the baseline on the current HEAD, or `git reset`
the stray commits out of the range. Remedy for (b): the rules change moves
`total_actions`, so record a FRESH `total_actions` for the new binary before
any allocation delta is read off it (see PERF_ENGINE_COMBINED.md §1,
"`total_actions` is the trajectory gate"). Mechanical, display-only, bot and
allocator work does not trip (b).
"""

import argparse
import subprocess
import sys

# Trajectory-affecting surfaces: anything that can change which cards move,
# which abilities fire, or how the decoded payloads read. Deliberately
# conservative — a false positive costs one re-baseline run; a false negative
# poisons the comparison (F8).
RULES_PREFIXES = (
    "engine/src/ability/",           # decode, evaluate, resolve, queue, enums
    "engine/src/core/game_state/",
    "engine/src/core/card/",         # condition.rs / effect.rs payloads, card data
    "engine/src/core/card_loader.rs",
    "engine/src/core/player/",
    "engine/src/core/types.rs",      # ZoneId decode/compare, ArcStr
    "engine/src/turn/",
    "engine/src/zones.rs",
    "engine/src/game/match_runner.rs",
    "engine/src/game/link.rs",
    "engine/src/game/game_setup.rs",
    "cards/abilities.json",
    "cards/cards.json",
)


def git(*args: str) -> str:
    out = subprocess.run(
        ["git", *args], capture_output=True, text=True
    )
    if out.returncode != 0:
        print(f"git {' '.join(args)} failed:\n{out.stderr.strip()}", file=sys.stderr)
        sys.exit(2)
    return out.stdout.strip()


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--baseline", required=True, help="commit-ish the baseline was measured on")
    args = ap.parse_args()

    head = git("rev-parse", "HEAD")
    baseline = git("rev-parse", args.baseline)

    ok = True

    if head != baseline:
        landed = git("log", "--oneline", f"{baseline}..HEAD")
        print(f"(a) FAIL: {len(landed.splitlines())} commit(s) landed since {args.baseline} ({baseline[:12]}):")
        print(landed)
        print("    A before/after delta across these is not attributable. Re-baseline on HEAD.\n")
        ok = False
    else:
        print(f"(a) PASS: HEAD is {head[:12]} — no commits since the baseline.")

    changed = [
        p
        for p in git("diff", "--name-only", f"{baseline}..HEAD").splitlines()
        if p.startswith(RULES_PREFIXES)
    ]
    if changed:
        print(f"(b) FAIL: the diff touches rules code ({len(changed)} path(s)):")
        for p in changed:
            print(f"    {p}")
        print("    Rules changes move total_actions; record a fresh total_actions for")
        print("    the new binary before reading any allocation delta off it.\n")
        ok = False
    else:
        print("(b) PASS: the diff touches no rules code.")

    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
