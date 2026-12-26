#!/usr/bin/env python3
"""R1g: migrate tests/ and tools/*.c from the removed extra_k/extra_v/n_extra
string bag onto the canonical rb_effect_extra* seam (see src/core/alloc.c).

Dry-run by default; --apply writes. Irregular patterns are reported, never
silently rewritten. The typed backing store lives in include/rb_effect_extras.h.
"""
import glob
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
APPLY = "--apply" in sys.argv

ELEM = r"[A-Za-z_][A-Za-z0-9_]*(?:\[\d+\])*(?:\s*(?:->|\.)\s*[A-Za-z_][A-Za-z0-9_]*(?:\[\d+\])*)*"
STR = r'"(?:\\.|[^"\\])*"'
VAL = r'(?:\(char\s*\*\))?(?:' + STR + r'|[A-Za-z_][A-Za-z0-9_]*)'


def owner(s):
    """Callers of this helper pass the ELEM captured before `->n_extra`, hence
    always a pointer: pass it directly, do not add `&`."""
    return s.strip()


def owner_val(s):
    """Writes capture ELEM before `.extra_k[...]`, hence a struct value."""
    return "&" + s.strip()


def rewrite_lookup(s):
    """Single-key scan loops whose entire body returns the value or a bool."""
    hdr = r'for\s*\(\s*int\s+(?P<v>\w+)\s*=\s*0\s*;\s*\1\s*<\s*(?P<E>' + ELEM + r')\s*->\s*n_extra\s*;\s*\1\+\+\s*\)\s*'
    ek = lambda e, v: re.escape(e) + r'->extra_k\[' + re.escape(v) + r'\]'
    ev = lambda e, v: re.escape(e) + r'->extra_v\[' + re.escape(v) + r'\]'

    # return E->extra_v[i] when key == K
    p1 = re.compile(
        hdr + r'if\s*\(\s*' + ek('(?P=E)', '(?P=v)') + r'\s*&&\s*!?strcmp\s*\(\s*' +
        ek('(?P=E)', '(?P=v)') + r'\s*,\s*(?P<K>' + STR + r')\s*\)\s*(?:==\s*0)?\s*\)\s*'
        r'return\s+' + ev('(?P=E)', '(?P=v)') + r'\s*;'
    )
    def f1(m):
        return "return rb_effect_extra(%s, %s);" % (owner(m.group("E")), m.group("K"))
    s, n1 = p1.subn(f1, s)

    # tools/audit_w_gate.c style truthy check
    p2 = re.compile(
        hdr + r'if\s*\(\s*' + ek('(?P=E)', '(?P=v)') + r'\s*&&\s*!strcmp\s*\(\s*' +
        ek('(?P=E)', '(?P=v)') + r'\s*,\s*(?P<K>' + STR + r'|[A-Za-z_]\w*' + r')\s*\)\s*&&\s*' +
        ev('(?P=E)', '(?P=v)') + r'\s*&&\s*\(\s*!strcmp\s*\(\s*' +
        ev('(?P=E)', '(?P=v)') + r'\s*,\s*"true"\s*\)\s*\|\|\s*!strcmp\s*\(\s*' +
        ev('(?P=E)', '(?P=v)') + r'\s*,\s*"1"\s*\)\s*\)\s*\)\s*return\s+1\s*;'
    )
    def f2(m):
        return ('{ const char *rb_xv = rb_effect_extra(%s, %s); '
                'return rb_xv && (!strcmp(rb_xv, "true") || !strcmp(rb_xv, "1")); }'
                % (owner(m.group("E")), m.group("K")))
    s, n2 = p2.subn(f2, s)

    # tools/audit_t7_decoders.c style presence check
    p3 = re.compile(
        hdr + r'if\s*\(\s*' + ek('(?P=E)', '(?P=v)') + r'\s*&&\s*!strcmp\s*\(\s*' +
        ek('(?P=E)', '(?P=v)') + r'\s*,\s*(?P<K>' + STR + r'|[A-Za-z_]\w*' + r')\s*\)\s*\)\s*return\s+1\s*;'
    )
    def f3(m):
        return "return rb_effect_has_extra(%s, %s);" % (owner(m.group("E")), m.group("K"))
    s, n3 = p3.subn(f3, s)
    return s, n1 + n2 + n3


PAIR = re.compile(
    r'(?P<E>' + ELEM + r')(?P<sep>\s*(?:->|\.)\s*)extra_k\[(?P<idx>\d+)\]\s*=\s*(?P<k>' + VAL + r')\s*;\s*'
    r'(?P=E)(?P=sep)extra_v\[(?P=idx)\]\s*=\s*(?P<v>' + VAL + r')\s*;'
)
COUNT_ASSIGN = re.compile(r'(?P<E>' + ELEM + r')\s*(?:->|\.)\s*n_extra\s*=\s*\d+\s*;')


def rewrite_writes(s):
    n = 0
    while True:
        m = PAIR.search(s)
        if not m:
            break
        repl = "rb_effect_append_extra_borrowed(%s, %s, %s);" % (
            owner_val(m.group("E")), m.group("k"), m.group("v"))
        s = s[:m.start()] + repl + s[m.end():]
        n += 1
    lines = []
    for line in s.splitlines(keepends=True):
        cm = COUNT_ASSIGN.search(line)
        if cm and not line[:cm.start()].strip() and not line[cm.end():].strip():
            n += 1
            continue
        lines.append(line)
    s = "".join(lines)
    # Inline trailing `e.n_extra=1;` after another statement on the same line.
    inline = re.compile(r'(?<=[;{}])\s*' + ELEM + r'\s*(?:->|\.)\s*n_extra\s*=\s*\d+\s*;')
    s, ni = inline.subn("", s)
    return s, n + ni


def rewrite_append_helper(s):
    p = re.compile(
        r'if\s*\(\s*e->n_extra\s*>=\s*RB_MAX_EXTRA\s*\)\s*return\s*;\s*'
        r'e->extra_k\[e->n_extra\]\s*=\s*\(char\s*\*\)\s*k\s*;\s*'
        r'e->extra_v\[e->n_extra\]\s*=\s*\(char\s*\*\)\s*v\s*;\s*'
        r'e->n_extra\+\+'
    )
    s, n = p.subn("rb_effect_append_extra_borrowed(e, k, v);", s)
    p2 = re.compile(
        r'if\s*\(i\s*>=\s*RB_MAX_EXTRA\)\s*return\s*;\s*'
        r'e->extra_k\[i\]\s*=\s*\(char\s*\*\)\s*k\s*;\s*'
        r'e->extra_v\[i\]\s*=\s*\(char\s*\*\)\s*v\s*;\s*'
        r'if\s*\(e->n_extra\s*<\s*i\s*\+\s*1\)\s*e->n_extra\s*=\s*i\s*\+\s*1\s*;'
    )
    s, n2 = p2.subn("rb_effect_append_extra_borrowed(e, k, v);", s)
    return s, n + n2


def rewrite_iteration(s):
    """for (int i = 0; i < E->n_extra; i++) { ... E->extra_k[i] ... E->extra_v[i] ... }"""
    n = 0
    hdr = re.compile(
        r'for\s*\(\s*(?:int\s+)?(?P<v>\w+)\s*=\s*0\s*;\s*\1\s*<\s*(?P<E>' +
        ELEM + r')\s*->\s*n_extra\s*;\s*\1\+\+\s*\)'
    )
    pos = 0
    while True:
        m = hdr.search(s, pos)
        if not m:
            break
        e, v = m.group("E"), m.group("v")
        p = m.end()
        while p < len(s) and s[p] in " \t\r\n":
            p += 1
        if p < len(s) and s[p] == "{":
            depth = 0
            q = p
            while q < len(s):
                if s[q] == "{":
                    depth += 1
                elif s[q] == "}":
                    depth -= 1
                    if depth == 0:
                        q += 1
                        break
                q += 1
        else:
            q = s.find(";", p) + 1
        body = s[p:q]
        k_re = re.compile(re.escape(e) + r'->extra_k\[' + re.escape(v) + r'\]')
        v_re = re.compile(re.escape(e) + r'->extra_v\[' + re.escape(v) + r'\]')
        if "n_extra" in body or not (k_re.search(body) or v_re.search(body)):
            pos = m.end()   # irregular: leave for manual migration
            continue
        oe = owner(e)
        body = k_re.sub("rb_effect_extra_key_at(%s, %s)" % (oe, v), body)
        body = v_re.sub("rb_effect_extra_value_at(%s, %s)" % (oe, v), body)
        new_hdr = "for (int %s = 0; %s < rb_effect_extra_count(%s); %s++)" % (v, v, oe, v)
        s = s[:m.start()] + new_hdr + body + s[q:]
        pos = m.start() + len(new_hdr) + len(body)
        n += 1
    return s, n


files = sorted(glob.glob(os.path.join(ROOT, "tests", "**", "*.c"), recursive=True)
               + glob.glob(os.path.join(ROOT, "tests", "**", "*.h"), recursive=True)
               + glob.glob(os.path.join(ROOT, "tools", "*.c")))
total = 0
leftovers = []
for f in files:
    orig = open(f, encoding="utf-8", errors="replace").read()
    s = orig
    for fn in (rewrite_lookup, rewrite_writes, rewrite_append_helper, rewrite_iteration):
        s, n = fn(s)
        total += n
    for _ in range(4):
        s2, n = rewrite_iteration(s)
        s = s2
        total += n
        if n == 0:
            break
    # Readability: split `for (...)if (...)` onto separate lines, preserving indent.
    if "--format-loops" in sys.argv:
        fmt = re.compile(r'^([ \t]*)(for\s*\([^;\n]*;\s*[^;\n]*;\s*[^)\n]*\))\s*if\s*\(', re.M)
        def fmt_sub(m):
            return m.group(1) + m.group(2) + "\n" + m.group(1) + "    if ("
        s, nf = fmt.subn(fmt_sub, s)
        total += nf
    if "--fix-pointer-args" in sys.argv:
        # Corrects the first migration pass, where owner() prepended `&` to
        # pointer ELEM captured before `->n_extra`.
        fix = re.compile(
            r'\b(rb_effect_(?:extra|has_extra|extra_count|extra_key_at|extra_value_at))\(&([A-Za-z_]\w*)(?=[,)])')
        s, nf = fix.subn(r'\1(\2', s)
        total += nf
    if s != orig and APPLY:
        open(f, "w", encoding="utf-8", newline="\n").write(s)
    for i, line in enumerate(s.splitlines(), 1):
        if re.search(r'\bn_extra\b|\bextra_k\b|\bextra_v\b|\bRB_MAX_EXTRA\b', line):
            leftovers.append("%s:%d: %s" % (os.path.relpath(f, ROOT), i, line.strip()))

print("%s: %d rewrites, %d leftover lines" % ("APPLIED" if APPLY else "DRY-RUN", total, len(leftovers)))
for line in leftovers:
    print("  " + line)
