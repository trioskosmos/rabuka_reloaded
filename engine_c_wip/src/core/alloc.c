#define RB_EFFECT_EXTRAS_TABLE
#include "rabuka_internal.h"
#include <stdlib.h>
#include <string.h>
#include <stdio.h>

/* ── Freed-effect ownership ledger (diagnostic) ─────────────────────────────
   A dangling continuation (queue.resume_parent / resume_eff / deferred) is a
   use-after-free: by the time the sibling walk reads cont->n_child the block may
   already be recycled, so the crash names neither the free nor the owner. This
   ring records every AbilityEffect allocation and TOP-LEVEL free with the return
   address of the code that ordered it, so a checker can ask "was this exact node
   freed, and by whom" in one lookup.

   ALLOC records are what make the answer trustworthy: heap addresses are
   recycled constantly, so a free record alone could be a stale match from an
   earlier life of the same address. The newest record wins, and if it is an
   ALLOC the pointer is live.

   Cost when unused: one branch per allocated/freed node plus one ring write per
   node. rb_ledger_freed_site is only called from diagnostics. */
typedef struct {
    const AbilityEffect *p;
    const void          *ra;      /* __builtin_return_address(0) of the freer */
    const void          *owner;   /* Ability* when rb_free_ability ordered it */
    int                  n_child; /* the node's shape AT free time */
    int                  kind;    /* 0 = alloc, 1 = free */
    unsigned             seq;
} RbFreedEffectRec;
/* Capacity override: -DRB_FREED_EFFECT_RING=0 removes the ledger entirely
 * (rb_ledger_record is a no-op, no allocation); a small value (256) bounds
 * it on a console while keeping the last events. Default stays 65536. */
#ifndef RB_FREED_EFFECT_RING
#define RB_FREED_EFFECT_RING 65536
#endif
#define RB_FREED_RING_SLOTS ((RB_FREED_EFFECT_RING) > 0 ? (RB_FREED_EFFECT_RING) : 1)
/* LAZILY ALLOCATED (2026-12-23 RAM audit). The ring is diagnostic-only: every
 * entry is written only when RB_TRACE_UAF is set (rb_ledger_enabled), and the
 * two readers are rb_ledger_freed_site / rb_ledger_freed_owner. As a static
 * array it cost 65536 * sizeof(RbFreedEffectRec) of .bss in EVERY build --
 * measured 1 572 864 B on the Dreamcast ELF (49% of its whole .bss) and
 * 2 621 440 B on the x86-64 host -- for a feature nothing enables by default.
 * Allocating on first use keeps the exact same capacity and behaviour when the
 * diagnostic IS enabled, and costs zero RAM when it is not.
 *
 * Ownership follows the same model as the keep-alive rings in GameState
 * (include/rabuka.h: "There is no GameState destructor in the C port"): the
 * block lives for the process. It is allocated at most once per process. */
static RbFreedEffectRec *s_freed_ring;
static unsigned s_freed_seq;

/* The ring, allocated on first use, or NULL when the diagnostic is off / the
 * allocation failed. A failed allocation only disables the diagnostic. */
static RbFreedEffectRec *rb_freed_ring(void) {
#if RB_FREED_EFFECT_RING <= 0
    return NULL;
#else
    if (!s_freed_ring)
        s_freed_ring = (RbFreedEffectRec *)rb_malloc(
            sizeof(RbFreedEffectRec) * (size_t)RB_FREED_EFFECT_RING);
    return s_freed_ring;
#endif
}

static int rb_ledger_enabled(void) {
    static int enabled = -1;
    if (enabled < 0) enabled = rb_debug_enabled("RB_TRACE_UAF");
    return enabled;
}

/* When the release is ordered by rb_free_ability, the interesting site is ITS
   caller (the owner decision), not rb_free_ability itself. The free helper sets
   this around its effect_free calls and the ledger prefers it. */
const void *rb_ledger_site_override;
const void *rb_ledger_owner_override;

static void rb_ledger_record(const AbilityEffect *e, const void *ra, int kind) {
    if (!rb_ledger_enabled()) return;
    RbFreedEffectRec *ring = rb_freed_ring();
    if (!ring) return;   /* diagnostic only: never fail a match for its sake */
    RbFreedEffectRec *r = &ring[s_freed_seq % RB_FREED_RING_SLOTS];
    r->p = e;
    r->ra = rb_ledger_site_override ? rb_ledger_site_override : ra;
    r->owner = rb_ledger_owner_override;
    r->n_child = e ? e->n_child : -1;
    r->kind = kind;
    r->seq = s_freed_seq;
    s_freed_seq++;
}

/* Every AbilityEffect allocation records itself, so a later free record for the
   same address is only believed when it is the newest event. */
void rb_ledger_effect_alloc(const AbilityEffect *e) {
    rb_ledger_record(e, __builtin_return_address(0), 0);
}

void rb_ledger_effect_freed(const AbilityEffect *e, const void *ra) {
    rb_ledger_record(e, ra, 1);
}

/* Newest ledger record of `e`, or NULL. A record with kind == 0 means the
   address is LIVE now (a lifetime began after any older free). */
static const RbFreedEffectRec *rb_ledger_find(const AbilityEffect *e) {
    if (!e || !s_freed_ring) return NULL;
    unsigned n = s_freed_seq < (unsigned)RB_FREED_RING_SLOTS ? s_freed_seq : (unsigned)RB_FREED_RING_SLOTS;
    for (unsigned k = 0; k < n; k++) {
        const RbFreedEffectRec *r = &s_freed_ring[(s_freed_seq - 1 - k) % RB_FREED_RING_SLOTS];
        if (r->p == e) return r;
    }
    return NULL;
}

/* Most recent free of `e`, or NULL while `e` is live/unknown. `*out_n_child`
   receives the shape the node had when it was released (-1 otherwise). */
const void *rb_ledger_freed_site(const AbilityEffect *e, int *out_n_child) {
    if (out_n_child) *out_n_child = -1;
    const RbFreedEffectRec *r = rb_ledger_find(e);
    if (!r || r->kind != 1) return NULL;
    if (out_n_child) *out_n_child = r->n_child;
    return r->ra;
}

/* Owning Ability* of the most recent free of `e`, or NULL. */
const void *rb_ledger_freed_owner(const AbilityEffect *e) {
    const RbFreedEffectRec *r = rb_ledger_find(e);
    return (r && r->kind == 1) ? r->owner : NULL;
}

/* ── Heap meter (ENGINE_STRATEGY 8.3 item 4) ─────────────────────────────────
   Records live bytes handed out by rb_malloc and their HIGH-WATER, so the
   "heap peak" that every remaining GameState decision is gated on stops being
   unmeasured. RB_HEAP_METER turns the bookkeeping on; without it the
   accessors read 0 and the allocator is byte-for-byte the old one.

   The arena branch measures its bump pointer directly (it never reclaims, so
   the high-water IS the final offset). The malloc branch asks the C runtime
   for the block size on free: a per-allocation header was rejected because
   vm.c's effect_free frees with libc free() while rb_effect_free uses
   rb_free(), and the header would corrupt that documented pairing. Direct
   libc malloc/free calls (vm.c condition trees) are outside rb_malloc and are
   therefore NOT counted -- the figure is a lower bound, stated as such in the
   audit. */
static size_t s_heap_live, s_heap_peak;
size_t rb_heap_live_bytes(void) { return s_heap_live; }
size_t rb_heap_peak_bytes(void) { return s_heap_peak; }
void rb_heap_meter_reset(void) { s_heap_live = 0; s_heap_peak = 0; }

#ifdef RB_HEAP_METER
static void meter_add(size_t n) {
    s_heap_live += n;
    if (s_heap_live > s_heap_peak) s_heap_peak = s_heap_live;
}
static void meter_sub(size_t n) { s_heap_live = s_heap_live >= n ? s_heap_live - n : 0; }
#else
#define meter_add(n) ((void)0)
#define meter_sub(n) ((void)0)
#endif

#ifdef RB_NO_MALLOC
/* Bare-metal bump arena: 512 KB static pool, no free(). Swap in per-platform. */
#define ARENA_SIZE (512u * 1024u)
static unsigned char arena[ARENA_SIZE];
static size_t arena_off = 0;

void *rb_malloc(size_t n) {
    n = (n + 7u) & ~7u; /* 8-byte align */
    if (arena_off + n > ARENA_SIZE) return NULL;
    void *p = arena + arena_off;
    arena_off += n;
    meter_add(n);   /* the arena never reclaims: peak == final bump offset */
    return p;
}
void rb_free(void *p) { (void)p; /* no-op */ }
void rb_alloc_reset(void) { arena_off = 0; }
#else
/* Block size of a live malloc pointer, for the meter's free side. */
#if defined(RB_HEAP_METER)
#if defined(__CYGWIN__) || defined(__linux__) || defined(__GLIBC__)
#include <malloc.h>
static size_t heap_block_size(void *p) { return malloc_usable_size(p); }
#elif defined(_WIN32)
#include <malloc.h>
static size_t heap_block_size(void *p) { return _msize(p); }
#else
/* No size query on this libc: the malloc meter is unavailable here (the
   arena branch above still measures). */
#define RB_HEAP_METER_NO_SIZE 1
#endif
#endif
void *rb_malloc(size_t n) {
    void *p = malloc(n);
#if defined(RB_HEAP_METER) && !defined(RB_HEAP_METER_NO_SIZE)
    if (p) meter_add(heap_block_size(p));
#endif
    return p;
}
void rb_free(void *p) {
#if defined(RB_HEAP_METER) && !defined(RB_HEAP_METER_NO_SIZE)
    if (p) meter_sub(heap_block_size(p));
#endif
    free(p);
}
void rb_alloc_reset(void) {}
#endif

char *rb_strdup2(const char *s) {
    if (!s) return NULL;
    size_t n = strlen(s) + 1;
    char *p = (char *)rb_malloc(n);
    if (p) memcpy(p, s, n);
    return p;
}

/* ── Pool (mirrors Rust Pool<T> from core/pool.rs) ──
   Fixed-size object pool with a free list. Used by EkBox. */
#define RB_POOL_CAPACITY 128
typedef struct {
    AbilityEffect *slots[RB_POOL_CAPACITY];
    int            free_list[RB_POOL_CAPACITY];
    int            free_count;
    int            next;
} RbPool;

/* Two freers exist for AbilityEffect and they MUST stay field-for-field
   identical:
     - effect_free      (vm.c:443, static)  — releases via libc free()
     - rb_effect_free   (here, exported)     — releases via rb_free()
   vm.c's is reachable through rb_free_ability -> effect_free, so an ability
   decoded by rb_decode_card_ability releases its effect through THAT path.
   rb_effect_free is what every other caller uses (ability_queue.c pending
   actions, turn/triggers.c delayed_gained_effects, engine.c target_selection_eff,
   effects/rules.c, and rb_drop_value below).
   When this function omitted resource_on_select / opponent_action /
   activation_condition, a clone produced by rb_effect_deep_clone SHARED those
   three subtrees with its source: rb_effect_free leaked them, so the leak
   looked harmless — but rb_clear_gained_abilities_for_card
   (game_state_abilities.c:227) releases the source through rb_free_ability ->
   effect_free, which DOES free them. Freeing both halves is a double free.
   The three were not dead code: vm.c:925-926 populates resource_on_select and
   opponent_action, and vm.c:781-782 populates activation_condition for the 13
   abilities that carry activation_condition_parsed (rabuka.h:121-127).
   effect_free is static in vm.c and cannot be called from here, so the two
   bodies are kept identical by hand. Adding a heap-owning field to
   AbilityEffect (include/rabuka.h) requires adding it to BOTH, plus
   rb_effect_deep_clone below. */
/* Is `node` inside the effect tree rooted at `root`?
 *
 * WHY: a continuation can be parked as a raw AbilityEffect* (queue.resume_parent)
 * into a tree that is later released -- the answer tail frees the activation
 * keepalive (choice.c:8000-8007) and the inline teardown frees it too
 * (engine.c:1676-1684), and neither retires the slot. The next prompt's answer
 * then reads cont->action, which is a use-after-free (measured: SIGSEGV inside
 * strcmp at choice.c:6682). Rust cannot have this: the continuation there is an
 * owned Arc. Before releasing a tree, the owner of the slot asks THIS function
 * whether the parked node lives inside it, and clears the slot when it does.
 *
 * The walk mirrors rb_effect_free's exact child list below -- if a heap-owning
 * AbilityEffect field is added there, it must be added here too, or a
 * continuation into it would be reported as "outside" and left dangling. */
static int effect_tree_contains_impl(const AbilityEffect *root,
                                     const AbilityEffect *node, int depth) {
    if (!root || depth > 64) return 0;
    if (root == node) return 1;
    for (int i = 0; i < root->n_child; i++)
        if (effect_tree_contains_impl(root->child[i], node, depth + 1)) return 1;
    for (int i = 0; i < root->n_options; i++)
        if (effect_tree_contains_impl(root->options[i], node, depth + 1)) return 1;
    return effect_tree_contains_impl(root->primary_effect, node, depth + 1) ||
           effect_tree_contains_impl(root->alternative_effect, node, depth + 1) ||
           effect_tree_contains_impl(root->look_action, node, depth + 1) ||
           effect_tree_contains_impl(root->select_action, node, depth + 1) ||
           effect_tree_contains_impl(root->followup_action, node, depth + 1) ||
           effect_tree_contains_impl(root->optional_action, node, depth + 1) ||
           effect_tree_contains_impl(root->conditional_action, node, depth + 1) ||
           effect_tree_contains_impl(root->gained_effect, node, depth + 1) ||
           effect_tree_contains_impl(root->resource_on_select, node, depth + 1) ||
           effect_tree_contains_impl(root->opponent_action, node, depth + 1);
}

/* Public entry: NULL node is "not inside" (an empty slot owns nothing). */
int rb_effect_tree_contains(const AbilityEffect *root, const AbilityEffect *node) {
    if (!node) return 0;
    /* Diagnostic: rb_game_destroy walks check_roots[] to decide ownership; a
     * stale root here means a slot was freed without clearing its owner. */
    if (rb_ledger_enabled()) {
        const RbFreedEffectRec *r = rb_ledger_find(root);
        if (r && r->kind == 1)
            fprintf(stderr, "[UAF] rb_effect_tree_contains stale root=%p node=%p freed_at=%p\n",
                    (void *)root, (void *)node, r->ra);
    }
    return effect_tree_contains_impl(root, node, 0);
}

/* ── AbilityEffect typed extras (R1f/R1g) ───────────────────────────────────
   Single home for the remaining key-driven/reflection access to
   AbilityEffect.extras. R1g replaced the 24-pair string bag with the generated
   RbEffectExtras struct (one typed field per key, `has` bit for None); the
   generated descriptor table maps dynamic wire key strings (vm.c decoder) to
   field offsets/types and drives the reflection API used by debug output and
   tests. STR values are rb_strdup2/rb_free-owned; BOOL/INT are int32_t
   formatted on read. Literal-key reads go through the generated typed
   accessors in rb_effect_extras.h. */
static const RbExtraFieldDesc *extra_desc(const char *key) {
    if (!key) return NULL;
    int lo = 0, hi = RB_EX_KEY_COUNT - 1;
    while (lo <= hi) {
        int mid = (lo + hi) >> 1;
        int c = strcmp(rb_extra_fields[mid].key, key);
        if (c == 0) return &rb_extra_fields[mid];
        if (c < 0) lo = mid + 1; else hi = mid - 1;
    }
    return NULL;
}

static int extra_id(const char *key) {
    const RbExtraFieldDesc *d = extra_desc(key);
    return d ? (int)(d - rb_extra_fields) : -1;
}

static inline int extra_has_bit(const AbilityEffect *e, int id) {
    return (e->extras.has[id >> 3] & (uint8_t)(1u << (id & 7))) != 0;
}

static inline void extra_set_bit(AbilityEffect *e, int id, int on) {
    uint8_t mask = (uint8_t)(1u << (id & 7));
    if (on) e->extras.has[id >> 3] |= mask;
    else e->extras.has[id >> 3] &= (uint8_t)~mask;
}

static inline char *extra_ptr(const AbilityEffect *e, int id) {
    return (char *)&e->extras + rb_extra_fields[id].offset;
}

/* Small ring so two read values can coexist in one expression. */
static char s_extra_val_buf[16][24];
static unsigned s_extra_val_i;

static const char *extra_format(int type, int32_t v) {
    char *buf = s_extra_val_buf[s_extra_val_i++ & 15];
    if (type == RB_EX_BOOL && v == 1) return "true";
    if (type == RB_EX_BOOL && v == 0) return "false";
    snprintf(buf, 24, "%d", v);
    return buf;
}

static int extra_assign(AbilityEffect *e, int id, const char *val, int borrowed) {
    if (!e || id < 0 || id >= RB_EX_KEY_COUNT) return 0;
    int type = rb_extra_fields[id].type;
    char *p = extra_ptr(e, id);
    if (!val) { extra_set_bit(e, id, 0); return 1; }
    if (type == RB_EX_STR) {
        if (borrowed) {
            *(const char **)p = val;
        } else {
            /* Duplicate BEFORE releasing the old value: `val` may alias it. */
            char *dup = rb_strdup2(val);
            if (!dup) return 0;
            rb_free(*(char **)p);
            *(const char **)p = dup;
        }
    } else if (type == RB_EX_BOOL) {
        int32_t v = (!strcmp(val, "true") || !strcmp(val, "1")) ? 1
                  : (!strcmp(val, "false") || !strcmp(val, "0")) ? 0
                  : (int32_t)atoi(val);
        *(int32_t *)p = v;
    } else {
        *(int32_t *)p = (int32_t)atoi(val);
    }
    extra_set_bit(e, id, 1);
    return 1;
}

/* Remaining key-driven entry points: rb_effect_set_extra for the bytecode
   decoder's dynamic wire keys (vm.c), and the reflection API below
   (count/key_at/value_at) used by debug output and tests. Literal-key reads
   in engine code go through the generated typed accessors in
   rb_effect_extras.h. */
int rb_effect_extra_count(const AbilityEffect *e) {
    if (!e) return 0;
    int n = 0;
    for (int id = 0; id < RB_EX_KEY_COUNT; id++) n += extra_has_bit(e, id);
    return n;
}

/* i-th present field in descriptor (alphabetical) order. */
static int extra_nth_present(const AbilityEffect *e, int i) {
    if (!e || i < 0) return -1;
    for (int id = 0; id < RB_EX_KEY_COUNT; id++)
        if (extra_has_bit(e, id) && i-- == 0) return id;
    return -1;
}

const char *rb_effect_extra_key_at(const AbilityEffect *e, int i) {
    int id = extra_nth_present(e, i);
    return id >= 0 ? rb_extra_fields[id].key : NULL;
}

const char *rb_effect_extra_value_at(const AbilityEffect *e, int i) {
    int id = extra_nth_present(e, i);
    if (id < 0) return NULL;
    int type = rb_extra_fields[id].type;
    if (type == RB_EX_STR) return *(const char * const *)extra_ptr(e, id);
    return extra_format(type, *(const int32_t *)extra_ptr(e, id));
}

int rb_effect_append_extra_borrowed(AbilityEffect *e, const char *key, const char *val) {
    return extra_assign(e, extra_id(key), val, 1);
}

void rb_effect_release_extra_slot(AbilityEffect *e, int slot) {
    if (!e || slot < 0 || slot >= RB_EX_KEY_COUNT) return;
    if (rb_extra_fields[slot].type == RB_EX_STR) {
        char *p = extra_ptr(e, slot);
        rb_free(*(char **)p);
        *(const char **)p = NULL;
    }
    extra_set_bit(e, slot, 0);
}

void rb_effect_clear_extras_shallow(AbilityEffect *e) {
    if (e) memset(&e->extras, 0, sizeof(e->extras));
}

int rb_effect_set_extra_id(AbilityEffect *e, int id, const char *val) {
    return extra_assign(e, id, val, 0);
}

int rb_effect_set_extra(AbilityEffect *e, const char *key, const char *val) {
    return rb_effect_set_extra_id(e, extra_id(key), val);
}

void rb_effect_free_extras(AbilityEffect *e) {
    if (!e) return;
    for (int id = 0; id < RB_EX_KEY_COUNT; id++) {
        if (rb_extra_fields[id].type == RB_EX_STR && extra_has_bit(e, id)) {
            char *p = extra_ptr(e, id);
            rb_free(*(char **)p);
            *(const char **)p = NULL;
        }
    }
    memset(&e->extras, 0, sizeof(e->extras));
}

int rb_effect_clone_extras(const AbilityEffect *src, AbilityEffect *dst) {
    if (!src || !dst) return 0;
    int n = 0;
    for (int id = 0; id < RB_EX_KEY_COUNT; id++) {
        if (!extra_has_bit(src, id)) continue;
        int type = rb_extra_fields[id].type;
        const char *p = extra_ptr(src, id);
        if (type == RB_EX_STR) {
            if (!extra_assign(dst, id, *(const char * const *)p, 0)) break;
        } else {
            *(int32_t *)extra_ptr(dst, id) = *(const int32_t *)p;
            extra_set_bit(dst, id, 1);
        }
        n++;
    }
    return n;
}

/* R1h typed action/zone setters: no owned strings on AbilityEffect any more.
 * Unknown strings map to Custom / Unknown with the valid flag cleared, which
 * matches Rust's ActionType::default() / None on an out-of-vocabulary wire key. */
void rb_effect_set_action_str(AbilityEffect *e, const char *s) {
    if (!e) return;
    if (!s || !*s) { e->action_type = RB_ACTION_CUSTOM; e->action_type_valid = 0; return; }
    int at = rb_action_type_from_str(s);
    e->action_type = (int16_t)(at >= 0 ? at : RB_ACTION_CUSTOM);
    e->action_type_valid = (uint8_t)(at >= 0);
}

void rb_effect_set_source_str(AbilityEffect *e, const char *s) {
    if (!e) return;
    if (!s || !*s) { e->source_zone_id = -1; e->source_zone_valid = 0; return; }
    int z = rb_core_zone_from_source_str(s);
    e->source_zone_id = (int16_t)(z >= 0 ? z : -1);
    e->source_zone_valid = (uint8_t)(z >= 0);
}

void rb_effect_set_dest_str(AbilityEffect *e, const char *s) {
    if (!e) return;
    if (!s || !*s) { e->dest_zone_id = -1; e->dest_zone_valid = 0; return; }
    int z = rb_core_zone_from_source_str(s);
    e->dest_zone_id = (int16_t)(z >= 0 ? z : -1);
    e->dest_zone_valid = (uint8_t)(z >= 0);
}

void rb_effect_free(AbilityEffect *e) {
    if (!e) return;
    rb_ledger_effect_freed(e, __builtin_return_address(0));
    rb_free(e->text); rb_free(e->target);
    rb_free_condition(e->condition);
    for (int i = 0; i < e->n_child; i++) rb_effect_free(e->child[i]);
    for (int i = 0; i < e->n_options; i++) rb_effect_free(e->options[i]);
    rb_effect_free_extras(e);
    rb_effect_free(e->primary_effect);
    rb_effect_free(e->alternative_effect);
    rb_effect_free(e->look_action);
    rb_effect_free(e->select_action);
    rb_effect_free(e->followup_action);
    rb_effect_free(e->optional_action);
    rb_effect_free(e->conditional_action);
    rb_effect_free(e->gained_effect);
    rb_effect_free(e->resource_on_select);
    rb_effect_free(e->opponent_action);
    rb_free_condition(e->result_condition);
    rb_free_condition(e->alternative_condition);
    rb_free_condition(e->activation_condition);
    rb_free(e);
}

/* put: write val into slot idx (mirrors Pool::put) */
void rb_put(RbPool *pool, int idx, AbilityEffect *val) {
    if (!pool || idx < 0 || idx >= RB_POOL_CAPACITY) return;
    pool->slots[idx] = val;
}

/* drop_value: drop the value at slot idx (mirrors Pool::drop_value) */
void rb_drop_value(RbPool *pool, int idx) {
    if (!pool || idx < 0 || idx >= RB_POOL_CAPACITY) return;
    if (pool->slots[idx]) {
        rb_effect_free(pool->slots[idx]);
        pool->slots[idx] = NULL;
    }
}

/* ── AbilityEffect deep clone (mirrors Rust #[derive(Clone)] on AbilityEffect,
    used by queue pending-action snapshots and deferred-cost parking) ── */
static Condition *rb_condition_clone(const Condition *c);
static void rb_cond_value_release(CondValue *v);
static void rb_condition_release(Condition *c);

/* Release a Condition THIS FILE allocated (rb_calloc / rb_strdup_heap), so the
   error paths below pair rb_free with rb_malloc.
   rb_free_condition (vm.c:257) is the equivalent for conditions vm.c itself
   decoded with calloc()/malloc(); it uses libc free(). Under -DRB_NO_MALLOC
   rb_free is a no-op, so calling rb_free_condition on an rb_malloc'd Condition
   would be a mismatched-free — hence this separate helper rather than reuse.
   The two cover the same fields: field keys, then each CondValue's owned
   member (string, nested Condition, or array). */
static void rb_condition_release(Condition *c) {
    if (!c) return;
    for (uint32_t i = 0; i < c->n_fields; i++) {
        rb_free(c->fields[i].key);
        rb_cond_value_release(&c->fields[i].v);
    }
    rb_free(c);
}

static char *rb_strdup_heap(const char *s) {
    if (!s) return NULL;
    size_t n = strlen(s) + 1;
    char *p = (char *)rb_malloc(n);
    if (p) memcpy(p, s, n);
    return p;
}

/* Zeroed allocation through rb_malloc. rb_malloc has no calloc variant and does
   not zero under -DRB_NO_MALLOC (the arena hands back raw bytes), so the memset
   is required for correctness, not just tidiness. */
static void *rb_calloc(size_t count, size_t size) {
    void *p = rb_malloc(count * size);
    if (p) memset(p, 0, count * size);
    return p;
}

/* Releases an rb_cond_value_clone'd / rb_condition_clone'd subtree. Mirrors
   cond_value_free + rb_free_condition (vm.c:248-264) field for field, so a
   cloned Condition is releasable by either path without a double free.
   A nested condition comes from rb_condition_clone, so it is released with
   rb_condition_release, not rb_free_condition (which frees with libc free() and
   would mismatch an rb_malloc'd block under -DRB_NO_MALLOC). */
static void rb_cond_value_release(CondValue *v) {
    if (!v) return;
    if (v->tag == RB_TAG_STR || v->tag == RB_TAG_F64) rb_free(v->s);
    else if (v->tag == RB_TAG_OBJVAR || v->tag == RB_TAG_OBJECT) rb_condition_release(v->cond);
    else if (v->tag == RB_TAG_ARRAY) {
        for (uint32_t i = 0; i < v->arr_n; i++) rb_cond_value_release(&v->arr[i]);
        rb_free(v->arr);
    }
}

static CondValue *rb_cond_value_clone(const CondValue *src) {
    if (!src) return NULL;
    CondValue *out = (CondValue *)rb_calloc(1, sizeof(*out));
    if (!out) return NULL;
    out->tag = src->tag;
    if (src->tag == RB_TAG_I64) {
        out->i = src->i;
    } else if (src->tag == RB_TAG_TRUE || src->tag == RB_TAG_FALSE || src->tag == RB_TAG_NULL) {
        out->b = src->b;
    } else if (src->tag == RB_TAG_STR || src->tag == RB_TAG_F64) {
        out->s = rb_strdup_heap(src->s);
        if (src->s && !out->s) { rb_free(out); return NULL; }
    } else if (src->tag == RB_TAG_OBJVAR || src->tag == RB_TAG_OBJECT) {
        out->cond = rb_condition_clone(src->cond);
        if (src->cond && !out->cond) { rb_free(out); return NULL; }
    } else if (src->tag == RB_TAG_ARRAY && src->arr_n > 0) {
        out->arr = (CondValue *)rb_calloc(src->arr_n, sizeof(*out->arr));
        if (!out->arr) { rb_free(out); return NULL; }
        for (uint32_t i = 0; i < src->arr_n; i++) {
            CondValue *copy = rb_cond_value_clone(&src->arr[i]);
            if (!copy) {
                for (uint32_t j = 0; j < i; j++) rb_cond_value_release(&out->arr[j]);
                rb_free(out->arr);
                rb_free(out);
                return NULL;
            }
            out->arr[i] = *copy;
            rb_free(copy);
        }
        out->arr_n = src->arr_n;
    }
    return out;
}

static Condition *rb_condition_clone(const Condition *c) {
    if (!c) return NULL;
    Condition *out = (Condition *)rb_calloc(1, sizeof(*out));
    if (!out) return NULL;
    out->variant = c->variant;
    for (uint32_t i = 0; i < c->n_fields; i++) {
        /* Clamp at RB_MAX_COND_FIELD like every sibling loop below. Rust's
           Condition::conditions is a Vec and cannot overflow, but the C's
           `fields[]` is a fixed 64 array; a decoded source carrying more than
           64 fields wrote straight past the end of the clone. */
        if (out->n_fields >= RB_MAX_COND_FIELD) break;
        CondField *dst = &out->fields[out->n_fields];
        dst->key = rb_strdup_heap(c->fields[i].key);
        CondValue *value = rb_cond_value_clone(&c->fields[i].v);
        if (value) dst->v = *value;
        if (!dst->key || !value) {
            /* Only the container is released here; dst->v's owned members are
               reached through out->n_fields by rb_condition_release below, so
               nothing is double-freed on this failure path. */
            rb_free(value);
            rb_condition_release(out);
            return NULL;
        }
        rb_free(value);
        out->n_fields++;
    }
    return out;
}

AbilityEffect *rb_effect_deep_clone(const AbilityEffect *src) {
    if (!src) return NULL;
    AbilityEffect *e = (AbilityEffect *)rb_malloc(sizeof(AbilityEffect));
    if (!e) return NULL;
    rb_ledger_effect_alloc(e);
    memcpy(e, src, sizeof(*e));
    /* heap-owned strings (action/source/destination are typed ordinals) */
    e->text = rb_strdup_heap(src->text);
    e->target = rb_strdup_heap(src->target);
    /* conditions */
    e->condition = src->condition ? rb_condition_clone(src->condition) : NULL;
    e->result_condition = src->result_condition ? rb_condition_clone(src->result_condition) : NULL;
    e->alternative_condition = src->alternative_condition ? rb_condition_clone(src->alternative_condition) : NULL;
    /* extras (memcpy above copied the typed fields; clone_extras deep-copies
       owned STR fields into the zeroed destination) */
    memset(&e->extras, 0, sizeof(e->extras));
    rb_effect_clone_extras(src, e);
    /* children + named sub-effects (recursive) */
    e->n_child = 0;
    for (int i = 0; i < src->n_child && i < RB_MAX_CHILD; i++) {
        AbilityEffect *cc = rb_effect_deep_clone(src->child[i]);
        if (!cc) break;
        e->child[e->n_child++] = cc;
    }
    e->n_options = 0;
    for (int i = 0; i < src->n_options && i < RB_MAX_CHILD; i++) {
        AbilityEffect *opt = rb_effect_deep_clone(src->options[i]);
        if (!opt) break;
        e->options[e->n_options++] = opt;
    }
    e->primary_effect = src->primary_effect ? rb_effect_deep_clone(src->primary_effect) : NULL;
    e->alternative_effect = src->alternative_effect ? rb_effect_deep_clone(src->alternative_effect) : NULL;
    e->look_action = src->look_action ? rb_effect_deep_clone(src->look_action) : NULL;
    e->select_action = src->select_action ? rb_effect_deep_clone(src->select_action) : NULL;
    e->followup_action = src->followup_action ? rb_effect_deep_clone(src->followup_action) : NULL;
    e->optional_action = src->optional_action ? rb_effect_deep_clone(src->optional_action) : NULL;
    e->conditional_action = src->conditional_action ? rb_effect_deep_clone(src->conditional_action) : NULL;
    e->gained_effect = src->gained_effect ? rb_effect_deep_clone(src->gained_effect) : NULL;
    e->resource_on_select = src->resource_on_select ? rb_effect_deep_clone(src->resource_on_select) : NULL;
    e->opponent_action = src->opponent_action ? rb_effect_deep_clone(src->opponent_action) : NULL;
    /* activation_condition was omitted here too, so a clone shared the gate with
       its source: the source is released through effect_free (vm.c:443), which
       frees it, while rb_effect_free only leaked it — freeing both halves was a
       double free. Live data: vm.c:781-782 populates this for the 13 abilities
       carrying activation_condition_parsed. */
    e->activation_condition = src->activation_condition ? rb_condition_clone(src->activation_condition) : NULL;
    return e;
}

/* ── P2 step 7: effect-copy arena ───────────────────────────────────────────
   ONE owner for every heap-copy AbilityEffect created during a resolution:
   compound.c sequential step copies, custom.c routed clones, look/move
   card-type override copies, resolver awaiting continuation vectors and parked
   paused commands. Append-only for the match lifetime; rb_game_destroy frees
   every root. All roots are independent deep clones (or independently owned
   roots adopted once), so freeing a root can never touch another owner's tree
   and no pin/frame/reachability bookkeeping is needed. */
static int effect_arena_reserve(GameState *g, int need) {
    if (!g || need < 0) return 0;
    if (need <= g->effect_arena.cap) return 1;
    int c = g->effect_arena.cap > 0 ? g->effect_arena.cap : 16;
    while (c < need) {
        if (c > (1 << 29)) return 0;
        c *= 2;
    }
    AbilityEffect **p = (AbilityEffect **)realloc(g->effect_arena.roots,
                                                  (size_t)c * sizeof(*p));
    if (!p) return 0;
    g->effect_arena.roots = p;
    g->effect_arena.cap = c;
    return 1;
}

AbilityEffect *rb_effect_arena_clone(GameState *g, const AbilityEffect *src) {
    if (!g || !src) return NULL;
    AbilityEffect *copy = rb_effect_deep_clone(src);
    if (!copy) return NULL;
    if (!effect_arena_reserve(g, g->effect_arena.n + 1)) {
        rb_effect_free(copy);
        return NULL;
    }
    g->effect_arena.roots[g->effect_arena.n++] = copy;
    return copy;
}

int rb_effect_arena_own(GameState *g, AbilityEffect *e) {
    if (!g || !e) return 0;
    if (!effect_arena_reserve(g, g->effect_arena.n + 1)) return 0;
    g->effect_arena.roots[g->effect_arena.n++] = e;
    return 1;
}

int rb_effect_arena_contains(const GameState *g, const AbilityEffect *e) {
    if (!g || !e) return 0;
    for (int i = 0; i < g->effect_arena.n; i++) {
        const AbilityEffect *root = g->effect_arena.roots[i];
        if (root == e || rb_effect_tree_contains(root, e)) return 1;
    }
    return 0;
}

void rb_effect_arena_free(GameState *g) {
    if (!g) return;
    for (int i = 0; i < g->effect_arena.n; i++)
        rb_effect_free(g->effect_arena.roots[i]);
    free(g->effect_arena.roots);
    g->effect_arena.roots = NULL;
    g->effect_arena.n = 0;
    g->effect_arena.cap = 0;
}

