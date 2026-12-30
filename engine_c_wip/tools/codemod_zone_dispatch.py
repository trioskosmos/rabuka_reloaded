#!/usr/bin/env python3
"""Convert zone-typed strcmp dispatch onto the generated rb_core_zone_is table.

Rust owns closed-set zone wire names in core/types.rs ZoneId; C mirrors them in
include/rb_wire_schema_gen.h. Rewriting `strcmp(zone, "hand")` to
`rb_core_zone_is(zone, RB_CORE_ZONE_HAND)` removes per-site string dispatch and
makes alias handling (e.g. "stage" / "ステージ", "left" / "left_side") match
Rust's ZoneId::from_str rather than whatever subset a given C site remembered.

Only the explicitly listed zone-typed operand expressions are rewritten;
variables like `per_unit_type`, `pos`, `key`, `name` that happen to share a
literal are deliberately excluded. C-only spellings absent from ZoneId (e.g.
"success") are left as strcmp.

usage:
  python3 tools/codemod_zone_dispatch.py --dry-run
  python3 tools/codemod_zone_dispatch.py --apply
"""
import pathlib
import re
import sys

HERE = pathlib.Path(__file__).resolve().parent
EC = HERE.parent
GEN = EC / "include/rb_wire_schema_gen.h"
SRC = EC / "src"

# Zone-typed variables/expressions verified by the zone-family census.
ZONE_EXPR = (
    "zone", "source", "loc", "destination", "dst", "dest",
    "destination_zone", "effective_source", "zone_str", "scan_src",
    "origin", "ch->zone", "remainder_zone", "source_zone",
    "count_zone", "rem_dest", "dest_opt", "dloc", "esrc",
    "zone_name", "location", "pool->origin", "put",
    "rb_effect_source_str(e)", "rb_effect_source_str(e->child[i])",
)


# Rust ZoneId collapses these spellings into single variants, but the C engine
# maintains distinct RB_CZ_* / success-pile semantics for each. Keep exact
# strcmp at those sites rather than silently merging C-only distinctions.
NON_EQUIVALENT_LITERALS = frozenset({
    "success_zone", "success_live_zone", "success_live_card_zone",
})


def load_zones():
    text = GEN.read_text(encoding="utf-8")
    tbl = re.search(r"static const RbWirePair rb_wire_core_zone_from_str\[\] = \{(.*?)\};",
                    text, re.S).group(1)
    zones = dict(re.findall(r'\{ "([^"]+)", (RB_[A-Z0-9_]+) \}', tbl))
    for lit in NON_EQUIVALENT_LITERALS:
        zones.pop(lit, None)
    return zones


def build_patterns(zones):
    lit = "|".join(re.escape(k) for k in sorted(zones, key=len, reverse=True))
    expr = "|".join(re.escape(e) for e in sorted(ZONE_EXPR, key=len, reverse=True))
    # Capture an optional leading "!" and the trailing comparison operator,
    # so negation is preserved without inventing a second pass.
    return re.compile(
        r'(!?)strcmp\(\s*(' + expr + r')\s*,\s*"(' + lit + r')"\s*\)'
        r'(\s*==\s*0|\s*!=\s*0)?'
    )


def rewrite(text, pat, zones):
    count = [0]

    def sub(m):
        neg, expr, wire, cmpop = m.group(1), m.group(2), m.group(3), m.group(4)
        zone = zones[wire]
        # !strcmp -> equal; bare strcmp in a boolean context -> NOT equal;
        # explicit == 0 / != 0 -> equal / NOT equal respectively.
        positive = True if neg else (cmpop is not None and cmpop.strip() == "== 0")
        count[0] += 1
        return ("rb_core_zone_is(%s, %s)" % (expr, zone)) if positive else ("!rb_core_zone_is(%s, %s)" % (expr, zone))

    return pat.sub(sub, text), count[0]


def main():
    zones = load_zones()
    pat = build_patterns(zones)
    dry = "--apply" not in sys.argv
    total = 0
    files = 0
    for p in sorted(SRC.rglob("*.c")):
        text = p.read_text(encoding="utf-8")
        new, n = rewrite(text, pat, zones)
        if n:
            files += 1
            total += n
            if not dry:
                p.write_text(new, encoding="utf-8")
            print("%4d  %s" % (n, p.relative_to(EC)))
    print("%s: %d comparisons in %d files" % ("DRY RUN" if dry else "APPLIED", total, files))


if __name__ == "__main__":
    main()
