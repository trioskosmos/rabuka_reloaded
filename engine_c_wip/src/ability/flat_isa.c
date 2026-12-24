/* flat_isa.c — Single authoritative Flat ISA executor (docs/FLAT_VM_ISA.md §8).
 *
 * One compiler (`cards/compile_flat_isa.py`), one opcode stream
 * (`RB_FLAT_ISA_OPS`), one executor. This file NEVER constructs an
 * `AbilityEffect` or `Condition`, NEVER calls `rb_execute_effect_ex` or
 * `rb_eval_condition_for_host`: every opcode dispatches straight to a native
 * `GameState` primitive shared with the AST path. Abilities not yet lowered
 * hold the 0xFFFF sentinel and return 0 so the host falls back to the AST.
 *
 * `global_aidx` is the GLOBAL `unique_abilities` index, resolved from the
 * card-local `(cid, aidx)` slot once at the boundary via
 * `rb_card_get_ability_idx` — never a card-local slot directly.
 *
 * Jumps are RELATIVE i16 offsets resolved at compile time by a 2-pass
 * assembler: `pc += 3 + rel` (3 = opcode + i16 operand).
 */
#include <stdint.h>
#include <string.h>
#include "rabuka.h"
#include "rb_flat_isa.h"
#include "flat_isa_gen.h"

/* Native primitives over GameState (defined in effects/ sources, no AST). */
int rb_flat_native_draw(GameState *g, int actor, int count);
int rb_flat_native_blade(GameState *g, int actor, int host_cid, int amount, int dur);
void rb_flat_native_score_live(GameState *gs, int actor, int delta);

static uint16_t rd_u16(const uint8_t *p, uint32_t pc) {
    return (uint16_t)((uint16_t)p[pc] | ((uint16_t)p[pc + 1] << 8));
}
static int16_t rd_i16(const uint8_t *p, uint32_t pc) {
    return (int16_t)rd_u16(p, pc);
}

static const uint8_t *g_ops = RB_FLAT_ISA_OPS;
static const uint32_t *g_offs = RB_FLAT_ISA_OFFSETS;

int rb_flat_isa_lowered_count(void) {
    int n = 0;
    for (int i = 0; i < RB_FLAT_ISA_NUM_ABILITIES; i++) {
        uint32_t s = g_offs[i], e = g_offs[i + 1];
        if (e - s < 2) continue;
        if (g_ops[s] == 0xFF && g_ops[s + 1] == 0xFF) continue;
        n++;
    }
    return n;
}

/* Const-ROM filter record walk (compiler's canonical encoding in
 * `intern_filter`): u16 field count, then per field
 *   key_ord:u8, tag:u8 (0=int/str_ord, 1=str_id, 2=bool, 3=array), payload.
 * `intern_filter` folds every string into its FLAT_ISA_STRS ordinal before
 * storing, so tag is 0 (u16 value) for those fields in practice. */
static int filter_next(uint32_t *pos, uint32_t end,
                       uint16_t *key_ord, uint8_t *tag, uint16_t *val) {
    if (*pos + 4 > end) return 0;
    *key_ord = RB_FLAT_ISA_FILTERS[(*pos)++];
    *tag = RB_FLAT_ISA_FILTERS[(*pos)++];
    if (*tag == 0 || *tag == 1) {
        *val = rd_u16(RB_FLAT_ISA_FILTERS, *pos);
        *pos += 2;
    } else if (*tag == 2) {
        *val = RB_FLAT_ISA_FILTERS[(*pos)++];
    } else if (*tag == 3) {
        if (*pos + 2 > end) return 0;
        int m = rd_u16(RB_FLAT_ISA_FILTERS, *pos);
        *pos += 2;
        for (int j = 0; j < m; j++) {
            if (*pos >= end) return 0;
            uint8_t t = RB_FLAT_ISA_FILTERS[(*pos)++];
            if (t == 0 || t == 1) *pos += 2;
            else if (t == 2) *pos += 1;
            else return 0;
            if (*pos > end) return 0;
        }
        *val = (uint16_t)m;
    } else {
        return 0;
    }
    return 1;
}

static int str_ordinal(const char *s) {
    for (int i = 0; i < RB_FLAT_ISA_STR_COUNT; i++)
        if (!strcmp(RB_FLAT_ISA_STRS[i], s)) return i;
    return -1;
}

/* The native draw primitive only implements deck -> hand, self, fixed count,
 * no card_type/group/etc. Verify the filter_id carries ONLY those keys so an
 * unexpected field can never be silently dropped. */
static int plain_deck_hand_filter(uint16_t fid) {
    int deck_id = str_ordinal("deck");
    int hand_id = str_ordinal("hand");
    if (fid >= RB_FLAT_ISA_FILTER_COUNT || deck_id < 0 || hand_id < 0) return 0;
    uint32_t pos = RB_FLAT_ISA_FILTER_OFFSETS[fid];
    uint32_t end = RB_FLAT_ISA_FILTER_OFFSETS[fid + 1];
    if (pos + 2 > end) return 0;
    int n = rd_u16(RB_FLAT_ISA_FILTERS, pos);
    pos += 2;
    for (int i = 0; i < n; i++) {
        uint16_t key_ord, val;
        uint8_t tag;
        if (!filter_next(&pos, end, &key_ord, &tag, &val)) return 0;
        if (key_ord >= RB_FLAT_ISA_STR_COUNT) return 0;
        const char *key = RB_FLAT_ISA_STRS[key_ord];
        if (!strcmp(key, "source")) {
            if (tag != 0 || (int)val != deck_id) return 0;
        } else if (!strcmp(key, "destination")) {
            if (tag != 0 || (int)val != hand_id) return 0;
        } else if (!strcmp(key, "count")) {
            if (tag != 0) return 0;
        } else {
            return 0;
        }
    }
    return pos == end;
}

int rb_flat_isa_run(GameState *g, int actor, uint32_t global_aidx, int host_cid) {
    if (!g || global_aidx >= RB_FLAT_ISA_NUM_ABILITIES) return 0;
    uint32_t start = g_offs[global_aidx];
    uint32_t end = g_offs[global_aidx + 1];
    if (end - start < 2) return 0;
    if (g_ops[start] == 0xFF && g_ops[start + 1] == 0xFF)
        return 0;  /* 0xFFFF sentinel: unlowered, host uses AST path */

    int32_t stack[8];
    int sp = 0;
    uint32_t pc = start;
    int steps = 0;
    while (pc < end) {
        if (++steps > 4096) return 0;  /* guard against malformed streams */
        uint8_t op = g_ops[pc];
        switch (op) {
        case RB_ISA_RET:
            return 1;
        case RB_ISA_JMP:
            if (pc + 3 > end) return 0;
            pc += 3 + (int32_t)rd_i16(g_ops, pc + 1);
            break;
        case RB_ISA_JMP_IF_FALSE:
            if (pc + 3 > end || sp <= 0) return 0;
            if (stack[--sp] == 0) pc += 3 + (int32_t)rd_i16(g_ops, pc + 1);
            else pc += 3;
            break;
        case RB_ISA_JMP_IF_TRUE:
            if (pc + 3 > end || sp <= 0) return 0;
            if (stack[--sp] != 0) pc += 3 + (int32_t)rd_i16(g_ops, pc + 1);
            else pc += 3;
            break;
        case RB_ISA_COND_LEAF:
            return 0;  /* no native condition variants lowered yet */
        case RB_ISA_COND_AND:
            if (sp < 2) return 0;
            stack[sp - 2] = stack[sp - 2] && stack[sp - 1];
            sp--;
            pc++;
            break;
        case RB_ISA_COND_OR:
            if (sp < 2) return 0;
            stack[sp - 2] = stack[sp - 2] || stack[sp - 1];
            sp--;
            pc++;
            break;
        case RB_ISA_COND_NOT:
            if (sp < 1) return 0;
            stack[sp - 1] = !stack[sp - 1];
            pc++;
            break;
        case RB_ISA_PUSH_I16:
            if (pc + 3 > end || sp >= 8) return 0;
            stack[sp++] = rd_i16(g_ops, pc + 1);
            pc += 3;
            break;
        case RB_ISA_DRAW:
            if (pc + 5 > end) return 0;
            if (g_ops[pc + 1] != RB_ISA_SELF) return 0;
            if (!plain_deck_hand_filter(rd_u16(g_ops, pc + 3))) return 0;
            rb_flat_native_draw(g, actor, g_ops[pc + 2]);
            pc += 5;
            break;
        case RB_ISA_ADD_MOD:
            if (pc + 6 > end) return 0;
            {
                int target = g_ops[pc + 1], stat = g_ops[pc + 2];
                int amount = rd_i16(g_ops, pc + 3), dur = g_ops[pc + 5];
                if (target == RB_ISA_T_SELF && stat == RB_ISA_S_BLADE)
                    rb_flat_native_blade(g, actor, host_cid, amount, dur);
                else if (target == RB_ISA_T_LIVE_TOTAL && stat == RB_ISA_S_SCORE)
                    rb_flat_native_score_live(g, actor, amount);
                else
                    return 0;
            }
            pc += 6;
            break;
        default:
            return 0;  /* unsupported opcode: refuse, never silently skip */
        }
    }
    return 1;
}
