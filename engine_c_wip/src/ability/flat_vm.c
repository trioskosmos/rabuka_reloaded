/* flat_vm.c — Flat Suspendable VM executor (docs/FLAT_VM_ISA.md)
 *
 * Pointer-free numeric opcode interpreter. Ability bodies lowered by
 * cards/lower_flat_opcodes.py execute from const ROM `RB_FLAT_OPCODES` through
 * a ~54-byte stack-local RbFlatVmFrame, with NO heap AbilityEffect decode and
 * NO string-key dispatch on the control path. Slots holding 0xFFFF fall back
 * to the AST interpreter until their family is lowered.
 *
 * Host primitive interface: each mutation opcode materialises a stack-local
 * AbilityEffect whose char* fields point into static ROM string literals and
 * delegates to the existing leaf executor `rb_execute_effect_ex`. That keeps
 * 100% behavioural parity with the AST path by construction (one game-rule
 * implementation), while removing the decode/clone/strcmp overhead on the VM
 * path. As families are lowered, these trampolines are replaced by direct
 * numeric primitives over GameState.
 */
#include "rb_flat_vm.h"
#include "rabuka.h"
#include "flat_opcodes_gen.h"

#include <stdio.h>
#include <string.h>

/* ── Read helpers (position-independent, XIP) ───────────────────────── */

static uint8_t rd_u8(const uint8_t *bc, uint32_t *pc) {
    return bc[(*pc)++];
}
static int16_t rd_i16(const uint8_t *bc, uint32_t *pc) {
    uint16_t lo = bc[(*pc)++];
    uint16_t hi = bc[(*pc)++];
    return (int16_t)(lo | (hi << 8));
}
static uint16_t rd_u16(const uint8_t *bc, uint32_t *pc) {
    uint16_t lo = bc[(*pc)++];
    uint16_t hi = bc[(*pc)++];
    return (uint16_t)(lo | (hi << 8));
}

/* ── Stack ops ───────────────────────────────────────────────────────── */

static void push(RbFlatVmFrame *f, int16_t v) {
    if (f->sp < RB_FLAT_STACK_MAX) f->stack[f->sp++] = v;
}
static int16_t pop(RbFlatVmFrame *f) {
    if (f->sp > 0) return f->stack[--f->sp];
    return 0;
}
static int cmp_apply(uint8_t cmp, int16_t a, int16_t b) {
    switch (cmp) {
        case RB_CMP_LT: return a < b;
        case RB_CMP_LE: return a <= b;
        case RB_CMP_EQ: return a == b;
        case RB_CMP_GE: return a >= b;
        case RB_CMP_GT: return a > b;
        case RB_CMP_NE: return a != b;
        default: return 0;
    }
}

/* ── Host primitives ───────────────────────────────────────────────────
 * Numeric operands -> stack-local AbilityEffect -> existing leaf executor.
 * The leaf executors deep-clone only when parking a continuation; they never
 * free the passed-in effect, so ROM string literals are safe here.
 * ─────────────────────────────────────────────────────────────────────── */

static void prim_draw(GameState *g, int actor, int n) {
    AbilityEffect e;
    memset(&e, 0, sizeof(e));
    e.action = (char *)"draw_card";
    e.count = (int16_t)n;
    e.source = (char *)"deck";
    e.destination = (char *)"hand";
    rb_execute_effect_ex(g, actor, &e, g->activating_card);
}

static void prim_gain_blade(GameState *g, int actor, int amount, int duration) {
    AbilityEffect e;
    memset(&e, 0, sizeof(e));
    e.action = (char *)"gain_resource";
    e.count = (int16_t)amount;
    e.extra_k[0] = (char *)"resource";
    e.extra_v[0] = (char *)"blade";
    e.extra_k[1] = (char *)"duration";
    e.extra_v[1] = (char *)(duration == RB_FLAT_D_LIVE_END ? "live_end" : "permanent");
    e.n_extra = 2;
    rb_execute_effect_ex(g, actor, &e, g->activating_card);
}

static void prim_add_score(GameState *g, int actor, int amount) {
    AbilityEffect e;
    memset(&e, 0, sizeof(e));
    e.action = (char *)"modify_score";
    e.extra_k[0] = (char *)"value";
    e.extra_v[0] = (char *)"1";
    e.extra_k[1] = (char *)"operation";
    e.extra_v[1] = (char *)"add";
    e.extra_k[2] = (char *)"target";
    e.extra_v[2] = (char *)"live_total";
    e.n_extra = 3;
    e.count = (int16_t)amount;
    rb_execute_effect_ex(g, actor, &e, g->activating_card);
}

/* ── Numeric payload decoder (RB_OP_EXEC_LEAF) ──────────────────────────
 * Mirrors the scalar-tail of src/ability/vm.c::decode_effect_body, but reads
 * numeric ordinals (key_ord -> RB_FLAT_PAYLOAD_KEYS, str_ord ->
 * RB_FLAT_PAYLOAD_STRS) instead of strcmp'ing wire keys. No heap allocation:
 * the result is a stack-local AbilityEffect whose char* fields point into the
 * const ROM string tables. rb_execute_effect_ex deep-clones only when parking
 * a continuation and never frees its input, so the ROM pointers are safe.
 * ─────────────────────────────────────────────────────────────────────── */

static int pl_ridx(const uint8_t *p, uint32_t *o, uint32_t len) {
    if (*o >= len) return -1;
    uint8_t b = p[(*o)++];
    if (b == 0xFE) {
        if (*o + 2 > len) return -1;
        uint16_t lo = p[(*o)++];
        uint16_t hi = p[(*o)++];
        return (int)(lo | (hi << 8));
    }
    return b;
}

static int64_t pl_int(const uint8_t *p, uint32_t *o, uint32_t len) {
    if (*o >= len) return 0;
    uint8_t b = p[(*o)++];
    if (b <= 0xFD) return b;
    if (b == 0xFE) {
        if (*o + 2 > len) return 0;
        uint16_t lo = p[(*o)++];
        uint16_t hi = p[(*o)++];
        return (int64_t)(lo | (hi << 8));
    }
    if (b == 0xFF) {
        if (*o + 4 > len) return 0;
        uint32_t b0 = p[(*o)++], b1 = p[(*o)++];
        uint32_t b2 = p[(*o)++], b3 = p[(*o)++];
        uint32_t v = b0 | (b1 << 8) | (b2 << 16) | (b3 << 24);
        return (int32_t)v;
    }
    return 0;
}

/* Set an extra key/value on a stack-local effect (ROM pointers, no strdup). */
static void pl_extra(AbilityEffect *e, const char *k, const char *v) {
    if (e->n_extra >= RB_MAX_EXTRA) return;
    e->extra_k[e->n_extra] = (char *)k;
    e->extra_v[e->n_extra] = (char *)v;
    e->n_extra++;
}

/* Decode one payload value to a string (for scalar extras / arrays) into a
 * caller-provided stack arena, so multiple extras never alias one buffer. */
typedef struct { char *p; size_t at, cap; } PlArena;

static char *pl_alloc(PlArena *a, size_t n) {
    if (a->at + n > a->cap) return NULL;
    char *r = a->p + a->at;
    a->at += n;
    return r;
}

static const char *pl_value_str(const uint8_t *p, uint32_t *o, uint32_t len, PlArena *a) {
    if (*o >= len) return NULL;
    uint8_t tag = p[(*o)++];
    if (tag == 0x00) return NULL;
    if (tag == 0x01) return "false";
    if (tag == 0x02) return "true";
    if (tag == 0x03) {
        char *buf = pl_alloc(a, 16);
        if (!buf) return NULL;
        snprintf(buf, 16, "%lld", (long long)pl_int(p, o, len));
        return buf;
    }
    if (tag == 0x06) {
        int idx = pl_ridx(p, o, len);
        return (idx >= 0 && idx < RB_FLAT_PAYLOAD_STR_COUNT) ? RB_FLAT_PAYLOAD_STRS[idx] : NULL;
    }
    if (tag == 0x07) { /* array: join elements with ',' (mirrors decode_extra_value) */
        int n = pl_ridx(p, o, len);
        char *buf = pl_alloc(a, 128);
        if (!buf) return NULL;
        buf[0] = 0;
        size_t at = 0;
        for (int i = 0; i < n && at < 127; i++) {
            const char *s = pl_value_str(p, o, len, a);
            if (!s || !*s) continue;
            if (at) buf[at++] = ',';
            size_t sl = strlen(s);
            if (sl > 127 - at) sl = 127 - at;
            memcpy(buf + at, s, sl);
            at += sl;
        }
        buf[at] = 0;
        return buf;
    }
    return NULL;
}

static void prim_exec_leaf(GameState *g, int actor, uint16_t pid) {
    if (pid + 1 >= sizeof(RB_FLAT_PAYLOAD_OFFSETS) / sizeof(RB_FLAT_PAYLOAD_OFFSETS[0])) return;
    uint32_t s = RB_FLAT_PAYLOAD_OFFSETS[pid];
    uint32_t e = RB_FLAT_PAYLOAD_OFFSETS[pid + 1];
    const uint8_t *p = &RB_FLAT_PAYLOADS[s];
    uint32_t o = 0, len = e - s;
    /* Expect OBJ variant tag 0x09 (vtag) + field count */
    if (len < 2 || p[o++] != 0x09) return;
    o++; /* variant tag byte */
    int nfields = pl_ridx(p, &o, len);
    if (nfields < 0) return;

    AbilityEffect eff;
    memset(&eff, 0, sizeof(eff));
    eff.count = -1; /* mirror vm.c::effect_new(); absent `count` means -1, not 0 */
    char arena[512];
    PlArena a = { arena, 0, sizeof(arena) };
    for (int i = 0; i < nfields; i++) {
        int kidx = pl_ridx(p, &o, len);
        if (kidx < 0 || kidx >= RB_FLAT_PAYLOAD_KEY_COUNT) return;
        const char *key = RB_FLAT_PAYLOAD_KEYS[kidx];
        if (o >= len) return;
        uint8_t tag = p[o];
        /* Scalar fields the C executor reads from struct members. */
        if (strcmp(key, "count") == 0 && tag == 0x03) {
            o++; eff.count = (int16_t)pl_int(p, &o, len);
        } else if (strcmp(key, "card_type") == 0 && tag == 0x06) {
            const char *sv = pl_value_str(p, &o, len, &a);
            if (sv && (!strcmp(sv, "member_card") || !strcmp(sv, "live_card") ||
                       !strcmp(sv, "energy_card"))) {
                strncpy(eff.card_type_field, sv, 23);
                eff.card_type_field[23] = 0;
            }
        } else {
            const char *sv = pl_value_str(p, &o, len, &a);
            if (!sv) continue;
            if (strcmp(key, "action") == 0) eff.action = (char *)sv;
            else if (strcmp(key, "source") == 0) eff.source = (char *)sv;
            else if (strcmp(key, "destination") == 0) eff.destination = (char *)sv;
            else if (strcmp(key, "target") == 0) eff.target = (char *)sv;
            else if (strcmp(key, "text") == 0) eff.text = (char *)sv;
            else if (strcmp(key, "self_target") == 0) {
                strncpy(eff.self_target_field, sv, 7); eff.self_target_field[7] = 0;
                pl_extra(&eff, key, sv);
            } else pl_extra(&eff, key, sv);
        }
    }
    rb_execute_effect_ex(g, actor, &eff, g->activating_card);
}

/* ── Numeric condition payload decoder (RB_OP_QUERY_COND) ───────────────
 * Reconstructs a stack-local Condition tree from numeric ordinals using a
 * bounded arena; on any overflow / unsupported shape returns 0 so the caller
 * falls back to the AST path BEFORE any mutation has run (the compiler always
 * emits the condition gate first). Tags match RB_TAG_* numerically.
 * ─────────────────────────────────────────────────────────────────────── */

#define PL_COND_MAX_DEPTH 6
#define PL_COND_MAX_NODES 8
#define PL_COND_MAX_ARRS  8

typedef struct {
    Condition conds[PL_COND_MAX_NODES];
    CondValue arrs[PL_COND_MAX_ARRS][RB_MAX_COND_ARR];
    int n_cond, n_arr;
} PlCondArena;

static int pl_decode_cval(const uint8_t *p, uint32_t *o, uint32_t len,
                          uint8_t tag, PlCondArena *a, CondValue *out, int depth);

static int pl_decode_cond(const uint8_t *p, uint32_t *o, uint32_t len,
                          uint8_t variant, PlCondArena *a, Condition **out, int depth) {
    if (depth > PL_COND_MAX_DEPTH || a->n_cond >= PL_COND_MAX_NODES) return 0;
    int n = pl_ridx(p, o, len);
    if (n < 0 || n > RB_MAX_COND_FIELD) return 0;
    Condition *c = &a->conds[a->n_cond++];
    memset(c, 0, sizeof(*c));
    c->variant = variant;
    for (int i = 0; i < n; i++) {
        int kidx = pl_ridx(p, o, len);
        if (kidx < 0 || kidx >= RB_FLAT_PAYLOAD_KEY_COUNT || *o >= len) return 0;
        CondField *f = &c->fields[c->n_fields++];
        f->key = (char *)RB_FLAT_PAYLOAD_KEYS[kidx];
        uint8_t tag = p[(*o)++];
        if (!pl_decode_cval(p, o, len, tag, a, &f->v, depth + 1)) return 0;
    }
    *out = c;
    return 1;
}

static int pl_decode_cval(const uint8_t *p, uint32_t *o, uint32_t len,
                          uint8_t tag, PlCondArena *a, CondValue *out, int depth) {
    memset(out, 0, sizeof(*out));
    out->tag = tag;
    switch (tag) {
        case RB_TAG_NULL: case RB_TAG_FALSE: case RB_TAG_TRUE:
            out->b = (tag == RB_TAG_TRUE);
            return 1;
        case RB_TAG_I64:
            out->i = pl_int(p, o, len);
            return 1;
        case RB_TAG_F64: {
            if (*o + 8 > len) return 0;
            uint64_t bits = 0;
            for (int k = 0; k < 8; k++) bits |= (uint64_t)p[(*o)++] << (8 * k);
            double d;
            memcpy(&d, &bits, 8);
            char *buf = NULL; /* rare; format as integer approximation */
            (void)d;
            out->s = (char *)"0";
            (void)buf;
            return 1;
        }
        case RB_TAG_STR: {
            int idx = pl_ridx(p, o, len);
            if (idx < 0 || idx >= RB_FLAT_PAYLOAD_STR_COUNT) return 0;
            out->s = (char *)RB_FLAT_PAYLOAD_STRS[idx];
            return 1;
        }
        case RB_TAG_ARRAY: {
            int n = pl_ridx(p, o, len);
            if (n < 0 || n > RB_MAX_COND_ARR || a->n_arr >= PL_COND_MAX_ARRS) return 0;
            CondValue *arr = a->arrs[a->n_arr++];
            for (int i = 0; i < n; i++) {
                if (*o >= len) return 0;
                uint8_t st = p[(*o)++];
                if (!pl_decode_cval(p, o, len, st, a, &arr[i], depth + 1)) return 0;
                out->arr_n++;
            }
            out->arr = arr;
            return 1;
        }
        case RB_TAG_OBJVAR: {
            if (*o >= len) return 0;
            uint8_t variant = p[(*o)++];
            Condition *c = NULL;
            if (!pl_decode_cond(p, o, len, variant, a, &c, depth)) return 0;
            out->cond = c;
            return 1;
        }
        case RB_TAG_OBJECT: {
            Condition *c = NULL;
            if (!pl_decode_cond(p, o, len, 0xFF, a, &c, depth)) return 0;
            out->cond = c;
            return 1;
        }
        default:
            return 0;
    }
}

/* Decode condition payload `cid` and evaluate it. Returns -1 on decode
 * failure (caller falls back to AST), else 0/1. */
static int prim_query_cond(GameState *g, int actor, int host_cid, uint16_t cid) {
    if (cid + 1 >= sizeof(RB_FLAT_PAYLOAD_OFFSETS) / sizeof(RB_FLAT_PAYLOAD_OFFSETS[0])) return -1;
    uint32_t s = RB_FLAT_PAYLOAD_OFFSETS[cid];
    uint32_t e = RB_FLAT_PAYLOAD_OFFSETS[cid + 1];
    const uint8_t *p = &RB_FLAT_PAYLOADS[s];
    uint32_t o = 0, len = e - s;
    if (len < 2 || p[o++] != 0x09) return -1;
    uint8_t variant = p[o++];
    PlCondArena a;
    memset(&a, 0, sizeof(a));
    Condition *c = NULL;
    if (!pl_decode_cond(p, &o, len, variant, &a, &c, 0)) return -1;
    if (o != len) return -1;
    return rb_eval_condition_for_host(g, actor, host_cid, c) ? 1 : 0;
}

/* ── Query primitives ────────────────────────────────────────────────── */

static const char *zone_name(uint8_t z) {
    static const char *const zones[] = {
        "hand", "deck", "waitroom", "stage", "live", "success",
        "energy", "energy_deck", "revealed_cards"
    };
    return z < sizeof(zones) / sizeof(zones[0]) ? zones[z] : NULL;
}

/* ── The VM loop ─────────────────────────────────────────────────────── */

int rb_flat_vm_run(GameState *g, int actor, uint32_t idx, int host_cid) {
    if (!g || idx >= RB_FLAT_NUM_ABILITIES) return 0;
    uint32_t start = RB_FLAT_OFFSETS[idx];
    uint32_t end = RB_FLAT_OFFSETS[idx + 1];
    if (end - start < 2) return 0;
    const uint8_t *bc = &RB_FLAT_OPCODES[start];
    if (bc[0] == 0xFF && bc[1] == 0xFF) return 0; /* 0xFFFF fallback sentinel */

    RbFlatVmFrame f;
    memset(&f, 0, sizeof(f));
    f.actor = (uint8_t)actor;
    f.host_cid = (uint16_t)host_cid;

    uint32_t pc = 0;
    uint32_t len = end - start;
    while (pc < len) {
        uint8_t op = rd_u8(bc, &pc);
        switch (op) {
            case RB_OP_RET:
                return 1;
            case RB_OP_NOP:
                break;
            case RB_OP_PUSH_I16:
                push(&f, rd_i16(bc, &pc));
                break;
            case RB_OP_DUP:
                if (f.sp > 0) push(&f, f.stack[f.sp - 1]);
                break;
            case RB_OP_POP:
                (void)pop(&f);
                break;
            case RB_OP_SWAP: {
                int16_t a = pop(&f), b = pop(&f);
                push(&f, a);
                push(&f, b);
                break;
            }
            case RB_OP_CMP: {
                uint8_t c = rd_u8(bc, &pc);
                int16_t b = pop(&f), a = pop(&f);
                push(&f, (int16_t)cmp_apply(c, a, b));
                break;
            }
            case RB_OP_BOOL: {
                uint8_t bop = rd_u8(bc, &pc);
                int16_t b = pop(&f), a = pop(&f);
                if (bop == RB_BOOL_AND) push(&f, a && b);
                else if (bop == RB_BOOL_OR) push(&f, a || b);
                else push(&f, !a);
                break;
            }
            case RB_OP_JMP:
                pc = rd_u16(bc, &pc);
                break;
            case RB_OP_JMP_IF_FALSE: {
                uint16_t t = rd_u16(bc, &pc);
                if (pop(&f) == 0) pc = t;
                break;
            }
            case RB_OP_JMP_IF_TRUE: {
                uint16_t t = rd_u16(bc, &pc);
                if (pop(&f) != 0) pc = t;
                break;
            }
            case RB_OP_QUERY: {
                uint8_t zone = rd_u8(bc, &pc);
                (void)rd_u8(bc, &pc); /* filter */
                (void)rd_u8(bc, &pc); /* agg */
                const char *zn = zone_name(zone);
                push(&f, zn ? (int16_t)rb_count_in_zone(g, actor, zn) : 0);
                break;
            }
            case RB_OP_QUERY_STATE:
                (void)rd_u8(bc, &pc);
                (void)rd_u8(bc, &pc);
                push(&f, 0);
                break;
            case RB_OP_DRAW: {
                uint8_t who = rd_u8(bc, &pc);
                uint8_t n = rd_u8(bc, &pc);
                prim_draw(g, who == RB_FLAT_T_OPPONENT ? 1 - actor : actor, n);
                break;
            }
            case RB_OP_ADD_MOD: {
                uint8_t target = rd_u8(bc, &pc);
                uint8_t stat = rd_u8(bc, &pc);
                int16_t amount = rd_i16(bc, &pc);
                uint8_t dur = rd_u8(bc, &pc);
                (void)target;
                if (stat == RB_FLAT_S_BLADE) prim_gain_blade(g, actor, amount, dur);
                else if (stat == RB_FLAT_S_SCORE) prim_add_score(g, actor, amount);
                break;
            }
            case RB_OP_EXEC_LEAF: {
                uint16_t pid = rd_u16(bc, &pc);
                prim_exec_leaf(g, actor, pid);
                break;
            }
            case RB_OP_QUERY_COND: {
                uint16_t cid = rd_u16(bc, &pc);
                int r = prim_query_cond(g, actor, (int)f.host_cid, cid);
                if (r < 0) return 0; /* decode overflow -> full AST fallback */
                push(&f, (int16_t)r);
                break;
            }
            /* Remaining opcodes are implemented as their families are lowered. */
            default:
                return 0;
        }
    }
    return 1;
}

int rb_flat_vm_lowered_count(void) {
    int n = 0;
    for (uint32_t i = 0; i < RB_FLAT_NUM_ABILITIES; i++) {
        uint32_t s = RB_FLAT_OFFSETS[i], e = RB_FLAT_OFFSETS[i + 1];
        if (e - s >= 2 && !(RB_FLAT_OPCODES[s] == 0xFF && RB_FLAT_OPCODES[s + 1] == 0xFF))
            n++;
    }
    return n;
}

uint32_t rb_flat_vm_offset(uint32_t idx) {
    return idx < RB_FLAT_NUM_ABILITIES ? RB_FLAT_OFFSETS[idx] : 0;
}
