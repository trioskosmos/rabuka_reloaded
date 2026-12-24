#!/usr/bin/env python3
"""Single authoritative Flat ISA compiler (docs/FLAT_VM_ISA.md §8).

One compiler, one opcode stream, one executor — fixed-layout numeric ROM
structs (RbFlatCond1, RbFlatHeart, RbFlatMove), zero strcmp on the control
path, zero AbilityEffect/Condition reconstruction, zero rb_execute_effect_ex.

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
OP_COND_LEAF = 0x04    # variant:u8, desc_id:u16        push native cond eval
OP_COND_AND = 0x05     # —                              pop b,a; push a&&b
OP_COND_OR = 0x06      # —                              pop b,a; push a||b
OP_COND_NOT = 0x07     # —                              pop a; push !a
OP_PUSH_I16 = 0x08     # v:i16                          push constant
OP_DRAW = 0x10         # who:u8, count:u8               native deck->hand draw
OP_ADD_MOD = 0x11      # target:u8, stat:u8, amount:i16, dur:u8
OP_ADD_HEART = 0x14    # target:u8, count:i16, dur:u8, heart_id:u16
OP_MOVE = 0x15         # move_id:u16                    native move_cards (+ yield)
OP_ENERGY_ACTIVE = 0x16 # who:u8, count:u8              native change_state(energy active)
SENTINEL = b"\xff\xff"

# ── Numeric enum tables (must match rb_flat_isa.h & rabuka.h) ───────────
ZONE_ENUM = {
    None: 0, "deck": 1, "hand": 2, "discard": 3, "stage": 4,
    "energy_zone": 5, "energy_deck": 6, "live_card_zone": 7,
    "success_live_card_zone": 8, "revealed_cards": 9,
    "deck_top": 10, "deck_bottom": 11,
}
CTYPE_ENUM = {
    None: 0, "card": 0, "member_card": 1, "live_card": 2, "energy_card": 3,
}
TARGET_ENUM = {
    None: 0, "self": 0, "opponent": 1, "both": 2, "either": 3,
}
OP_ENUM = {
    None: 0, ">=": 1, ">": 2, "<=": 3, "<": 4, "==": 5, "=": 5,
}
STATE_ENUM = {
    None: 0, "active": 1, "wait": 2,
}
HEART_ENUM = {
    "heart00": 0, "h00": 0, "heart07": 0,
    "heart01": 1, "h01": 1,
    "heart02": 2, "h02": 2,
    "heart03": 3, "h03": 3,
    "heart04": 4, "h04": 4,
    "heart05": 5, "h05": 5,
    "heart06": 6, "h06": 6,
    "b_all": 7, "draw": 8, "score": 9, "all": 10, "orange": 11, "heart08": 11,
}

# ── Deduplicated const ROM descriptor tables ────────────────────────────
GROUPS = []      # 1-based group_id; 0 = none
GROUP_ORD = {}
COND1_RECS = []
COND1_ORD = {}
HEART_RECS = []
HEART_ORD = {}
MOVE_RECS = []
MOVE_ORD = {}


def group_id(name):
    if not name:
        return 0
    if name not in GROUP_ORD:
        GROUP_ORD[name] = len(GROUPS) + 1
        GROUPS.append(name)
    return GROUP_ORD[name]


def intern_cond1(f, default_loc=None):
    flags = 0
    if "count" in f and f["count"] is not None:
        flags |= 0x01
    if f.get("negation") is True:
        flags |= 0x02
    if f.get("cost_limit") is not None:
        flags |= 0x04
    if f.get("exclude_self") is True:
        flags |= 0x08
    if f.get("all_members") is True:
        flags |= 0x10
    gn = f.get("group_names")
    gid = group_id(gn[0]) if gn else 0
    loc = f.get("location") or default_loc
    rec = (
        ZONE_ENUM[loc],
        TARGET_ENUM[f.get("target")],
        CTYPE_ENUM[f.get("card_type")],
        OP_ENUM[f.get("operator")],
        OP_ENUM[f.get("cost_limit_operator")],
        STATE_ENUM[f.get("state")],
        flags,
        f.get("count", 1) if f.get("count") is not None else 1,
        f.get("cost_limit", 0) if f.get("cost_limit") is not None else 0,
        gid,
    )
    if rec not in COND1_ORD:
        COND1_ORD[rec] = len(COND1_RECS)
        COND1_RECS.append(rec)
    return COND1_ORD[rec]


def intern_heart(colors):
    cids = tuple(HEART_ENUM[c] for c in colors)
    if cids not in HEART_ORD:
        HEART_ORD[cids] = len(HEART_RECS)
        HEART_RECS.append(cids)
    return HEART_ORD[cids]


def intern_move(src, dst, target, ctype, count, state_change, cost_op,
                has_cost, cost_limit, can_skip, grp):
    flags = (0x01 if has_cost else 0) | (0x02 if can_skip else 0)
    rec = (
        ZONE_ENUM[src],
        ZONE_ENUM[dst],
        TARGET_ENUM[target],
        CTYPE_ENUM[ctype],
        count,
        STATE_ENUM[state_change],
        OP_ENUM[cost_op],
        flags,
        cost_limit if has_cost else 0,
        group_id(grp),
    )
    if rec not in MOVE_ORD:
        MOVE_ORD[rec] = len(MOVE_RECS)
        MOVE_RECS.append(rec)
    return MOVE_ORD[rec]


def u16(v):
    assert 0 <= v <= 0xFFFF
    return struct.pack("<H", v)


def i16(v):
    assert -32768 <= v <= 32767
    return struct.pack("<h", v)


# ── Condition compilation ───────────────────────────────────────────────
NATIVE_COND_VARIANTS = {1, 4}

COND1_ALLOWED = {"location", "target", "card_type", "group_names", "count",
                 "operator", "negation", "cost_limit", "cost_limit_operator",
                 "state", "exclude_self", "text"}
COND4_ALLOWED = COND1_ALLOWED | {"all_members"}
COND1_LOCS = {"stage", "hand", "discard", "deck", "energy_zone",
              "live_card_zone", "success_live_card_zone", "revealed_cards"}


def cond1_ok(f, is_v4=False):
    allowed = COND4_ALLOWED if is_v4 else COND1_ALLOWED
    if not set(f.keys()) <= allowed:
        return False
    loc = f.get("location")
    if is_v4 and loc is None:
        loc = "stage"
    if loc not in COND1_LOCS:
        return False
    if f.get("card_type") not in CTYPE_ENUM or f.get("target") not in TARGET_ENUM:
        return False
    if f.get("operator") not in OP_ENUM or f.get("cost_limit_operator") not in OP_ENUM:
        return False
    if f.get("state") not in STATE_ENUM:
        return False
    cnt = f.get("count", 1)
    if cnt is not None and (not isinstance(cnt, int) or isinstance(cnt, bool) or not (0 <= cnt <= 32767)):
        return False
    cl = f.get("cost_limit")
    if cl is not None and (not isinstance(cl, int) or isinstance(cl, bool) or not (-32768 <= cl <= 32767)):
        return False
    gn = f.get("group_names")
    if gn is not None and (not isinstance(gn, list) or len(gn) != 1 or not isinstance(gn[0], str)):
        return False
    if is_v4 and gn is None:
        return False
    neg = f.get("negation")
    if neg is not None and not isinstance(neg, bool):
        return False
    es = f.get("exclude_self")
    if es is not None and not isinstance(es, bool):
        return False
    am = f.get("all_members")
    if am is not None and not isinstance(am, bool):
        return False
    if am is True and (cl is not None or f.get("state") is not None or es is True or f.get("target") in ("both", "either")):
        return False
    return True


def lower_cond(c, asm, blockers):
    if not (isinstance(c, tuple) and c and c[0] == "obj"):
        blockers.add("cond:non-object")
        return False
    variant, f = c[1], c[2]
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
    if variant == 1 and not cond1_ok(f, is_v4=False):
        blockers.add("cond:variant:1:unsupported")
        return False
    if variant == 4 and not cond1_ok(f, is_v4=True):
        blockers.add("cond:variant:4:unsupported")
        return False
    if "positions_characters" in f:
        blockers.add("cond:positions_characters")
        return False
    desc_id = intern_cond1(f, default_loc="stage" if variant == 4 else None)
    asm.emit(bytes([OP_COND_LEAF, 1]) + u16(desc_id))
    return True


# ── 2-pass assembler: symbolic labels -> relative i16 jumps ─────────────
class Assembler:
    def __init__(self):
        self.buf = bytearray()
        self.fixups = []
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


# ── Effect compilation ──────────────────────────────────────────────────
STRUCTURAL_KEYS = (
    "costs", "options", "primary_effect", "alternative_effect",
    "followup_action", "optional_action", "conditional_action",
    "look_action", "select_action", "gained_effect", "resource_on_select",
    "opponent_action", "activation_condition", "result_condition",
    "alternative_condition",
)
SPECIAL_KEYS = (
    "per_unit", "heart_colors_from_selected_card", "target_from_selection",
    "optional", "dynamic_count", "choice", "choice_options",
    "sequential_cost", "repeat_procedure", "is_further",
)

POS_TARGET_ORD = {"left_side": 5, "center": 6, "right_side": 7}


def try_lower_move(f, elif_keys, asm):
    """Lower supported native move_cards slices to OP_MOVE(move_id)."""
    src = f.get("source")
    dst = f.get("destination")
    cnt = f.get("count", 1)
    if not isinstance(cnt, int) or isinstance(cnt, bool) or not (1 <= cnt <= 20):
        return False

    # Slice 1: energy_deck -> energy_zone (prompt-free energy ramp)
    if (src == "energy_deck" and dst == "energy_zone"
            and f.get("card_type") in (None, "energy_card", "card")
            and f.get("target") in (None, "self", "both")
            and f.get("state_change") in (None, "wait", "active")
            and elif_keys <= {"action", "condition", "source", "destination",
                              "card_type", "target", "count", "state_change",
                              "multiple_targets"}):
        mid = intern_move(src, dst, f.get("target"), f.get("card_type"),
                          cnt, f.get("state_change"), None, False, 0, False, None)
        asm.emit(bytes([OP_MOVE]) + u16(mid))
        return True

    # Slice 2: discard -> hand / deck_top / deck_bottom (self, numeric OP_SELECT yield)
    if (src == "discard" and dst in ("hand", "deck_top", "deck_bottom")
            and f.get("card_type") in (None, "card", "member_card", "live_card")
            and f.get("target") in (None, "self")
            and f.get("state_change") is None
            and f.get("cost_limit_operator") in OP_ENUM
            and elif_keys <= {"action", "condition", "source", "destination",
                              "card_type", "target", "count", "group_names",
                              "cost_limit", "cost_limit_operator", "max"}):
        gn = f.get("group_names")
        if gn is not None and (not isinstance(gn, list) or len(gn) != 1 or not isinstance(gn[0], str)):
            return False
        cl = f.get("cost_limit")
        if cl is not None and (not isinstance(cl, int) or isinstance(cl, bool) or not (-32768 <= cl <= 32767)):
            return False
        mx = f.get("max")
        if mx is not None and not isinstance(mx, bool):
            return False
        mid = intern_move(src, dst, f.get("target"), f.get("card_type"),
                          cnt, None, f.get("cost_limit_operator"),
                          cl is not None, cl if cl is not None else 0,
                          bool(mx), gn[0] if gn else None)
        asm.emit(bytes([OP_MOVE]) + u16(mid))
        return True

    return False


def lower_effect(e, asm, blockers):
    if not (isinstance(e, tuple) and e and e[0] == "obj"):
        blockers.add("eff:non-object")
        return False
    f = e[2]
    act = f.get("action")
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

    DISPLAY_OR_HOST = {"text", "quoted_text", "parenthetical",
                       "activation_position"}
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
          and elif_keys <= {"action", "condition", "count", "destination", "source", "target", "position"}):
        asm.emit(bytes([OP_DRAW, 0, f.get("count", 1)]))
    elif (act == "gain_resource" and f.get("resource") == "blade"
          and f.get("target") in (None, "self")
          and f.get("duration", "permanent") in ("permanent", "live_end")
          and isinstance(f.get("count", 1), int) and 1 <= f.get("count", 1) <= 127
          and f.get("position") in (None, "left_side", "center", "right_side")
          and f.get("all") in (None, False, True)
          and not (f.get("all") is True and f.get("position") is not None)
          and elif_keys <= {"action", "condition", "count", "duration", "resource",
                            "target", "position", "all"}):
        dur = 1 if f.get("duration") == "live_end" else 0
        tord = 4 if f.get("all") is True else POS_TARGET_ORD.get(f.get("position"), 0)
        asm.emit(bytes([OP_ADD_MOD, tord, 0]) + i16(f.get("count", 1)) + bytes([dur]))
    elif (act == "gain_resource" and f.get("resource") == "heart"
          and f.get("target") in (None, "self")
          and f.get("duration", "permanent") in ("permanent", "live_end")
          and isinstance(f.get("count", 1), int) and 1 <= f.get("count", 1) <= 127
          and isinstance(f.get("heart_colors"), list)
          and 1 <= len(f["heart_colors"]) <= 8
          and all(isinstance(x, str) and x in HEART_ENUM for x in f["heart_colors"])
          and f.get("position") in (None, "left_side", "center", "right_side")
          and f.get("all") in (None, False, True)
          and not (f.get("all") is True and f.get("position") is not None)
          and elif_keys <= {"action", "condition", "count", "duration",
                            "resource", "target", "heart_colors", "position", "all"}):
        dur = 1 if f.get("duration") == "live_end" else 0
        tord = 4 if f.get("all") is True else POS_TARGET_ORD.get(f.get("position"), 0)
        hid = intern_heart(f["heart_colors"])
        asm.emit(bytes([OP_ADD_HEART, tord]) + i16(f.get("count", 1))
                 + bytes([dur]) + u16(hid))
    elif (act == "modify_score" and f.get("target") == "live_total"
          and f.get("operation", "add") == "add"
          and isinstance(f.get("value", 0), int) and -127 <= f.get("value", 0) <= 127
          and elif_keys <= {"action", "condition", "operation", "target", "value", "position"}):
        asm.emit(bytes([OP_ADD_MOD, 3, 1]) + i16(f.get("value", 0)) + bytes([0]))
    elif (act == "change_state" and f.get("card_type") == "energy_card"
          and f.get("state_change") == "active"
          and f.get("target") in (None, "self")
          and isinstance(f.get("count", 1), int) and 1 <= f.get("count", 1) <= 20
          and elif_keys <= {"action", "condition", "card_type", "state_change",
                            "target", "count", "position"}):
        asm.emit(bytes([OP_ENERGY_ACTIVE, 0, f.get("count", 1)]))
    elif act == "move_cards" and try_lower_move(f, elif_keys, asm):
        pass
    else:
        if "all" in f:
            blockers.add("special:all")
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
    print(f"  opcode ROM: {len(blob)} B   "
          f"groups={len(GROUPS)} cond1={len(COND1_RECS)} hearts={len(HEART_RECS)} moves={len(MOVE_RECS)}")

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

    # Self-verification: deterministic layout, every jump lands on an opcode boundary.
    LEN = {
        OP_RET: 1, OP_JMP: 3, OP_JMP_IF_FALSE: 3, OP_JMP_IF_TRUE: 3,
        OP_COND_LEAF: 4, OP_COND_AND: 1, OP_COND_OR: 1, OP_COND_NOT: 1,
        OP_PUSH_I16: 3, OP_DRAW: 3, OP_ADD_MOD: 6, OP_ADD_HEART: 7, OP_MOVE: 3,
        OP_ENERGY_ACTIVE: 3,
    }
    for i in range(len(objs)):
        s, e = offsets[i], offsets[i + 1]
        stream = blob[s:e]
        if stream[:2] == SENTINEL:
            assert e - s == 2
            continue
        pc = 0
        ends = set()
        jumps = []
        while pc < len(stream):
            ends.add(pc)
            op = stream[pc]
            assert op in LEN, f"ability {i}: unknown opcode {op:#x} at {pc}"
            if op in (OP_JMP, OP_JMP_IF_FALSE, OP_JMP_IF_TRUE):
                jumps.append((pc, struct.unpack_from("<h", stream, pc + 1)[0]))
            elif op == OP_COND_LEAF:
                assert struct.unpack_from("<H", stream, pc + 2)[0] < len(COND1_RECS)
            elif op == OP_ADD_HEART:
                assert struct.unpack_from("<H", stream, pc + 5)[0] < len(HEART_RECS)
            elif op == OP_MOVE:
                assert struct.unpack_from("<H", stream, pc + 1)[0] < len(MOVE_RECS)
            pc += LEN[op]
            if op == OP_RET:
                break
        assert pc == len(stream), f"ability {i}: stream length {len(stream)} != {pc}"
        for jpc, rel in jumps:
            assert jpc + 3 + rel in ends or jpc + 3 + rel == len(stream) - 1, \
                f"ability {i}: jump at {jpc} rel {rel} -> {jpc+3+rel}"

    build = CARDS_DIR / "build"
    build.mkdir(parents=True, exist_ok=True)
    (build / "flat_isa.bin").write_bytes(blob)

    gen_dir = ROOT / "engine_c_wip" / "src" / "core" / "generated"
    gen_dir.mkdir(parents=True, exist_ok=True)

    offs = ", ".join(str(x) for x in offsets)
    grp_init = ", ".join('"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"' for s in GROUPS) or '""'
    c1_init = ",\n    ".join(
        f"{{{r[0]},{r[1]},{r[2]},{r[3]},{r[4]},{r[5]},{r[6]},0,{r[7]},{r[8]},{r[9]}}}"
        for r in COND1_RECS
    ) or "{0}"
    ht_init = ",\n    ".join(
        f"{{{len(c)}, {{{','.join(str(x) for x in c)}}}}}"
        for c in HEART_RECS
    ) or "{0, {0}}"
    mv_init = ",\n    ".join(
        f"{{{r[0]},{r[1]},{r[2]},{r[3]},{r[4]},{r[5]},{r[6]},{r[7]},{r[8]},{r[9]}}}"
        for r in MOVE_RECS
    ) or "{0}"

    hdr = f"""/* Auto-generated by cards/compile_flat_isa.py — DO NOT EDIT. */
#ifndef RB_FLAT_ISA_GEN_H
#define RB_FLAT_ISA_GEN_H
#include <stdint.h>
#include "rb_flat_isa.h"
#define RB_FLAT_ISA_NUM_ABILITIES {len(objs)}
#define RB_FLAT_ISA_BYTES {len(blob)}
#define RB_FLAT_ISA_GROUP_COUNT {len(GROUPS)}
#define RB_FLAT_ISA_COND1_COUNT {len(COND1_RECS)}
#define RB_FLAT_ISA_HEART_COUNT {len(HEART_RECS)}
#define RB_FLAT_ISA_MOVE_COUNT {len(MOVE_RECS)}
extern const uint8_t RB_FLAT_ISA_OPS[RB_FLAT_ISA_BYTES];
extern const uint32_t RB_FLAT_ISA_OFFSETS[RB_FLAT_ISA_NUM_ABILITIES + 1];
extern const char *const RB_FLAT_ISA_GROUPS[{max(1, len(GROUPS))}];
extern const RbFlatCond1 RB_FLAT_ISA_COND1[{max(1, len(COND1_RECS))}];
extern const RbFlatHeart RB_FLAT_ISA_HEARTS[{max(1, len(HEART_RECS))}];
extern const RbFlatMove RB_FLAT_ISA_MOVES[{max(1, len(MOVE_RECS))}];
#endif
"""
    src = f"""/* Auto-generated by cards/compile_flat_isa.py — DO NOT EDIT. */
#include "flat_isa_gen.h"
const uint8_t RB_FLAT_ISA_OPS[RB_FLAT_ISA_BYTES] = {{
    {", ".join(f"0x{b:02x}" for b in blob)}
}};
const uint32_t RB_FLAT_ISA_OFFSETS[RB_FLAT_ISA_NUM_ABILITIES + 1] = {{ {offs} }};
const char *const RB_FLAT_ISA_GROUPS[{max(1, len(GROUPS))}] = {{ {grp_init} }};
const RbFlatCond1 RB_FLAT_ISA_COND1[{max(1, len(COND1_RECS))}] = {{
    {c1_init}
}};
const RbFlatHeart RB_FLAT_ISA_HEARTS[{max(1, len(HEART_RECS))}] = {{
    {ht_init}
}};
const RbFlatMove RB_FLAT_ISA_MOVES[{max(1, len(MOVE_RECS))}] = {{
    {mv_init}
}};
"""
    (gen_dir / "flat_isa_gen.h").write_text(hdr, encoding="utf-8")
    (gen_dir / "flat_isa_gen.c").write_text(src, encoding="utf-8")
    print(f"\nwrote {gen_dir / 'flat_isa_gen.c'} + cards/build/flat_isa.bin")


if __name__ == "__main__":
    main()
