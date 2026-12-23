#!/usr/bin/env python3
"""parity_harness.py -- normalized per-action state diff for the Rust/C parity
oracle (ENGINE_STRATEGY section 5.2).

The contract is in docs/PARITY_HARNESS_DESIGN.md. Each engine writes JSON Lines:

    {"seq": 0, "kind": "setup", "action": "setup", "state": {...}}
    {"seq": 1, "kind": "state", "action": "play ...", "state": {...}}

This driver does NOT know engine internals. It validates the dump shape,
canonicalizes it (sorted object keys, order-preserving arrays, no floats), and
reports the first differing field of the first differing action.

Usage:
    python tools/parity_harness.py --selftest
    python tools/parity_harness.py --diff rust.jsonl c.jsonl [--max-report N]

Exit status: 0 identical, 1 divergent, 2 malformed input.
"""
import argparse
import json
import sys

KINDS = ("setup", "state", "error")


def fail(msg):
    print("error: " + msg, file=sys.stderr)
    return 2


def load_dump(path):
    """Load and validate a JSONL dump. Returns a list of records."""
    records = []
    with open(path, encoding="utf-8") as f:
        for lineno, line in enumerate(f, 1):
            line = line.strip()
            if not line:
                continue
            try:
                rec = json.loads(line)
            except json.JSONDecodeError as exc:
                raise ValueError("%s:%d: not JSON: %s" % (path, lineno, exc))
            if not isinstance(rec, dict):
                raise ValueError("%s:%d: record is not an object" % (path, lineno))
            for key in ("seq", "kind", "action", "state"):
                if key not in rec:
                    raise ValueError("%s:%d: missing %r" % (path, lineno, key))
            if rec["kind"] not in KINDS:
                raise ValueError("%s:%d: unknown kind %r" % (path, lineno, rec["kind"]))
            if not isinstance(rec["state"], dict):
                raise ValueError("%s:%d: state is not an object" % (path, lineno))
            if records and rec["seq"] != records[-1]["seq"] + 1:
                raise ValueError("%s:%d: seq %r is not contiguous" %
                                 (path, lineno, rec["seq"]))
            records.append(rec)
    if not records:
        raise ValueError("%s: empty dump" % path)
    return records


def normalize(value):
    """Canonical form: object keys sorted recursively, arrays keep order,
    floats rejected (the contract has no floats), everything else as-is."""
    if isinstance(value, dict):
        return {k: normalize(value[k]) for k in sorted(value)}
    if isinstance(value, list):
        return [normalize(v) for v in value]
    if isinstance(value, float):
        raise ValueError("float in dump: %r (the contract has no floats)" % value)
    return value


def diff_value(a, b, path, out, limit):
    """Recursively compare two normalized values, appending human-readable
    paths to out (at most limit)."""
    if len(out) >= limit:
        return
    if type(a) is not type(b):
        out.append("%s: type %s vs %s" % (path, type(a).__name__, type(b).__name__))
        return
    if isinstance(a, dict):
        for key in sorted(set(a) | set(b)):
            if key not in a:
                out.append("%s.%s: missing in A (B=%r)" % (path, key, b[key]))
            elif key not in b:
                out.append("%s.%s: missing in B (A=%r)" % (path, key, a[key]))
            else:
                diff_value(a[key], b[key], "%s.%s" % (path, key), out, limit)
            if len(out) >= limit:
                return
        return
    if isinstance(a, list):
        if len(a) != len(b):
            out.append("%s: length %d vs %d" % (path, len(a), len(b)))
        for i in range(min(len(a), len(b))):
            diff_value(a[i], b[i], "%s[%d]" % (path, i), out, limit)
            if len(out) >= limit:
                return
        return
    if a != b:
        out.append("%s: %r vs %r" % (path, a, b))


def diff_dumps(recs_a, recs_b, max_report=20):
    """Return a list of divergence lines (empty means identical)."""
    out = []
    if len(recs_a) != len(recs_b):
        out.append("record count: %d vs %d" % (len(recs_a), len(recs_b)))
    for ra, rb in zip(recs_a, recs_b):
        tag = "seq %d (%s)" % (ra["seq"], ra["action"])
        if ra["seq"] != rb["seq"]:
            out.append("%s: seq %r vs %r" % (tag, ra["seq"], rb["seq"]))
        if ra["action"] != rb["action"]:
            out.append("%s: action text %r vs %r" % (tag, ra["action"], rb["action"]))
        if ra["kind"] != rb["kind"]:
            out.append("%s: kind %r vs %r" % (tag, ra["kind"], rb["kind"]))
        before = len(out)
        diff_value(normalize(ra["state"]), normalize(rb["state"]), tag, out, max_report)
        if len(out) > before:
            # One action is enough context for a first report; the differ can
            # be re-run with a larger --max-report for the whole file.
            break
    return out[:max_report]


def _rec(seq, kind, action, state):
    return {"seq": seq, "kind": kind, "action": action, "state": state}


def selftest():
    checks = 0
    base = [
        _rec(0, "setup", "setup", {"turn": 1, "p": [{"hand": ["A", "B"]}]}),
        _rec(1, "state", "play A 0", {"turn": 1, "p": [{"hand": ["B"]}],
                                     "mods": {"score": {"A": {"set": 0, "add": 1}}}}),
    ]

    def expect(name, got, want):
        nonlocal checks
        checks += 1
        if got != want:
            raise AssertionError("%s:\n  got  %r\n  want %r" % (name, got, want))

    expect("identical dumps are equal", diff_dumps(base, base), [])
    changed = json.loads(json.dumps(base))
    changed[0]["state"]["turn"] = 2
    expect("scalar change detected",
           diff_dumps(base, changed),
           ["seq 0 (setup).turn: 1 vs 2"])
    reordered = json.loads(json.dumps(base))
    reordered[0]["state"]["p"][0]["hand"] = ["B", "A"]
    expect("list ORDER is significant",
           diff_dumps(base, reordered),
           ["seq 0 (setup).p[0].hand[0]: 'A' vs 'B'",
            "seq 0 (setup).p[0].hand[1]: 'B' vs 'A'"])
    missing = json.loads(json.dumps(base))
    del missing[1]["state"]["mods"]
    expect("missing field detected",
           diff_dumps(base, missing),
           ["seq 1 (play A 0).mods: missing in B (A={'score': {'A': {'add': 1, 'set': 0}}})"])
    short = base[:1]
    expect("record count detected",
           diff_dumps(base, short),
           ["record count: 2 vs 1"])
    try:
        normalize({"x": 1.5})
        expect("float rejected", "no error", "ValueError")
    except ValueError:
        expect("float rejected", "ValueError", "ValueError")
    print("parity_harness selftest: %d checks passed" % checks)
    return 0


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--selftest", action="store_true",
                    help="run the built-in checks on the normalizer/differ")
    ap.add_argument("--diff", nargs=2, metavar=("A", "B"),
                    help="two JSONL dumps to compare")
    ap.add_argument("--max-report", type=int, default=20,
                    help="maximum divergence lines to print (default 20)")
    args = ap.parse_args(argv)

    if args.selftest:
        return selftest()
    if not args.diff:
        return fail("nothing to do: pass --selftest or --diff A B")
    try:
        a = load_dump(args.diff[0])
        b = load_dump(args.diff[1])
    except (OSError, ValueError) as exc:
        return fail(str(exc))
    out = diff_dumps(a, b, args.max_report)
    if not out:
        print("parity_harness: %d records identical" % len(a))
        return 0
    print("parity_harness: DIVERGENCE (%d record(s) in A, %d in B)" %
          (len(a), len(b)))
    for line in out:
        print("  " + line)
    return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
