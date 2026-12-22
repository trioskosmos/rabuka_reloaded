#!/usr/bin/env python3
"""field_census.py -- per-field size and tree-wide reference count for GameState.

Why: a struct field can be 100 KB and dead (0 writers / 0 readers) or 100 B and
load-bearing. Guessing from the declaration text is how the earlier census
mistook a field's comment for its usage. This tool joins two MEASUREMENTS:

  1. exact field sizes, from a generated TU compiled against the live header
     (`offsetof` / `sizeof(((GameState *)0)->field)`) -- not from hand arithmetic
     over array bounds;
  2. reference counts, from every occurrence of the identifier under src/,
     tests/ and platforms/ (the header itself is excluded: a declaration is not
     a use).

A field with 0 references outside the header is a dead-storage candidate, but
the count is only a LOCATOR -- it cannot see a macro, a string name, or an
access through a pointer to a sub-object. Every 0 is confirmed BY HAND before
anything is deleted.

Usage:
    python3 tools/field_census.py            # sizes + counts
    python3 tools/field_census.py --emit     # also write the generated TU
"""
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HEADER = os.path.join(ROOT, "include", "rabuka.h")
GEN = os.path.join(ROOT, "tools", "field_census_gen.c")
EXE = os.path.join(ROOT, "tools", "field_census_gen.exe")
SCAN_DIRS = ("src", "tests", "platforms")

DECL = re.compile(r"^(?P<type>[A-Za-z_][\w ]*?)\s+\**(?P<name>[A-Za-z_]\w*)\s*(?P<arr>\[[^;]*\])?\s*;")


def fields():
    """Yield field names declared directly in GameState (single-line decls)."""
    text = open(HEADER, encoding="utf-8", errors="replace").read()
    start = text.index("typedef struct GameState {")
    end = text.index("} GameState;", start)
    body = text[start:end]
    # strip block comments and line comments
    body = re.sub(r"/\*.*?\*/", " ", body, flags=re.S)
    body = re.sub(r"//[^\n]*", " ", body)
    out = []
    for stmt in body.split(";"):
        stmt = " ".join(stmt.split())
        if not stmt:
            continue
        # several declarators can share one declaration: split on commas that
        # are not inside [] (there are none in GameState, but be honest)
        for part in re.split(r",(?![^\[]*\])", stmt):
            m = DECL.match(part + ";")
            if m:
                out.append(m.group("name"))
    # de-duplicate, keep order
    seen = set()
    return [f for f in out if not (f in seen or seen.add(f))]


def emit_tu(names):
    with open(GEN, "w", encoding="utf-8") as f:
        f.write('#include <stdio.h>\n#include <stddef.h>\n#include "rabuka.h"\n')
        f.write("int main(void) {\n")
        for n in names:
            f.write('  printf("%%s\\t%%zu\\t%%zu\\n", "%s", '
                    'offsetof(GameState, %s), sizeof(((GameState *)0)->%s));\n'
                    % (n, n, n))
        f.write("  return 0;\n}\n")


def measure():
    subprocess.check_call(["gcc", "-std=c11", "-O0", "-Iinclude", "-Isrc",
                           "-Isrc/core/generated", GEN, "-o", EXE], cwd=ROOT)
    out = subprocess.check_output([EXE], cwd=ROOT)
    sizes = {}
    for line in out.decode().splitlines():
        name, off, sz = line.split("\t")
        sizes[name] = (int(off), int(sz))
    return sizes


def strip_code(txt):
    """Blank comments and string/char literals so prose is not a reference.

    A field named in a comment is not used; the earlier census got this wrong by
    counting raw lines. Same rationale as test_harness_self.c's comment blanking.
    """
    out = []
    i = 0
    n = len(txt)
    while i < n:
        c = txt[i]
        if c == "/" and i + 1 < n and txt[i + 1] == "*":
            j = txt.find("*/", i + 2)
            i = n if j < 0 else j + 2
            out.append(" ")
        elif c == "/" and i + 1 < n and txt[i + 1] == "/":
            j = txt.find("\n", i)
            i = n if j < 0 else j
            out.append(" ")
        elif c == '"' or c == "'":
            q = c
            i += 1
            while i < n:
                if txt[i] == "\\":
                    i += 2
                    continue
                if txt[i] == q:
                    i += 1
                    break
                i += 1
            out.append(" ")
        else:
            out.append(c)
            i += 1
    return "".join(out)


def count_refs(names):
    counts = {n: 0 for n in names}
    pat = re.compile(r"\b(" + "|".join(map(re.escape, names)) + r")\b")
    for base in SCAN_DIRS:
        for dp, _dn, fn in os.walk(os.path.join(ROOT, base)):
            for f in fn:
                if not f.endswith((".c", ".h")):
                    continue
                p = os.path.join(dp, f)
                if os.path.abspath(p) == os.path.abspath(HEADER):
                    continue
                try:
                    txt = open(p, encoding="utf-8", errors="replace").read()
                except OSError:
                    continue
                for h in pat.findall(strip_code(txt)):
                    counts[h] += 1
    return counts


def main():
    names = fields()
    emit_tu(names)
    if "--emit" not in sys.argv:
        pass  # the TU is always written: it is the measurement input
    sizes = measure()
    counts = count_refs(names)
    rows = sorted(((sizes[n][1], n, counts[n]) for n in names), reverse=True)
    print("%10s %6s  %s" % ("bytes", "refs", "field"))
    for sz, n, c in rows:
        if c == 0:
            print("%10d %6d  %s   <-- 0 refs outside the header" % (sz, c, n))
    print("--- all fields ---")
    for sz, n, c in rows:
        print("%10d %6d  %s" % (sz, c, n))
    return 0


if __name__ == "__main__":
    sys.exit(main())
