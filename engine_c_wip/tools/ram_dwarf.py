#!/usr/bin/env python3
"""ram_dwarf.py -- read struct sizes out of `objdump --dwarf=info` text.

Why: the host probe (tools/ram_probe.c) prints the x86-64 sizes by running.
Console sizes come from a 32-bit ABI, and an ARM/68k/sh binary cannot run on
this host -- but its DWARF can be READ. This parses the objdump text dump and
prints named struct/union sizes, so
`arm-none-eabi-gcc -g -c tools/ram_probe.c` is enough to measure a 32-bit ABI.

The tricky part is that GCC emits a forward DECLARATION carrying the name and a
DEFINITION that carries only DW_AT_byte_size + DW_AT_specification (or a
DW_TAG_typedef wrapping an anonymous struct). So this resolves names through
typedef/specification/type chains instead of matching the name line only.

Usage: python3 tools/ram_dwarf.py <objdump-dwarf-info.txt> [name ...]
"""
import re
import sys

TAG = re.compile(r"^ <(\d+)><([0-9a-f]+)>: Abbrev Number: \d+ \(DW_TAG_(\w+)\)")
ATTR = re.compile(r"^ +(?:<[0-9a-f]+> +)?DW_AT_(\w+)\s*:\s*(.*)$")
REF = re.compile(r"<0x([0-9a-f]+)>")
NAMED = re.compile(r"\(.*?\):\s*(\S.*)$")


def parse(path):
    """Return {die_offset: {'tag','name','size','type','spec'}}."""
    dies = {}
    cur = None
    for line in open(path, encoding="utf-8", errors="replace"):
        m = TAG.match(line)
        if m:
            cur = {"tag": m.group(3), "name": None, "size": None,
                   "type": None, "spec": None}
            dies[int(m.group(2), 16)] = cur
            continue
        if cur is None:
            continue
        a = ATTR.match(line)
        if not a:
            continue
        key, val = a.group(1), a.group(2)
        if key == "name":
            nm = NAMED.search(val)
            cur["name"] = (nm.group(1) if nm else val).strip()
        elif key == "byte_size":
            cur["size"] = int(val, 0)
        elif key in ("type", "specification"):
            r = REF.search(val)
            if r:
                cur["type" if key == "type" else "spec"] = int(r.group(1), 16)
    return dies


def resolve(dies, off, depth=0):
    """Follow type/specification links to a sized DIE."""
    if off not in dies or depth > 16:
        return None
    d = dies[off]
    if d["tag"] in ("structure_type", "union_type", "enumeration_type") and d["size"] is not None:
        return d
    for nxt in (d["spec"], d["type"]):
        if nxt is not None:
            r = resolve(dies, nxt, depth + 1)
            if r is not None:
                return r
    return None


def main():
    if len(sys.argv) < 2:
        print(__doc__)
        return 1
    dies = parse(sys.argv[1])
    named = {}
    for off, d in dies.items():
        if not d["name"]:
            continue
        r = resolve(dies, off)
        if r is not None and r["size"]:
            named[d["name"]] = max(named.get(d["name"], 0), r["size"])
    wanted = sys.argv[2:]
    if wanted:
        for w in wanted:
            print("%-32s %s" % (w, named.get(w, "NOT FOUND")))
    else:
        for k in sorted(named, key=lambda k: -named[k]):
            print("%-32s %8d" % (k, named[k]))
    return 0


if __name__ == "__main__":
    sys.exit(main())
