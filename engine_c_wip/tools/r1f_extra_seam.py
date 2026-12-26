#!/usr/bin/env python3
"""R1f: collapse the AbilityEffect extras bag onto the canonical seam.

Mechanically rewrites, across engine_c_wip/src:
  1. every static `*_extra(e, key)` lookup helper -> calls to rb_effect_extra()
     (definition + forward declaration deleted),
  2. the setter helpers eff_set_extra / effect_set_extra -> rb_effect_set_extra(),
  3. every single-key inline scan loop
        for (i ... n_extra) if (E->extra_k[i] && !strcmp(E->extra_k[i], "K") ...)
     -> { const char *rb_xv = rb_effect_extra(E, "K"); if (presence ...) ... }

Anything it does not recognise is left untouched and listed in the report, so
the leftovers are small and visible. Run with --apply to write; default is a
dry run. Idempotent: already-rewritten files produce no further changes.
"""
import os
import re
import sys

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "src")

# (relative path, helper name) — pure lookup helpers only.
GETTERS = [
    ("ability/choice.c", "choice_effect_extra"),
    ("ability/choice.c", "choice_eff_extra"),
    ("ability/compound.c", "eff_extra"),
    ("ability/cost.c", "eff_extra"),
    ("ability/cost.c", "cr_eff_extra"),
    ("ability/describe.c", "d_extra"),
    ("ability/dynamic_count.c", "dc_extra"),
    ("ability/effects/ability.c", "gain_extra"),
    ("ability/effects/ability_effects.c", "effect_extra"),
    ("ability/effects/custom.c", "custom_extra"),
    ("ability/effects/draw.c", "draw_extra"),
    ("ability/effects/executor.c", "effect_extra"),
    ("ability/effects/look.c", "look_extra"),
    ("ability/effects/misc.c", "eff_extra"),
    ("ability/effects/move.c", "cmf_extra"),
    ("ability/effects/move_missing.c", "cmf_extra"),
    ("ability/effects/rules.c", "r_extra"),
    ("ability/effects/score.c", "sc_extra"),
    ("ability/effects/state.c", "s_eff_extra"),
    ("ability/resolver.c", "eff_extra"),
    ("ability/util.c", "eff_extra"),
    ("core/card.c", "fx_extra"),
    ("core/modifiers.c", "cost_extra"),
    ("engine.c", "extra"),
    ("game/game_setup.c", "setup_effect_extra"),
    ("turn/phase.c", "ptc_effect_extra"),
    ("turn/triggers.c", "cextra"),
]

SETTERS = [
    ("ability/compound.c", "eff_set_extra"),
    ("ability/vm.c", "effect_set_extra"),
]


def find_matching(s, i, open_ch, close_ch):
    depth = 0
    n = len(s)
    while i < n:
        c = s[i]
        if c == open_ch:
            depth += 1
        elif c == close_ch:
            depth -= 1
            if depth == 0:
                return i
        i += 1
    return -1


def strip_def(s, name):
    """Delete `static ... name(...) {...}` and any forward decl of it."""
    changed = False
    # forward declaration (may be multi-line signature but ends with ';')
    fwd = re.compile(
        r'^[ \t]*static\s+[^;{}]*?\b' + re.escape(name) + r'\s*\([^;{}]*\)\s*;[ \t]*\n',
        re.M)
    s2, n = fwd.subn('', s)
    if n:
        changed = True
        s = s2
    # definition
    m = re.search(
        r'^[ \t]*static\s+[A-Za-z_][A-Za-z0-9_\s\*]*?\b' + re.escape(name) +
        r'\s*\([^;{}]*\)\s*\{', s, re.M)
    if m:
        b = m.end() - 1
        e = find_matching(s, b, '{', '}')
        if e > 0:
            # swallow the trailing newline
            end = e + 1
            while end < len(s) and s[end] in ' \t':
                end += 1
            if end < len(s) and s[end] == '\n':
                end += 1
            s = s[:m.start()] + s[end:]
            changed = True
    return s, changed


def collapse_helpers(s, pairs, new_name):
    for name in pairs:
        s, ch = strip_def(s, name)
        if ch:
            # rename remaining calls (word boundary, call syntax)
            s = re.sub(r'\b' + re.escape(name) + r'\s*\(', new_name + '(', s)
    return s


# ── inline loop rewrite ─────────────────────────────────────────────────────

ELEM = r'[A-Za-z_]\w*(?:\[[^\]]+\])?(?:(?:->|\.)[A-Za-z_]\w*(?:\[[^\]]+\])?)*'


def skip_ws(s, i):
    while i < len(s) and s[i] in ' \t\r\n':
        i += 1
    return i


def scan_stmt(s, i):
    """Return the index just past one C statement starting at/after i."""
    i = skip_ws(s, i)
    if i >= len(s):
        return i
    if s[i] == '{':
        e = find_matching(s, i, '{', '}')
        return e + 1 if e >= 0 else i
    if s[i] == ';':
        return i + 1
    m = re.match(r'(?:if|for|while|switch)\s*\(', s[i:])
    if m:
        po = i + m.end() - 1
        pc = find_matching(s, po, '(', ')')
        if pc < 0:
            return i
        end = scan_stmt(s, pc + 1)
        j = skip_ws(s, end)
        if s[j:j + 4] == 'else':
            end = scan_stmt(s, j + 4)
        return end
    depth = 0
    e = i
    while e < len(s):
        c = s[e]
        if c in '({':
            depth += 1
        elif c in ')}':
            if depth == 0:
                return e
            depth -= 1
        elif c == ';' and depth == 0:
            return e + 1
        e += 1
    return e


def parse_loop_header(header):
    """-> (elem, sep, var) or None."""
    m = re.search(r'(' + ELEM + r')\s*(->|\.)\s*n_extra', header)
    if not m:
        return None
    elem, sep = m.group(1), m.group(2)
    mv = re.search(r'\(\s*(?:[A-Za-z_]\w*\s+)?([A-Za-z_]\w*)\s*=', header)
    if not mv:
        return None
    var = mv.group(1)
    return elem, sep, var


def rewrite_single_key_loop(header, body):
    """Return replacement text, or None if the loop shape is not recognised."""
    parsed = parse_loop_header(header)
    if not parsed:
        return None
    elem, sep, var = parsed
    k_re = re.escape(elem) + r'\s*' + re.escape(sep) + r'\s*extra_k\s*\[\s*' + re.escape(var) + r'\s*\]'
    v_re = re.escape(elem) + r'\s*' + re.escape(sep) + r'\s*extra_v\s*\[\s*' + re.escape(var) + r'\s*\]'
    kr = re.compile(k_re)
    vr = re.compile(v_re)

    # Must not be a storage-managing loop.
    if re.search(r'n_extra', body):
        return None
    if 'continue' in body:
        return None
    # extra_k only in K_re form, extra_v only in V_re form
    if len(kr.findall(body)) == 0:
        return None
    if len(kr.findall(body)) != len(re.findall(r'extra_k', body)):
        return None
    if len(vr.findall(body)) != len(re.findall(r'extra_v', body)):
        return None
    # loop variable must not be used as a free identifier outside K/V
    stripped = kr.sub('', body)
    stripped = vr.sub('', stripped)
    if re.search(r'\b' + re.escape(var) + r'\b', stripped):
        return None
    # no assignment into the value slot
    if re.search(v_re + r'\s*=', body):
        return None
    # no `else` at the top of the body (multi-branch dispatch is manual)
    core = body.strip()
    if core.startswith('{') and core.endswith('}'):
        core = core[1:-1].strip()
    if not core.startswith('if'):
        return None
    # locate the guard of the leading if
    im = re.match(r'if\s*\(', core)
    if not im:
        return None
    po = im.end() - 1
    pc = find_matching(core, po, '(', ')')
    if pc < 0:
        return None
    guard = core[po + 1:pc]
    then_end = scan_stmt(core, pc + 1)
    rest = core[pc + 1:then_end].strip()
    after = core[then_end:].strip()
    if re.match(r'^else\b', after) or re.match(r'^else\b', rest):
        return None
    if after:
        # extra statements after the leading if: not a single-lookup body
        return None
    if re.search(r'\belse\b', guard):
        return None

    # key tests inside the guard (K, optionally followed by a V truthiness
    # test, then the strcmp on K)
    opt_v = r'(?:' + v_re + r'\s*&&\s*)?'
    key_single = re.compile(
        k_re + r'\s*&&\s*' + opt_v + r'!strcmp\s*\(\s*' + k_re + r'\s*,\s*"([^"]+)"\s*\)')
    key_single_eq = re.compile(
        k_re + r'\s*&&\s*' + opt_v + r'strcmp\s*\(\s*' + k_re + r'\s*,\s*"([^"]+)"\s*\)\s*==\s*0')
    key_any = re.compile(
        k_re + r'\s*&&\s*' + opt_v + r'\(\s*(?:!strcmp\s*\(\s*' + k_re + r'\s*,\s*"([^"]+)"\s*\)\s*\|\|\s*)+!strcmp\s*\(\s*' + k_re + r'\s*,\s*"([^"]+)"\s*\)\s*\)')

    found_keys = []
    matches = []
    for rx in (key_single, key_single_eq, key_any):
        for mm in rx.finditer(guard):
            matches.append((mm.start(), mm.end(), rx, mm))
    # Also reject if guard mentions strcmp(K, ...) not covered by a match
    total_k_strcmp = len(re.findall(r'strcmp\s*\(\s*' + k_re, guard))
    if len(matches) != 1:
        return None
    # ensure every strcmp(K, "x") in guard is inside the matched span
    ms, me, rx, mm = matches[0]
    outside = guard[:ms] + guard[me:]
    if re.search(r'strcmp\s*\(\s*' + k_re, outside):
        return None

    if rx is key_any:
        keys = re.findall(r'!strcmp\s*\(\s*' + k_re + r'\s*,\s*"([^"]+)"\s*\)', mm.group(0))
        arr = ', '.join('"%s"' % k for k in keys)
        getter = 'rb_effect_extra_any(%s, (const char *const[]){%s}, %d)' % (elem, arr, len(keys))
        haser = 'rb_effect_has_extra_any(%s, (const char *const[]){%s}, %d)' % (elem, arr, len(keys))
    else:
        key = mm.group(1)
        getter = 'rb_effect_extra(%s, "%s")' % (elem, key)
        haser = 'rb_effect_has_extra(%s, "%s")' % (elem, key)

    # `K && V && strcmp(K, ...)` also required a non-NULL value
    if vr.search(mm.group(0)):
        keyexpr = '(rb_xv != NULL)'
    else:
        keyexpr = haser
    guard2 = guard[:ms] + keyexpr + guard[me:]
    guard2 = vr.sub('rb_xv', guard2)
    rest2 = vr.sub('rb_xv', rest)
    # A `break;` in the body only ended the scan loop. Once the loop is gone
    # it would be a syntax error, so strip scan-breaks (but refuse the loop if
    # the body has a nested loop/switch whose break we must keep).
    if re.search(r'\bbreak\b', rest2):
        if re.search(r'\b(for|while|switch|do)\b', rest2):
            return None
        rest2 = re.sub(r'\bbreak\s*;\s*', '', rest2)
    out = '{ const char *rb_xv = %s; if (%s) %s }' % (getter, guard2, rest2)
    return out


def rewrite_loops(s):
    """Rewrite all recognised inline n_extra loops. Returns (s, kept_report)."""
    spans = []
    for m in re.finditer(r'\bfor\s*\(', s):
        po = m.end() - 1
        pc = find_matching(s, po, '(', ')')
        if pc < 0:
            continue
        header = s[po:pc + 1]
        if 'n_extra' not in header:
            continue
        k = pc + 1
        while k < len(s) and s[k] in ' \t\r\n':
            k += 1
        if k < len(s) and s[k] == '{':
            bc = find_matching(s, k, '{', '}')
            if bc < 0:
                continue
            body = s[k:bc + 1]
            end = bc + 1
        else:
            end = scan_stmt(s, k)
            body = s[k:end]
        spans.append((m.start(), end, header, body))

    kept = []
    for start, end, header, body in reversed(spans):
        rep = rewrite_single_key_loop(header, body)
        if rep is None:
            ln = s[:start].count('\n') + 1
            kept.append(ln)
            continue
        s = s[:start] + rep + s[end:]
    return s, kept


def direct_access_lines(s):
    """Lines that still touch the bag outside the seam functions."""
    out = []
    for i, line in enumerate(s.splitlines(), 1):
        if re.search(r'\bextra_[kv]\b|\bn_extra\b', line):
            out.append((i, line.strip()[:140]))
    return out


def main():
    apply = '--apply' in sys.argv
    files = []
    for dp, _, fs in os.walk(ROOT):
        for f in fs:
            if f.endswith('.c'):
                files.append(os.path.relpath(os.path.join(dp, f), ROOT).replace('\\', '/'))
    files.sort()

    by_get = {}
    for rel, name in GETTERS:
        by_get.setdefault(rel, []).append(name)
    by_set = {}
    for rel, name in SETTERS:
        by_set.setdefault(rel, []).append(name)

    total_changed = 0
    for rel in files:
        path = os.path.join(ROOT, rel)
        s = open(path, encoding='utf-8', errors='surrogateescape').read()
        orig = s
        if rel in by_get:
            s = collapse_helpers(s, by_get[rel], 'rb_effect_extra')
        if rel in by_set:
            s = collapse_helpers(s, by_set[rel], 'rb_effect_set_extra')
        s, kept = rewrite_loops(s)
        if s != orig:
            total_changed += 1
            if apply:
                open(path, 'w', encoding='utf-8', errors='surrogateescape', newline='').write(s)
        left = direct_access_lines(s)
        if left or kept:
            print('--- %s%s' % (rel, '' if s != orig else '  (unchanged)'))
            if kept:
                print('    unhandled loops at lines (pre-rewrite): %s' % kept)
            for ln, line in left:
                print('    %5d  %s' % (ln, line))
    print('files changed: %d%s' % (total_changed, '' if apply else '  (dry run)'))


if __name__ == '__main__':
    main()
