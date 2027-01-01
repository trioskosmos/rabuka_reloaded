#!/usr/bin/env python3
"""Parse AbilityEffect/CompoundBranch/EffectFilter from
engine/src/core/card/effect.rs and generate a Rust direct decoder for ability
effects.

Run: python cards/generate_effect_decoder.py
Output: engine/src/ability/effect_decoder_gen.rs
"""

import re, os, sys

sys.path.insert(0, os.path.dirname(__file__))
from generator_types import is_copy_type

CARD_RS = os.path.join(
    os.path.dirname(__file__), "..", "engine", "src", "core", "card", "effect.rs"
)
OUT_RS = os.path.join(
    os.path.dirname(__file__), "..", "engine", "src", "ability", "effect_decoder_gen.rs"
)

# --- Rust type -> BcReader method ---
READER_MAP = {
    "Option<bool>": "bc.read_bool_value()",
    "Option<u8>": "bc.read_u8_value()",
    "Option<i8>": "bc.read_i8_value()",
    "Option<ArcStr>": "bc.read_arc_str_value()",
    # Parser-stamped per-unit mode (§5.2): wire spelling decoded to the
    # typed enum in build_filter (unknown spellings -> None, chains log
    # and fall back to the tally policy).
    "Option<PerUnitMode>": "bc.read_arc_str_value()",
    # Parser-stamped canonical energy placement shape (R9): wire spelling
    # decoded to the typed enum in build_filter (unknown spellings -> None).
    "Option<EnergyPlaceShape>": "bc.read_arc_str_value()",
    "Option<ZoneId>": "bc.read_zone_value()",
    "Option<Box<ArcStr>>": "bc.read_arc_str_value().map(|s| Box::new(s))",
    "Option<CardType>": "bc.read_card_type_value()",
    "Option<PlacementOrder>": "bc.read_placement_order_value()",
    "Option<Box<QuotedText>>": "bc.read_quoted_text_value()",
    "Option<Operator>": "bc.read_operator_value()",
    "Option<Operation>": "bc.read_operation_value()",
    "Option<Box<Vec<String>>>": "bc.read_opt_str_vec_value()",
    "Option<Vec<String>>": "bc.read_opt_str_vec_value().map(|b| *b)",
    "Box<Vec<String>>": "bc.read_str_vec_value()",
    "Vec<String>": "*bc.read_str_vec_value()",
    "Option<Box<Vec<u8>>>": "bc.read_opt_u8_vec_value()",
    "Option<Vec<u8>>": "bc.read_opt_u8_vec_value().map(|b| *b)",
    "Option<Box<Condition>>": "bc.read_condition_value()",
    # Effects and compound branches hold conditions behind an `Arc` so copying
    # an ability is a refcount bump rather than a deep copy of a recursive
    # tree. The wire reader still produces a `Box`; re-wrap on the way out.
    "Option<Arc<Condition>>": "bc.read_condition_value().map(|c| crate::Arc::new(*c))",
    "Option<Box<AbilityEffect>>": "bc.read_effect_value()",
    "Option<Vec<Box<AbilityEffect>>>": "bc.read_effect_vec_value()",
    "Option<Box<Vec<Box<AbilityEffect>>>>": "bc.read_effect_vec_boxed_value()",
    "Option<Vec<Box<Box<AbilityEffect>>>>": "bc.read_effect_vec_boxed_value().map(|b| *b)",
    # Compound/effect_steps children are Arc-shared (effect clones are
    # refcount bumps, not deep tree copies — the hot execution path
    # clones effects per step). The wire reader still produces `Box`;
    # re-wrap on the way out (load-time only, once per ability).
    "Option<Arc<AbilityEffect>>": "bc.read_effect_value().map(Arc::from)",
    "Option<Vec<Arc<AbilityEffect>>>": "bc.read_effect_vec_value().map(|v| v.into_iter().map(Arc::from).collect())",
    "Option<Box<PositionInfo>>": "bc.read_position_value()",
    "Option<Box<DynamicCount>>": "bc.read_dynamic_count_value()",
    "Option<Box<EffectState>>": "bc.read_effect_state_value()",
    "Option<Box<DistinctType>>": "bc.read_distinct_value()",
    "Option<AbilityFilter>": "bc.read_ability_filter_value()",
    "Option<Box<Vec<AbilityFilterBranch>>>": "bc.read_or_ability_filters_value()",
    "Option<Vec<AbilityFilterBranch>>": "bc.read_or_ability_filters_value().map(|b| *b)",
}

# Lints that cannot apply to a generated decode table. Emitted on every
# generated top-level item so the output is warning-free without hand edits
# (hand edits here are wiped by regeneration and fail the CI freshness check).
# It has to be an outer attribute on each item, not a crate/module inner
# attribute: vm.rs `include!`s this file, where `#![...]` is not permitted.
#
# - `vec_box`: `AbilityEffect`/`Condition` are recursive, so the decoded
#   `Vec<Box<T>>` boxes are load-bearing. Clippy's `Vec<T>` suggestion would
#   make the type infinitely sized.
# - `vec_box`: recursive decode types need the Box inside the Vec.
# The decoder writes directly through `&mut AbilityEffect`, `&mut CompoundBranch`
# and `&mut EffectFilterLocals` — 5 arguments total, no 30-arg local fan-out.
# Parser-stamped EffectFilter fields whose wire spelling decodes to a typed
# enum via `<Enum>::from_wire`; the accumulator holds Option<ArcStr>.
TYPED_WIRE_ENUMS = {
    "per_unit_mode": "PerUnitMode",
    "energy_place_shape": "EnergyPlaceShape",
}

ITEM_ALLOW = (
    "#[allow(\n"
    "    // Recursive decode types need the Box inside the Vec.\n"
    "    // Rationale: cards/generate_effect_decoder.py LINT_ALLOW note.\n"
    "    clippy::vec_box\n"
    ")]"
)


def debox(ftype):
    """Scratch-accumulator type for an `EffectFilter` field type.

    `EffectFilterLocals` exists for the duration of a single
    `decode_effect_direct` call and is consumed only by `build_filter`.
    `Box<Vec<T>>` buys nothing there (a Vec is already a heap allocation, so
    the Box is a second one), but the `EffectFilter` field it feeds genuinely
    is `Option<Box<Vec<T>>>` — so the accumulator drops the Box on read and
    `build_filter` puts it back. The wire format is untouched: the BcReader
    methods still decode the same bytes.
    """
    m = re.fullmatch(r"Option<Box<Vec<(.+)>>>", ftype)
    if m:
        return "Option<Vec<{}>>".format(m.group(1))
    m = re.fullmatch(r"Box<Vec<(.+)>>", ftype)
    if m:
        return "Vec<{}>".format(m.group(1))
    return ftype


def rebox_expr(local_type, target_type, base):
    """Wrap `base` so an accumulator read as `local_type` builds a `target_type`.

    Returns `base` unchanged when the two types already agree.
    """
    if local_type == target_type:
        return base
    m = re.fullmatch(r"Option<Box<Vec<(.+)>>>", target_type)
    if m and local_type == "Option<Vec<{}>>".format(m.group(1)):
        return "{}.map(Box::new)".format(base)
    m = re.fullmatch(r"Box<Vec<(.+)>>", target_type)
    if m:
        inner = m.group(1)
        if local_type == "Vec<{}>".format(inner):
            return "Box::new({})".format(base)
        if local_type == "Option<Vec<{}>>".format(inner):
            return "{}.map(Box::new)".format(base)
    return base


def rust_type_to_reader(field_type):
    """Map a Rust type to the appropriate BcReader method call."""
    return READER_MAP.get(field_type.strip())


def parse_raw_fields(text, struct_name):
    """Extract fields from a struct definition.
    Returns [(field_name, rust_type_str, [aliases], is_flatten)].
    Handles nested generics via brace-depth counting and pub prefixes.
    """
    m = re.search(rf"pub struct {struct_name}\s*\{{", text, re.DOTALL)
    if not m:
        return []
    start = m.end()
    depth = 1
    pos = start
    while pos < len(text) and depth > 0:
        if text[pos] == "{":
            depth += 1
        elif text[pos] == "}":
            depth -= 1
        pos += 1
    body = text[start : pos - 1]

    fields = []
    pending_aliases = []
    skip_next = False  # skip #[serde(skip)] fields
    flatten_next = False

    for line in body.split("\n"):
        stripped = line.strip()

        if "serde(skip" in stripped:
            skip_next = True
            continue
        if "serde(flatten" in stripped:
            flatten_next = True
            continue

        # Detect alias attribute
        alias_m = re.search(r'alias\s*=\s*"(\w+)"', stripped)
        if alias_m:
            pending_aliases.append(alias_m.group(1))
            continue

        if not stripped or stripped.startswith("//") or stripped.startswith("#["):
            continue

        fm = re.match(r"(?:pub\s+)?(\w+)\s*:\s*(.+?)(?:,|$)", stripped)
        if fm:
            if skip_next:
                skip_next = False
                continue
            fields.append(
                (fm.group(1), fm.group(2).strip(), list(pending_aliases), flatten_next)
            )
            flatten_next = False
            pending_aliases = []
        else:
            skip_next = False

    return fields


def parse_struct_fields(text, struct_name):
    """Flat struct fields as [(field_name, rust_type_str, [aliases])]."""
    return [
        (n, t, a)
        for (n, t, a, flatten) in parse_raw_fields(text, struct_name)
        if not flatten
    ]


def parse_filter_fields(text):
    """EffectFilter is composed of `#[serde(flatten)]` concern groups.

    Returns (leaves, groups):
      leaves = [(field_name, rust_type_str, [aliases], group_name)]
      groups = [(group_name, group_type)]
    The wire/JSON shape stays flat; only the Rust struct is nested.
    """
    leaves = []
    groups = []
    for name, ftype, aliases, flatten in parse_raw_fields(text, "EffectFilter"):
        if flatten:
            groups.append((name, ftype))
            for sub_name, sub_type, sub_aliases, sub_flatten in parse_raw_fields(
                text, ftype
            ):
                if sub_flatten:
                    raise SystemExit(
                        f"nested #[serde(flatten)] is not supported: {ftype}.{sub_name}"
                    )
                leaves.append((sub_name, sub_type, sub_aliases, name))
        else:
            leaves.append((name, ftype, aliases, ""))
    return leaves, groups


def generate_decoder(ability_effect_fields, compound_fields, filter_fields, filter_groups):
    """Generate the Rust decoder code."""
    lines = []
    lines.append("// AUTO-GENERATED by generate_effect_decoder.py — DO NOT EDIT")
    lines.append("// Re-run: python cards/generate_effect_decoder.py")
    lines.append("")

    # === Collect all field names across all sources ===
    ae_field_names = {f[0] for f in ability_effect_fields}
    cb_field_names = {f[0] for f in compound_fields}
    ae_cb_keys = ae_field_names | cb_field_names

    # Effect-filter fields that overlap with AE/CB are handled by the AE/CB
    # dispatch first, so the ek map is derived from EffectFilter's own fields.
    ek_field_map = {}  # field_name -> (reader_expr, rust_type)
    ek_aliases = {}  # alias_name -> field_name

    for fname, ftype, aliases, _group in filter_fields:
        if fname not in ek_field_map:
            reader = rust_type_to_reader(debox(ftype))
            if reader:
                ek_field_map[fname] = (reader, ftype)
        for alias in aliases:
            ek_aliases[alias] = fname

    # === Build the decode_effect_field function ===
    lines.append(ITEM_ALLOW)
    lines.append("/// Read one field from a TAG_OBJECT_VARIANT effect object.")
    lines.append(
        "/// Returns true if the field was recognized and consumed, false to skip."
    )
    lines.append("fn decode_effect_field(")
    lines.append("    bc: &mut BcReader,")
    lines.append("    key: &str,")
    lines.append("    effect: &mut AbilityEffect,")
    lines.append("    compound: &mut crate::card::CompoundBranch,")
    lines.append("    ek: &mut EffectFilterLocals,")
    lines.append(") -> Option<bool> {")
    lines.append("    match key {")

    # text needs a special reader (non-Option type)
    ae_special = {
        "text": "effect.text = bc.read_string_value().map(ArcStr::from).unwrap_or_default();",
    }

    # --- AbilityEffect match arms ---
    # action must fail loudly on unknown strings instead of silently
    # decoding into ActionType::Custom (which executes as a no-op).
    # The empty string is a legacy encoding meaning "no action" — real card
    # data uses it for text-only effects — so it maps to Custom explicitly.
    def _action_arm():
        return [
            '            "action" => {',
            "                let s = bc.read_string_value().unwrap_or_default();",
            '                if s.is_empty() { effect.action = ActionType::Custom; Some(true) } else {',
            "                    let result = match ActionType::from_str(&s) {",
            "                        Some(a) => { effect.action = a; Some(true) }",
            '                        None => { log::error!("decode_effect_field: unknown action string {:?}", s); None }',
            "                    };",
            "                    result",
            "                }",
            "            }",
        ]

    for fname, ftype, _ in ability_effect_fields:
        if fname == "action":
            lines.extend(_action_arm())
        elif fname in ae_special:
            lines.append(
                f'            "{fname}" => {{ {ae_special[fname]} Some(true) }}'
            )
        else:
            reader = rust_type_to_reader(ftype)
            if reader:
                lines.append(
                    f'            "{fname}" => {{ effect.{fname} = {reader}; Some(true) }}'
                )

    # --- CompoundBranch match arms ---
    for fname, ftype, _ in compound_fields:
        reader = rust_type_to_reader(ftype)
        if reader:
            lines.append(
                f'            "{fname}" => {{ compound.{fname} = {reader}; Some(true) }}'
            )

    # --- EffectFilter fields (ek) ---
    for fname in sorted(ek_field_map.keys()):
        if fname in ae_cb_keys:
            continue
        reader, ftype = ek_field_map[fname]
        lines.append(
            f'            "{fname}" => {{ ek.{fname} = {reader}; Some(true) }}'
        )

    # --- Field name aliases (serde aliases) ---
    for alias, target in sorted(ek_aliases.items()):
        if alias in ae_cb_keys or alias in ek_field_map:
            continue  # already handled by the field arm above
        reader, ftype = ek_field_map.get(target, (None, None))
        if reader:
            lines.append(
                f'            "{alias}" => {{ ek.{target} = {reader}; Some(true) }}'
            )

    # Bytecode uses different key names than Rust field names in some cases
    # These are fields where the parser writes "key_A" but Rust struct has "key_B"
    filter_field_types = {f[0]: f[1] for f in filter_fields}

    bytecode_key_aliases = {
        "energy": "energy_count",
        "max_repeats": "repeat_limit",
        # Cost objects carry a redundant "zone" (e.g. hand/energy_zone) that
        # duplicates source/location — decode it into the generic location.
        "zone": "location",
    }
    for alias, target in bytecode_key_aliases.items():
        if alias in ae_cb_keys or alias in ek_field_map or alias in ek_aliases:
            continue  # already handled
        reader = None
        if target in ek_field_map:
            reader, _ = ek_field_map[target]
        elif target in filter_field_types:
            reader = rust_type_to_reader(debox(filter_field_types[target]))
        if reader:
            lines.append(
                f'            "{alias}" => {{ ek.{target} = {reader}; Some(true) }}'
            )

    lines.append('            _ => { log::error!("[decode] unknown effect field {:?} (ability {:?})", key, bc.idx); return None; }')
    lines.append("        }")
    lines.append("    }")
    lines.append("")

    # === EffectFilterLocals struct ===
    # Collect ALL unique fields from the filter (excluding 'filter' itself)
    all_ek_fields = {}
    for fname, ftype, _aliases, _group in filter_fields:
        if fname == "filter":
            continue
        if fname not in all_ek_fields:
            all_ek_fields[fname] = ftype

    lines.append(ITEM_ALLOW)
    lines.append("/// Accumulator for EffectFilter fields during direct decode.")
    lines.append("#[derive(Default)]")
    lines.append("pub(crate) struct EffectFilterLocals {")
    for fname, ftype in sorted(all_ek_fields.items()):
        ltype = debox(ftype)
        if fname in ("per_unit_mode", "energy_place_shape"):
            # Accumulator holds the wire spelling; build_filter converts
            # it to the typed enum via <Enum>::from_wire.
            lines.append(f"    pub {fname}: Option<ArcStr>,")
        elif ltype == "Vec<String>":
            lines.append(f"    pub {fname}: {ltype},")
        elif ltype.startswith("Option<"):
            lines.append(f"    pub {fname}: {ltype},")
        else:
            lines.append(f"    pub {fname}: Option<{ltype}>,")
    lines.append("}")
    lines.append("")

    # === build_filter function ===
    lines.append(ITEM_ALLOW)
    lines.append("/// Build an EffectFilter from the flat EffectFilterLocals.")
    lines.append("/// Lazily allocates: returns None when every filter field is empty,")
    lines.append("/// so effects that carry no targeting/filter data pay no heap box.")
    lines.append("fn build_filter(ek: &EffectFilterLocals) -> Option<Box<EffectFilter>> {")
    lines.append("    let f = EffectFilter {")
    for group_name, group_type in filter_groups:
        lines.append(f"        {group_name}: {group_type} {{")
        for fname, ftype, _aliases, group in filter_fields:
            if group != group_name:
                continue
            if fname in all_ek_fields:
                ek_type = all_ek_fields[fname]
                ltype = debox(ek_type)
                if fname in TYPED_WIRE_ENUMS:
                    lines.append(
                        f"            {fname}: ek.{fname}.as_deref()"
                        f".and_then(crate::card::{TYPED_WIRE_ENUMS[fname]}::from_wire),"
                    )
                elif is_copy_type(ek_type):
                    lines.append(f"            {fname}: ek.{fname},")
                else:
                    lines.append(
                        "            {}: {},".format(
                            fname, rebox_expr(ltype, ftype, f"ek.{fname}.clone()")
                        )
                    )
            else:
                lines.append(f"            {fname}: Default::default(),")
        lines.append("        },")
    for fname, ftype, _aliases, group in filter_fields:
        if group != "":
            continue
        if fname in all_ek_fields:
            ek_type = all_ek_fields[fname]
            ltype = debox(ek_type)
            if fname in TYPED_WIRE_ENUMS:
                lines.append(
                    f"        {fname}: ek.{fname}.as_deref()"
                    f".and_then(crate::card::{TYPED_WIRE_ENUMS[fname]}::from_wire),"
                )
            elif is_copy_type(ek_type):
                lines.append(f"        {fname}: ek.{fname},")
            else:
                lines.append(
                    "        {}: {},".format(
                        fname, rebox_expr(ltype, ftype, f"ek.{fname}.clone()")
                    )
                )
        else:
            lines.append(f"        {fname}: Default::default(),")
    lines.append("    };")
    lines.append("    if f == EffectFilter::default() {")
    lines.append("        None")
    lines.append("    } else {")
    lines.append("        Some(Box::new(f))")
    lines.append("    }")
    lines.append("}")
    lines.append("")

    # === filter construction ===
    # The decoder builds the flat `EffectFilter` via `build_filter` and stores
    # it directly on `AbilityEffect.kind`; there is no per-variant or
    # per-action wrapper to construct.

    return "\n".join(lines)


def main():
    with open(CARD_RS, "r", encoding="utf-8") as f:
        card_rs = f.read()

    ability_effect_fields = parse_struct_fields(card_rs, "AbilityEffect")
    compound_fields = parse_struct_fields(card_rs, "CompoundBranch")
    filter_fields, filter_groups = parse_filter_fields(card_rs)

    print(f"AbilityEffect: {len(ability_effect_fields)} fields")
    for fname, ftype, aliases in ability_effect_fields:
        alias_str = f" (aliases: {aliases})" if aliases else ""
        print(f"  {fname}: {ftype}{alias_str}")

    print(f"CompoundBranch: {len(compound_fields)} fields")
    for fname, ftype, aliases in compound_fields:
        alias_str = f" (aliases: {aliases})" if aliases else ""
        print(f"  {fname}: {ftype}{alias_str}")

    print(f"EffectFilter: {len(filter_fields)} fields in {len(filter_groups)} groups")
    for group_name, group_type in filter_groups:
        count = sum(1 for f in filter_fields if f[3] == group_name)
        print(f"  {group_name}: {group_type} ({count} fields)")

    code = generate_decoder(
        ability_effect_fields, compound_fields, filter_fields, filter_groups
    )

    # Write-if-changed (byte-exact): the enums this derives from rarely
    # change, and rewriting identical output churns the mtime cargo
    # watches. A CRLF leftover still differs from the LF bytes.
    data = code.encode("utf-8")
    unchanged = os.path.exists(OUT_RS) and open(OUT_RS, "rb").read() == data
    if not unchanged:
        with open(OUT_RS, "w", encoding="utf-8", newline="\n") as f:
            f.write(code)

    print(f"\nGenerated: {OUT_RS} ({len(code)} bytes)")


if __name__ == "__main__":
    main()
