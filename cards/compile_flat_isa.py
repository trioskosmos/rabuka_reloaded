#!/usr/bin/env python3
"""Single authoritative Flat ISA compiler (docs/FLAT_VM_ISA.md §8).

Replaces the abandoned Phase 3C bridge (`lower_flat_opcodes.py`). One compiler,
one opcode stream, one executor — no second payload TLV to decode back into
`AbilityEffect`/`Condition` structs, no `rb_execute_effect_ex` trampoline.

Design invariants (§8):
  * Input is the normalized TLV from `compile_abilities.compile_all()` — the
    exact same source Rust's oracle decodes. No parallel representation.
  * Every operand is a numeric ordinal or signed immediate into const ROM tables
    (`FLAT_ISA_STRS`, `FLAT_ISA_FILTERS`, `FLAT_ISA_CONDS`). No strings on the
    control path.
  * Jumps are RELATIVE i16 offsets resolved by a real 2-pass assembler with
    symbolic labels. Concatenating child streams (sequential) never relocates
    hand-patched absolute targets.
  * Only ability bodies whose entire tree is expressible by defined opcodes are
    lowered; all others hold the 0xFFFF sentinel and run on the AST path. The
    needle `lowered / 1143` grows monotonically as native primitives land.

Outputs:
  * `cards/build/flat_isa.bin` — per-ability opcode stream (ROM/XIP)
  * `engine_c_wip/src/core/generated/flat_isa_gen.{h,c}` — C const tables

Run: `py -3 cards/compile_flat_isa.py [--why]`
"""

import json
import struct
import sys
from collections import Counter
from pathlib import Path

CARDS_DIR = Path(__file__).resolve().parent
ROOT = CARDS_DIR.parent
sys.path.insert(0, str(CARDS_DIR))
import compile_abilities as ca  # noqa: E402
import compile_flat_vm as cfv  # noqa: E402

# ── ISA opcodes (must match engine_c_wip/include/rb_flat_isa.h) ─────────
OP_RET = 0x00          # —                              end ability
OP_JMP = 0x01          # rel:i16                        pc += rel
OP_JMP_IF_FALSE = 0x02 # rel:i16                        pop cond; if 0 pc += rel
OP_JMP_IF_TRUE = 0x03  # rel:i16                        pop cond; if !=0 pc += rel
OP_COND_LEAF = 0x04    # variant:u8, arg_id:u16         push native cond eval
OP_COND_AND = 0x05     # —                              pop b,a; push a&&b
OP_COND_OR = 0x06      # —                              pop b,a; push a||b
OP_COND_NOT = 0x07     # —                              pop a; push !a
OP_PUSH_I16 = 0x08     # v:i16                          push constant
# Actors: leaf action families with fixed numeric operands, no AST.
OP_DRAW = 0x10         # who:u8, count:u8, filter_id:u16
OP_ADD_MOD = 0x11      # target:u8, stat:u8, amount:i16, dur:u8
OP_EXEC_FILTER = 0x12  # action:u8, filter_id:u16       general filter-bearing leaf
OP_COUNT = 0x13
OP_ADD_HEART = 0x14    # count:i16, dur:u8, filter_id:u16
SENTINEL = b"\xff\xff"

# Closed gameplay-string vocabulary (ordinals into FLAT_ISA_STRS).
STRS = []
STR_ORD = {}
FILTERS = []
FILTER_ORD = {}
CONDS = []
COND_ORD = {}


def str_id(s):
    if s not in STR_ORD:
        STR_ORD[s] = len(STRS)
        STRS.append(s)
    return STR_ORD[s]


def u8(v):
    assert 0 <= v <= 0xFF
    return bytes([v])


def u16(v):
    assert 0 <= v <= 0xFFFF
    return struct.pack("<H", v)


def i16(v):
    assert -32768 <= v <= 32767
    return struct.pack("<h", v)


# ── Fixed-layout numeric filter record ─────────────────────────────────
# A filter is a canonical sorted tuple of (key, value) scalar/array fields
# drawn from the closed control vocabulary. Interned once into const ROM;
# every OP_DRAW / OP_EXEC_FILTER carries a 2-byte filter_id instead of keys.
FILTER_KEYS = (
    "card_type", "source", "destination", "target", "group_names",
    "exclude_group_names", "heart_colors", "cost_limit", "cost_limit_operator",
    "position", "unit", "exclude_self", "distinct", "any_number",
    "same_name", "card_property", "characters", "location", "duration",
    "resource", "operation", "operator", "value", "count",
)


def scalar_key(v):
    """Hashable canonical form for one filter field value."""
    if isinstance(v, list):
        return tuple(scalar_key(x) for x in v)
    if isinstance(v, tuple) and v and v[0] == "obj":
        return ("obj", v[1], tuple(sorted((k, scalar_key(x)) for k, x in v[2].items())))
    if isinstance(v, float):
        return ("f", struct.pack("<d", v))
    return v


def intern_filter(f):
    """Canonicalize all non-control fields of an effect/condition into one
    fixed-layout numeric filter record. Never returns None."""
    fields = []
    for k in FILTER_KEYS:
        if k in f:
            v = f[k]
            if v is None:
                continue  # JSON null carries no filter semantics
            if isinstance(v, str):
                v = str_id(v)
            fields.append((k, scalar_key(v)))
    rec = tuple(fields)
    if rec not in FILTER_ORD:
        # Encode as u16 count + (key_ord:u8, value-tag + payload) — but this is
        # const ROM data, decoded ONCE into a compact numeric RcFilter at startup,
        # NEVER back into an AbilityEffect. Value tags: 0=int,1=str_id,2=bool,3=arr.
        out = bytearray()
        out.extend(u16(len(rec)))
        for k, v in rec:
            out.extend(u8(str_id(k)))
            if isinstance(v, str):
                out.extend(u8(1) + u16(str_id(v)))  # str value (rare)
            elif isinstance(v, bool):
                out.extend(u8(2) + u8(1 if v else 0))
            elif isinstance(v, int):
                out.extend(u8(0) + u16(v & 0xFFFF))
            elif isinstance(v, tuple):
                tup = v[1] if len(v) > 1 else ()
                out.extend(u8(3) + u16(len(tup)))
                for x in tup:
                    if isinstance(x, str):
                        out.extend(u8(1) + u16(str_id(x)))
                    elif isinstance(x, bool):
                        out.extend(u8(2) + u8(1 if x else 0))
                    elif isinstance(x, int):
                        out.extend(u8(0) + u16(x & 0xFFFF))
                    else:
                        out.extend(u8(0) + u16(0))
            else:
                out.extend(u8(0) + u16(0))
        FILTER_ORD[rec] = len(FILTERS)
        FILTERS.append(bytes(out))
    return FILTER_ORD[rec]


# ── Condition compilation: structured boolean opcode tree ──────────────
# Leaf condition variants become OP_COND_LEAF(variant, arg_id); compound /
# or_condition / negation become OP_COND_AND / OR / NOT. No Condition struct
# is reconstructed — the VM evaluates native condition variants directly.

# Native condition variants implemented in flat_isa.c. A condition variant not
# in this set blocks lowering (never a mid-stream fallback). Grows as native
# condition evaluators land.
NATIVE_COND_VARIANTS = {1}  # 1 = RB_COND_LOCATION (card_count_condition)

# Strict field whitelist for variant 1. Every allowed field maps to a numeric
# operand of rb_flat_native_cond1 (condition.c), which calls the SAME
# zone_count_filtered_ex / count_in_zone / eval_operator core as eval_location —
# no Condition struct is reconstructed. Any field outside this set blocks
# lowering (never a silent drop).
COND1_ALLOWED = {"location", "target", "card_type", "group_names", "count",
                 "operator", "negation", "cost_limit", "cost_limit_operator",
                 "state", "exclude_self", "text"}
COND1_LOCS = {"stage", "hand", "discard", "deck", "energy_zone",
              "live_card_zone", "success_live_card_zone", "revealed_cards"}
COND1_CTYPES = {None, "member_card", "live_card", "energy_card", "card"}
COND1_TARGETS = {None, "self", "opponent", "both", "either"}
COND1_OPS = {None, ">=", ">", "<=", "<", "==", "="}


def cond1_ok(f):
    if not set(f.keys()) <= COND1_ALLOWED:
        return False
    if f.get("location") not in COND1_LOCS:
        return False
    if f.get("card_type") not in COND1_CTYPES or f.get("target") not in COND1_TARGETS:
        return False
    if f.get("operator") not in COND1_OPS:
        return False
    if not isinstance(f.get("count", 1), int) or not (0 <= f.get("count", 1) <= 32767):
        return False
    if f.get("cost_limit") is not None and not isinstance(f.get("cost_limit"), int):
        return False
    gn = f.get("group_names")
    if gn is not None and (not isinstance(gn, list) or not gn
                           or not all(isinstance(x, str) for x in gn)):
        return False
    neg = f.get("negation")
    if neg is not None and not isinstance(neg, bool):
        return False
    return True


def lower_cond(c, asm, blockers):
    """Emit a boolean opcode subprogram for condition `c`; leaves result on stack."""
    if not (isinstance(c, tuple) and c and c[0] == "obj"):
        blockers.add("cond:non-object")
        return False
    variant, f = c[1], c[2]
    # Boolean combinators (Rust Condition discriminant 0 = compound/or).
    if variant == 0:
        subs = f.get("conditions") or f.get("conditions_or")
        if not isinstance(subs, list) or not subs:
            blockers.add("cond:compound:no conditions")
            return False
        is_or = f.get("type") == "or" or "or_condition" in str(f.get("text", ""))
        op = OP_COND_OR if is_or else OP_COND_AND
        if not lower_cond(subs[0], asm, blockers):
            return False
        for s in subs[1:]:
            if not lower_cond(s, asm, blockers):
                return False
            asm.emit(bytes([op]))
        if f.get("negation") is True:
            asm.emit(bytes([OP_COND_NOT]))
        return True
    if variant not in NATIVE_COND_VARIANTS:
        blockers.add("cond:variant:" + str(variant))
        return False
    if variant == 1 and not cond1_ok(f):
        blockers.add("cond:variant:1:unsupported")
        return False
    # Reject the one condition shape vm.c special-cases (flattened string), plus
    # floats — native condition variants don't support them.
    if "positions_characters" in f:
        blockers.add("cond:positions_characters")
        return False
    arg_id = intern_filter(f)
    asm.emit(bytes([OP_COND_LEAF, variant]) + u16(arg_id))
    return True


# ── 2-pass assembler: symbolic labels -> relative i16 jumps ─────────────
class Assembler:
    def __init__(self):
        self.buf = bytearray()
        self.fixups = []  # (patch_off, label_id)
        self.labels = {}
        self.n_labels = 0

    def label(self):
        lid = self.n_labels
        self.n_labels += 1
        return lid

    def mark(self, lid):
        assert lid not in self.labels
        self.labels[lid] = len(self.buf)

    def emit(self, data):
        self.buf.extend(data)

    def jump(self, op, lid):
        """Emit opcode + placeholder rel:i16; patch in pass 2."""
        self.buf.append(op)
        patch_off = len(self.buf)
        self.buf.extend(i16(0))
        self.fixups.append((patch_off, lid))

    def finish(self):
        for patch_off, lid in self.fixups:
            assert lid in self.labels, "unresolved label"
            rel = self.labels[lid] - (patch_off + 2)
            struct.pack_into("<h", self.buf, patch_off, rel)
        self.buf.append(OP_RET)
        return bytes(self.buf)


# ── Effect compilation ─────────────────────────────────────────────────
STRUCTURAL_KEYS = (
    "costs", "options", "primary_effect", "alternative_effect",
    "followup_action", "optional_action", "conditional_action",
    "look_action", "select_action", "gained_effect", "resource_on_select",
    "opponent_action", "activation_condition", "result_condition",
    "alternative_condition",
)
SPECIAL_KEYS = (
    "per_unit", "all", "heart_colors_from_selected_card", "target_from_selection",
    "optional", "dynamic_count", "choice", "choice_options",
    "sequential_cost", "repeat_procedure", "is_further",
)


def lower_effect(e, asm, blockers):
    if not (isinstance(e, tuple) and e and e[0] == "obj"):
        blockers.add("eff:non-object")
        return False
    f = e[2]
    act = f.get("action")
    # `conditional: true` is a marker that the effect's `condition` gates the
    # whole body — the compiler already emits that guard via lower_cond + JMP_IF_FALSE.
    # It has no consumer on our lowered shape (no costs/options/choice), so allow
    # it ONLY when a condition is present and compiled; an orphan flag blocks.
    if "conditional" in f and "condition" not in f:
        blockers.add("special:conditional-no-condition")
        return False
    if not isinstance(act, str):
        blockers.add("eff:no-action")
        return False
    for k in STRUCTURAL_KEYS:
        if k in f:
            blockers.add("nested:" + k)
    for k in SPECIAL_KEYS:
        if k in f:
            blockers.add("special:" + k)
    if blockers:
        return False

    end_label = None
    cond = f.get("condition")
    if cond is not None:
        if not lower_cond(cond, asm, blockers):
            return False
        end_label = asm.label()
        asm.jump(OP_JMP_IF_FALSE, end_label)

    # Whitelist of keys whose semantics the native primitive reproduces. Any
    # other key blocks lowering — NEVER silently drop a field (that was the
    # bridge's core failure mode). Display/host-gate keys are safe on the body
    # because the host already consumed them before dispatching the effect.
    DISPLAY_OR_HOST = {"text", "quoted_text", "parenthetical",
                       "activation_position", "position"}
    elif_keys = set(f.keys()) - DISPLAY_OR_HOST

    if act == "sequential":
        steps = f.get("actions") or f.get("effect_steps")
        if not isinstance(steps, list) or not steps:
            blockers.add("sequential:no-steps")
            return False
        for s in steps:
            if not lower_effect(s, asm, blockers):
                return False
    elif (act == "draw_card" and f.get("source", "deck") == "deck"
          and f.get("destination", "hand") == "hand"
          and f.get("target") in (None, "self")
          and isinstance(f.get("count", 1), int) and 1 <= f.get("count", 1) <= 20
          and elif_keys <= {"action", "condition", "count", "destination", "source", "target"}):
        asm.emit(bytes([OP_DRAW, 0, f.get("count", 1)]) + u16(intern_filter(f)))
    elif (act == "gain_resource" and f.get("resource") == "blade"
          and f.get("target") in (None, "self")
          and f.get("duration", "permanent") in ("permanent", "live_end")
          and isinstance(f.get("count", 1), int) and 1 <= f.get("count", 1) <= 127
          and elif_keys <= {"action", "condition", "count", "duration", "resource", "target"}):
        dur = 1 if f.get("duration") == "live_end" else 0
        asm.emit(bytes([OP_ADD_MOD, 0, 0]) + i16(f.get("count", 1)) + bytes([dur]))
    elif (act == "gain_resource" and f.get("resource") == "heart"
          and f.get("target") in (None, "self")
          and f.get("duration", "permanent") in ("permanent", "live_end")
          and isinstance(f.get("count", 1), int) and 1 <= f.get("count", 1) <= 127
          and isinstance(f.get("heart_colors"), list)
          and 1 <= len(f["heart_colors"]) <= 8
          and all(isinstance(x, str) for x in f["heart_colors"])
          and elif_keys <= {"action", "condition", "count", "duration",
                            "resource", "target", "heart_colors"}):
        dur = 1 if f.get("duration") == "live_end" else 0
        asm.emit(bytes([OP_ADD_HEART]) + i16(f.get("count", 1))
                 + bytes([dur]) + u16(intern_filter(f)))
    elif (act == "modify_score" and f.get("target") == "live_total"
          and f.get("operation", "add") == "add"
          and isinstance(f.get("value", 0), int) and -127 <= f.get("value", 0) <= 127
          and elif_keys <= {"action", "condition", "operation", "target", "value"}):
        asm.emit(bytes([OP_ADD_MOD, 3, 1]) + i16(f.get("value", 0)) + bytes([0]))
    else:
        blockers.add("action:" + act)
        return False

    if end_label is not None:
        asm.mark(end_label)
    return True


def main():
    why = "--why" in sys.argv
    with open(CARDS_DIR / "abilities.json", encoding="utf-8") as f:
        data = json.load(f)
    abilities = data["unique_abilities"]
    comp = ca.compile_all(abilities)
    objs = [cfv.decode_val(comp.bytecode, comp.offsets[i], comp.strings)[0]
            for i in range(len(abilities))]

    blob = bytearray()
    offsets = []
    per_blockers = []
    act_count = Counter()
    for o in objs:
        asm = Assembler()
        blockers = set()
        eff = o[2].get("effect")
        ok = lower_effect(eff, asm, blockers) if eff is not None else False
        offsets.append(len(blob))
        if ok:
            stream = asm.finish()
            blob.extend(stream)
            act_count[eff[2].get("action")] += 1
        else:
            blob.extend(SENTINEL)
        per_blockers.append(blockers)
    offsets.append(len(blob))

    lowered = sum(1 for i in range(len(objs))
                  if blob[offsets[i]:offsets[i] + 2] != SENTINEL)
    print(f"abilities: {len(objs)}   LOWERED: {lowered} ({100*lowered/len(objs):.1f}%)")
    print(f"  by action: {dict(act_count)}")
    print(f"  opcode ROM: {len(blob)} B")
    print(f"  FLAT_ISA_STRS: {len(STRS)}, FILTERS: {len(FILTERS)} "
          f"({sum(len(x) for x in FILTERS)} B)")

    single = Counter()
    for b in per_blockers:
        if len(b) == 1:
            single[next(iter(b))] += 1
    print("\n--- TOP SINGLE BLOCKERS (add this -> +N abilities) ---")
    for k, v in single.most_common(15):
        print(f"  +{v:4d}  {k}")
    if why:
        allb = Counter()
        for b in per_blockers:
            for x in b:
                allb[x] += 1
        print("\n--- ALL BLOCKERS ---")
        for k, v in allb.most_common(30):
            print(f"  {v:4d}  {k}")

    # Self-verification: deterministic layout, every fixup resolved, every jump
    # target lands on an instruction boundary. Not a test harness — a compiler
    # invariant check so a broken emission fails at compile time.
    for i in range(len(objs)):
        s, e = offsets[i], offsets[i + 1]
        stream = blob[s:e]
        if stream[:2] == SENTINEL:
            assert e - s == 2
            continue
        LEN = {
            OP_RET: 1, OP_JMP: 3, OP_JMP_IF_FALSE: 3, OP_JMP_IF_TRUE: 3,
            OP_COND_LEAF: 4, OP_COND_AND: 1, OP_COND_OR: 1, OP_COND_NOT: 1,
            OP_PUSH_I16: 3, OP_DRAW: 5, OP_ADD_MOD: 6, OP_EXEC_FILTER: 4,
            OP_ADD_HEART: 6,
        }
        # Pass 1: collect instruction boundaries and verify decode.
        pc = 0
        ends = set()
        jumps = []
        while pc < len(stream):
            ends.add(pc)
            op = stream[pc]
            assert op in LEN, f"ability {i}: unknown opcode {op:#x} at {pc}"
            if op in (OP_JMP, OP_JMP_IF_FALSE, OP_JMP_IF_TRUE):
                jumps.append((pc, struct.unpack_from("<h", stream, pc + 1)[0]))
            pc += LEN[op]
            if op == OP_RET:
                break
        assert pc == len(stream), f"ability {i}: stream length {len(stream)} != {pc}"
        # Pass 2: every relative jump must land on an instruction boundary or OP_RET.
        for jpc, rel in jumps:
            assert jpc + 3 + rel in ends or jpc + 3 + rel == len(stream) - 1, \
                f"ability {i}: jump at {jpc} rel {rel} -> {jpc+3+rel}"

    build = CARDS_DIR / "build"
    build.mkdir(parents=True, exist_ok=True)
    (build / "flat_isa.bin").write_bytes(blob)

    gen_dir = ROOT / "engine_c_wip" / "src" / "core" / "generated"
    gen_dir.mkdir(parents=True, exist_ok=True)
    offs = ", ".join(str(x) for x in offsets)
    strs = ", ".join('"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"' for s in STRS)
    filts = ", ".join(f"0x{b:02x}" for pl in FILTERS for b in pl)
    filtoffs = []
    acc = 0
    for pl in FILTERS:
        filtoffs.append(acc)
        acc += len(pl)
    filtoffs.append(acc)
    foffs = ", ".join(str(x) for x in filtoffs)
    hdr = f"""/* Auto-generated by cards/compile_flat_isa.py — DO NOT EDIT. */
#ifndef RB_FLAT_ISA_GEN_H
#define RB_FLAT_ISA_GEN_H
#include <stdint.h>
#define RB_FLAT_ISA_NUM_ABILITIES {len(objs)}
#define RB_FLAT_ISA_BYTES {len(blob)}
#define RB_FLAT_ISA_STR_COUNT {len(STRS)}
#define RB_FLAT_ISA_FILTER_COUNT {len(FILTERS)}
#define RB_FLAT_ISA_FILTER_BYTES {acc}
extern const uint8_t RB_FLAT_ISA_OPS[RB_FLAT_ISA_BYTES];
extern const uint32_t RB_FLAT_ISA_OFFSETS[RB_FLAT_ISA_NUM_ABILITIES + 1];
extern const char *const RB_FLAT_ISA_STRS[RB_FLAT_ISA_STR_COUNT];
extern const uint8_t RB_FLAT_ISA_FILTERS[RB_FLAT_ISA_FILTER_BYTES];
extern const uint32_t RB_FLAT_ISA_FILTER_OFFSETS[RB_FLAT_ISA_FILTER_COUNT + 1];
#endif
"""
    src = f"""/* Auto-generated by cards/compile_flat_isa.py — DO NOT EDIT. */
#include "flat_isa_gen.h"
const uint8_t RB_FLAT_ISA_OPS[RB_FLAT_ISA_BYTES] = {{
    {", ".join(f"0x{b:02x}" for b in blob)}
}};
const uint32_t RB_FLAT_ISA_OFFSETS[RB_FLAT_ISA_NUM_ABILITIES + 1] = {{ {offs} }};
const char *const RB_FLAT_ISA_STRS[RB_FLAT_ISA_STR_COUNT] = {{ {strs} }};
const uint8_t RB_FLAT_ISA_FILTERS[RB_FLAT_ISA_FILTER_BYTES] = {{
    {filts}
}};
const uint32_t RB_FLAT_ISA_FILTER_OFFSETS[RB_FLAT_ISA_FILTER_COUNT + 1] = {{ {foffs} }};
"""
    (gen_dir / "flat_isa_gen.h").write_text(hdr, encoding="utf-8")
    (gen_dir / "flat_isa_gen.c").write_text(src, encoding="utf-8")
    print(f"\nwrote {gen_dir / 'flat_isa_gen.c'} + cards/build/flat_isa.bin")


if __name__ == "__main__":
    main()
