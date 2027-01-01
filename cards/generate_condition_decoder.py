#!/usr/bin/env python3
"""Generate a direct Condition decoder from the `Condition` enum in
engine/src/core/card/condition.rs.

Mirrors generate_effect_decoder.py but for the serde internally-tagged
`Condition` enum. Field name collisions across variants (the "field-type trap":
state = EffectState|CardState, ability_filter = AbilityFilter|ArcStr) are handled
by storing the raw ArcStr in the superset ConditionLocals and converting in the
per-variant build_* constructors.

Run: python cards/generate_condition_decoder.py
Output: engine/src/ability/condition_decoder_gen.rs
"""

import os
import sys

CARD_RS = os.path.join(
    os.path.dirname(__file__), "..", "engine", "src", "core", "card", "condition.rs"
)
OUT_RS = os.path.join(
    os.path.dirname(__file__),
    "..",
    "engine",
    "src",
    "ability",
    "condition_decoder_gen.rs",
)

# --- Rust field type -> BcReader method ---
READER_MAP = {
    "Option<bool>": "bc.read_bool_value()",
    "Option<u8>": "bc.read_u8_value()",
    "Option<ArcStr>": "bc.read_arc_str_value()",
    "Option<String>": "bc.read_string_value()",
    "Option<Operator>": "bc.read_operator_value()",
    "Option<Box<Vec<String>>>": "bc.read_opt_str_vec_value()",
    "Option<Vec<String>>": "bc.read_opt_str_vec_value().map(|b| *b)",
    "Option<Vec<Box<Condition>>>": "bc.read_condition_vec_value()",
    "Option<Box<Vec<u8>>>": "bc.read_opt_u8_vec_value()",
    "Option<Vec<u8>>": "bc.read_opt_u8_vec_value().map(|b| *b)",
    "Option<Box<Vec<Box<AbilityEffect>>>>": "bc.read_effect_vec_boxed_value()",
    "Option<Vec<Box<AbilityEffect>>>": "bc.read_effect_vec_boxed_value().map(|b| *b)",
    "Option<Box<Condition>>": "bc.read_condition_value()",
    "Option<Box<AbilityEffect>>": "bc.read_effect_value()",
    "Option<Box<PositionInfo>>": "bc.read_position_value()",
    "Option<Box<DistinctInfo>>": "bc.read_distinct_info_value()",
    "Option<Box<Vec<PositionCharacter>>>": "bc.read_positions_characters_value()",
    "Option<Vec<PositionCharacter>>": "bc.read_positions_characters_value().map(|b| *b)",
    "Option<Box<LocationSubChecks>>": "bc.read_location_sub_checks_value()",
    "Option<Box<TriggerEvent>>": "bc.read_trigger_event_value()",
}

# Lints that cannot apply to a generated decode table. Emitted on every
# generated top-level item so the output is warning-free without hand edits
# (hand edits here are wiped by regeneration and fail the CI freshness check).
# It has to be an outer attribute on each item, not a crate/module inner
# attribute: vm.rs `include!`s this file, where `#![...]` is not permitted.
#
# - `vec_box`: `Condition`/`AbilityEffect` are recursive, so the decoded
#   `Vec<Box<T>>` boxes are load-bearing. Clippy's `Vec<T>` suggestion would
#   make the type infinitely sized.
ITEM_ALLOW = (
    "#[allow(\n"
    "    // Recursive decode types need the Box inside the Vec. Rationale:\n"
    "    // cards/generate_condition_decoder.py ITEM_ALLOW note.\n"
    "    clippy::vec_box\n"
    ")]"
)


def debox(ftype):
    """Scratch-accumulator type for a Condition enum field type.

    `ConditionLocals` exists for the duration of a single `decode_condition`
    call and is consumed by one `build_*`. `Box<Vec<T>>` buys nothing there
    (a Vec is already a heap allocation, so the Box is a second one), but the
    enum field it feeds genuinely is `Option<Box<Vec<T>>>` — so the accumulators
    drop the Box on read and `build_field_expr` puts it back when building the
    variant. The wire format is untouched: the BcReader methods still decode
    the same bytes.
    """
    m = re_fullmatch(r"Option<Box<Vec<(.+)>>>", ftype)
    if m:
        return "Option<Vec<{}>>".format(m.group(1))
    return ftype


def rebox_to(ftype):
    """True when a de-boxed accumulator has to be re-boxed to build `ftype`."""
    return bool(re_fullmatch(r"Option<Box<Vec<(.+)>>>", ftype))

# Fields stored as raw ArcStr in the superset locals; converted per-variant in
# build_* (the serde field types differ across variants for the same key).
CONVERSION_FIELDS = {
    "card_type": "card_type",  # -> Option<ConditionCardType>
    "card_property": "card_property",  # -> Option<CardProperty>
    "comparison_type": "comparison_type",  # -> Option<ComparisonType>
    "comparison_target": "comparison_target",  # -> Option<ComparisonTarget>
    "condition_route": "condition_route",  # -> Option<ConditionRoute>
    "state": "state",  # -> Option<EffectState> | Option<CardState>
    "ability_filter": "ability_filter",  # -> Option<AbilityFilter> | Option<ArcStr>
}

# Common fields on every variant (cfg-gated where the enum field is cfg-gated).
COMMON_FIELDS = ["text", "negation", "phase", "phase_target", "cache", "trigger_event"]


def parse_condition_enum(text):
    m = re_search(r"pub enum Condition\s*\{", text)
    if not m:
        print("ERROR: Could not find Condition enum", file=sys.stderr)
        return {}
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

    variants = {}
    cur = None
    bd = 0
    for line in body.split("\n"):
        s = line.strip()
        vm = re_match(r"(\w+)\s*\{", s)
        if vm and bd == 0:
            cur = vm.group(1)
            variants[cur] = []
            bd = 1
            continue
        if cur is None:
            continue
        bd += s.count("{") - s.count("}")
        if s.startswith("#"):
            continue
        fm = re_match(r"(\w+)\s*:\s*(.+?)(?:,|$)", s)
        if fm and bd == 1:
            fname = fm.group(1)
            ftype = fm.group(2).strip().rstrip(",")
            if fname not in ("pub", "struct", "enum", "fn", "let", "mut", "if", "else", "common"):
                variants[cur].append((fname, ftype))
        if bd <= 0 and cur:
            cur = None
            bd = 0
    return variants


def parse_condition_common(text):
    """Parse the shared ConditionCommon struct field names/types."""
    m = re_search(r"pub struct ConditionCommon\s*\{", text)
    if not m:
        return {}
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
    fields = {}
    for line in body.split("\n"):
        s = line.strip()
        if s.startswith("#"):
            continue
        fm = re_match(r"(?:pub\s+)?(\w+)\s*:\s*(.+?)(?:,|$)", s)
        if fm:
            fname = fm.group(1)
            ftype = fm.group(2).strip().rstrip(",")
            if fname not in ("struct", "enum", "fn", "let", "mut", "if", "else"):
                fields[fname] = ftype
    return fields


# Types that are `Copy` live in one shared place, so this generator and
# generate_effect_decoder.py cannot disagree about which fields need a clone.
sys.path.insert(0, os.path.dirname(__file__))
from generator_types import is_copy_type


def build_field_expr(fname, ftype):
    """Return the Condition enum field expression for a variant field."""
    # `AbilityEffect` and `CompoundBranch` hold their conditions as
    # `Option<Arc<Condition>>` so that copying an effect is a refcount bump
    # rather than a deep copy of a recursive tree. The accumulator below is
    # still a plain `Option<Box<Condition>>` (it is the wire reading buffer,
    # not something the engine holds), so re-wrap on the way out.
    if ftype.startswith("Option<Arc<"):
        return f"{fname}: l.{fname}.clone().map(|b| crate::Arc::new(*b))"
    if fname in CONVERSION_FIELDS:
        if fname == "state":
            enum = "CardState" if ftype == "Option<CardState>" else "EffectState"
            return f"state: l.state.as_deref().map({enum}::from_str)"
        if fname == "ability_filter":
            if ftype == "Option<AbilityFilter>":
                return "ability_filter: l.ability_filter.as_deref().map(AbilityFilter::from_str)"
            return f"ability_filter: l.ability_filter{'.clone()' if not is_copy_type(ftype) else ''}"
        if fname == "condition_route":
            # Unknown wire spellings decode to None; the router fails closed
            # with an error log instead of guessing an evaluator.
            return "condition_route: l.condition_route.as_deref().and_then(crate::card::ConditionRoute::from_wire)"
        enum = {
            "card_type": "ConditionCardType",
            "card_property": "CardProperty",
            "comparison_type": "ComparisonType",
            "comparison_target": "ComparisonTarget",
        }[fname]
        return f"{fname}: l.{fname}.as_deref().map({enum}::from_str)"
    if fname == "text":
        return '#[cfg(feature = "debug_conditions")] text: l.text.clone()'
    if fname == "trigger_event":
        return '#[cfg(feature = "debug_conditions")] trigger_event: l.trigger_event.clone()'
    if rebox_to(ftype):
        return f"{fname}: l.{fname}.clone().map(Box::new)"
    return f"{fname}: l.{fname}{'.clone()' if not is_copy_type(ftype) else ''}"


def main():
    with open(CARD_RS, "r", encoding="utf-8") as f:
        card_rs = f.read()

    variants = parse_condition_enum(card_rs)
    print(f"Condition variants: {len(variants)}")
    for vname, vfields in variants.items():
        print(f"  {vname}: {len(vfields)} fields")

    # Union of all field names across variants + ConditionCommon (superset locals).
    common_fields = parse_condition_common(card_rs)
    all_names = []
    seen = set()
    for fname in common_fields:
        if fname not in seen:
            seen.add(fname)
            all_names.append(fname)
    for vname, vfields in variants.items():
        for fname, _ftype in vfields:
            if fname not in seen:
                seen.add(fname)
                all_names.append(fname)

    # Field type lookup: preferred type is the widest; CONVERSION_FIELDS use ArcStr.
    def field_type(fname):
        if fname in CONVERSION_FIELDS:
            return "Option<ArcStr>"
        if fname in common_fields:
            return common_fields[fname]
        for vname, vfields in variants.items():
            for fn, ft in vfields:
                if fn == fname:
                    return ft
        return None

    lines = []
    lines = []
    lines.append("// ============================================================================")
    lines.append("// Hand edits are silently wiped by regeneration and fail CI freshness checks.")
    lines.append("// Change cards/generate_condition_decoder.py instead, then re-run it.")
    lines.append("// ============================================================================")
    lines.append("// Re-run: python cards/generate_condition_decoder.py")
    lines.append("//")
    lines.append("// Direct decoder for the serde internally-tagged `Condition` enum.")
    lines.append(
        "// `text`/`trigger_event` exist only under the `debug_conditions` feature"
    )
    lines.append("// and are skipped otherwise.")
    lines.append("use crate::card::{ConditionCommon, DistinctInfo};")
    lines.append('#[cfg(feature = "debug_conditions")]')
    lines.append("use crate::card::TriggerEvent;")
    lines.append("")

    # === ConditionLocals accumulator ===
    lines.append(ITEM_ALLOW)
    lines.append("/// Accumulator for Condition fields during direct decode.")
    lines.append("#[derive(Default)]")
    lines.append("struct ConditionLocals {")
    for fname in sorted(all_names):
        ftype = field_type(fname)
        cfg = ""
        if fname in ("text", "trigger_event"):
            cfg = '#[cfg(feature = "debug_conditions")]\n    '
        lines.append(f"    {cfg}pub {fname}: {debox(ftype)},")
    lines.append("}")
    lines.append("")

    # === decode_condition_field ===
    lines.append(ITEM_ALLOW)
    lines.append("/// Read one field from a condition object.")
    lines.append(
        "/// Returns true if the field was recognized and consumed, false to skip."
    )
    lines.append("fn decode_condition_field(")
    lines.append("    bc: &mut BcReader,")
    lines.append("    key: &str,")
    lines.append("    l: &mut ConditionLocals,")
    lines.append(") -> Option<bool> {")
    lines.append("    match key {")
    for fname in sorted(all_names):
        if fname == "text":
            lines.append(
                '            #[cfg(feature = "debug_conditions")]'
                ' "text" => { l.text = bc.read_string_value(); Some(true) }'
            )
            lines.append(
                '            #[cfg(not(feature = "debug_conditions"))]'
                ' "text" => { bc.skip_value()?; Some(true) }'
            )
            continue
        if fname == "trigger_event":
            lines.append(
                '            #[cfg(feature = "debug_conditions")]'
                ' "trigger_event" => { l.trigger_event = bc.read_trigger_event_value(); Some(true) }'
            )
            lines.append(
                '            #[cfg(not(feature = "debug_conditions"))]'
                ' "trigger_event" => { bc.skip_value()?; Some(true) }'
            )
            continue
        reader = READER_MAP.get(debox(field_type(fname) or ""))
        if reader:
            lines.append(
                f'            "{fname}" => {{ l.{fname} = {reader}; Some(true) }}'
            )
        else:
            # Unknown-but-in-enum field type: skip the value.
            lines.append(
                f'            "{fname}" => {{ bc.skip_value()?; Some(true) }}'
            )
    lines.append('            "type" => { bc.skip_value()?; Some(true) }')
    lines.append('            _ => { log::error!("[decode] unknown condition field {:?} (ability {:?})", key, bc.idx); return None; }')
    lines.append("        }")
    lines.append("    }")
    lines.append("")

    # === build_* per variant ===
    for vname, vfields in variants.items():
        lines.append(ITEM_ALLOW)
        lines.append(f"fn build_{vname.lower()}(l: &ConditionLocals) -> Condition {{")
        lines.append(f"    Condition::{vname} {{")
        lines.append("        common: Box::new(ConditionCommon {")
        for fname in sorted(common_fields):
            expr = build_field_expr(fname, common_fields[fname])
            lines.append(f"            {expr},")
        lines.append("        }),")
        for fname, ftype in vfields:
            expr = build_field_expr(fname, ftype)
            lines.append(f"        {expr},")
        lines.append("    }")
        lines.append("}")
        lines.append("")

    # === decode_condition_direct ===
    lines.append(ITEM_ALLOW)
    lines.append("/// Direct decoder for TAG_OBJECT_VARIANT conditions.")
    lines.append("fn decode_condition_direct(")
    lines.append("    bc: &mut BcReader,")
    lines.append("    variant: u8,")
    lines.append(") -> Option<Condition> {")
    lines.append("    let count = bc.read_len()?;")
    lines.append("    let mut l = ConditionLocals::default();")
    lines.append("    for _ in 0..count {")
    lines.append("        let key = bc.key()?;")
    lines.append("        decode_condition_field(bc, key, &mut l)?;")
    lines.append("    }")
    lines.append("    Some(match variant {")
    for i, vname in enumerate(variants):
        lines.append(f"        {i} => build_{vname.lower()}(&l),")
    lines.append('        _ => { log::error!("[decode] unknown condition variant {} (ability {:?})", variant, bc.idx); return None; }')
    lines.append("    })")
    lines.append("}")
    lines.append("")

    code = "\n".join(lines)
    # Write-if-changed (byte-exact): see generate_effect_decoder.py.
    data = code.encode("utf-8")
    unchanged = os.path.exists(OUT_RS) and open(OUT_RS, "rb").read() == data
    if not unchanged:
        with open(OUT_RS, "w", encoding="utf-8", newline="\n") as f:
            f.write(code)
    print(f"\nGenerated: {OUT_RS} ({len(code)} bytes)")

    # R2: emit the C typed Condition schema from THE SAME parsed Rust source,
    # so the C struct layout and descriptor table can never drift from the
    # Rust enum that generates the bytecode decoder above.
    emit_c_condition_types(common_fields, variants)


# ── R2 typed C Condition schema ──────────────────────────────────────────────
# Mirror of ConditionCommon + Condition enum variants from condition.rs.
# All fields are projected from the decoded CondField array by one descriptor
# table (rb_cond_project_typed in C), which keeps the bytecode wire format
# untouched while giving evaluators typed fields instead of strcmp on keys.

OUT_C_HEADER = os.path.join(
    os.path.dirname(__file__),
    "..", "engine_c_wip", "include", "rb_condition_types.h",
)

# Rust type -> (C field kind, C type). Kinds drive rb_cond_project_typed.
C_COND_KINDS = (
    "RB_COND_F_STR",      # 0: const char *   (None = NULL)
    "RB_COND_F_BOOL",     # 1: int8_t         (-1 None / 0 / 1)
    "RB_COND_F_U8",       # 2: int16_t        (-1 None, 0..255)
    "RB_COND_F_OP",       # 3: int8_t         (-1 None or RbOperator)
    "RB_COND_F_STRVEC",   # 4: RbCondStrVec   (n == 0 None)
    "RB_COND_F_U8VEC",    # 5: RbCondU8Vec    (n == 0 None)
    "RB_COND_F_OBJ",      # 6: const void *   (None = NULL; nested structs)
    "RB_COND_F_COND",     # 7: struct Condition * (None = NULL)
    "RB_COND_F_EFFECT",   # 8: struct AbilityEffect * (None = NULL)
    "RB_COND_F_CONDVEC",  # 9: struct Condition *const * + n
    "RB_COND_F_EFFECTVEC",# 10: struct AbilityEffect *const * + n
)


def c_field_for(ftype):
    """Return (kind_index, c_type) for a Rust Option<...> condition field."""
    if re_fullmatch(r"Option<(?:ArcStr|String)>", ftype):
        return 0, "const char *"
    if re_fullmatch(r"Option<bool>", ftype):
        return 1, "int8_t"
    if re_fullmatch(r"Option<u8>", ftype):
        return 2, "int16_t"
    if re_fullmatch(r"Option<Operator>", ftype):
        return 3, "int8_t"
    if re_fullmatch(r"Option<Box<Vec<String>>>", ftype) or \
       re_fullmatch(r"Option<Vec<String>>", ftype):
        return 4, "RbCondVec"
    if re_fullmatch(r"Option<Box<Vec<u8>>>", ftype) or \
       re_fullmatch(r"Option<Vec<u8>>", ftype):
        return 5, "RbCondVec"
    if re_fullmatch(r"Option<Box<Vec<PositionCharacter>>>", ftype) or \
       re_fullmatch(r"Option<Vec<PositionCharacter>>", ftype) or \
       re_fullmatch(r"Option<Box<PositionInfo>>", ftype) or \
       re_fullmatch(r"Option<Box<DistinctInfo>>", ftype) or \
       re_fullmatch(r"Option<Box<LocationSubChecks>>", ftype) or \
       re_fullmatch(r"Option<Box<TriggerEvent>>", ftype):
        return 6, "const void *"
    if re_fullmatch(r"Option<Box<Condition>>", ftype) or \
       re_fullmatch(r"Option<Arc<Condition>>", ftype):
        return 7, "struct Condition *"
    if re_fullmatch(r"Option<Box<AbilityEffect>>", ftype) or \
       re_fullmatch(r"Option<Arc<AbilityEffect>>", ftype):
        return 8, "struct AbilityEffect *"
    if re_fullmatch(r"Option<Vec<Box<Condition>>>", ftype):
        return 9, "RbCondVec"
    if re_fullmatch(r"Option<Box<Vec<Box<AbilityEffect>>>>", ftype) or \
       re_fullmatch(r"Option<Vec<Box<AbilityEffect>>>", ftype):
        return 10, "RbCondVec"
    # Enum-as-string fields (CardState, EffectState, CardProperty,
    # ConditionCardType, AbilityFilter, ComparisonTarget, ComparisonType).
    if re_fullmatch(r"Option<\w+>", ftype):
        return 0, "const char *"
    raise ValueError("unmapped Rust condition field type: " + ftype)


def emit_c_condition_types(common_fields, variants):
    # C's decoded Condition is a FLAT key/value node (the bytecode wire format),
    # so the typed mirror is a flat superset of all distinct field names --
    # exactly like `ConditionLocals` in condition_decoder_gen.rs. Fields that
    # appear in multiple Rust variants (state, ability_filter, appearance, ...)
    # get ONE canonical typed slot; there are no duplicate slots to keep in sync.
    # The 22 variant shapes are still emitted as reference typedefs below.
    # Bytecode nested structs (DistinctInfo, LocationSubChecks, TriggerEvent,
    # PositionInfo) are decoded by the C VM as generic Condition* nodes with
    # these extra keys. Typing them too makes the projection cover 100% of
    # decoded condition fields, not just the Rust ConditionCommon/enum fields.
    C_NESTED_FIELDS = {
        "cause_group_names": "Option<Box<Vec<String>>>",
        "cost_comparison": "Option<Box<Condition>>",
        "events": "Option<Box<Vec<String>>>",
        "group": "Option<ArcStr>",
        "min_count": "Option<u8>",
        "relative_to": "Option<ArcStr>",
        "source_character": "Option<ArcStr>",
        "tense": "Option<ArcStr>",
        "type": "Option<ArcStr>",
        "watches_area_move": "Option<bool>",
    }
    field_type = dict(C_NESTED_FIELDS)
    for fn, ft in common_fields.items():
        field_type[fn] = ft
    for vname, vfields in variants.items():
        for fn, ft in vfields:
            if fn not in field_type:
                field_type[fn] = ft
            elif field_type[fn] != ft and c_field_for(ft)[0] != c_field_for(field_type[fn])[0]:
                # Prefer the more specific non-opaque shape (e.g. Condition*
                # over opaque void*) when two variants disagree on representation.
                if c_field_for(field_type[fn])[0] == 6:
                    field_type[fn] = ft
    all_fields = sorted(field_type.items())
    c_types = {fn: c_field_for(ft) for fn, ft in all_fields}

    def cname(fn):
        return "f_" + fn

    w = []
    w.append("/* AUTO-GENERATED by cards/generate_condition_decoder.py (R2 typed")
    w.append("   Condition schema). Hand edits are wiped by regeneration and fail CI")
    w.append("   freshness checks. Re-run: python cards/generate_condition_decoder.py */")
    w.append("#ifndef RB_CONDITION_TYPES_H")
    w.append("#define RB_CONDITION_TYPES_H")
    w.append("")
    w.append("#include <stdint.h>")
    w.append("#include <stddef.h>")
    w.append("")
    w.append("struct Condition;")
    w.append("struct AbilityEffect;")
    w.append("")
    w.append("/* Borrowed view into the decoded CondValue array (zero allocation).")
    w.append("   The field kind tells readers which CondValue union member to use. */")
    w.append("typedef struct RbCondVec { const struct CondValue *v; uint16_t n; } RbCondVec;")
    w.append("")
    w.append("/* Field kind enum: rb_cond_project_typed switches on this to fill one typed")
    w.append("   slot from the decoded CondValue, replacing key strcmp in evaluators. */")
    w.append("typedef enum {")
    for i, k in enumerate(C_COND_KINDS):
        w.append("    %s = %d," % (k, i))
    w.append("} RbCondFieldKind;")
    w.append("")
    w.append("/* Typed mirror of Rust ConditionCommon + all variant fields (%d distinct" % len(all_fields))
    w.append("   keys across %d Condition variants), flattened like the bytecode wire" % len(variants))
    w.append("   format and like `ConditionLocals` in condition_decoder_gen.rs. */")
    w.append("typedef struct RbCondCommon {")
    for fn, _ in all_fields:
        _, ct = c_types[fn]
        w.append("    %-24s %s;" % (ct, cname(fn)))
        if fn == "condition_route":
            # Derived typed route (R8d): rb_cond_project_typed fills this from
            # f_condition_route via rb_condition_route_from_str; keeping it in
            # the generator makes regeneration stable.
            w.append("    %-24s %s;      /* derived: RbCondRoute of f_condition_route */"
                     % ("int8_t", "f_cond_route"))
    w.append("} RbCondCommon;")
    w.append("")
    w.append("/* Per-variant field-name reference (Rust 1:1 shape documentation; not")
    w.append("   stored separately -- every name resolves to RbCondCommon above). */")
    w.append("typedef enum RbCondFieldId {")
    for i, (fn, _) in enumerate(all_fields):
        w.append("    RB_CF_%s = %d," % (fn.upper(), i))
    w.append("    RB_COND_FIELD_COUNT = %d" % len(all_fields))
    w.append("} RbCondFieldId;")
    w.append("")
    w.append("#ifdef RB_CONDITION_TYPES_TABLE")
    w.append("typedef struct {")
    w.append("    const char *key;")
    w.append("    uint8_t     kind;    /* RbCondFieldKind */")
    w.append("    uint16_t    offset;  /* offsetof(RbCondCommon, ...) */")
    w.append("} RbCondFieldDesc;")
    w.append("static const RbCondFieldDesc rb_cond_fields[RB_COND_FIELD_COUNT] = {")
    for fn, _ in all_fields:
        kind, _ = c_types[fn]
        w.append('    { "%s", %d, offsetof(RbCondCommon, %s) },' %
                 (fn, kind, cname(fn)))
    w.append("};")
    w.append("#endif")
    w.append("")
    w.append("#endif /* RB_CONDITION_TYPES_H */")
    w.append("")

    code_c = "\n".join(w)
    data = code_c.encode("utf-8")
    unchanged = os.path.exists(OUT_C_HEADER) and open(OUT_C_HEADER, "rb").read() == data
    if not unchanged:
        with open(OUT_C_HEADER, "w", encoding="utf-8", newline="\n") as f:
            f.write(code_c)
    print(f"Generated: {OUT_C_HEADER} ({len(code_c)} bytes, "
          f"{len(all_fields)} distinct typed fields, {len(variants)} variants)")


# Minimal regex helpers (avoid importing re at module top for clarity).
def re_search(pattern, text):
    import re

    return re.search(pattern, text)


def re_match(pattern, text):
    import re

    return re.match(pattern, text)


def re_fullmatch(pattern, text):
    import re

    return re.fullmatch(pattern, text)


if __name__ == "__main__":
    main()
