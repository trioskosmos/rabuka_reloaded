#!/usr/bin/env python3
"""ram_elf_symbols.py -- rank OBJECT symbols of an ELF by size from readelf -s.

Needed because the host `nm` ranks the x86-64 build, while the console
footprint is a 32-bit ELF that cannot be run here. `readelf` reads any ELF, so
this parses its symbol table and ranks the data objects (.data + .bss).

Usage: readelf -sW x.elf > syms.txt ; python3 tools/ram_elf_symbols.py syms.txt [top]
"""
import re
import sys

LINE = re.compile(r"^\s*\d+:\s+([0-9a-f]+)\s+(0x[0-9a-f]+|\d+)\s+OBJECT\s+\S+\s+\S+\s+(\S+)\s+(.*)$")


def main():
    if len(sys.argv) < 2:
        print(__doc__)
        return 1
    top = int(sys.argv[2]) if len(sys.argv) > 2 else 30
    rows = []
    total = 0
    for line in open(sys.argv[1], encoding="utf-8", errors="replace"):
        m = LINE.match(line)
        if not m:
            continue
        value, size, ndx, name = m.groups()
        if ndx in ("UND", "ABS"):
            continue
        size = int(size, 0)
        total += size
        rows.append((size, name.strip(), ndx))
    rows.sort(reverse=True)
    print("total OBJECT bytes: %d" % total)
    for size, name, ndx in rows[:top]:
        print("%8d  %-4s %s" % (size, ndx, name))
    return 0


if __name__ == "__main__":
    sys.exit(main())
