#!/usr/bin/env python3
"""R2c mechanical migration of condition field reads from key strcmp to O(1)
typed field IDs (rb_condition_types.h). Dry-run by default; --apply edits.

Rewrites:
  find_val(c, "key")  -> rb_cond_val(c, RB_CF_KEY)
  get_str(c, "key")   -> rb_cond_str(c, RB_CF_KEY)
  get_i(c, "key", o)  -> rb_cond_int(c, RB_CF_KEY, o)
  get_bool(c, "key", o)-> rb_cond_bool(c, RB_CF_KEY, o)
  get_cond(c, "key")  -> rb_cond_obj(c, RB_CF_KEY)
Only literal keys present in the generated RbCondFieldId enum are rewritten;
unknown keys are reported as diagnostics, never guessed.
"""
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HDR = os.path.join(ROOT, "include", "rb_condition_types.h")
MAP = {
    "find_val": "rb_cond_val",
    "get_str": "rb_cond_str",
    "get_i": "rb_cond_int",
    "get_bool": "rb_cond_bool",
    "get_cond": "rb_cond_obj",
}

with open(HDR, encoding="utf-8") as f:
    h = f.read()
IDS = set(re.findall(r"\bRB_CF_([A-Z0-9_]+)\s*=", h))


def split_args(s):
    """Split top-level comma-separated args of a balanced (...) body."""
    args, depth, cur, quote = [], 0, [], None
    for ch in s:
        if quote:
            cur.append(ch)
            if ch == quote:
                quote = None
            continue
        if ch in "\"'":
            quote = ch
            cur.append(ch)
        elif ch in "([{":
            depth += 1
            cur.append(ch)
        elif ch in ")]}":
            depth -= 1
            cur.append(ch)
        elif ch == "," and depth == 0:
            args.append("".join(cur).strip())
            cur = []
        else:
            cur.append(ch)
    args.append("".join(cur).strip())
    return args


def rewrite(text, path):
    out = []
    i, n, changes, unknown = 0, len(text), 0, set()
    pat = re.compile(r"\b(" + "|".join(MAP) + r")\s*\(")
    while True:
        m = pat.search(text, i)
        if not m:
            out.append(text[i:])
            break
        # Find matching ')' for the opening paren at m.end()-1
        open_p = m.end() - 1
        depth, j, quote = 0, open_p, None
        while j < n:
            ch = text[j]
            if quote:
                if ch == quote:
                    quote = None
            elif ch in "\"'":
                quote = ch
            elif ch in "([{":
                depth += 1
            elif ch in ")]}":
                depth -= 1
                if depth == 0:
                    break
            j += 1
        if j >= n:
            out.append(text[i:])
            break
        body = text[open_p + 1:j]
        args = split_args(body)
        key_m = re.fullmatch(r'"([a-z_][a-z_0-9]*)"', args[1]) if len(args) >= 2 else None
        if key_m and key_m.group(1).upper() in IDS:
            if len(args) > 2:
                new_call = "%s(%s, RB_CF_%s, %s)" % (
                    MAP[m.group(1)], args[0], key_m.group(1).upper(), ", ".join(args[2:]))
            else:
                new_call = "%s(%s, RB_CF_%s)" % (
                    MAP[m.group(1)], args[0], key_m.group(1).upper())
            out.append(text[i:m.start()])
            out.append(new_call)
            changes += 1
            i = j + 1
        elif key_m:
            unknown.add(key_m.group(1))
            out.append(text[i:j + 1])
            i = j + 1
        else:
            out.append(text[i:j + 1])
            i = j + 1
    return "".join(out), changes, unknown


def main():
    apply = "--apply" in sys.argv
    targets = [os.path.join(ROOT, "src", "ability", "condition.c")]
    total_chunks = 0
    all_unknown = set()
    for path in targets:
        with open(path, encoding="utf-8") as f:
            src = f.read()
        # Repeat passes so nested get_str(get_cond(c, "x"), "y") rewrites cleanly.
        res, chunks, unknown = src, 0, set()
        for _ in range(6):
            res, c, u = rewrite(res, path)
            chunks += c
            unknown |= u
            if c == 0:
                break
        total_chunks += chunks
        all_unknown |= unknown
        print("%s: %d typed reads" % (os.path.relpath(path, ROOT), chunks))
        if apply and res != src:
            with open(path, "w", encoding="utf-8", newline="\n") as f:
                f.write(res)
    if all_unknown:
        print("UNKNOWN KEYS:", ", ".join(sorted(all_unknown)))
    print("TOTAL:", total_chunks, "(apply=%s)" % apply)


if __name__ == "__main__":
    main()
