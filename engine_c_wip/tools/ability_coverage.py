#!/usr/bin/env python3
"""ability_coverage.py -- which cards with printed abilities are exercised by
the C test corpus (engine_c_wip/tests/test_*.c)?

WHY. The parity suites are ports of Rust clusters, and the corpus has more
cards than any one cluster tests. "All abilities accounted for" needs a
MEASUREMENT, not a feeling: this tool lists, per ability-bearing card, whether
any C test names the card. It is a CARD-LEVEL census -- naming a card in a test
is necessary, not sufficient, for behavioural coverage -- so it is used to FIND
gaps (a card in no test at all cannot be covered), and every gap it reports is
closed by a real behavioural test, never by a comment.

CARD IDENTITY. The trailing printing suffix is NOT part of identity (AGENTS.md),
so numbers are compared by BASE: everything up to and including the card NUMBER
(PL!SP-bp1-004-PR and PL!SP-bp1-004-R are one base). The base is derived from
the number itself -- the first all-digit dash component -- which is why LL-*,
IKZL-* and every other prefix works: an earlier regex-based version only
recognised `PL!` and could never clear an LL-* card (measured: 10 LL-* cards
stuck as "uncovered" no matter what the tests did).

INPUTS (read-only):
  cards/abilities.json   -- every parsed ability and the cards that print it
  cards/cards.json       -- the full card list (for the denominator)
  tests/test_*.c         -- the C corpus (also tests/ported/*.c)

OUTPUT: a summary on stdout and, with --json, a machine-readable record.
Exit status is 0 unless --check is passed and uncovered cards remain.

USAGE (from engine_c_wip):
  py -3 tools/ability_coverage.py
  py -3 tools/ability_coverage.py --check      # non-zero if any card is uncovered
  py -3 tools/ability_coverage.py --json out.json
"""
import glob
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
EC = os.path.dirname(HERE)
REPO = os.path.dirname(EC)


def base_key(card_no):
    """Base identity: up to and including the first all-digit component
    (the card number), dropping the printing suffix. Works for any prefix."""
    parts = card_no.split("-")
    for i, p in enumerate(parts):
        if p.isdigit():
            return "-".join(parts[: i + 1])
    return card_no


def load_json(path):
    with open(path, "r", encoding="utf-8") as f:
        return json.load(f)


def ability_cards():
    """Base key -> one representative full card number, from abilities.json."""
    data = load_json(os.path.join(REPO, "cards", "abilities.json"))
    entries = data.get("unique_abilities") or data.get("abilities") or []
    out = {}
    for ab in entries:
        for spec in ab.get("cards") or []:
            no = spec.split("|")[0].strip()
            if not no:
                continue
            out.setdefault(base_key(no), no)
    return out


def all_cards():
    data = load_json(os.path.join(REPO, "cards", "cards.json"))
    # cards.json is a DICT keyed by card number (measured), each value a record
    # that also carries card_no; a list form is accepted for older generations.
    items = data.values() if isinstance(data, dict) else data
    out = {}
    for c in items:
        no = c.get("card_no") or c.get("number") or ""
        if no:
            out.setdefault(base_key(no), no)
    return out


def test_files():
    paths = sorted(glob.glob(os.path.join(EC, "tests", "test_*.c")))
    paths += sorted(glob.glob(os.path.join(EC, "tests", "ported", "*.c")))
    return paths


def test_references(base_keys):
    """Which base keys appear in any C test? Exact substring search of each
    known base number -- no regex, so no prefix can be silently unsupported."""
    refs = set()
    for p in test_files():
        with open(p, "r", encoding="utf-8", errors="replace") as f:
            text = f.read()
        for bk in base_keys:
            if bk in text:
                refs.add(bk)
    return refs


def main(argv):
    # Card numbers carry the FULLWIDTH plus (U+FF0B) in the printing suffix;
    # a cp932/cp1252 console cannot round-trip it and printed "P\uff0b{-0" as
    # mojibake ("P�{"), so the uncovered list could not be copy-pasted into a
    # test. backslashreplace keeps every byte of information and stays ASCII.
    try:
        sys.stdout.reconfigure(errors="backslashreplace")
    except Exception:
        pass
    want_json = None
    check = "--check" in argv
    if "--json" in argv:
        want_json = argv[argv.index("--json") + 1]
    ab_cards = ability_cards()
    cards = all_cards()
    refs = test_references(ab_cards)
    covered = sorted(k for k in ab_cards if k in refs)
    uncovered = sorted(k for k in ab_cards if k not in refs)
    print("ability-bearing cards : %d" % len(ab_cards))
    print("all cards in database: %d" % len(cards))
    print("referenced by tests   : %d of %d (%.1f%%)" % (
        len(covered), len(ab_cards),
        100.0 * len(covered) / len(ab_cards) if ab_cards else 0.0))
    print("UNCOVERED (%d):" % len(uncovered))
    for k in uncovered:
        print("  %s" % ab_cards[k])
    if want_json:
        with open(want_json, "w", encoding="utf-8") as f:
            json.dump({
                "ability_cards": len(ab_cards),
                "covered": [ab_cards[k] for k in covered],
                "uncovered": [ab_cards[k] for k in uncovered],
            }, f, ensure_ascii=False, indent=1)
        print("wrote %s" % want_json)
    if check and uncovered:
        print("COVERAGE GAP: %d ability-bearing card(s) appear in no C test"
              % len(uncovered))
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
