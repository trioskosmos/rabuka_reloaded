#!/usr/bin/env python3
"""Generate include/rb_wire_schema_gen.h from the Rust wire vocabularies.

The C engine used to hand-transcribe Rust's `from_str` tables as chains of
`strcmp` in src/ability/enums.c. That drifted twice (see the ACTION-TYPE TABLE
INVARIANT comment in enums.c): appending a Rust variant or alias left C
answering -1 for valid wire strings, with no compile error.

This generator makes Rust the single owner of closed-set wire vocabularies.
It parses the Rust enum/impl blocks, maps each Rust variant onto the matching
C enum constant, verifies every mapped constant exists in include/rabuka.h,
and emits sorted binary-search lookup tables plus the exact existing C
`*_from_str` entry points. Run `--verify` to fail loudly on drift.

usage:
  python3 tools/gen_wire_schema.py            # write include/rb_wire_schema_gen.h
  python3 tools/gen_wire_schema.py --verify   # check committed header is current
"""
import pathlib
import re
import sys

HERE = pathlib.Path(__file__).resolve().parent
EC = HERE.parent
REPO = EC.parent
RUST_ABILITY = REPO / "engine/src/ability/enums.rs"
RUST_TYPES = REPO / "engine/src/core/types.rs"
RUST_COND = REPO / "engine/src/core/card/condition.rs"
RUST_EFFECT = REPO / "engine/src/core/card/effect.rs"
RUST_UTIL = REPO / "engine/src/ability/util/utility.rs"
RUST_PER_UNIT = REPO / "engine/src/ability/util/per_unit.rs"
RUST_PLAYER = REPO / "engine/src/core/player.rs"
RUST_CARD_DATA = REPO / "engine/src/core/card/data.rs"
C_HEADER = EC / "include/rabuka.h"
C_INTERNAL_HEADER = EC / "include/rabuka_internal.h"
OUT = EC / "include/rb_wire_schema_gen.h"

# Rust ability/util/utility.rs::compare_with_operator is the ONE place the
# engine knows comparison-operator spellings. Its `Some(...)` expressions map
# 1:1 onto C's canonical comparison relations (RbCompareOp in rabuka.h).
CMP_EXPR_TO_VARIANT = {
    "actual >= expected": "GE",
    "actual > expected": "GT",
    "actual <= expected": "LTE",
    "actual < expected": "LT",
    "actual == expected": "EQ",
    "actual != expected": "NE",
}

# C-only legacy spellings kept for stack-built effects and old traces. They are
# explicitly listed here (not scattered through enums.c) so a Rust change can
# never silently hide behind a C alias.
C_COMPAT_ALIASES = {
    "rb_action_type_from_str": [
        ("draw", "RB_ACTION_DRAW_CARD"),
        ("pay_cost", "RB_ACTION_PAY_ENERGY"),
        ("pay_any_cost", "RB_ACTION_PAY_ENERGY"),
        ("double_baton_touch", "RB_ACTION_PLAY_BATON_TOUCH"),
        ("energy_placement", "RB_ACTION_ENERGY_PLACEMENT"),
        ("energy_state_change", "RB_ACTION_ENERGY_STATE_CHANGE"),
    ],
    "rb_select_target_kind_from_str": [
        ("heart_color", "RB_STK_HEART_COLOR"),
    ],
    "rb_comparison_type_from_str": [
        ("energy", "RB_CCT_ENERGY"),
    ],
    # C-only per-unit zone spellings kept outside Rust's per_unit_zone table.
    # They normalise onto the SAME RbCoreZone vocabulary, never a second enum.
    "rb_per_unit_zone_from_str": [
        ("人", "RB_CORE_ZONE_STAGE"),
        ("下", "RB_CORE_ZONE_UNDER_MEMBER"),
        ("waitroom", "RB_CORE_ZONE_DISCARD"),
        ("revealed_cards", "RB_CORE_ZONE_REVEALED_CARDS"),
        ("live", "RB_CORE_ZONE_LIVE_CARD_ZONE"),
        ("live_zone", "RB_CORE_ZONE_LIVE_CARD_ZONE"),
        ("success", "RB_CORE_ZONE_SUCCESS_LIVE_ZONE"),
    ],
}

# C-only legacy stage-area spellings kept out of the Rust wire vocabulary.
# Explicit here (never scattered through src/) so a Rust change cannot hide
# behind a local strcmp chain.
C_STAGE_AREA_COMPAT_ALIASES = {
    "LeftSide": 0,
    "Center": 1,
    "RightSide": 2,
    "左サイドエリア": 0,
    "センターエリア": 1,
    "右サイドエリア": 2,
}

# C-only internal ActionType values with no Rust wire_tables! variant. They are
# C's own procedural action names, listed once here for rb_action_type_to_str
# (and in C_COMPAT_ALIASES for rb_action_type_from_str).
C_ACTION_TO_STR_EXTRAS = [
    ("RB_ACTION_ENERGY_PLACEMENT", "energy_placement"),
    ("RB_ACTION_ENERGY_STATE_CHANGE", "energy_state_change"),
]

# Rust variant spelling -> C constant suffix, where the upper-snake rule alone
# does not match the C declaration.
VARIANT_SUFFIX_OVERRIDES = {
    ("TargetPlayer", "Self_"): "SELF",
    ("Operator", "Gte"): "GE",
    ("Operator", "Lte"): "LTE",
    ("Operator", "Eq"): "EQ",
    ("EffectCardType", "Member"): "MEMBER_CARD",
    ("EffectCardType", "Live"): "LIVE_CARD",
    ("EffectCardType", "Energy"): "ENERGY_CARD",
    ("SelectTargetKind", "PayOptionalCostSkipOptionalCost"): "PAY_OPTIONAL_COST_SKIP_OPTIONAL_COST",
    ("SelectTargetKind", "PayCostAllDiscard"): "PAY_COST_ALL_DISCARD",
    ("ZoneId", "SuccessLiveZone"): "SUCCESS_LIVE_ZONE",
    ("ZoneId", "LiveCardZone"): "LIVE_CARD_ZONE",
    ("ZoneId", "UnderMember"): "UNDER_MEMBER",
    ("ZoneId", "LookedAtRemaining"): "LOOKED_AT_REMAINING",
    ("ZoneId", "RevealedCards"): "REVEALED_CARDS",
    ("ZoneId", "SelectedCards"): "SELECTED_CARDS",
    ("ZoneId", "ThoseCards"): "THOSE_CARDS",
    ("ZoneId", "PrecedingMoved"): "PRECEDING_MOVED",
    ("ZoneId", "RecentlyMoved"): "RECENTLY_MOVED",
    ("ZoneId", "DeckTopOrBottom"): "DECK_TOP_OR_BOTTOM",
    ("ZoneId", "LiveTotal"): "LIVE_TOTAL",
    ("ZoneId", "EmptyArea"): "EMPTY_AREA",
    ("ZoneId", "SameArea"): "SAME_AREA",
    ("ZoneId", "EnergyZone"): "ENERGY_ZONE",
    ("ZoneId", "EnergyDeck"): "ENERGY_DECK",
    ("ZoneId", "SuccessZone"): "SUCCESS_ZONE",
    ("ZoneId", "ExclusionZone"): "EXCLUSION_ZONE",
}


def upper_snake(name):
    s = re.sub(r"(.)([A-Z][a-z]+)", r"\1_\2", name)
    s = re.sub(r"([a-z0-9])([A-Z])", r"\1_\2", s)
    return s.upper().replace("__", "_")


def extract_block(text, start_pat):
    m = re.search(start_pat, text, re.S)
    if not m:
        raise SystemExit("wire schema: could not locate %r" % start_pat)
    return m.group(0)


def parse_wire_tables(text):
    """Parse `wire_tables! { Variant => "wire" | "alias", ... }`."""
    body = extract_block(text, r"wire_tables!\s*\{(.*?)\n\s*\}")
    out = []
    for m in re.finditer(r"^\s*([A-Za-z_][A-Za-z0-9_]*)\s*=>\s*((?:\"[^\"]+\"(?:\s*\|\s*\"[^\"]+\")*))",
                         body, re.M):
        variant = m.group(1)
        for lit in re.findall(r'"([^"]+)"', m.group(2)):
            out.append((lit, variant))
    return out


def parse_from_str_arms(body):
    """Parse `"wire" | ... => Some(Enum::Variant)` arms."""
    out = []
    for line in body.splitlines():
        line = re.sub(r"//.*$", "", line)
        m = re.match(r'\s*((?:"[^"]+"(?:\s*\|\s*"[^"]+")*)|crate::ability::types::PAY_SKIP_TARGET)\s*=>\s*Some\((?:Self::|([A-Za-z_][A-Za-z0-9_]*)::)([A-Za-z_][A-Za-z0-9_]*)\)', line)
        if not m:
            continue
        variant = m.group(3)
        raw = m.group(1)
        if "PAY_SKIP_TARGET" in raw:
            lits = ["pay_optional_cost:skip_optional_cost"]
        else:
            lits = re.findall(r'"([^"]+)"', raw)
        for lit in lits:
            out.append((lit, variant))
    return out


def parse_to_str_arms(body, rust_enum, c_prefix, c_symbols, include_other_empty=False):
    """Parse literal `Enum::Variant => "wire"` arms of a Rust to_str/as_str."""
    out = {}
    for m in re.finditer(r'(?:Self::|' + re.escape(rust_enum) + r'::)([A-Za-z_][A-Za-z0-9_]*)\s*=>\s*"([^"]+)"', body):
        variant, wire = m.group(1), m.group(2)
        suffix = VARIANT_SUFFIX_OVERRIDES.get((rust_enum, variant), upper_snake(variant))
        sym = c_prefix + suffix
        if sym in c_symbols:
            out[sym] = wire
    if include_other_empty:
        # C's compact projection enums have no payload for Rust's Other(ArcStr).
        other = c_prefix + "OTHER"
        if other in c_symbols:
            out[other] = ""
    return sorted(out.items())


def parse_total_from_str(body, enum_name):
    """Parse `"wire" => Enum::Variant` arms (total from_str with catch-all)."""
    out = []
    for line in body.splitlines():
        line = re.sub(r"//.*$", "", line)
        m = re.match(r'\s*"([^"]+)"\s*=>\s*' + re.escape(enum_name) + r'::([A-Za-z_][A-Za-z0-9_]*)', line)
        if m:
            out.append((m.group(1), m.group(2)))
    return out


def parse_alias_match_arms(body, enum_name):
    """Parse `"wire" | "alias" => Enum::Variant` arms of a decoder match."""
    out = []
    for line in body.splitlines():
        line = re.sub(r"//.*$", "", line)
        m = re.match(r'\s*((?:"[^"]+"(?:\s*\|\s*"[^"]+")*))\s*=>\s*' +
                     re.escape(enum_name) + r'::([A-Za-z_][A-Za-z0-9_]*)', line)
        if m:
            variant = m.group(2)
            for lit in re.findall(r'"([^"]+)"', m.group(1)):
                out.append((lit, variant))
    return out


def parse_per_unit_zone_arms(body):
    """Parse `Some("a") | Some("b") => ZoneId::Variant.to_str()` arms."""
    out = []
    for line in body.splitlines():
        line = re.sub(r"//.*$", "", line)
        m = re.match(r'\s*((?:Some\("[^"]+"\)(?:\s*\|\s*Some\("[^"]+"\))*))\s*=>\s*'
                     r'ZoneId::([A-Za-z_][A-Za-z0-9_]*)\.to_str\(\)', line)
        if m:
            variant = m.group(2)
            for lit in re.findall(r'"([^"]+)"', m.group(1)):
                out.append((lit, variant))
    return out


def parse_seat_rules(player_rs):
    """Parse the TWO Rust seat rules from core/player.rs::Seat.

    `from_label` has exact `"p1"`/`"p2"` arms plus ASCII-case-insensitive
    `"player1"`/`"player2"` arms (fail-closed -> None); `normalize_wire_id`
    has exact legacy `"player1"`/`"player2"` -> `"p1"`/`"p2"` arms and passes
    everything else through unchanged. Both are mirrored verbatim into C.
    """
    from_body = extract_block(player_rs, r"pub fn from_label\(s: &str\).*?\n    \}")
    norm_body = extract_block(player_rs, r"pub fn normalize_wire_id\(s: &str\).*?\n    \}")
    seat_of = {"P1": 0, "P2": 1}
    exact, ci = [], []
    from_lines = from_body.splitlines()
    for i, line in enumerate(from_lines):
        line = re.sub(r"//.*$", "", line)
        m = re.match(r'\s*\}?\s*(?:else\s+)?if s == "([^"]+)" \|\| s\.eq_ignore_ascii_case\("([^"]+)"\) \{', line)
        if m and i + 1 < len(from_lines):
            vm = re.match(r'\s*Some\(Seat::(P1|P2)\)', from_lines[i + 1])
            if vm:
                exact.append((m.group(1), seat_of[vm.group(1)]))
                ci.append((m.group(2), seat_of[vm.group(1)]))
    norm = []
    for line in norm_body.splitlines():
        line = re.sub(r"//.*$", "", line)
        m = re.match(r'\s*"([^"]+)"\s*=>\s*Seat::(P1|P2)\.as_str\(\),', line)
        if m:
            norm.append((m.group(1), Seat_as_str_of[m.group(2)]))
    if len(exact) != 2 or len(ci) != 2 or len(norm) != 2:
        raise SystemExit("wire schema: Rust Seat rules changed: exact=%r ci=%r norm=%r"
                         % (exact, ci, norm))
    return (sorted(exact), sorted(ci), sorted(norm))


Seat_as_str_of = {"P1": "p1", "P2": "p2"}


# C-local friendly heart-name spellings for the 8-bucket index space, kept in
# ONE explicit list here rather than five hand-written strcmp chains.
# "orange" and "b_all" intentionally follow the pre-existing C chains
# (orange=heart06=6, b_all=7), NOT Rust's HeartColor::index() (orange=8,
# BAll=0); changing those buckets is behaviour, not vocabulary migration.
C_HEART_FRIENDLY_ALIASES = [
    ("pink", 0), ("red", 1), ("yellow", 2), ("green", 3),
    ("blue", 4), ("purple", 5), ("orange", 6),
    ("all", 7), ("heart07", 7), ("b_all", 7),
]


def parse_heart_color_table(card_data):
    """Parse Rust core/card/data.rs::heart_color_table! and HeartColor::from_str.

    Row ordinal == C's raw RbHeartColor discriminant (heart00..heart06=0..6,
    b_all=7, draw=8, score=9, all=10, orange=11). Extra alias arms in
    FromStr are parsed too so C cannot drift from Rust's blade-heart spellings.
    """
    table = extract_block(card_data, r"macro_rules! heart_color_table \{.*?\$macro! \{(.*?)\}\s*\}")
    rows = re.findall(r'(\w+)\s*=>\s*"([^"]+)",\s*"([^"]+)",\s*(\d+),', table)
    # The third column is HeartColor::index() (the 8-bucket space), NOT the
    # raw discriminant; C's RbHeartColor uses the table's row ordinal 0..11.
    ordinal = {v: i for i, (v, _, _, _) in enumerate(rows)}
    if len(rows) != 12 or len(ordinal) != 12:
        raise SystemExit("wire schema: Rust heart_color_table! changed: %r" % (rows,))
    # as_str + short_label spellings both come from the single Rust table;
    # short_label is emitted by C's choice renderers, so accepting it on input
    # keeps that display vocabulary round-trippable.
    entries = []
    for variant, wire, short_label, _ in rows:
        entries.append((wire, ordinal[variant]))
        entries.append((short_label, ordinal[variant]))
    from_body = extract_block(card_data, r"impl core::str::FromStr for HeartColor \{.*?\n\}")
    extras = []
    for line in from_body.splitlines():
        m = re.match(r'\s*"[^"]+"(?:\s*\|\s*"[^"]+")*\s*=>\s*HeartColor::(\w+),', line)
        if not m:
            continue
        wires = re.findall(r'"([^"]+)"', line.split("=>")[0])
        variant = m.group(1)
        if variant not in ordinal:
            raise SystemExit("wire schema: Rust HeartColor::from_str unknown variant %s" % variant)
        for wire in wires:
            extras.append((wire, ordinal[variant]))
    if len(extras) != 5:
        raise SystemExit("wire schema: Rust HeartColor::from_str extra arms changed: %r" % (extras,))
    merged = {}
    for wire, idx in entries + extras:
        if wire in merged and merged[wire] != idx:
            raise SystemExit("wire schema: conflicting HeartColor arm for %r" % wire)
        merged[wire] = idx
    # 8-bucket index table: Rust owns heart00..heart06 -> 0..6 (and short
    # labels); C-friendly aliases are the single explicit list above.
    index_table = {}
    for variant, wire, short_label, bucket in rows[:7]:
        index_table[wire] = int(bucket)
        index_table[short_label] = int(bucket)
    for wire, bucket in C_HEART_FRIENDLY_ALIASES:
        if wire in index_table and index_table[wire] != bucket:
            raise SystemExit("wire schema: conflicting heart-name bucket for %r" % wire)
        index_table[wire] = bucket
    return sorted(merged.items()), sorted(index_table.items())


def build_families():
    ability = RUST_ABILITY.read_text(encoding="utf-8")
    types = RUST_TYPES.read_text(encoding="utf-8")
    cond = RUST_COND.read_text(encoding="utf-8")
    effect = RUST_EFFECT.read_text(encoding="utf-8")
    util = RUST_UTIL.read_text(encoding="utf-8")
    per_unit = RUST_PER_UNIT.read_text(encoding="utf-8")
    player = RUST_PLAYER.read_text(encoding="utf-8")
    card_data = RUST_CARD_DATA.read_text(encoding="utf-8")
    c_decls = C_HEADER.read_text(encoding="utf-8") + C_INTERNAL_HEADER.read_text(encoding="utf-8")
    c_symbols = set(re.findall(r"\b(RB_[A-Z][A-Z0-9_]*)\b", c_decls))

    families = []

    def add(fn, rust_enum, prefix, pairs, miss, ret="int"):
        mapped = []
        skipped = set()
        for wire, variant in pairs:
            suffix = VARIANT_SUFFIX_OVERRIDES.get((rust_enum, variant), upper_snake(variant))
            sym = prefix + suffix
            if sym not in c_symbols:
                skipped.add(variant)
                continue
            mapped.append((wire, sym))
        # C-only legacy spellings (verified against the C header too).
        for wire, sym in C_COMPAT_ALIASES.get(fn, []):
            if sym not in c_symbols:
                raise SystemExit("wire schema: C compat alias %s -> unknown %s" % (wire, sym))
            mapped.append((wire, sym))
        # Canonical sorted lookup: first wire wins on duplicates.
        table = {}
        for wire, sym in mapped:
            table.setdefault(wire, sym)
        entries = sorted(table.items(), key=lambda kv: kv[0])
        for a, b in zip(entries, entries[1:]):
            if a[0] == b[0] and a[1] != b[1]:
                raise SystemExit("wire schema: conflicting mapping for %r in %s" % (a[0], fn))
        families.append((fn, entries, miss, sorted(skipped), ret))

    # TargetPlayer (ability/enums.rs)
    add("rb_target_player_from_str", "TargetPlayer", "RB_TARGET_",
        parse_from_str_arms(extract_block(ability, r"pub enum TargetPlayer \{.*?\n\}\s*\nimpl TargetPlayer \{.*?\n\}\n")),
        "-1")

    # Operator (core/card/condition.rs): serde rename = canonical, alias = extra.
    op_pairs = []
    opblock = extract_block(cond, r"pub enum Operator \{.*?\n\}\s*\nimpl Operator \{")
    for m in re.finditer(r'serde\(rename\s*=\s*"([^"]+)"(?:,\s*alias\s*=\s*"([^"]+)")?\)\s*\)\]\s*\n\s*([A-Za-z_][A-Za-z0-9_]*)', opblock):
        op_pairs.append((m.group(1), m.group(3)))
        if m.group(2):
            op_pairs.append((m.group(2), m.group(3)))
    add("rb_operator_from_str", "Operator", "RB_OP_", op_pairs, "-1")

    # Comparison relations: canonical spellings from the ONE Rust operator
    # decoder (core/card/condition.rs::parse_operator), plus the three spellings
    # with no Operator variant from ability/util/utility.rs::compare_with_operator.
    # ONE C spelling table replaces the old hand-written RbCondOpKind strcmp
    # chain and its divergent per-site copies.
    op_variant_to_cmp = {
        "Gte": "GE", "Lte": "LTE", "Gt": "GT", "Lt": "LT", "Eq": "EQ",
    }
    parse_op_body = extract_block(cond, r"pub\(crate\) fn parse_operator\(s: &str\).*?\n\}")
    cmp_pairs = [(wire, op_variant_to_cmp[variant])
                 for wire, variant in parse_alias_match_arms(parse_op_body, "Operator")]
    if len(cmp_pairs) != 6:
        raise SystemExit("wire schema: parse_operator changed: %r" % cmp_pairs)
    cmp_body = extract_block(util, r"pub fn compare_with_operator\(.*?\n\}")
    for line in cmp_body.splitlines():
        line = re.sub(r"//.*$", "", line)
        m = re.match(r'\s*((?:"[^"]+"(?:\s*\|\s*"[^"]+")*))\s*=>\s*Some\((actual [!<>=]+ expected)\)', line)
        if not m:
            continue
        expr = m.group(2)
        if expr not in CMP_EXPR_TO_VARIANT:
            raise SystemExit("wire schema: new compare_with_operator expression %r" % expr)
        variant = CMP_EXPR_TO_VARIANT[expr]
        for lit in re.findall(r'"([^"]+)"', m.group(1)):
            cmp_pairs.append((lit, variant))
    add("rb_compare_op_from_str", "CompareOp", "RB_CMP_", cmp_pairs, "-1")
    if families[-1][3]:
        raise SystemExit("wire schema: Rust compare_with_operator relation missing in C: %s"
                         % families[-1][3])

    # ZoneId (core/types.rs) drives the ONE C zone vocabulary.
    zone_impl = extract_block(types, r"pub enum ZoneId \{.*?\n\}\s*\nimpl ZoneId \{.*?pub fn to_str\(&self\).*?\n    \}")
    zone_pairs = parse_from_str_arms(extract_block(
        zone_impl, r"pub fn from_str\(s: &str\).*?\n    \}"))
    add("rb_core_zone_from_str", "ZoneId", "RB_CORE_ZONE_", zone_pairs, "-1")

    # per_unit.rs::per_unit_zone is the ONE Rust per-unit zone decoder. Its
    # ZoneId output maps onto the same RbCoreZone enum; C-only legacy per-unit
    # spellings stay listed explicitly in C_COMPAT_ALIASES above.
    pu_zone_body = extract_block(per_unit, r"fn per_unit_zone\(.*?\n\}")
    pu_zone_pairs = parse_per_unit_zone_arms(pu_zone_body)
    if len(pu_zone_pairs) != 11:
        raise SystemExit("wire schema: Rust per_unit_zone changed: %r" % pu_zone_pairs)
    add("rb_per_unit_zone_from_str", "ZoneId", "RB_CORE_ZONE_", pu_zone_pairs, "-1")
    if families[-1][3]:
        raise SystemExit("wire schema: Rust per_unit_zone ZoneId missing in C: %s"
                         % families[-1][3])

    # Stage-area index decoders derive from ONE Rust-owned table,
    # core/types.rs::STAGE_AREA_WIRE, shared by Rust's stage_position_index and
    # MemberArea::from_str. C's legacy-only spellings are explicit above.
    stage_block = extract_block(
        types, r"pub const STAGE_AREA_WIRE: &\[\(&str, usize\)\] = &\[(.*?)\];")
    stage_area = {w: int(i) for w, i in
                  re.findall(r'\("([^"]+)",\s*(\d+)\)', stage_block)}
    if set(stage_area) != {"center", "left", "left_side", "right", "right_side",
                           "センターエリア", "右サイドエリア", "左サイドエリア"}:
        raise SystemExit("wire schema: Rust STAGE_AREA_WIRE changed: %r" % sorted(stage_area))
    stage_area_compat = dict(stage_area)
    for wire, idx in C_STAGE_AREA_COMPAT_ALIASES.items():
        stage_area_compat.setdefault(wire, idx)
    # Several C call sites intentionally accept only the "*_side" spellings
    # ("left_side"/"center"/"right_side"); broadening them to "left"/"right"
    # changes condition/position gates. Keep a third generated table for them.
    stage_side = {w: i for w, i in stage_area.items()
                  if w in ("left_side", "center", "right_side")}
    stage_area_entries = sorted(stage_area.items())
    stage_area_compat_entries = sorted(stage_area_compat.items())
    stage_side_entries = sorted(stage_side.items())

    # Canonical ZoneId::to_str arms drive rb_core_zone_to_str.
    to_str_block = extract_block(zone_impl, r"pub fn to_str\(&self\).*?\n    \}")
    zone_as_str = re.findall(
        r'ZoneId::([A-Za-z_][A-Za-z0-9_]*)\s*=>\s*"([^"]+)"', to_str_block)
    canonical = []
    for variant, wire in zone_as_str:
        sym = "RB_CORE_ZONE_" + upper_snake(variant)
        if sym not in c_symbols:
            continue
        canonical.append((sym, wire))
    if not canonical:
        raise SystemExit("wire schema: parsed 0 ZoneId::to_str arms")

    # ActionType wire_tables! owns BOTH from_str and to_str in Rust, so generate
    # the C to_str switch from the same canonical wire list instead of keeping a
    # second 72-case hand-maintained table that can drift.
    action_body = extract_block(ability, r"impl ActionType \{.*?wire_tables!\s*\{.*?\n\s*\}")
    action_wires = parse_wire_tables(action_body)
    add("rb_action_type_from_str", "ActionType", "RB_ACTION_", action_wires, "-1")
    action_canonical = {}
    for wire, variant in action_wires:
        sym = "RB_ACTION_" + VARIANT_SUFFIX_OVERRIDES.get(("ActionType", variant), upper_snake(variant))
        if sym in c_symbols:
            action_canonical.setdefault(sym, wire)
    for sym, wire in C_ACTION_TO_STR_EXTRAS:
        if sym not in c_symbols:
            raise SystemExit("wire schema: C action to_str extra -> unknown %s" % sym)
        action_canonical[sym] = wire
    action_to_str = sorted(action_canonical.items())

    # All C wire encoders derive from their Rust counterparts; no hand-written
    # to_str/as_str tables remain in src/ability/enums.c.
    target_to_str = parse_to_str_arms(
        extract_block(ability, r"impl TargetPlayer \{.*?pub fn to_str\(&self\).*?\n    \}"),
        "TargetPlayer", "RB_TARGET_", c_symbols)
    op_to_str = parse_to_str_arms(
        extract_block(cond, r"impl Operator \{.*?pub fn as_str\(self\).*?\n    \}"),
        "Operator", "RB_OP_", c_symbols)
    es_to_str = parse_to_str_arms(
        extract_block(ability, r"impl EffectState \{.*?pub fn as_str\(&self\).*?\n    \}"),
        "EffectState", "RB_ES_", c_symbols, include_other_empty=True)
    to_str_switches = [
        ("rb_target_player_to_str", "tp", target_to_str),
        ("rb_operator_to_str", "op", op_to_str),
        ("rb_effect_state_as_str", "es", es_to_str),
    ]
    for fn, _, entries in to_str_switches:
        if not entries:
            raise SystemExit("wire schema: parsed 0 arms for %s" % fn)

    # Condition comparison_type (core/card/condition.rs::ComparisonType::from_str).
    # Rust falls back to Score on unknown; C keeps RB_CCT_OTHER (no consumer
    # distinguishes the two) and handles NULL -> RB_CCT_NONE at the call site.
    add("rb_comparison_type_from_str", "ComparisonType", "RB_CCT_",
        parse_total_from_str(
            extract_block(cond, r"impl ComparisonType \{.*?pub fn from_str\(s: &str\).*?\n    \}"),
            "ComparisonType"),
        "RB_CCT_OTHER")

    add("rb_select_target_kind_from_str", "SelectTargetKind", "RB_STK_",
        parse_from_str_arms(extract_block(ability, r"pub enum SelectTargetKind \{.*?\n\}\s*\nimpl SelectTargetKind \{.*?\n    \}")),
        "-1")

    # ConditionRoute (core/card/condition.rs::from_wire): the parser-stamped
    # evaluator discriminant for the four shape-routed condition families
    # (Location/Comparison/Resource/State). Fail closed (-1) on a missing or
    # foreign-family route, exactly like Rust's ability/condition/routes.rs.
    add("rb_condition_route_from_str", "ConditionRoute", "RB_COND_ROUTE_",
        parse_from_str_arms(extract_block(cond, r"pub fn from_wire\(s: &str\).*?\n    \}")),
        "-1")
    if families[-1][3]:
        raise SystemExit("wire schema: Rust ConditionRoute missing in C: %s"
                         % families[-1][3])

    # PerUnitMode (core/card/effect.rs::from_wire): the parser-stamped
    # per-unit branch mode. Fail closed (-1); the gain/constant/draw chains
    # log and fall back to the tally policy on a missing/unexpected mode like
    # Rust's ability/util/per_unit.rs resolvers.
    add("rb_per_unit_mode_from_str", "PerUnitMode", "RB_PUM_",
        parse_from_str_arms(extract_block(effect, r"pub fn from_wire\(s: &str\).*?\n    \}")),
        "-1")
    if families[-1][3]:
        raise SystemExit("wire schema: Rust PerUnitMode missing in C: %s"
                         % families[-1][3])

    # EnergyPlaceShape (core/card/effect.rs::from_wire): the parser-stamped
    # canonical branch for place_energy_under_member (R9). Fail closed (-1).
    add("rb_energy_place_shape_from_str", "EnergyPlaceShape", "RB_EPS_",
        parse_from_str_arms(extract_block(
            effect, r"impl EnergyPlaceShape \{.*?pub fn from_wire\(s: &str\).*?\n    \}")),
        "-1")
    if families[-1][3]:
        raise SystemExit("wire schema: Rust EnergyPlaceShape missing in C: %s"
                         % families[-1][3])
    # CARD_TYPE_WIRE (core/card/data.rs) is the ONE card-type spelling table for
    # both CardType and EffectCardType in Rust; C's from_str and to_str derive
    # from it too.
    ct_block = extract_block(
        card_data, r"pub const CARD_TYPE_WIRE: &\[\(&str, CardType\)\] = &\[(.*?)\];")
    ct_pairs = re.findall(r'\("([^"]+)",\s*CardType::([A-Za-z_][A-Za-z0-9_]*)\)', ct_block)
    if len(ct_pairs) != 3:
        raise SystemExit("wire schema: Rust CARD_TYPE_WIRE changed: %r" % ct_pairs)
    add("rb_effect_card_type_from_str", "EffectCardType", "RB_ECT_", ct_pairs, "RB_ECT_OTHER")
    if families[-1][3]:
        raise SystemExit("wire schema: Rust CARD_TYPE_WIRE missing in C: %s" % families[-1][3])
    ect_to_str = sorted(
        ("RB_ECT_" + VARIANT_SUFFIX_OVERRIDES.get(("EffectCardType", variant), upper_snake(variant)), wire)
        for wire, variant in ct_pairs) + [("RB_ECT_OTHER", "")]
    to_str_switches.insert(2, ("rb_effect_card_type_as_str", "ect", ect_to_str))

    seat_exact, seat_ci, seat_norm = parse_seat_rules(player)
    heart_entries, heart_index_entries = parse_heart_color_table(card_data)
    es_body = extract_block(ability, r"impl EffectState \{.*?pub fn from_str\(s: &str\).*?\n    \}")
    es_pairs = re.findall(r'"([^"]+)"\s*=>\s*EffectState::(Active|Wait)', es_body)
    if sorted(es_pairs) != [("active", "Active"), ("wait", "Wait")]:
        raise SystemExit("wire schema: Rust EffectState::from_str changed: %r" % (es_pairs,))
    es_entries = sorted((wire, "RB_ES_" + variant.upper()) for wire, variant in es_pairs)
    return (families, canonical, stage_area_entries, stage_area_compat_entries,
            stage_side_entries, action_to_str, to_str_switches,
            seat_exact, seat_ci, seat_norm, heart_entries, heart_index_entries,
            es_entries)


def emit(families, canonical, stage_area_entries, stage_area_compat_entries,
         stage_side_entries, action_to_str, to_str_switches,
         seat_exact, seat_ci, seat_norm, heart_entries, heart_index_entries,
         es_entries):
    out = []
    w = out.append
    w("/* AUTO-GENERATED by tools/gen_wire_schema.py from the Rust wire")
    w(" * vocabularies (engine/src/ability/enums.rs, core/types.rs,")
    w(" * core/card/condition.rs). Do not edit by hand; re-run the generator.")
    w(" * Rust owns closed-set wire names; C mirrors them as sorted lookup tables")
    w(" * instead of hand-transcribed strcmp chains. */")
    w("#ifndef RB_WIRE_SCHEMA_GEN_H")
    w("#define RB_WIRE_SCHEMA_GEN_H")
    w("#include <string.h>")
    w("")
    w("typedef struct { const char *wire; int value; } RbWirePair;")
    w("static inline int rb_wire_lookup(const char *s, const RbWirePair *t, int n, int miss) {")
    w("    if (!s) return miss;")
    w("    int lo = 0, hi = n - 1;")
    w("    while (lo <= hi) {")
    w("        int mid = lo + (hi - lo) / 2;")
    w("        int cmp = strcmp(s, t[mid].wire);")
    w("        if (cmp == 0) return t[mid].value;")
    w("        if (cmp < 0) hi = mid - 1; else lo = mid + 1;")
    w("    }")
    w("    return miss;")
    w("}")
    w("")
    for fn, entries, miss, skipped, ret in families:
        w("/* %s: %d wire names; miss -> %s */" % (fn, len(entries), miss))
        if skipped:
            w("/* Rust-only variants absent from the C enum (no C constant): %s */"
              % ", ".join(skipped))
        w("static const RbWirePair rb_wire_%s[] = {" % fn[3:])
        for wire, sym in entries:
            w('    { "%s", %s },' % (wire, sym))
        w("};")
        w("%s %s(const char *s) {" % (ret, fn))
        w("    return (%s)rb_wire_lookup(s, rb_wire_%s, %d, %s);" % (ret, fn[3:], len(entries), miss))
        w("}")
        w("")
    for fn, entries in (("rb_stage_area_from_str", stage_area_entries),
                        ("rb_stage_area_compat_from_str", stage_area_compat_entries),
                        ("rb_stage_side_from_str", stage_side_entries)):
        w("/* %s: %d stage-area names; miss -> -1 */" % (fn, len(entries)))
        w("static const RbWirePair rb_wire_%s[] = {" % fn[3:])
        for wire, idx in entries:
            w('    { "%s", %d },' % (wire, idx))
        w("};")
        w("int %s(const char *s) {" % fn)
        w("    return (int)rb_wire_lookup(s, rb_wire_%s, %d, -1);" % (fn[3:], len(entries)))
        w("}")
        w("")
    w("/* rb_core_zone_to_str: %d canonical ZoneId::to_str names */" % len(canonical))
    w("const char *rb_core_zone_to_str(int z) {")
    w("    switch (z) {")
    for sym, wire in canonical:
        w('    case %s: return "%s";' % (sym, wire))
    w('    default: return NULL;')
    w("    }")
    w("}")
    w("")
    for fn, arg, entries in to_str_switches:
        w("/* %s: %d arms derived from Rust */" % (fn, len(entries)))
        w("const char *%s(int %s) {" % (fn, arg))
        w("    switch (%s) {" % arg)
        for sym, wire in entries:
            w('    case %s: return "%s";' % (sym, wire))
        w('    default: return NULL;')
        w("    }")
        w("}")
        w("")
    w("/* rb_action_type_to_str: %d canonical ActionType::to_str names (plus C-only extras) */" % len(action_to_str))
    w("const char *rb_action_type_to_str(int at) {")
    w("    switch (at) {")
    for sym, wire in action_to_str:
        w('    case %s: return "%s";' % (sym, wire))
    w('    default: return NULL;')
    w("    }")
    w("}")
    w("")
    # Seat vocabulary: Rust core/player.rs::Seat owns both exact/case-insensitive
    # label decoding and legacy wire-id normalisation; C gets generated mirrors.
    w("/* rb_seat_from_label: generated from Rust Seat::from_label (%d exact + %d"
      " * ASCII-case-insensitive arms; every other string -> -1, never a default seat) */"
      % (len(seat_exact), len(seat_ci)))
    w("static const RbWirePair rb_wire_seat_exact[] = {")
    for wire, idx in seat_exact:
        w('    { "%s", %d },' % (wire, idx))
    w("};")
    w("static const RbWirePair rb_wire_seat_ci[] = {")
    for wire, idx in seat_ci:
        w('    { "%s", %d },' % (wire, idx))
    w("};")
    w("int rb_seat_from_label(const char *s) {")
    w("    int v = rb_wire_lookup(s, rb_wire_seat_exact, %d, -1);" % len(seat_exact))
    w("    if (v >= 0 || !s) return v;")
    w("    size_t n = strlen(s);")
    w("    if (n >= 32) return -1;")
    w("    char folded[32];")
    w("    for (size_t i = 0; i < n; i++) {")
    w("        unsigned char c = (unsigned char)s[i];")
    w("        folded[i] = (c >= 'A' && c <= 'Z') ? (char)(c + 32) : (char)c;")
    w("    }")
    w("    folded[n] = '\\0';")
    w("    return rb_wire_lookup(folded, rb_wire_seat_ci, %d, -1);" % len(seat_ci))
    w("}")
    w("")
    w("/* rb_seat_normalize_wire_id: generated from Rust Seat::normalize_wire_id.")
    w(" * Exact legacy wire spellings only; every other string (including \"\")")
    w(" * passes through untouched. */")
    w("const char *rb_seat_normalize_wire_id(const char *s) {")
    w("    if (!s) return NULL;")
    for wire, canonical_id in seat_norm:
        w('    if (!strcmp(s, "%s")) return "%s";' % (wire, canonical_id))
    w("    return s;")
    w("}")
    w("")
    w("/* rb_effect_card_type_is: typed predicate over rb_effect_card_type_from_str,")
    w(" * replacing scattered strcmp against the CARD_TYPE_WIRE spellings. */")
    w("int rb_effect_card_type_is(const char *s, int ect) {")
    w("    return rb_effect_card_type_from_str(s) == ect;")
    w("}")
    w("")
    w("/* rb_target_player_is: typed predicate over Rust's TargetPlayer spellings,")
    w(" * replacing scattered strcmp against \"self\"/\"opponent\"/\"both\"/\"either\". */")
    w("int rb_target_player_is(const char *s, int tp) {")
    w("    return rb_target_player_from_str(s) == tp;")
    w("}")
    w("")
    w("/* rb_heart_color_from_str: generated from Rust heart_color_table! and")
    w(" * HeartColor::from_str (%d wire names). Determinant is the raw RbHeartColor"
      % len(heart_entries))
    w(" * value; unknown spellings default to RB_HEART_PINK (heart00) like Rust. */")
    w("static const RbWirePair rb_wire_heart_color_from_str[] = {")
    for wire, idx in heart_entries:
        w('    { "%s", %d },' % (wire, idx))
    w("};")
    w("int rb_heart_color_from_str(const char *s) {")
    w("    int v = rb_wire_lookup(s, rb_wire_heart_color_from_str, %d, -1);" % len(heart_entries))
    w("    if (v >= 0 || !s) return v >= 0 ? v : (int)RB_HEART_PINK;")
    w('    if (s[0] == \'b\' && s[1] == \'_\') return rb_heart_color_from_str(s + 2);')
    w("    return (int)RB_HEART_PINK;")
    w("}")
    w("")
    w("/* rb_heart_name_to_index: single decoder for the 8-bucket heart index space")
    w(" * used by look/trigger/state prompts (%d wire names from Rust's" % len(heart_index_entries))
    w(" * heart_color_table! plus one explicit C-friendly alias list); miss -> -1. */")
    w("static const RbWirePair rb_wire_heart_name_to_index[] = {")
    for wire, idx in heart_index_entries:
        w('    { "%s", %d },' % (wire, idx))
    w("};")
    w("int rb_heart_name_to_index(const char *s) {")
    w("    return (int)rb_wire_lookup(s, rb_wire_heart_name_to_index, %d, -1);" % len(heart_index_entries))
    w("}")
    w("")
    w("/* rb_effect_state_from_str / _is: generated from Rust EffectState::from_str;")
    w(" * any other string (including NULL) maps to RB_ES_OTHER. */")
    w("static const RbWirePair rb_wire_effect_state_from_str[] = {")
    for wire, sym in es_entries:
        w('    { "%s", %s },' % (wire, sym))
    w("};")
    w("int rb_effect_state_from_str(const char *s) {")
    w("    return (int)rb_wire_lookup(s, rb_wire_effect_state_from_str, %d, (int)RB_ES_OTHER);" % len(es_entries))
    w("}")
    w("int rb_effect_state_is(const char *s, int es) {")
    w("    return rb_effect_state_from_str(s) == es;")
    w("}")
    w("")
    w("#endif /* RB_WIRE_SCHEMA_GEN_H */")
    return "\n".join(out) + "\n"


def main():
    (families, canonical, stage_area, stage_area_compat, stage_side,
     action_to_str, to_str_switches, seat_exact, seat_ci, seat_norm,
     heart_entries, heart_index_entries, es_entries) = build_families()
    total = sum(len(e) for _, e, _, _, _ in families)
    text = emit(families, canonical, stage_area, stage_area_compat, stage_side,
                action_to_str, to_str_switches, seat_exact, seat_ci, seat_norm,
                heart_entries, heart_index_entries, es_entries)
    if "--verify" in sys.argv:
        if not OUT.exists() or OUT.read_text(encoding="utf-8") != text:
            raise SystemExit("wire schema drift: run tools/gen_wire_schema.py")
        print("wire schema: up to date (%d families, %d wire names)" % (len(families), total))
        return
    OUT.write_text(text, encoding="utf-8")
    print("wrote %s (%d families, %d wire names)" % (OUT, len(families), total))


if __name__ == "__main__":
    main()
