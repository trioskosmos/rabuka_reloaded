/* flat_isa.c — Single authoritative Flat ISA executor (docs/FLAT_VM_ISA.md §8).
 *
 * One compiler (`cards/compile_flat_isa.py`), one opcode stream
 * (`RB_FLAT_ISA_OPS`), fixed-layout const ROM descriptors (`RbFlatCond1`,
 * `RbFlatHeart`, `RbFlatMove`), one executor. Zero strcmp on the control path,
 * zero AbilityEffect/Condition reconstruction, zero rb_execute_effect_ex.
 */
#include <stdint.h>
#include <stddef.h>
#include "rabuka.h"
#include "rb_flat_isa.h"
#include "flat_isa_gen.h"

/* Native primitives over GameState (defined in effects/ & condition.c). */
int  rb_flat_native_draw(GameState *g, int actor, int count);
int  rb_flat_native_blade(GameState *g, int actor, int host_cid,
                          int target_ord, int amount, int dur);
int  rb_flat_native_heart(GameState *g, int actor, int host_cid,
                          int target_ord, int count, int dur,
                          const uint8_t *heart_colors, int n_heart_colors);
void rb_flat_native_score_live(GameState *gs, int actor, int delta);
int  rb_flat_native_energy_active(GameState *g, int actor, int count);
int  rb_flat_native_cond1(const struct GameState *g, int actor, int host_cid,
                          const char *loc, int target_ord, const char *ctype,
                          const char *group, int has_count, int count,
                          const char *op, int negation, int has_cost_limit,
                          int cost_limit, const char *cost_op,
                          const char *state, int exclude_self, int all_members);
int  rb_flat_native_move(GameState *g, int actor, int host_cid,
                         const RbFlatMove *m, const char *group_str,
                         uint32_t global_aidx, uint32_t next_pc,
                         uint16_t move_id);
void rb_flat_native_move_resume(GameState *g, int actor,
                                const RbFlatMove *m,
                                const int *phys_indices, int n_phys);

static const char *const Z_NAMES[] = {
    NULL, "deck", "hand", "discard", "stage", "energy_zone", "energy_deck",
    "live_card_zone", "success_live_card_zone", "revealed_cards",
    "deck_top", "deck_bottom"
};
static const char *const CT_NAMES[] = {
    NULL, "member_card", "live_card", "energy_card"
};
static const char *const OP_NAMES[] = {
    NULL, ">=", ">", "<=", "<", "=="
};
static const char *const ST_NAMES[] = {
    NULL, "active", "wait"
};

static inline uint16_t rd_u16(const uint8_t *p, uint32_t pc) {
    return (uint16_t)((uint16_t)p[pc] | ((uint16_t)p[pc + 1] << 8));
}
static inline int16_t rd_i16(const uint8_t *p, uint32_t pc) {
    return (int16_t)rd_u16(p, pc);
}
static inline const char *group_name(uint16_t gid) {
    return (gid > 0 && gid <= RB_FLAT_ISA_GROUP_COUNT)
           ? RB_FLAT_ISA_GROUPS[gid - 1] : NULL;
}

int rb_flat_isa_lowered_count(void) {
    int n = 0;
    for (int i = 0; i < RB_FLAT_ISA_NUM_ABILITIES; i++) {
        uint32_t s = RB_FLAT_ISA_OFFSETS[i], e = RB_FLAT_ISA_OFFSETS[i + 1];
        if (e - s >= 2 && !(RB_FLAT_ISA_OPS[s] == 0xFF && RB_FLAT_ISA_OPS[s + 1] == 0xFF))
            n++;
    }
    return n;
}

static int run_from(GameState *g, int actor, uint32_t global_aidx,
                    int host_cid, uint32_t pc) {
    if (!g || global_aidx >= RB_FLAT_ISA_NUM_ABILITIES) return 0;
    uint32_t start = RB_FLAT_ISA_OFFSETS[global_aidx];
    uint32_t end   = RB_FLAT_ISA_OFFSETS[global_aidx + 1];
    if (end - start < 2) return 0;
    if (RB_FLAT_ISA_OPS[start] == 0xFF && RB_FLAT_ISA_OPS[start + 1] == 0xFF)
        return 0;  /* 0xFFFF sentinel: unlowered, host uses AST path */

    int32_t stack[8];
    int sp = 0;
    int steps = 0;
    while (pc < end) {
        if (++steps > 4096) return 0;
        uint8_t op = RB_FLAT_ISA_OPS[pc];
        switch (op) {
        case RB_ISA_RET:
            return 1;
        case RB_ISA_JMP:
            if (pc + 3 > end) return 0;
            pc += 3 + (int32_t)rd_i16(RB_FLAT_ISA_OPS, pc + 1);
            break;
        case RB_ISA_JMP_IF_FALSE:
            if (pc + 3 > end || sp <= 0) return 0;
            if (stack[--sp] == 0) pc += 3 + (int32_t)rd_i16(RB_FLAT_ISA_OPS, pc + 1);
            else pc += 3;
            break;
        case RB_ISA_JMP_IF_TRUE:
            if (pc + 3 > end || sp <= 0) return 0;
            if (stack[--sp] != 0) pc += 3 + (int32_t)rd_i16(RB_FLAT_ISA_OPS, pc + 1);
            else pc += 3;
            break;
        case RB_ISA_COND_LEAF:
            if (pc + 4 > end || sp >= 8) return 0;
            if (RB_FLAT_ISA_OPS[pc + 1] != 1) return 0;
            {
                uint16_t id = rd_u16(RB_FLAT_ISA_OPS, pc + 2);
                if (id >= RB_FLAT_ISA_COND1_COUNT) return 0;
                const RbFlatCond1 *c = &RB_FLAT_ISA_COND1[id];
                const char *loc     = c->zone < 12 ? Z_NAMES[c->zone] : NULL;
                const char *ctype   = c->card_type < 4 ? CT_NAMES[c->card_type] : NULL;
                const char *cop     = c->op < 6 ? OP_NAMES[c->op] : NULL;
                const char *cost_op = c->cost_op < 6 ? OP_NAMES[c->cost_op] : NULL;
                const char *state   = c->state < 3 ? ST_NAMES[c->state] : NULL;
                stack[sp++] = rb_flat_native_cond1(
                    g, actor, host_cid, loc, c->target, ctype,
                    group_name(c->group_id),
                    (c->flags & RB_ISA_C1_HAS_COUNT)   ? 1 : 0, c->count, cop,
                    (c->flags & RB_ISA_C1_NEGATION)    ? 1 : 0,
                    (c->flags & RB_ISA_C1_HAS_COST)    ? 1 : 0, c->cost_limit,
                    cost_op, state,
                    (c->flags & RB_ISA_C1_EXCL_SELF)   ? 1 : 0,
                    (c->flags & RB_ISA_C1_ALL_MEMBERS) ? 1 : 0) ? 1 : 0;
            }
            pc += 4;
            break;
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
            stack[sp++] = rd_i16(RB_FLAT_ISA_OPS, pc + 1);
            pc += 3;
            break;
        case RB_ISA_DRAW:
            if (pc + 3 > end || RB_FLAT_ISA_OPS[pc + 1] != RB_ISA_SELF) return 0;
            rb_flat_native_draw(g, actor, RB_FLAT_ISA_OPS[pc + 2]);
            pc += 3;
            break;
        case RB_ISA_ADD_HEART:
            if (pc + 7 > end) return 0;
            {
                int target = RB_FLAT_ISA_OPS[pc + 1];
                uint16_t hid = rd_u16(RB_FLAT_ISA_OPS, pc + 5);
                if (hid >= RB_FLAT_ISA_HEART_COUNT) return 0;
                const RbFlatHeart *h = &RB_FLAT_ISA_HEARTS[hid];
                rb_flat_native_heart(g, actor, host_cid, target,
                                     rd_i16(RB_FLAT_ISA_OPS, pc + 2),
                                     RB_FLAT_ISA_OPS[pc + 4],
                                     h->colors, h->n_colors);
            }
            pc += 7;
            break;
        case RB_ISA_ADD_MOD:
            if (pc + 6 > end) return 0;
            {
                int target = RB_FLAT_ISA_OPS[pc + 1], stat = RB_FLAT_ISA_OPS[pc + 2];
                int amount = rd_i16(RB_FLAT_ISA_OPS, pc + 3), dur = RB_FLAT_ISA_OPS[pc + 5];
                if (stat == RB_ISA_S_BLADE &&
                    (target == RB_ISA_T_SELF || target == RB_ISA_T_ALL ||
                     (target >= RB_ISA_T_POS_LEFT && target <= RB_ISA_T_POS_RIGHT)))
                    rb_flat_native_blade(g, actor, host_cid, target, amount, dur);
                else if (target == RB_ISA_T_LIVE_TOTAL && stat == RB_ISA_S_SCORE)
                    rb_flat_native_score_live(g, actor, amount);
                else
                    return 0;
            }
            pc += 6;
            break;
        case RB_ISA_ENERGY_ACTIVE:
            if (pc + 3 > end || RB_FLAT_ISA_OPS[pc + 1] != RB_ISA_SELF) return 0;
            rb_flat_native_energy_active(g, actor, RB_FLAT_ISA_OPS[pc + 2]);
            pc += 3;
            break;
        case RB_ISA_MOVE:
            if (pc + 3 > end) return 0;
            {
                uint16_t mid = rd_u16(RB_FLAT_ISA_OPS, pc + 1);
                if (mid >= RB_FLAT_ISA_MOVE_COUNT) return 0;
                const RbFlatMove *m = &RB_FLAT_ISA_MOVES[mid];
                if (!rb_flat_native_move(g, actor, host_cid, m,
                                         group_name(m->group_id),
                                         global_aidx, pc + 3, mid))
                    return 0;
                pc += 3;
                if (g->queue.has_pending)
                    return 1;  /* yielded on numeric SelectCard prompt */
            }
            break;
        default:
            return 0;
        }
    }
    return 1;
}

int rb_flat_isa_run(GameState *g, int actor, uint32_t global_aidx, int host_cid) {
    if (!g || global_aidx >= RB_FLAT_ISA_NUM_ABILITIES) return 0;
    return run_from(g, actor, global_aidx, host_cid, RB_FLAT_ISA_OFFSETS[global_aidx]);
}

int rb_flat_isa_resume_select(GameState *g, int entry_actor, int host_cid,
                              const int *phys_indices, int n_phys) {
    if (!g) return 0;
    uint32_t aidx    = (uint32_t)rb_resolver_draw_count(g);
    uint32_t next_pc = (uint32_t)rb_resolver_draw_target(g);
    uint16_t mid     = (uint16_t)rb_resolver_draw_self_id(g);
    rb_resolver_set_draw_count(g, 0);
    rb_resolver_set_draw_target(g, 0);
    rb_resolver_set_draw_self_id(g, -1);
    if (mid < RB_FLAT_ISA_MOVE_COUNT && phys_indices && n_phys > 0)
        rb_flat_native_move_resume(g, entry_actor, &RB_FLAT_ISA_MOVES[mid],
                                   phys_indices, n_phys);
    return run_from(g, entry_actor, aidx, host_cid, next_pc);
}
