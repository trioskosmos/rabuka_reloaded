#!/usr/bin/env python3
"""Phase 3C — Lower ability bodies into the Flat Suspendable VM opcode stream.

Reads `cards/abilities.json` (via compile_abilities.compile_all's normalized
TLV) and emits:
  * `cards/build/flat_opcodes.bin` — per-ability linear opcode stream (ROM/XIP)
  * `cards/build/flat_payloads.bin` — deduplicated numeric effect payloads
  * `engine_c_wip/src/core/generated/flat_opcodes_gen.{h,c}` — C tables

Encoding (docs/FLAT_VM_ISA.md, engine_c_wip/include/rb_flat_vm.h):
  1-byte opcode + fixed operands, 0xFFFF sentinel for unlowered abilities.
  Every slot's opcode stream ends with OP_RET.

MONOTONIC NEEDLE: only abilities whose entire body is expressible in the
current opcode set are lowered; every other ability holds 0xFFFF and falls
back to the AST interpreter. `--why` prints a single-blocker histogram:
"if you add X next, +N abilities unlock immediately", so each edit targets a
large family instead of guessing.

Run: `py -3 cards/lower_flat_opcodes.py [--why]`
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

# Must match engine_c_wip/include/rb_flat_vm.h
OP_RET = 0x00
OP_PUSH_I16 = 0x04
OP_ADD_MOD = 0x0E
OP_DRAW = 0x10
OP_EXEC_LEAF = 0x1C   # payload:u16 -> numeric effect payload (filter-bearing leaf)
OP_QUERY_COND = 0x1D  # cond_id:u16 -> push 0/1
OP_JMP_IF_FALSE = 0x02  # target:u16
SENTINEL = b"\xff\xff"

# Ordinal tables (must match rb_flat_vm.h)
RB_FLAT_T_SELF, RB_FLAT_T_OPPONENT, RB_FLAT_T_BOTH, RB_FLAT_T_LIVE_TOTAL = 0, 1, 2, 3
RB_FLAT_S_BLADE, RB_FLAT_S_SCORE = 0, 1
RB_FLAT_D_PERMANENT, RB_FLAT_D_LIVE_END = 0, 1

# Numeric ordinal key/string tables for flat payloads (generated into C header).
PAYLOAD_KEYS = []
PAYLOAD_STRS = []
KEY_ORD = {}
STR_ORD = {}


def key_id(s):
    if s not in KEY_ORD:
        KEY_ORD[s] = len(PAYLOAD_KEYS)
        PAYLOAD_KEYS.append(s)
    return KEY_ORD[s]


def str_id(s):
    if s not in STR_ORD:
        STR_ORD[s] = len(PAYLOAD_STRS)
        PAYLOAD_STRS.append(s)
    return STR_ORD[s]


def ridx(b, p):
    x = b[p]
    p += 1
    return (struct.unpack_from("<H", b, p)[0], p + 2) if x == 0xFE else (x, p)


def dec_val(b, p, strings):
    t = b[p]
    p += 1
    if t in (0x00, 0x01, 0x02):
        return (None if t == 0x00 else t == 0x02), p
    if t == 0x03:
        n = b[p]
        p += 1
        if n == 0xFF:
            return struct.unpack_from("<I", b, p)[0], p + 4
        return n, p
    if t == 0x04:
        return struct.unpack_from("<d", b, p)[0], p + 8
    if t == 0x06:
        i, p = ridx(b, p)
        return strings[i], p
    if t == 0x07:
        n, p = ridx(b, p)
        arr = []
        for _ in range(n):
            v, p = dec_val(b, p, strings)
            arr.append(v)
        return arr, p
    if t in (0x08, 0x09):
        vtag = None
        if t == 0x09:
            vtag = b[p]
            p += 1
        n, p = ridx(b, p)
        obj = {}
        for _ in range(n):
            ki, p = ridx(b, p)
            v, p = dec_val(b, p, strings)
            obj[strings[ki]] = v
        return ("obj", vtag, obj), p
    raise ValueError(f"unknown TLV tag {t:#x}")


def u16(v):
    return struct.pack("<H", v)


def i16(v):
    return struct.pack("<h", v)


# ── Payload encoding: numeric ordinal TLV of a leaf effect ──────────────
# Tags: 0=null 1=false 2=true 3=int(variable) 6=str-ordinal 7=array
#       8=obj(len+(key-ord,val)*) 9=objvariant(vtag,len+(key-ord,val)*)
def enc_widx(v):
    return bytes([v]) if v < 0xFE else b"\xfe" + u16(v)


def enc_payload_val(v, out):
    if v is None:
        out.append(0x00)
    elif v is False:
        out.append(0x01)
    elif v is True:
        out.append(0x02)
    elif isinstance(v, int):
        out.append(0x03)
        if 0 <= v <= 0xFD:
            out.append(v)
        elif 0 <= v <= 0xFFFF:
            out.append(0xFE)
            out.extend(u16(v))
        else:
            out.append(0xFF)
            out.extend(struct.pack("<I", v & 0xFFFFFFFF))
    elif isinstance(v, str):
        out.append(0x06)
        out.extend(enc_widx(str_id(v)))
    elif isinstance(v, list):
        out.append(0x07)
        out.extend(enc_widx(len(v)))
        for x in v:
            enc_payload_val(x, out)
    elif isinstance(v, tuple) and v and v[0] == "obj":
        _, vtag, obj = v
        if vtag is None:
            out.append(0x08)
        else:
            out.append(0x09)
            out.append(vtag)
        out.extend(enc_widx(len(obj)))
        for k, val in obj.items():
            out.extend(enc_widx(key_id(k)))
            enc_payload_val(val, out)
    else:
        raise TypeError(f"cannot encode payload {type(v)}")


PAYLOADS = []
PAYLOAD_INDEX = {}


def intern_payload(e):
    out = bytearray()
    enc_payload_val(e, out)
    b = bytes(out)
    if b not in PAYLOAD_INDEX:
        PAYLOAD_INDEX[b] = len(PAYLOADS)
        PAYLOADS.append(b)
    return PAYLOAD_INDEX[b]


# ── Lowering ────────────────────────────────────────────────────────────
# A blocker is a short reason recorded for EVERY unsupported feature in an
# ability, so the histogram can answer "add X -> +N unlock".

# `actions` / `effect_steps` are handled by the `sequential` concatenation arm
# (and guarded there), so they are NOT generic blockers.
NESTED_KEYS = (
    "costs", "options", "primary_effect",
    "alternative_effect", "followup_action", "optional_action",
    "conditional_action", "look_action", "select_action", "gained_effect",
    "resource_on_select", "opponent_action", "activation_condition",
    "result_condition", "alternative_condition",
)

SPECIAL_KEYS = (
    "per_unit", "all", "heart_colors_from_selected_card", "target_from_selection",
    "conditional", "optional", "dynamic_count", "choice", "choice_options",
    "sequential_cost", "repeat_procedure", "is_further",
)


def cond_is_representable(c):
    """True if pl_decode_cond in flat_vm.c reconstructs the exact Condition tree
    that vm.c::read_condition_fields would. Two shapes are NOT reproduced:
      * `positions_characters` (special flattened-string arm in vm.c:423)
      * RB_TAG_F64 values (vm.c formats them; pl_decode_cval uses "0")
    Refuse to lower those abilities so they stay on the AST path. """
    if isinstance(c, float):
        return False
    if isinstance(c, list):
        return all(cond_is_representable(x) for x in c)
    if isinstance(c, tuple) and c and c[0] == "obj":
        for k, v in c[2].items():
            if k == "positions_characters":
                return False
            if not cond_is_representable(v):
                return False
    return True


def lower_body(e, blockers):
    """Lower one effect node's body (WITHOUT trailing OP_RET), or None."""
    if not isinstance(e, tuple) or not e or e[0] != "obj":
        blockers.add("non-object effect")
        return None
    _, _, f = e
    act = f.get("action")
    if act is None:
        blockers.add("no action")
        return None

    for k in NESTED_KEYS:
        if k in f:
            blockers.add("nested:" + k)
    for k in SPECIAL_KEYS:
        if k in f:
            blockers.add("special:" + k)
    if blockers:
        return None

    if act == "sequential":
        steps = f.get("actions") or f.get("effect_steps")
        if not isinstance(steps, list) or not steps:
            blockers.add("sequential:no steps")
            return None
        out = bytearray()
        for s in steps:
            sub = lower_effect(s, blockers)
            if sub is None:
                return None
            out.extend(sub[:-1])  # drop inner OP_RET, concatenate
        return out

    # `actions` / `effect_steps` on a non-sequential effect would silently drop
    # child effects; block rather than mis-lower.
    for k in ("actions", "effect_steps"):
        if k in f:
            blockers.add("nested:" + k)

    # Scalar fast-path opcodes (no payload, direct numeric operands).
    if act == "draw_card" and f.get("source", "deck") == "deck" and f.get("destination", "hand") == "hand":
        n = f.get("count", 1)
        if isinstance(n, int) and 1 <= n <= 20:
            return bytearray([OP_DRAW, RB_FLAT_T_SELF, n])

    if act == "gain_resource" and f.get("resource") == "blade" and f.get("target") in (None, "self"):
        n = f.get("count", 1)
        if isinstance(n, int) and 1 <= n <= 127:
            dur = RB_FLAT_D_LIVE_END if f.get("duration") == "live_end" else RB_FLAT_D_PERMANENT
            return bytearray([OP_ADD_MOD, RB_FLAT_T_SELF, RB_FLAT_S_BLADE]) + i16(n) + bytes([dur])

    if act == "modify_score" and f.get("target") == "live_total" and f.get("operation") == "add":
        v = f.get("value", 0)
        if isinstance(v, int) and -127 <= v <= 127:
            return bytearray([OP_ADD_MOD, RB_FLAT_T_LIVE_TOTAL, RB_FLAT_S_SCORE]) + i16(v) + bytes([RB_FLAT_D_PERMANENT])

    # General filter-bearing leaf: numeric ordinal payload -> OP_EXEC_LEAF.
    if act in ("move_cards", "discard_card", "draw_card", "gain_resource",
               "modify_score", "change_state", "pay_energy", "reveal"):
        pid = intern_payload(e)
        return bytearray([OP_EXEC_LEAF]) + u16(pid)

    blockers.add("action:" + str(act))
    return None


def lower_effect(e, blockers):
    """Lower one effect node to an opcode stream ending with OP_RET, or None.

    A `condition` field gates the whole node: OP_QUERY_COND pushes 0/1 and
    OP_JMP_IF_FALSE skips to the final OP_RET (patched once the body length is
    known). Emitted FIRST so a decode overflow in flat_vm.c falls back to the
    AST path before any mutation has run. Mirrors engine.c:543's
    `rb_execute_effect_ex` condition gate for the top-level effect.
    """
    if not isinstance(e, tuple) or not e or e[0] != "obj":
        blockers.add("non-object effect")
        return None
    cond = e[2].get("condition")
    body = lower_body(e, blockers)
    if body is None:
        return None

    out = bytearray()
    jmp_target_at = None
    if cond is not None:
        if not (isinstance(cond, tuple) and cond and cond[0] == "obj"):
            blockers.add("condition:non-object")
            return None
        if not cond_is_representable(cond):
            blockers.add("condition:non-representable")
            return None
        cid = intern_payload(cond)
        out.extend(bytes([OP_QUERY_COND]) + u16(cid))
        jmp_target_at = len(out) + 1  # OP_JMP_IF_FALSE opcode at len(out)
        out.extend(bytes([OP_JMP_IF_FALSE]) + u16(0))
    out.extend(body)
    out.append(OP_RET)
    if jmp_target_at is not None:
        struct.pack_into("<H", out, jmp_target_at, len(out) - 1)
    return bytes(out)


def main():
    why = "--why" in sys.argv
    with open(CARDS_DIR / "abilities.json", encoding="utf-8") as f:
        data = json.load(f)
    abilities = data["unique_abilities"]
    comp = ca.compile_all(abilities)

    slots = []
    per_ability_blockers = []
    action_count = Counter()
    for i in range(len(abilities)):
        obj, p = dec_val(comp.bytecode, comp.offsets[i], comp.strings)
        assert p == comp.offsets[i + 1]
        fields = obj[2]
        # `cost` is a separate AST effect on ab->cost, paid by the host in
        # pca_resolve_entry BEFORE the flat VM runs the effect body; it is not
        # part of the lowered opcode stream and must not block lowering.
        eff = fields.get("effect")
        blockers = set()
        stream = lower_effect(eff, blockers) if eff is not None else None
        if stream is None:
            slots.append(SENTINEL)
        else:
            slots.append(stream)
            action_count[eff[2].get("action")] += 1
        per_ability_blockers.append(blockers)

    lowered = sum(1 for s in slots if s != SENTINEL)
    print(f"abilities: {len(slots)}   LOWERED: {lowered} ({100*lowered/len(slots):.1f}%)")
    print(f"  by action: {dict(action_count)}")
    print(f"  payloads: {len(PAYLOADS)} ({sum(len(p) for p in PAYLOADS)} B)")
    print(f"  PAYLOAD_KEYS: {len(PAYLOAD_KEYS)}, PAYLOAD_STRS: {len(PAYLOAD_STRS)}")

    single = Counter()
    any_blocker = Counter()
    for bset in per_ability_blockers:
        if len(bset) == 1:
            single[next(iter(bset))] += 1
        for b in bset:
            any_blocker[b] += 1
    print("\n--- TOP SINGLE BLOCKERS (add just this -> +N abilities) ---")
    for k, v in single.most_common(20):
        print(f"  +{v:4d}  {k}")
    if why:
        print("\n--- ALL BLOCKERS (freq across unlowered abilities) ---")
        for k, v in any_blocker.most_common(40):
            print(f"  {v:4d}  {k}")

    blob = bytearray()
    offsets = []
    for s in slots:
        offsets.append(len(blob))
        blob.extend(s)
    offsets.append(len(blob))
    payload_blob = bytearray()
    payload_offsets = []
    for pl in PAYLOADS:
        payload_offsets.append(len(payload_blob))
        payload_blob.extend(pl)
    payload_offsets.append(len(payload_blob))

    build = CARDS_DIR / "build"
    build.mkdir(parents=True, exist_ok=True)
    (build / "flat_opcodes.bin").write_bytes(blob)
    (build / "flat_payloads.bin").write_bytes(payload_blob)

    gen_dir = ROOT / "engine_c_wip" / "src" / "core" / "generated"
    gen_dir.mkdir(parents=True, exist_ok=True)
    offs = ", ".join(str(x) for x in offsets)
    poffs = ", ".join(str(x) for x in payload_offsets)
    pkeys = ", ".join('"' + k.replace("\\", "\\\\").replace('"', '\\"') + '"' for k in PAYLOAD_KEYS)
    pstrs = ", ".join('"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"' for s in PAYLOAD_STRS)
    hdr = f"""/* Auto-generated by cards/lower_flat_opcodes.py — DO NOT EDIT. */
#ifndef RB_FLAT_OPCODES_GEN_H
#define RB_FLAT_OPCODES_GEN_H
#include <stdint.h>
#define RB_FLAT_NUM_ABILITIES {len(slots)}
#define RB_FLAT_OPCODES_BYTES {len(blob)}
#define RB_FLAT_PAYLOADS_BYTES {len(payload_blob)}
#define RB_FLAT_PAYLOAD_KEY_COUNT {len(PAYLOAD_KEYS)}
#define RB_FLAT_PAYLOAD_STR_COUNT {len(PAYLOAD_STRS)}
extern const uint8_t RB_FLAT_OPCODES[RB_FLAT_OPCODES_BYTES];
extern const uint32_t RB_FLAT_OFFSETS[RB_FLAT_NUM_ABILITIES + 1];
extern const uint8_t RB_FLAT_PAYLOADS[RB_FLAT_PAYLOADS_BYTES];
extern const uint32_t RB_FLAT_PAYLOAD_OFFSETS[{len(PAYLOADS) + 1}];
extern const char *const RB_FLAT_PAYLOAD_KEYS[RB_FLAT_PAYLOAD_KEY_COUNT];
extern const char *const RB_FLAT_PAYLOAD_STRS[RB_FLAT_PAYLOAD_STR_COUNT];
#endif
"""
    src = f"""/* Auto-generated by cards/lower_flat_opcodes.py — DO NOT EDIT. */
#include "flat_opcodes_gen.h"
const uint8_t RB_FLAT_OPCODES[RB_FLAT_OPCODES_BYTES] = {{
    {", ".join(f"0x{b:02x}" for b in blob)}
}};
const uint32_t RB_FLAT_OFFSETS[RB_FLAT_NUM_ABILITIES + 1] = {{ {offs} }};
const uint8_t RB_FLAT_PAYLOADS[RB_FLAT_PAYLOADS_BYTES] = {{
    {", ".join(f"0x{b:02x}" for b in payload_blob)}
}};
const uint32_t RB_FLAT_PAYLOAD_OFFSETS[{len(PAYLOADS) + 1}] = {{ {poffs} }};
const char *const RB_FLAT_PAYLOAD_KEYS[RB_FLAT_PAYLOAD_KEY_COUNT] = {{ {pkeys} }};
const char *const RB_FLAT_PAYLOAD_STRS[RB_FLAT_PAYLOAD_STR_COUNT] = {{ {pstrs} }};
"""
    (gen_dir / "flat_opcodes_gen.h").write_text(hdr, encoding="utf-8")
    (gen_dir / "flat_opcodes_gen.c").write_text(src, encoding="utf-8")
    print(f"\nflat_opcodes.bin: {len(blob)} B   wrote {gen_dir / 'flat_opcodes_gen.c'}")


if __name__ == "__main__":
    main()
