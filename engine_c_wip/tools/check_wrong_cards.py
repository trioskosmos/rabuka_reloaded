#!/usr/bin/env python3
"""Wrong-card identity check for the C test corpus.

A test file that stages two CONFUSABLE card numbers -- same character and
number, different set segment (`bp2` vs `pb2`, `sd1` vs `pb1`) -- is staging
two DIFFERENT cards that read as one at a glance, so a transposition silently
tests the wrong card.  AGENTS.md records exactly that failure ("bp2 vs pb2 are
DIFFERENT CARDS that share character + number").

`cards/test_inventory.py` has this smell for the RUST corpus only; nothing
looked at `engine_c_wip/tests`.  This is the C gate's own check.

Rules:
  * a group is keyed by the card number with its SET SEGMENT wildcarded, so
    confusable prints group together;
  * the rarity suffix stays in the key: same number + different rarity is ONE
    card (AGENTS.md), not a confusable pair;
  * a file that pins identity (`assert_card_identity`, or compares `card_no`
    itself) may stage a confusable pair on purpose -- it is reported as
    pinned, not as a failure;
  * C comments are stripped first: a commented-out card number is not staged.

Usage:
    py -3 engine_c_wip/tools/check_wrong_cards.py [TESTS_DIR]

Exit status: 0 clean, 1 unpinned confusable group(s), 2 bad invocation.
"""
import re
import sys
from pathlib import Path

# Same literal shape as cards/test_inventory.py Q_CARD_NO_RE.
CARD_NO = re.compile(r'"(PL![A-Za-z0-9!\-\+＋]+?)"')
# The set segment is the only part wildcarded for grouping.
SET_SEG = re.compile(r"-(bp\d+|sd\d+|pb\d+|cl\d+|PR)-")
# A file with one of these has a guard against a mis-staged card.
PIN = re.compile(r"assert_card_identity|card_no")
LINE_COMMENT = re.compile(r"//[^\n]*")
BLOCK_COMMENT = re.compile(r"/\*.*?\*/", re.S)


def group_key(card_no):
    return SET_SEG.sub("-SET-", card_no)


def scan(path):
    """(groups_with_more_than_one_number, file_pins_identity) for one file."""
    text = path.read_text(encoding="utf-8", errors="replace")
    code = BLOCK_COMMENT.sub(" ", LINE_COMMENT.sub(" ", text))
    groups = {}
    for no in CARD_NO.findall(code):
        groups.setdefault(group_key(no), set()).add(no)
    pinned = bool(PIN.search(code))
    return [(k, sorted(v)) for k, v in sorted(groups.items()) if len(v) > 1], pinned


def main(argv):
    if len(argv) > 2:
        print(__doc__, file=sys.stderr)
        return 2
    root = (Path(argv[1]) if len(argv) == 2
            else Path(__file__).resolve().parent.parent / "tests")
    if not root.is_dir():
        print(f"check_wrong_cards: not a directory: {root}", file=sys.stderr)
        return 2
    files = sorted(root.rglob("*.c"))
    unpinned = []
    n_pinned = 0
    for f in files:
        groups, pinned = scan(f)
        if not groups:
            continue
        rel = f.relative_to(root.parent).as_posix()
        if pinned:
            n_pinned += len(groups)
            print(f"pinned  {rel}: " + "; ".join(", ".join(v) for _, v in groups))
        else:
            for _key, nos in groups:
                unpinned.append((rel, nos))
    print(f"wrong-card check: {len(files)} C test files, "
          f"{n_pinned} pinned confusable group(s), {len(unpinned)} unpinned")
    for rel, nos in unpinned:
        print(f"FAIL: {rel} stages confusable {', '.join(nos)} with no identity pin",
              file=sys.stderr)
    if unpinned:
        print("Add assert_card_identity (or compare card_no) to each file above, "
              "or stop staging the confusable pair.", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
