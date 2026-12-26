#!/usr/bin/env python3
"""R1h: rewrite AbilityEffect legacy action/source/destination field accesses
reported by GCC onto the derived string accessors / typed setters.

Usage:
  py -3 tools/r1h_typed_fields.py --errors <gcc-log> [--apply]

GCC's "'AbilityEffect' has no member named 'action'" pins the exact file:line
and field, so no guesswork about which struct a receiver name belongs to.
Reads are replaced with rb_effect_action_str / rb_effect_source_str /
rb_effect_dest_str; standalone assignments are replaced with
rb_effect_set_action_str / rb_effect_set_source_str / rb_effect_set_dest_str.
"""
import collections
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
APPLY = "--apply" in sys.argv
ERRLOG = None
for i, a in enumerate(sys.argv):
    if a == "--errors" and i + 1 < len(sys.argv):
        ERRLOG = sys.argv[i + 1]
if not ERRLOG:
    raise SystemExit("usage: r1h_typed_fields.py --errors <gcc-log> [--apply]")

err_re = re.compile(r"^([^:\s]+\.c):(\d+):\d+:\s*error:\s*'(?:struct\s+)?AbilityEffect'\s*has no member named\s*'(action|source|destination)'")
by_line = collections.defaultdict(set)
for line in open(ERRLOG, encoding="utf-8", errors="replace"):
    m = err_re.match(line)
    if m:
        by_line[(m.group(1), int(m.group(2)))].add(m.group(3))

# Receiver expression: identifier chain with optional array indices / arrow / dot.
RECV = r"[A-Za-z_]\w*(?:\[[^\]]*\])*(?:(?:->|\.)\s*[A-Za-z_]\w*(?:\[[^\]]*\])*)*"
FIELD = r"action|source|destination"
ACC = re.compile(r"(?P<recv>" + RECV + r")(?P<sep>\s*(?:->|\.)\s*)(?P<f>" + FIELD + r")\b")
ASSIGN = re.compile(
    r'^(?P<indent>[ \t]*)(?P<recv>' + RECV + r')\s*(?:->|\.)\s*(?P<f>' + FIELD + r')\s*=\s*(?P<rhs>[^;]+);\s*(?P<tail>/\*.*\*/)?\s*$'
)
GETTER = {"action": "rb_effect_action_str", "source": "rb_effect_source_str", "destination": "rb_effect_dest_str"}
SETTER = {"action": "rb_effect_set_action_str", "source": "rb_effect_set_source_str", "destination": "rb_effect_set_dest_str"}

files = collections.defaultdict(dict)
for (rel, ln), fields in by_line.items():
    files[rel][ln] = fields

total = 0
unhandled = []
for rel, lines in sorted(files.items()):
    path = os.path.join(ROOT, rel)
    if not os.path.isfile(path):
        continue
    src = open(path, encoding="utf-8", errors="replace").read().splitlines(keepends=True)
    for ln, fields in sorted(lines.items()):
        if ln > len(src):
            continue
        raw = src[ln - 1]
        line = raw.rstrip("\r\n")
        eol = raw[len(line):]
        am = ASSIGN.match(line)
        if am and am.group("f") in fields:
            recv = am.group("recv").strip()
            rhs = am.group("rhs").strip()
            rhs = re.sub(r'^\(char\s*\*\)\s*', '', rhs)
            new = "%s%s(%s, %s);%s" % (
                am.group("indent"), SETTER[am.group("f")], recv, rhs,
                (" " + am.group("tail")) if am.group("tail") else "")
            src[ln - 1] = new + eol
            total += 1
            continue
        # Read replacement: match only the reported field(s), with receiver prefix.
        changed = [False]
        def sub(m):
            if m.group("f") not in fields:
                return m.group(0)
            changed[0] = True
            return "%s(%s)" % (GETTER[m.group("f")], m.group("recv").strip())
        new = ACC.sub(sub, line)
        if changed[0]:
            src[ln - 1] = new + eol
            total += 1
        else:
            unhandled.append("%s:%d: %s" % (rel, ln, line.strip()))
    if APPLY:
        open(path, "w", encoding="utf-8", newline="\n").write("".join(src))

print("%s: %d lines rewritten, %d unhandled" % ("APPLIED" if APPLY else "DRY-RUN", total, len(unhandled)))
for u in unhandled:
    print("  " + u)

# Second pass: struct-valued stack receivers need `&` as setter arg 1.
if "--fix-setters" in sys.argv:
    set_re = re.compile(r"^([^:\s]+\.c):(\d+):\d+:\s*error:\s*incompatible type for argument 1 of '(rb_effect_set_(?:action|source|dest)_str)'")
    add_amp = collections.defaultdict(set)
    for line in open(ERRLOG, encoding="utf-8", errors="replace"):
        m = set_re.match(line)
        if m:
            add_amp[m.group(1)].add(int(m.group(2)))
    n_fix = 0
    for rel, lns in sorted(add_amp.items()):
        path = os.path.join(ROOT, rel)
        if not os.path.isfile(path):
            continue
        src = open(path, encoding="utf-8", errors="replace").read().splitlines(keepends=True)
        for ln in sorted(lns):
            if ln > len(src):
                continue
            raw = src[ln - 1]
            new = re.sub(r'\b(rb_effect_set_(?:action|source|dest)_str)\(\s*([A-Za-z_]\w*)\s*,',
                         r'\1(&\2,', raw)
            if new != raw:
                src[ln - 1] = new
                n_fix += 1
        if APPLY:
            open(path, "w", encoding="utf-8", newline="\n").write("".join(src))
    print("%s: %d setter receiver address-of fixes" % ("APPLIED" if APPLY else "DRY-RUN", n_fix))
