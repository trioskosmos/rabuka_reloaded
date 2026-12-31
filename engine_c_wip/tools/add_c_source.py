#!/usr/bin/env python3
"""Keep every C engine build file in sync with the host Makefile SRC list.

Why this exists: a new engine .c file has to be added to 10 separate build
files (host Makefile, Amiga/CD-i/Dreamcast/Genesis/Saturn, Jaguar native and
Windows). Doing that by hand caused repeated drift; this tool is the single
place that knows the build-file formats and the deliberate platform subsets.

Usage (from any cwd):
    python3 tools/add_c_source.py --check
        Ratchet: verify every non-platform-omitted source in Makefile SRC is
        present in every build file. Exit 1 on drift (prints exact fixes).
    python3 tools/add_c_source.py src/core/foo.c [src/ability/bar.c ...]
        Insert each given source into every build file that should carry it.
        Idempotent: already-present entries are skipped.
    python3 tools/add_c_source.py --all
        Insert every missing non-omitted source (same as passing each name).

OMIT records the platform-specific differences that existed when the tool was
introduced (host-only main/test/web_server, CD-i's gen_data_cdi decoder,
Saturn's monolithic condition.c list, the probe's reduced link set, ...).
Adding a new engine source to the host Makefile makes `--check` fail until it
is also added to every build file that has not explicitly omitted it.
"""

import argparse
import os
import re
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
ENGINE = os.path.join(ROOT, "engine_c_wip")

# (path relative to ROOT, variable name, strip leading "src/"?, omitted sources)
TARGETS = [
    ("engine_c_wip/Makefile", "SRC", False, set()),
    ("engine_c_wip/platforms/amiga/build_amiga.sh", "SRCS", False, {
        "src/ability/abilities_gen.c", "src/ability/choice_renderer.c",
        "src/bytecode_data.c", "src/core/gen_data_rom.c",
        "src/core/generated/bytecode_blob.c", "src/core/generated/gen_data.c",
        "src/main.c", "src/test_game.c", "src/web_server.c",
    }),
    ("engine_c_wip/platforms/cdi/build_app.sh", "SRCS", False, {
        "src/ability/abilities_gen.c", "src/ability/choice_renderer.c",
        "src/bytecode_data.c", "src/core/gen_data_rom.c",
        "src/core/generated/bytecode_blob.c", "src/core/generated/gen_data.c",
        "src/main.c", "src/test_game.c", "src/web_server.c",
    }),
    ("engine_c_wip/platforms/cdi/build_cdi.sh", "SRC", False, {
        "src/ability/choice_renderer.c", "src/core/gen_data_rom.c",
        "src/game/console_shell.c", "src/game/match_runner.c",
        "src/main.c", "src/test_game.c", "src/web_server.c",
    }),
    ("engine_c_wip/platforms/cdi/probe.sh", "SRC", False, {
        "src/ability/abilities_gen.c", "src/ability/choice_renderer.c",
        "src/ability/describe.c", "src/ability/effects/ability_effects.c",
        "src/ability/effects/custom.c", "src/ability/effects/executor.c",
        "src/ability/effects/rules.c", "src/ability/enums.c",
        "src/ability/types.c", "src/bytecode_data.c",
        "src/core/game_state_core.c", "src/core/gen_data_rom.c",
        "src/game/console_shell.c", "src/game/deck_builder.c",
        "src/game/deck_parser.c", "src/game/game_setup.c",
        "src/game/match_runner.c", "src/test_game.c", "src/web_server.c",
    }),
    ("engine_c_wip/platforms/dreamcast/build_dreamcast.sh", "SRC", False, {
        "src/main.c", "src/test_game.c", "src/web_server.c",
    }),
    ("engine_c_wip/platforms/genesis/build_genesis.sh", "SRC", False, {
        "src/ability/choice_renderer.c", "src/main.c",
        "src/test_game.c", "src/web_server.c",
    }),
    ("engine_c_wip/platforms/saturn/makefile", "SRCS", False, {
        "src/ability/choice_renderer.c",
        "src/ability/condition/comparison.c",
        "src/ability/condition/group_appearance.c",
        "src/ability/condition/location.c",
        "src/ability/condition/movement.c",
        "src/ability/condition/movement_evidence.c",
        "src/ability/condition/state_compound.c",
        "src/core/debug.c", "src/main.c", "src/test_game.c",
        "src/web_server.c",
    }),
    ("platforms/jaguar/c/build_c.sh", "ENG_SRC", True, {
        "src/ability/choice_renderer.c", "src/core/debug.c",
        "src/game/console_shell.c", "src/game/match_runner.c",
        "src/main.c", "src/test_game.c", "src/web_server.c",
    }),
    ("platforms/jaguar/c/build_jaguar_win.sh", "ENG_SRC", True, {
        "src/ability/choice_renderer.c", "src/core/debug.c",
        "src/game/console_shell.c", "src/game/match_runner.c",
        "src/main.c", "src/test_game.c", "src/web_server.c",
    }),
]


def load_region(path, var):
    """Return (start_line_idx, end_line_idx, lines) of a variable assignment.

    Handles `VAR := a b c`, `VAR="a b \\\\ ..."`, and multi-line backslash runs.
    """
    lines = open(path, encoding="utf-8", errors="replace").read().split("\n")
    start = None
    for i, line in enumerate(lines):
        if re.match(r"^" + re.escape(var) + r"\s*[:?]?=\s*", line):
            start = i
            break
    if start is None:
        raise RuntimeError(f"no assignment to {var} in {path}")
    quoted = '"' in lines[start]
    qcount = lines[start].count('"')
    j = start
    while j < len(lines):
        if j > start:
            qcount += lines[j].count('"')
        if quoted:
            # The opening quote is on the first line; stop on the line that
            # closes it (cumulative even >= 2), not on a later `OBJS=""` line.
            if qcount >= 2 and qcount % 2 == 0:
                break
        else:
            if not lines[j].rstrip().endswith("\\"):
                break
        j += 1
    return start, j, lines


def listed_sources(region_lines, strip_src):
    text = "\n".join(region_lines)
    found = re.findall(r"[A-Za-z0-9_/]+\.c", text)
    if strip_src:
        found = [x if x.startswith("src/") else "src/" + x for x in found]
    return set(found)


def canonical_sources():
    path = os.path.join(ROOT, TARGETS[0][0])
    s, e, lines = load_region(path, TARGETS[0][1])
    return sorted(listed_sources(lines[s:e + 1], False))


def insert_entry(path, var, strip_src, entry):
    """Append `entry` to the last line of the assignment, preserving format."""
    s, e, lines = load_region(path, var)
    token = entry[4:] if strip_src else entry
    last = lines[e]
    suffix = ""
    if last.rstrip().endswith("\\"):
        m = re.search(r"(\s*\\)\s*$", last)
        suffix = m.group(1)
        last = last[:m.start()]
    if '"' in last:
        pos = last.rfind('"')
        last = last[:pos] + " " + token + " " + last[pos:]
    else:
        last = last.rstrip() + " " + token
    lines[e] = last + suffix
    with open(path, "w", encoding="utf-8", newline="") as f:
        f.write("\n".join(lines))
    return f"{path}:{e + 1} += {token}"


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("sources", nargs="*", help="engine-relative .c paths, e.g. src/core/foo.c")
    ap.add_argument("--check", action="store_true", help="verify sync, exit 1 on drift")
    ap.add_argument("--all", action="store_true", help="insert every missing source")
    args = ap.parse_args()

    canon = canonical_sources()
    requested = args.sources
    if args.all:
        requested = canon
    elif not args.check:
        for src in requested:
            norm = src.replace("\\", "/")
            if not norm.startswith("src/"):
                norm = "src/" + norm
            if norm not in canon:
                ap.error(f"{src} is not in the host Makefile SRC list; add it there first")

    drift = []
    changes = []
    for rel, var, strip_src, omit in TARGETS:
        path = os.path.join(ROOT, rel)
        s, e, lines = load_region(path, var)
        present = listed_sources(lines[s:e + 1], strip_src)
        expected = [c for c in canon if c not in omit]
        missing = [c for c in expected if c not in present]
        if args.check:
            for c in missing:
                drift.append(f"  {rel}: missing {c}")
        else:
            for c in requested:
                if c in expected and c not in present:
                    changes.append(insert_entry(path, var, strip_src, c))
                    present.add(c)

    if args.check:
        if drift:
            print("build-list drift (fix with `python3 tools/add_c_source.py --all`):")
            print("\n".join(drift))
            return 1
        print(f"build-list sync: OK ({len(TARGETS)} files, {len(canon)} canonical sources)")
        return 0
    if changes:
        print("\n".join(changes))
    else:
        print("no build-list changes needed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
