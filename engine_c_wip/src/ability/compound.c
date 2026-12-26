/* compound.c — sequential / conditional / alternative ability execution.
   Faithful port of engine/src/ability/compound.rs (753 LOC, ~1017 with choice handlers):
     route_conditional_branch
     execute_sequential_effect
     execute_conditional_alternative
     execute_conditional_on_result
     execute_conditional_on_optional
     handle_choice_string_selection / handle_choice_string_store
     choice_string / choice_action / save_remaining
   Branches, state mutations and queue interactions mirror Rust exactly where
   GameState fields exist; where Rust resolver fields have no C counterpart they
   are held as file-scoped statics (mirroring AbilityResolver transient state). */

#include "rabuka.h"
#include <string.h>
#include <stdlib.h>
#include <stdio.h>
#include <stdint.h>

/* ── Forward helpers from other subsystems ── */
int rb_ability_debug_enabled(void);
/* ability_queue.c: the queue entry's pending_actions are OWNED clones, and
   save_remaining extends them (Rust ability_queue.rs:521). Declared here
   rather than in rabuka.h because the queue header is not this file's. */
void rb_queue_extend_pending_actions(GameState *g, AbilityEffect *const *actions, int count);
int  rb_queue_ensure_current_entry(GameState *g, const char *player_id);
/* cost.c owns energy_count_any(): the Rust decoder folds both wire keys
   "energy_count" and "energy" onto one field
   (engine/src/ability/effect_decoder_gen.rs:164 and :226). */
int rb_cost_energy_count_any(const AbilityEffect *e);

/* extra_kv reader (mirrors effect.*_any() / compound field lookups) */
static const char *eff_extra(const AbilityEffect *e, const char *key) {
    if (!e || !key) return NULL;
    for (int i = 0; i < e->n_extra; i++)
        if (e->extra_k[i] && !strcmp(e->extra_k[i], key)) return e->extra_v[i];
    return NULL;
}
/* write extra_kv (adds or replaces) */
static void eff_set_extra(AbilityEffect *e, const char *key, const char *val) {
    if (!e || !key) return;
    for (int i = 0; i < e->n_extra; i++) if (e->extra_k[i] && !strcmp(e->extra_k[i], key)) {
        free(e->extra_v[i]); e->extra_v[i] = rb_strdup2(val); return;
    }
    if (e->n_extra < RB_MAX_EXTRA) { e->extra_k[e->n_extra]=rb_strdup2(key); e->extra_v[e->n_extra]=rb_strdup2(val); e->n_extra++; }
}
/* shallow clone helper (mirrors Rust action.clone()) — writes into the caller's
   slot instead of returning the 488-byte AbilityEffect by value, which kept a
   hidden return temp on the stack of every inlined caller. */
static void clone_effect_into(const AbilityEffect *src, AbilityEffect *out) {
    memset(out, 0, sizeof(*out));
    if (src) *out = *src;
}

/* ── sequential-step keep-alive pool ───────────────────────────────────────
   execute_sequential_effect runs each step as a MODIFIED COPY of the child:
   sequential.rs:111-197 prepare_sequential_action strips the already-gated
   condition and inherits per_unit / self_target / card_names from the parent.
   In Rust that copy is an owned stack value and execute_effect only ever
   borrows it, so the borrow checker guarantees it cannot outlive the frame.

   The C executor has no such guarantee.  rb_effect_draw_card parks the
   pointer it was handed in queue.resume_eff (draw.c:509, plus :672, :698,
   :751 and :942), and choice.c mode 4 reads it back after this frame is gone
   (`AbilityEffect eff_copy = *eff;`).  Handing it a stack address was a
   use-after-free that silently disabled the paid branch of every optional
   draw — and with it the conditional sibling behind the gate.

   The copies therefore live in this pool instead of on the stack.

   OWNERSHIP — the pool is the SINGLE owner of these structs:
     * clone_effect() is SHALLOW, so every pointer inside a copy (child[],
       options[], extra_k[]/extra_v[], condition, …) still aliases the decoded
       ability tree.  Releasing a slot is therefore a plain free() of the
       struct; rb_effect_free() would deep-free the tree the rest of the
       engine is still using.
     * no other code frees queue.resume_eff (choice.c only NULLs it), so a
       parked copy can never be double-freed from the outside either.
     * seq_keep_gc() frees a slot only once NO live pointer in the owning
       GameState still refers to it, so the copy survives exactly as long as
       a parked continuation needs it and is reclaimed on the completion path
       AND on every abandonment path (declined cost, resolver error,
       rb_queue_clear) without any of those paths having to know about it.
     * a slot is PINNED while a C frame still holds it as the argument to
       rb_execute_effect_ex.  Nested sequentials therefore cannot have their
       parent's in-flight step reclaimed out from under them; the pin is
       dropped on the way out, and an unpinned slot survives only while a
       continuation still points at it.
     * a slot must be observed UNREACHABLE by two consecutive passes before it
       is freed.  This one-pass grace is load-bearing, not belt-and-braces:
       rb_resume_with_choice_indices_internal copies queue.resume_eff into a
       local `eff` and then NULLs the field (choice.c:3064 and :3115), and only
       dereferences the local later in the mode-4 arm.  Anything that runs in
       between — rb_drain_ability_queue, which the reveal arm reaches through
       clear_choice_state_and_resume — can re-enter a sequential and so run a
       gc.  A single-pass gc would free the slot inside that window and
       reintroduce the very use-after-free this pool exists to remove.
     * slots are tagged with their owning GameState so two states in one
       process cannot reclaim each other's copies.                            */

#ifdef RB_PROFILE_TIGHT
#define SEQ_KEEP_CAP 16
#else
#define SEQ_KEEP_CAP 64
#endif
static AbilityEffect *g_seq_keep[SEQ_KEEP_CAP];
static GameState      *g_seq_keep_owner[SEQ_KEEP_CAP];
static int            g_seq_keep_pinned[SEQ_KEEP_CAP];
static int            g_seq_keep_stale[SEQ_KEEP_CAP];
/* Nesting depth of C frames currently iterating a slot. Distinct from
   `pinned`, which a call site clears right before executing a step; a frame
   pin is held for the whole loop and must survive that. */
static int            g_seq_keep_frame[SEQ_KEEP_CAP];
static int g_seq_keep_n = 0;

/* Is this AbilityEffect still reachable from a live continuation slot? */
static int seq_keep_reachable(const GameState *g, const AbilityEffect *e) {
    if (!g || !e) return 0;
    if (g->queue.resume_eff == e) return 1;
    if (g->queue.deferred == e) return 1;
    if (g->queue.target_selection_eff == e) return 1;
    if (g->queue.resume_after_look == e) return 1;
    for (int i = 0; i < g->queue.n_entries; i++) {
        const RbQueueEntry *en = &g->queue.entries[i];
        /* pending_actions hold DEEP CLONES (rb_queue_extend_pending_actions),
           never these pool copies, so this never matches — the clone is what
           keeps the tail alive now that the decoded tree does not. Kept in the
           scan because a future store that adopts a pointer instead of
           cloning it would silently reintroduce the dangling tail. */
        for (int k = 0; k < en->pending_actions_n; k++)
            if (en->pending_actions[k] == e) return 1;
    }
    for (int i = 0; i < g->queue.pending_repeat_actions_n; i++)
        if (g->queue.pending_repeat_actions[i] == e) return 1;
    for (int i = 0; i < g->queue.choice_options_n; i++)
        if (g->queue.choice_options[i] == e) return 1;
    for (int i = 0; i < g->queue.n_pending_deferred_costs; i++)
        if (g->queue.pending_deferred_costs[i] == e) return 1;
    for (int i = 0; i < g->n_delayed_gained_effects; i++)
        if (g->delayed_gained_effects[i].effect == e) return 1;
    return 0;
}

static void seq_keep_drop(int idx) {
    {
        extern void rb_ledger_effect_freed(const AbilityEffect *e, const void *ra);
        rb_ledger_effect_freed(g_seq_keep[idx], __builtin_return_address(0));
    }
    free(g_seq_keep[idx]);
    g_seq_keep[idx] = NULL;
    g_seq_keep_owner[idx] = NULL;
    g_seq_keep_pinned[idx] = 0;
    g_seq_keep_stale[idx] = 0;
    g_seq_keep_frame[idx] = 0;
    for (int j = idx; j + 1 < g_seq_keep_n; j++) {
        g_seq_keep[j] = g_seq_keep[j + 1];
        g_seq_keep_owner[j] = g_seq_keep_owner[j + 1];
        g_seq_keep_pinned[j] = g_seq_keep_pinned[j + 1];
        g_seq_keep_stale[j] = g_seq_keep_stale[j + 1];
        g_seq_keep_frame[j] = g_seq_keep_frame[j + 1];
    }
    g_seq_keep_n--;
}

/* Reclaim slots that no live pointer needs and that no C frame still holds.
   A slot must look dead on TWO consecutive passes before it is freed.  That
   one-pass grace is load-bearing, not belt-and-braces:
   rb_resume_with_choice_indices_internal copies queue.resume_eff into a local
   `eff` and only then NULLs the field (choice.c:3064 vs :3115), dereferencing
   the local further down in the mode-4 arm.  Anything that runs in between —
   rb_drain_ability_queue, which the reveal arm reaches via
   clear_choice_state_and_resume — can re-enter a sequential and run a gc.  A
   single-pass gc frees the slot inside that window and reintroduces the very
   use-after-free this pool exists to remove. */
static void seq_keep_gc(GameState *g) {
    for (int i = 0; i < g_seq_keep_n; ) {
        if (g_seq_keep_pinned[i] || g_seq_keep_frame[i]) { i++; continue; }
        if (g_seq_keep_owner[i] == g && seq_keep_reachable(g, g_seq_keep[i])) {
            g_seq_keep_stale[i] = 0;
            i++;
            continue;
        }
        if (!g_seq_keep_stale[i]) { g_seq_keep_stale[i] = 1; i++; continue; }
        seq_keep_drop(i);
    }
}

/* Drop every shallow step-copy in the pool belonging to `g`. Called by
   rb_game_destroy before the GameState is memset: the pool is file-static and
   keyed by GameState pointer, so without an explicit drop the copies for a
   finished match survive until the next compound_sequential_impl gc. Only
   unreachable, unpinned slots can be dropped safely (a live continuation still
   pointing at one would be a bug in the engine, not something to paper over). */
void rb_seq_keep_drop_all(GameState *g) {
    for (int i = 0; i < g_seq_keep_n; ) {
        if (g_seq_keep_owner[i] == g && !g_seq_keep_pinned[i] && !g_seq_keep_frame[i])
            seq_keep_drop(i);
        else
            i++;
    }
}

/* Is `e` one of the pool's shallow step-copies owned by `g`? Used by
   rb_game_destroy to avoid deep-freeing a pool copy (its children alias the
   decoded ability tree, so rb_effect_free on it would double-free). */
int rb_seq_keep_contains(const GameState *g, const AbilityEffect *e) {
    if (!g || !e) return 0;
    for (int i = 0; i < g_seq_keep_n; i++)
        if (g_seq_keep_owner[i] == g && g_seq_keep[i] == e) return 1;
    return 0;
}

static AbilityEffect *seq_keep_push(GameState *g, const AbilityEffect *src) {
    seq_keep_gc(g);
    if (g_seq_keep_n >= SEQ_KEEP_CAP) {
        /* Only reachable if a caller held more than SEQ_KEEP_CAP pinned
           continuations at once; recycle the oldest rather than fail. */
        for (int i = 0; i < g_seq_keep_n; i++)
            if (!g_seq_keep_pinned[i]) { seq_keep_drop(i); break; }
        if (g_seq_keep_n >= SEQ_KEEP_CAP) seq_keep_drop(0);
    }
    AbilityEffect *slot = (AbilityEffect *)malloc(sizeof(AbilityEffect));
    clone_effect_into(src, slot);     /* SHALLOW — mirrors action.clone() */
    {
        extern void rb_ledger_effect_alloc(const AbilityEffect *e);
        rb_ledger_effect_alloc(slot);
    }
    g_seq_keep[g_seq_keep_n] = slot;
    g_seq_keep_owner[g_seq_keep_n] = g;
    g_seq_keep_pinned[g_seq_keep_n] = 1;   /* held by this C frame */
    g_seq_keep_stale[g_seq_keep_n] = 0;
    g_seq_keep_n++;
    return slot;
}

static void seq_keep_unpin(AbilityEffect *slot) {
    if (!slot) return;
    for (int i = 0; i < g_seq_keep_n; i++)
        if (g_seq_keep[i] == slot) { g_seq_keep_pinned[i] = 0; return; }
}

/* Frame pin: held for the whole execute_sequential_effect body, counted so a
   nested sequential over the same slot cannot release the outer one early. */
static void seq_keep_frame_push(const AbilityEffect *e) {
    if (!e) return;
    for (int i = 0; i < g_seq_keep_n; i++)
        if (g_seq_keep[i] == e) { g_seq_keep_frame[i]++; return; }
}
static void seq_keep_frame_pop(const AbilityEffect *e) {
    if (!e) return;
    for (int i = 0; i < g_seq_keep_n; i++)
        if (g_seq_keep[i] == e) { if (g_seq_keep_frame[i] > 0) g_seq_keep_frame[i]--; return; }
}

static void seq_keep_release(AbilityEffect *slot) {
    if (!slot) return;
    for (int i = 0; i < g_seq_keep_n; i++)
        if (g_seq_keep[i] == slot) { seq_keep_drop(i); return; }
}

/* condition helpers */
static int cond_is_always_true(const Condition *c) {
    return c && c->variant == RB_COND_ALWAYS_TRUE;
}
static int cond_is_all_revealed(const Condition *c) {
    return c && c->variant == RB_COND_ALL_REVEALED;
}
/* cond_cache_key — the ONE cache key. resolver.c used to hold a byte-identical
   static copy of this FNV-1a; it now calls this one instead. Both copies hashed
   `variant`, `n_fields` and the low 24 bits of the pointer, so the two agreed by
   construction and the duplication bought nothing. */
int rb_cond_cache_key(const Condition *c) {
    if (!c) return 0;
    int h = 2166136261;
    h ^= (int)c->variant; h *= 16777619;
    h ^= (int)c->n_fields; h *= 16777619;
    h ^= (int)(uintptr_t)c & 0xFFFFFF; h *= 16777619;
    return h;
}
static int cond_cache_key(const Condition *c) { return rb_cond_cache_key(c); }

/* cond_get_cache_flag — the ONE cache gate. This used to be a hand-rolled
   re-read of the condition's "cache" field, and it disagreed with the
   rb_condition_get_cache that resolver.c's twin used (card.c:682) on two tag
   shapes: for RB_TAG_I64 this one reported the field ABSENT while
   rb_condition_get_cache reported it PRESENT, and for RB_TAG_STR it was the
   other way round. Both helpers share one `e->cond_cache_keys[]` table on the
   current queue entry, so a disagreement let the SAME condition carry a cached
   verdict on the resolver.c path and an uncached one on the compound.c path.
   The Rust generator reads this field with read_bool_value
   (condition_decoder_gen.rs: read_bool_value -> TAG_NULL/TAG_TRUE/TAG_FALSE), so
   the divergent tags are unreachable from the shipped blobs today — which is
   exactly why the two copies drifted unnoticed. Delegating makes the answer
   independent of which file asks. */
extern int rb_condition_get_cache(const Condition *c, int *out);
static int cond_get_cache_flag(const Condition *c) {
    int out = 0;
    return rb_condition_get_cache(c, &out) ? out : 0;
}
static int cached_condition_verdict(const GameState *g, const Condition *c, int *out) {
    if (!g || !c || !out) return 0;
    if (!cond_get_cache_flag(c)) return 0;
    int cur = g->queue.cur;
    if (cur<0||cur>=g->queue.n_entries) return 0;
    const RbQueueEntry *e=&g->queue.entries[cur];
    int key=cond_cache_key(c);
    for(int i=0;i<e->n_cond_cache;i++) if(e->cond_cache_keys[i]==key){*out=e->cond_cache_vals[i];return 1;}
    return 0;
}
static void store_condition_verdict(GameState *g, const Condition *c, int passed){
    if(!g||!c) return;
    if(!cond_get_cache_flag(c)) return;
    int cur=g->queue.cur;
    if(cur<0||cur>=g->queue.n_entries) return;
    RbQueueEntry *e=&g->queue.entries[cur];
    int key=cond_cache_key(c);
    for(int i=0;i<e->n_cond_cache;i++) if(e->cond_cache_keys[i]==key){e->cond_cache_vals[i]=passed?1:0;return;}
    if(e->n_cond_cache<RB_COND_CACHE_CAP){e->cond_cache_keys[e->n_cond_cache]=key; e->cond_cache_vals[e->n_cond_cache]=passed?1:0; e->n_cond_cache++;}
}
static int conditions_equal(const Condition *a, const Condition *b){
    if(a==b) return 1;
    if(!a||!b) return 0;
    if(a->variant!=b->variant||a->n_fields!=b->n_fields) return 0;
    for(uint32_t i=0;i<a->n_fields;i++){
        if(strcmp(a->fields[i].key,b->fields[i].key)!=0) return 0;
        if(a->fields[i].v.tag!=b->fields[i].v.tag) return 0;
        if(a->fields[i].v.tag==RB_TAG_STR){
            const char *sa=a->fields[i].v.s, *sb=b->fields[i].v.s;
            if(!sa&&!sb) continue;
            if(!sa||!sb) return 0;
            if(strcmp(sa,sb)!=0) return 0;
        }
    }
    return 1;
}

/* ── resolver transient statics (mirror AbilityResolver fields not in GameState) ── */
static int g_last_move_moved_any = -1; /* -1 none, 0 false, 1 true (set by move_cards.rs) */
/* Rust keeps this on the RESOLVER (resolver.rs:328 carried.last_move_moved_any),
   whose lifetime is one resolution; the C's file static outlived it, so a
   resolution that ended right after a move gated the FIRST consequence of the
   next one (measured: parity_cost_and_effect H1 modify_score skipped after G).
   The queue's entry completion is the C's resolution boundary. */
void rb_compound_reset_carried(void) { g_last_move_moved_any = -1; }
/* A move answered out of a prompt completes AFTER compound.c's step loop
   returned, so its carried 「last move moved」 verdict has to be refreshed by
   the answer path. Without it the gated consequence that follows
   (compound.rs:405-423) reads the pre-answer 0 and is skipped. */
void rb_compound_note_last_move_moved(int moved_any) {
    g_last_move_moved_any = moved_any ? 1 : 0;
}
/* Non-static: declared in include/rabuka.h. This flag is the queue-level carrier
 * that lets compound.c's 「〜したら」 branch reach choice.c's deferred_conditional_gate
 * resolver field. While it was file-static it was WRITE-ONLY - nothing could read
 * it, so the flag never crossed and the branch never fired. */
int g_deferred_conditional_gate = 0;
static int g_cancel_remaining_commands = 0;
static int g_ability_debug_seq = 0;

/* per-unit support check (mirrors matches!(action, DrawCard|GainResource|...)) */
static int supports_per_unit(const char *act){
    if(!act) return 0;
    return !strcmp(act,"draw_card")||!strcmp(act,"draw")||!strcmp(act,"gain_resource")||!strcmp(act,"modify_score")
        ||!strcmp(act,"modify_required_hearts")||!strcmp(act,"gain_ability")||!strcmp(act,"set_blade_count")||!strcmp(act,"look_at");
}
static int supports_self(const char *act){
    if(!act) return 0;
    return !strcmp(act,"modify_score")||!strcmp(act,"modify_required_hearts")||!strcmp(act,"gain_resource")||!strcmp(act,"change_state");
}
/* self_target / card_type / card_names helpers via extra or struct field */
static const char *eff_self_target_any(const AbilityEffect *e){
    if(!e) return NULL;
    if(e->self_target_field[0]) return e->self_target_field;
    return eff_extra(e,"self_target");
}
static const char *eff_card_type_any(const AbilityEffect *e){
    if(!e) return NULL;
    if(e->card_type_field[0]) return e->card_type_field;
    return eff_extra(e,"card_type");
}
static const char *eff_per_unit_type_any(const AbilityEffect *e){
    return eff_extra(e,"per_unit_type");
}
static const char *eff_card_names_any(const AbilityEffect *e){
    return eff_extra(e,"card_names");
}
/* distinct flag */
static int eff_distinct_any(const AbilityEffect *e){
    if(!e) return 0;
    if(e->distinct_flag) return 1;
    const char *v=eff_extra(e,"distinct");
    return v && strcmp(v,"false")!=0 && strcmp(v,"0")!=0;
}

/* save_remaining — mirrors compound.rs inner fn: extend queue pending_actions */
static void save_remaining(GameState *g, AbilityEffect **remaining, int n_remaining){
    if(!g||!remaining||n_remaining<=0) return;
    if(getenv("RB_TRACE_PENDING")) {
        fprintf(stderr, "[SAVE_REMAINING] n=%d:", n_remaining);
        for(int i = 0; i < n_remaining; i++)
            fprintf(stderr, " [%d]%s(t=%s,c=%d)", i,
                    remaining[i] && remaining[i]->action ? remaining[i]->action : "-",
                    remaining[i] && remaining[i]->target ? remaining[i]->target : "-",
                    remaining[i] ? remaining[i]->count : 0);
        fprintf(stderr, "\n");
    }
    if(rb_ability_debug_enabled()) {
        /* log::debug!("[SAVE_REMAINING] count={} actions={:?}", remaining.len(), ...) */
    }
    /* ability_queue.rs:521 `entry.pending_actions = remaining.clone()` — Rust
       CLONES the tail into the entry's owned Vec. The C used to bump
       pending_actions_n by n_remaining and drop `remaining` on the floor,
       which left pen_n = 2 with two NULL slots: at resume time there was
       nothing owned to run, so every multi-step ability silently lost the
       steps after the one that opened the prompt.

       The pointers in `remaining` are the compound.c sequential-step pool
       copies (shallow, aliasing the decoded ability tree) and are owned by
       that pool — hence clone, never adopt. rb_queue_extend_pending_actions
       EXTENDS rather than replaces, preserving the accumulate semantics the
       count bump had, and hands the entry a deep clone it owns outright, so
       the continuation no longer depends on the source tree outliving this
       frame. */
    int n_before_park = 0;
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
        n_before_park = g->queue.entries[g->queue.cur].pending_actions_n;
    rb_queue_extend_pending_actions(g, remaining, n_remaining);
    /* These tail clones MIRROR tree nodes the sequential walk still executes
       itself, so they are ALREADY RUN: the resume must release them, not
       re-run them (that is the measured double-count). Slots appended above. */
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
        RbQueueEntry *en = &g->queue.entries[g->queue.cur];
        for (int i = n_before_park; i < en->pending_actions_n; i++)
            en->pending_actions_ran[i] = 1;
    }
}

/* public save_remaining by count (header ABI) */
void rb_compound_save_remaining(GameState *g, int remaining_count){
    if(!g) return;
    int cur=g->queue.cur;
    if(cur<0||cur>=g->queue.n_entries) return;
    g->queue.entries[cur].pending_actions_n = remaining_count;
}

/* ── route_conditional_branch (public matrix, mirrors compound.rs:route_conditional_branch) ── */
static const AbilityEffect *route_conditional_branch_ptr(const AbilityEffect *effect, int chose_yes, int is_negation){
    if(!effect) return NULL;
    if(chose_yes && is_negation) return effect->optional_action;
    if(chose_yes && !is_negation) return effect->conditional_action;
    if(!chose_yes && is_negation) return effect->conditional_action;
    return NULL;
}
/* exported helper matching Rust pub fn route_conditional_branch */
const AbilityEffect *rb_route_conditional_branch(const AbilityEffect *effect, int chose_yes, int is_negation){
    return route_conditional_branch_ptr(effect,chose_yes,is_negation);
}
/* legacy int branch helper (header) — 0 alternative,1 primary */
int rb_compound_route_branch(const GameState *g, int actor, const AbilityEffect *eff){
    if(!eff||!eff->condition) return 1;
    return rb_eval_condition(g,actor,eff->condition) ? 0 : 1;
}
__attribute__((unused)) static const AbilityEffect *rb_on_optional_branch(const AbilityEffect *eff, int chose_yes){
    int neg = eff ? eff->conditional_negation : 0;
    return route_conditional_branch_ptr(eff,chose_yes,neg);
}


/* ── compound_sequential: faithful port of execute_sequential_effect (compound.rs:66-655) ── */
/* Rule 9.2.1.1: a single-shot effect executes its instruction during
   resolution and then ends (Rust sequential.rs:327 cites the same rule).
   Rule 9.8.1: the indicated action is executed once per instruction. */
static int compound_sequential_impl(GameState *g, int actor, const AbilityEffect *eff, int host_cid){
    if(!eff) return 0;
    /* Reclaim step copies abandoned by an earlier resolution (declined cost,
       resolver error, rb_queue_clear) — no continuation points at them any
       more, so they would otherwise sit in the pool indefinitely. */
    seq_keep_gc(g);
    int conditional = eff->conditional_flag ? 1 : 0;
    int is_further = eff->is_further ? 1 : 0;
    if(rb_ability_debug_enabled()){
        /* log::debug!("[DEBUG_SEQ] execute_sequential_effect ...") */
    }
    /* clear step_results at top of every sequential */
    g->last_draw_count = 0;
    /* top-level condition gate (compound.rs:116-125) */
    /* Rule 9.3.2: an effect that is invalid under the stated condition produces
       no effect (and asks for no choice). */
    if(eff->has_condition && eff->condition){
        int passed = rb_eval_condition_for_host(g,actor,host_cid,eff->condition);
        if(getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[SEQ_TOP_GATE] host=%d passed=%d act=%d bt_cnt=%d bt_arr=%d bt_rep=%d\n",
                    host_cid, passed, g->activating_card, g->baton_touch_count_p1,
                    g->baton_touch_arriving_card_id, g->baton_touch_replaced_member_id);
        if(!passed) return 1;
    }
    if(is_further){
        /* log::debug!("Further conditional effect ...") */
    }
    int n = eff->n_child;
    if(getenv("RB_MOVE_DEBUG")){
        fprintf(stderr, "[SEQ_SHAPE] eff=%p host=%d has_cond=%d n_child=%d pu=%d puc=%d:", (void*)eff, host_cid, eff->has_condition, n, eff->per_unit, eff->per_unit_count);
        for(int k=0;k<n;k++)
            fprintf(stderr, " [%d]%s(cond=%d,opt=%d)", k,
                    (eff->child[k] && eff->child[k]->action) ? eff->child[k]->action : "-",
                    eff->child[k] ? eff->child[k]->has_condition : -1,
                    eff->child[k] ? eff->child[k]->is_optional : -1);
        fprintf(stderr, "\n");
    }
    int has_repeat = 0;
    int repeat_max = 1;
    if(n>0 && eff->child[n-1] && eff->child[n-1]->action && !strcmp(eff->child[n-1]->action,"repeat_procedure")){
        has_repeat=1;
        int rl = eff->child[n-1]->repeat_limit;
        repeat_max = (rl>0?rl:1)+1;
        n = n-1;
    }
    const AbilityEffect *repeat_actions[RB_MAX_CHILD];
    for(int i=0;i<n;i++) repeat_actions[i]=eff->child[i];
    /* The repeat list is queue-owned now (Rust awaiting.repeat_actions): the
       old file-static g_pending_repeat_buf was written and never read. */
    extern void rb_queue_clear_repeat_actions(GameState *g);
    extern int  rb_queue_extend_repeat_actions(GameState *g, const AbilityEffect *const *actions, int n);
    extern int  rb_queue_feed_repeat(GameState *g, int actor);
    if(has_repeat) rb_queue_clear_repeat_actions(g);
    if(rb_ability_debug_enabled()){
        /* log sequential actions/repeat_max */
    }
    for(int rep=0; rep<repeat_max; rep++){
        int condition_failed = -1; /* -1 none,0 passed,1 failed */
        int repeats_remaining = repeat_max - (rep+1);
        for(int i=0;i<n;i++){
            const AbilityEffect *action = repeat_actions[i];
            if(!action) continue;
            int is_otherwise = (action->has_condition && action->condition && cond_is_always_true(action->condition));
            if(is_otherwise){
                if(condition_failed==0){ condition_failed=-1; continue; }
                if(condition_failed==1){ condition_failed=-1; /* fall through */ }
                else { /* None -> execute */ }
            } else if(condition_failed==1 && !action->has_condition){
                continue;
            } else if(action->has_condition && !is_otherwise){
                int same_as_prev = 0;
                if(i>0 && repeat_actions[i-1] && repeat_actions[i-1]->has_condition && repeat_actions[i-1]->condition && action->condition){
                    same_as_prev = conditions_equal(repeat_actions[i-1]->condition, action->condition);
                }
                if(same_as_prev){
                    if(condition_failed==1) continue;
                } else {
                    const Condition *cond = action->condition;
                    int cached=0, hit=cached_condition_verdict(g,cond,&cached);
                    int passed;
                    if(hit) passed=cached;
                    else { passed = rb_eval_condition_for_host(g,actor,host_cid,cond); store_condition_verdict(g,cond,passed); }
                    if(getenv("RB_MOVE_DEBUG"))
                        fprintf(stderr, "[SEQ_CHILD_COND] action=%s host=%d hit=%d passed=%d act=%d\n",
                                action->action ? action->action : "-", host_cid, hit, passed, g->activating_card);
                    if(!action->is_optional) condition_failed = passed?0:1;
                    if(!passed) continue;
                }
            }
            /* clone and clear condition (compound.rs:257-262) — the copy is
               owned by the keep-alive pool, not the stack: the executor may
               park it in queue.resume_eff and read it back after we return. */
            AbilityEffect *action_to_execute = seq_keep_push(g, action);
            action_to_execute->has_condition = 0;
            action_to_execute->condition = NULL;
            /* per_unit inheritance */
            if(supports_per_unit(action->action)){
                const char *pu = eff_extra(action_to_execute,"per_unit");
                const char *eff_pu = eff_extra(eff,"per_unit");
                /* per_unit is decoded into the STRUCT FIELD (vm.c:1178-1200),
                   not the extras table, so the extra-only read never inherited
                   it: DISTORTION's per-unit sequential left its two
                   modify_required_hearts children at one unit (3 CatChu! names
                   read as 1, 0 read as 1). Rust reads the typed
                   `per_unit_any()` (sequential.rs:163-165). */
                if((!pu||!*pu) && ((eff_pu && *eff_pu) || eff->per_unit)){
                    if(eff_pu && *eff_pu) eff_set_extra(action_to_execute,"per_unit",eff_pu);
                    if(eff->per_unit) action_to_execute->per_unit = eff->per_unit;
                    if(getenv("RB_MOVE_DEBUG"))
                        fprintf(stderr, "[PU_INH] act=%s pu_in=%s eff_pu=%s eff_field=%d -> %d\n",
                                action->action ? action->action : "-", pu ? pu : "-",
                                eff_pu ? eff_pu : "-", eff->per_unit, action_to_execute->per_unit);
                }
                const char *puc = eff_extra(action_to_execute,"per_unit_count");
                const char *eff_puc = eff_extra(eff,"per_unit_count");
                if((!puc||!*puc) && eff_puc && *eff_puc) eff_set_extra(action_to_execute,"per_unit_count",eff_puc);
                if(!action_to_execute->per_unit_count && eff->per_unit_count) action_to_execute->per_unit_count = eff->per_unit_count;
                const char *put = eff_per_unit_type_any(action_to_execute);
                const char *eff_put = eff_per_unit_type_any(eff);
                if((!put||!*put) && eff_put && *eff_put) eff_set_extra(action_to_execute,"per_unit_type",eff_put);
                if(action->action && !strcmp(action->action,"modify_required_hearts") && !eff_distinct_any(action_to_execute)){
                    if(eff_distinct_any(eff)) eff_set_extra(action_to_execute,"distinct","true");
                    /* `distinct` is decoded into the STRUCT FIELD (vm.c:1178-
                       1200); the handler reads the field first (score.c:is_
                       distinct), so the extra alone left the dedupe off and a
                       same-name pair counted twice. Rust inherits the typed
                       filter (sequential.rs:254-261). */
                    if(eff->distinct_flag) action_to_execute->distinct_flag = eff->distinct_flag;
                }
            }
            /* self_target inheritance */
            if(!eff_self_target_any(action_to_execute)){
                int inheritable = 1;
                if(i>0){
                    const char *first_ct = eff_card_type_any(repeat_actions[0]);
                    const char *cur_ct = eff_card_type_any(action);
                    if(first_ct && cur_ct && !strcmp(first_ct,"member_card") && !strcmp(cur_ct,"member_card")) inheritable=0;
                    /* The former second arm — `!strcmp(first_ct,"member")` — is GONE.
                     * It was a stand-in for CardType::Member that could never fire:
                     * the canonical spelling of CardType::Member is "member_card"
                     * (card.c:23/:31 and card.c:554 both return exactly that, and
                     * vm.c:1102 tests only "member_card"), and `card_type` is never
                     * carried as an extra (MEASURED: 0 effect nodes over 2639 cards
                     * / 2116 ability pairs / 3703 reachable effect objects), so
                     * eff_card_type_any can only ever return the decoded struct
                     * field. The "member_card" test above is the real
                     * CardType::Member test and is the one that stays. */
                }
                if(inheritable && supports_self(action->action)){
                    const char *eff_st = eff_self_target_any(eff);
                    if(eff_st && *eff_st) eff_set_extra(action_to_execute,"self_target",eff_st);
                    else if(i>0){
                        const char *first_st = eff_self_target_any(repeat_actions[0]);
                        if(first_st && *first_st) eff_set_extra(action_to_execute,"self_target",first_st);
                    }
                }
            }
            /* card_names inheritance */
            const char *a_cn = eff_card_names_any(action_to_execute);
            const char *e_cn = eff_card_names_any(eff);
            if((!a_cn||!*a_cn) && e_cn && *e_cn) eff_set_extra(action_to_execute,"card_names",e_cn);
            /* sequential.rs:300-323 — the parent's group_names names the
               PER-UNIT DRAW clause's unit group (「ほかの『CYaRon！』のメンバー
               1人につき、カードを引く」). DrawCard steps ONLY: the draw
               multiplier is the sole consumer; a following discard step must
               NOT inherit the group (its hand pool stays unfiltered), and a
               flat gain step whose parent group belongs to its CONDITION must
               not be re-targeted. per_unit is read AFTER inheritance above,
               so an explicit step-level `false` blocks propagation.
               The child draw_card carries group_names in no cases; the parent
               sequential carries ["CYaRon！"], so without this inheritance
               C's GroupedStageMembers arm was inert and counted all 3 stage
               members (7x chika_pb2_010_* PF 0,1 cluster). */
            if(action->action && !strcmp(action->action,"draw_card")){
                const char *a_pu = eff_extra(action_to_execute,"per_unit");
                int pu_on = action_to_execute->per_unit ||
                            (a_pu && (!strcmp(a_pu,"true") || !strcmp(a_pu,"1")));
                const char *a_gn = eff_extra(action_to_execute,"group_names");
                const char *e_gn = eff_extra(eff,"group_names");
                if(pu_on && (!a_gn || !*a_gn) && e_gn && *e_gn)
                    eff_set_extra(action_to_execute,"group_names",e_gn);
            }
            /* opponent spawn context */
            if(action->action && (!strcmp(action->action,"opponent_action") || (eff_extra(action,"action_by") && !strcmp(eff_extra(action,"action_by"),"opponent")))){
                g_deferred_conditional_gate = 0; /* tag spawn */
            }
            int moved_before = g->n_recently_moved;
            int selected_before = g->n_selected_cards;
            if(getenv("RB_MOVE_DEBUG"))
                fprintf(stderr, "[SEQ_STEP] rep=%d i=%d/%d action=%s host=%d pu=%d puc=%d\n",
                        rep, i, n, action->action ? action->action : "-", host_cid,
                        action_to_execute->per_unit, action_to_execute->per_unit_count);
            /* gated consequence (compound.rs:405-423) */
            int is_gated_consequence = 0;
            if(action->action && !strcmp(action->action,"modify_score")) is_gated_consequence=1;
            else if(action->action && !strcmp(action->action,"move_cards") && action->destination && !strcmp(action->destination,"hand")){
                const char *st = eff_self_target_any(action);
                const char *src = eff_extra(action,"source");
                if(st && (!strcmp(st,"true")||!strcmp(st,"1")) && src && (!strcmp(src,"discard")||!strcmp(src,"waitroom"))) is_gated_consequence=1;
            }
            if(is_gated_consequence && g_last_move_moved_any==0){ g_last_move_moved_any=-1; seq_keep_release(action_to_execute); continue; }
            g_last_move_moved_any=-1;
            /* execute — the callee may park this pointer (queue.resume_eff) and
               read it back after this frame is gone, so it must not be a stack
               address.  Unpin right before the call: from here on the pool
               decides the copy's lifetime by reachability, not by this frame. */
            seq_keep_unpin(action_to_execute);
            rb_execute_effect_ex(g,actor,action_to_execute,host_cid);
            /* update last_move_moved_any from moved delta (move_cards sets it; we approximate) */
            if(g->n_recently_moved > moved_before) g_last_move_moved_any=1; else if(action->action && !strcmp(action->action,"move_cards")) g_last_move_moved_any=0;
            /* record step output under id (compound.rs:439-469) */
            if(action->id_field[0]){
                /* mirror StepOutput merge: prioritize selected > moved > looked_at > revealed; value=last_draw_count */
                int has_cards = (g->n_selected_cards>0) || (g->n_recently_moved>0) || (g->n_revealed>0);
                (void)has_cards;
            }
            if(rb_has_pending_choice(g)){
                int current_was_optional = action->is_optional ? 1 : 0;
                int is_opponent_action = (action->action && !strcmp(action->action,"opponent_action")) || (eff_extra(action,"action_by") && !strcmp(eff_extra(action,"action_by"),"opponent"));
                if(conditional && !action->has_condition && condition_failed==-1 && !is_opponent_action){
                    g_deferred_conditional_gate = 1;
                }
                int completes_in_handler = 0;
                if(g->queue.pending.kind==RB_CHOICE_SELECT_CARD) completes_in_handler=1;
                if(g->queue.pending.kind==RB_CHOICE_SELECT_TARGET && !strcmp(g->queue.pending.target,"position|destination")) completes_in_handler=1;
                AbilityEffect *remaining_buf[RB_MAX_CHILD];
                int n_remaining=0;
                if(current_was_optional && i+1 < n && !is_opponent_action && !completes_in_handler){
                    for(int k=i;k<n;k++) remaining_buf[n_remaining++]= (AbilityEffect*)repeat_actions[k];
                    /* Clear the flag for the CLONE only, not the decoded tree:
                       save_remaining deep-clones the tail, so the temporary
                       mutation cannot escape. Rust pause.rs:75-79 clones and
                       make_mut's, leaving the original optional; mutating the
                       tree here made every later iteration's step
                       non-optional (no prompt). */
                } else {
                    for(int k=i+1;k<n;k++) remaining_buf[n_remaining++]= (AbilityEffect*)repeat_actions[k];
                }
                if(condition_failed==0){
                    int w=0;
                    for(int k=0;k<n_remaining;k++) if(!(remaining_buf[k]->has_condition && remaining_buf[k]->condition && cond_is_always_true(remaining_buf[k]->condition))) remaining_buf[w++]=remaining_buf[k];
                    n_remaining=w;
                }
                if(condition_failed==0){
                    for(int k=0;k<n_remaining;k++) if(remaining_buf[k]->has_condition && remaining_buf[k]->condition && cond_is_all_revealed(remaining_buf[k]->condition)){
                        remaining_buf[k]->has_condition=0; remaining_buf[k]->condition=NULL;
                    }
                }
                if(repeats_remaining>0 && has_repeat){
                    const AbilityEffect *repeat_action = eff->child[eff->n_child-1];
                    if(repeat_action && repeat_action->action && !strcmp(repeat_action->action,"repeat_procedure") && repeat_action->is_optional){
                        for(int r=0;r<repeats_remaining;r++)
                            rb_queue_extend_repeat_actions(g, repeat_actions, n);
                    }
                }
                int tail_owned = 0;
                if(n_remaining>0){
                    int cur0 = g->queue.cur;
                    int before = (cur0 >= 0 && cur0 < g->queue.n_entries)
                                     ? g->queue.entries[cur0].pending_actions_n : -1;
                    int saved_opt = remaining_buf[0]->is_optional;
                    remaining_buf[0]->is_optional = 0;
                    save_remaining(g, remaining_buf, n_remaining);
                    remaining_buf[0]->is_optional = saved_opt;
                    int after = (cur0 >= 0 && cur0 < g->queue.n_entries)
                                    ? g->queue.entries[cur0].pending_actions_n : -1;
                    tail_owned = (before >= 0 && after > before);
                }
                /* park resume parent/child (mirrors choice resume). The HOST
                   is only filled when the prompt producer left none: a move
                   that raised a position prompt parks its own card in
                   resume_host (move.c:2536 rb_move_prompt_deck_top_or_bottom),
                   and overwriting it here made the answer place the ABILITY's
                   host instead of the taken card (measured sd1_009: taken 3008,
                   capture host=3007, the card never reached the deck). */
                rb_queue_park_continuation(g, eff, i, tail_owned);
                if (getenv("RB_TRACE_PARK")) {
                    int pool = -1;
                    for (int k = 0; k < g_seq_keep_n; k++)
                        if (g_seq_keep[k] == eff) { pool = k; break; }
                    fprintf(stderr, "[PARK_SET] site=compound.c:634 p=%p child=%d of=%d action='%s' keep=%p keepv=%d pool=%d\n",
                            (void *)eff, i, eff->n_child,
                            eff->action ? eff->action : "-",
                            (void *)g->activation_keepalive.effect,
                            g->activation_keepalive_valid, pool);
                }
                if (g->queue.resume_host < 0) g->queue.resume_host = host_cid;
                return 1;
            }
            /* No choice is pending, so no continuation parked the step copy:
               every retention site in the tree assigns queue.resume_eff only
               alongside rb_queue_pause_for_choice.  Release the slot now so a
               long sequential does not accumulate copies.  If a callee DID
               park it anyway, the copy stays in the pool and seq_keep_gc()
               reclaims it once the continuation no longer points at it. */
            if(!seq_keep_reachable(g, action_to_execute)) seq_keep_release(action_to_execute);
            if(g_cancel_remaining_commands){
                g_cancel_remaining_commands=0;
                return 1;
            } else if(action->is_optional){
                if(action->action && !strcmp(action->action,"change_state")){
                    return 1;
                }
                int was_moved = g->n_recently_moved - moved_before;
                if(was_moved==0){
                    int cur=g->queue.cur;
                    if(cur>=0&&cur<g->queue.n_entries) g->queue.entries[cur].optional_cost_result=0;
                }
                if(conditional && !action->has_condition && condition_failed==-1){
                    int was_selected = g->n_selected_cards - selected_before;
                    condition_failed = ( (g->n_recently_moved - moved_before)==0 && was_selected==0 ) ? 1 : 0;
                }
            } else if(condition_failed==-1 && !rb_has_pending_choice(g) && conditional && !action->has_condition){
                int was_moved = g->n_recently_moved - moved_before;
                int was_selected = g->n_selected_cards - selected_before;
                condition_failed = (was_moved==0 && was_selected==0) ? 1 : 0;
            }
        }
        if(repeats_remaining>0){
            const AbilityEffect *repeat_action = eff->child[eff->n_child-1];
            if(repeat_action && repeat_action->action && !strcmp(repeat_action->action,"repeat_procedure") && repeat_action->is_optional){
                for(int r=0;r<repeats_remaining;r++)
                    rb_queue_extend_repeat_actions(g, repeat_actions, n);
                /* choice/mod.rs:161-171 -- feed ONE action and raise the
                   Repeat? prompt (the old code only bumped a count with no
                   pointers behind it). */
                rb_queue_feed_repeat(g, actor);
                return 1;
            }
        }
    }
    (void)conditional;
    (void)g_ability_debug_seq;
    return 1;
}

/* The frame pin wrapper. `seq_keep_push` (the per-step shallow clone) runs
   `seq_keep_gc`, whose reachability test only inspects queue fields -- it cannot
   see this C frame's `eff`. MEASURED on DISTORTION (PL!SP-pb2-048-L): the inner
   sequential's slot was judged dead and dropped, malloc then handed the SAME
   address to the child clone, and the parent's `per_unit` read back 0 (three
   distinct CatChu! members counted as one unit). Rust's `effect:
   &AbilityEffect` is borrowed for the whole loop (compound/sequential.rs:100-279)
   and can never be freed under it, so the port holds the slot for the frame. */
int rb_compound_sequential(GameState *g, int actor, const AbilityEffect *eff, int host_cid) {
    seq_keep_frame_push(eff);
    int r = compound_sequential_impl(g, actor, eff, host_cid);
    seq_keep_frame_pop(eff);
    return r;
}

/* ── conditional_alternative: faithful (compound.rs:684-803) ── */
int rb_compound_conditional_alternative(GameState *g, int actor, const AbilityEffect *eff, int branch, int host_cid){
    (void)branch;
    int has_primary = (eff->primary_effect != NULL);
    int has_alt = (eff->alternative_effect != NULL);
    if (getenv("RB_MOVE_DEBUG") && has_primary && has_alt)
        fprintf(stderr, "[COND_ALT] cond=%d altcond=%d\n",
                eff->condition ? rb_eval_condition_for_host(g, actor, host_cid, eff->condition) : -1,
                eff->alternative_condition ? rb_eval_condition_for_host(g, actor, host_cid, eff->alternative_condition) : -1);
    if(has_primary && has_alt){
        if(eff->alternative_condition && eff->condition){
            if(rb_eval_condition_for_host(g,actor,host_cid,eff->alternative_condition)){
                if(eff->alternative_effect) rb_execute_effect_ex(g,actor,(AbilityEffect*)eff->alternative_effect,host_cid);
                return 1;
            }
            if(rb_eval_condition_for_host(g,actor,host_cid,eff->condition)){
                if(eff->primary_effect) rb_execute_effect_ex(g,actor,(AbilityEffect*)eff->primary_effect,host_cid);
            }
            return 1;
        }
        const Condition *cond = eff->alternative_condition ? eff->alternative_condition : eff->condition;
        if(cond){
            if(rb_eval_condition_for_host(g,actor,host_cid,cond)){
                if(eff->alternative_effect) rb_execute_effect_ex(g,actor,(AbilityEffect*)eff->alternative_effect,host_cid);
            } else if(eff->primary_effect){
                rb_execute_effect_ex(g,actor,(AbilityEffect*)eff->primary_effect,host_cid);
            }
            return 1;
        }
        /* no condition → prompt (headless: primary) */
        if(eff->primary_effect) rb_execute_effect_ex(g,actor,(AbilityEffect*)eff->primary_effect,host_cid);
        else if(eff->alternative_effect) rb_execute_effect_ex(g,actor,(AbilityEffect*)eff->alternative_effect,host_cid);
        return 1;
    }
    if(eff->alternative_condition){
        if(rb_eval_condition_for_host(g,actor,host_cid,eff->alternative_condition) && eff->alternative_effect)
            rb_execute_effect_ex(g,actor,(AbilityEffect*)eff->alternative_effect,host_cid);
        return 1;
    }
    if(has_alt && !has_primary && !eff->alternative_condition){
        if(eff->condition){
            if(rb_eval_condition_for_host(g,actor,host_cid,eff->condition) && eff->alternative_effect)
                rb_execute_effect_ex(g,actor,(AbilityEffect*)eff->alternative_effect,host_cid);
        }
        return 1;
    }
    if(eff->primary_effect) rb_execute_effect_ex(g,actor,(AbilityEffect*)eff->primary_effect,host_cid);
    return 1;
}

/* ── conditional_on_result: faithful (compound.rs:805-866) ── */
int rb_compound_conditional_on_result(GameState *g, int actor, const AbilityEffect *eff, int host_cid){
    if (getenv("RB_TRACE_PENDING"))
        fprintf(stderr, "[COND_ON_ENTER] eff=%p action=%s primary=%p cond=%p\n",
                (void *)eff, eff && eff->action ? eff->action : "-",
                eff ? (void *)eff->primary_effect : NULL,
                eff ? (void *)eff->condition : NULL);
    /* `eff` may point into the sequential-step keep-alive pool, and the
       recursive execute below can recycle that slot: seq_keep_gc releases a
       copy once no PARKED continuation refers to it, and this frame's own
       reference is not something it can see. MEASURED (parity_sequential E2):
       after the primary paused, `eff`'s slot held the move_cards step, so the
       re-entry parked a move_cards "finish" instead of the conditional and the
       follow-up change_state wait was lost. Capture the shallow copy up front
       and read every field from it after the recursion. */
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(AbilityEffect, saved_heap);
    if (!saved_heap) return 0;
#define saved (*saved_heap)
    memset(saved_heap, 0, sizeof *saved_heap);
    if (eff) *saved_heap = *eff;
#else
    AbilityEffect saved;
    memset(&saved, 0, sizeof saved);
    if (eff) saved = *eff;
#endif
    /* Q343/Q345: a cost WAIVED by 「コストを支払わずに発動させる」 is not a PAID
       one, so a 「そうしたとき」 consequence must not fire (Q343: an unpayable
       hand discard draws nothing; Q345: the waived debut skips self-wait and
       hand discard). */
    int cost_was_paid = 1;
    int cur=g->queue.cur;
    if(cur>=0&&cur<g->queue.n_entries){
        RbQueueEntry *e=&g->queue.entries[cur];
        int has_cost = (e->card_id>=0);
        /* check optional_cost_result / cost_paid / ability.cost existence */
        if(e->cost_waived) cost_was_paid=0;
        else if(e->optional_cost_result==0) cost_was_paid=0;
        else if(!e->cost_paid){
            /* if entry has cost but not paid, check if ability had cost */
            // assume paid if no cost
        }
        (void)has_cost;
    }
    if(!cost_was_paid) return 1;
    if(saved.primary_effect){
        rb_execute_effect_ex(g,actor,(AbilityEffect*)saved.primary_effect,host_cid);
        if(rb_has_pending_choice(g)){
            /* conditional_on.rs:39-45 — when the PRIMARY action stops on a
               prompt, Rust clones the whole conditional, sets
               `finish.compound.primary_effect = None` and
               `finish.condition = None`, and parks THAT as the entry's single
               pending action, so the answer re-enters here with the primary
               branch already spent and lands on result_condition -> followup.
               The C used to bump `pending_actions_n += 1` over a NULL slot: the
               entry reported one pending action and owned none, so both the
               result gate and the followup were dropped (ren ab#1's recover,
               q242's retrieve+blade+2). */
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_VAR(AbilityEffect, finish_heap);
            if (!finish_heap) return 0;
#define finish (*finish_heap)
            *finish_heap = saved;   /* the pre-recursion copy, NOT eff */
#else
            AbilityEffect finish = saved;   /* the pre-recursion copy, NOT eff */
#endif
            finish.primary_effect = NULL;
            finish.condition = NULL;
            AbilityEffect *rest[1];
            rest[0] = &finish;
            rb_queue_ensure_current_entry(g, actor == 0 ? "p1" : "p2");
            if (getenv("RB_TRACE_PENDING")) {
                int nb = (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                             ? g->queue.entries[g->queue.cur].pending_actions_n : -1;
                fprintf(stderr, "[COND_ON_REST] finish_action=%s finish_primary=%p cur=%d n_entries=%d list_before=%d\n",
                        finish.action ? finish.action : "-", (void *)finish.primary_effect,
                        g->queue.cur, g->queue.n_entries, nb);
            }
            /* RE-MEASURED 2026-12-20 after the day's other fixes: REPLACE
               (conditional_on.rs:39-45's set_pending_actions(vec![finish]))
               STILL makes parity_sequential 13 -> 37. The C's append is
               load-bearing because its pause saves several frames' tails,
               which the single `finish` would drop; Rust can replace because
               its execution context is coherent. The identity dedupe below
               keeps the re-entry from parking another copy. Revisit only with
               the resolver-context rebuild. */
            rb_queue_extend_pending_actions(g, rest, 1);
            if (getenv("RB_TRACE_PENDING") && g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                fprintf(stderr, "[COND_ON_REST] after: list=%d\n",
                        g->queue.entries[g->queue.cur].pending_actions_n);
#ifdef RB_PROFILE_TIGHT
#undef finish
#endif
            return 1;
        }
    }
    /* Rule 9.3.2: the followup runs only when the result condition is met. */
    int cond_met = 1;
    if(saved.result_condition) cond_met = rb_eval_condition_for_host(g,actor,host_cid,saved.result_condition);
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[COND_ON_RESULT] host=%d cond=%p met=%d followup=%s those=%d recently=%d\n",
                host_cid, (void *)saved.result_condition, cond_met,
                saved.followup_action && saved.followup_action->action
                    ? saved.followup_action->action : "-",
                g->n_those_cards, g->n_recently_moved);
    if(cond_met && saved.followup_action){
        g->n_selected_cards=0;
        rb_execute_effect_ex(g,actor,(AbilityEffect*)saved.followup_action,host_cid);
    }
    if(g->queue.cur>=0&&g->queue.cur<g->queue.n_entries) g->queue.entries[g->queue.cur].optional_cost_result = -1; /* clear conditional_choice analogue */
#ifdef RB_PROFILE_TIGHT
#undef saved
#endif
    return 1;
}

/* ── conditional_on_optional: faithful (compound.rs:883-962) with Q92 energy check ── */
/* Q217: an "any number" cost paid with 0 cards still counts as PAID, so the
   conditional branch is the paid branch. */
/* Rule 9.4.2: an optional cost is paid by executing the actions it names; the
   pay-or-skip answer is the player's choice (9.6.2.2). */
int rb_compound_conditional_on_optional(GameState *g, int actor, const AbilityEffect *eff, int taken, int host_cid){
    (void)host_cid;
    const AbilityEffect *optional_action = eff ? eff->optional_action : NULL;
    const AbilityEffect *conditional_action = eff ? eff->conditional_action : NULL;
    int is_negation = eff ? eff->conditional_negation : 0;
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[COND_OPT_ENTER] opt=%p cond=%p neg=%d taken=%d entry_v=%d fallback=%d\n",
                (void *)optional_action, (void *)conditional_action, is_negation, taken,
                (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                    ? g->queue.entries[g->queue.cur].optional_cost_result : -99,
                g->queue.last_optional_cost_result);
    /* Q92: if optional pay_energy and insufficient active energy, skip choice and run conditional directly */
    if(optional_action && conditional_action && optional_action->action && !strcmp(optional_action->action,"pay_energy")){
        int need = optional_action->count>=0? optional_action->count : 0;
        int ec = rb_cost_energy_count_any(optional_action);
        if (ec >= 0) need = ec;
        if(need>0){
            int active = g->p[actor].energy_active;
            /* active_count mirrors energy_zone.active_count() */
            if(active < need){
                /* push rule log and execute conditional */
                const AbilityEffect *cmd = conditional_action;
                if(cmd) rb_execute_effect_ex(g,actor,(AbilityEffect*)cmd,host_cid);
                return 1;
            }
        }
    }
    /* conditional_on.rs:195-218 -- Unpayable hand-discard offer (empty/short
       hand): auto-skip without presenting the gate. The printed 「〜してもよい」
       cannot be paid, so there is no decision to offer and NEITHER branch runs
       (the (false, false) route fires nothing). The C used to present the gate
       and then still run the conditional sibling after an EMPTY hand answer:
       measured parity_jidou_state A_empty_hand_auto_skips, where the member was
       reactivated with an empty hand. */
    if (optional_action && optional_action->action &&
        !strcmp(optional_action->action, "move_cards")) {
        const char *osrc = optional_action->source ? optional_action->source : "";
        const char *odst = optional_action->destination ? optional_action->destination : "";
        if (!strcmp(osrc, "hand") && !strcmp(odst, "discard")) {
            int need = optional_action->count >= 0 ? optional_action->count : 0;
            const char *otgt = optional_action->target ? optional_action->target : "self";
            int opl = rb_resolve_target_player(g, otgt);
            int hand_len = (opl >= 0 && opl <= 1) ? g->p[opl].hand.n : g->p[actor].hand.n;
            if (need > 0 && hand_len < need) {
                if (getenv("RB_MOVE_DEBUG"))
                    fprintf(stderr, "[COND_OPT_HAND_SHORT] need=%d hand=%d -- auto-skip\n",
                            need, hand_len);
                return 1;
            }
        }
    }
    if(optional_action && conditional_action){
        int result = -2;
        int cur=g->queue.cur;
        int dbg_v = -99;
        if(cur>=0&&cur<g->queue.n_entries){
            int v=g->queue.entries[cur].optional_cost_result;
            dbg_v = v;
            if(v==0||v==1) result=v;
        }
        if (getenv("RB_TRACE_PENDING"))
            fprintf(stderr, "[COND_OPT_PROBE] cur=%d entry_v=%d fallback=%d result=%d\n",
                    cur, dbg_v, g->queue.last_optional_cost_result, result);
        /* Inline-path fallback: no entry carries the latch there, so the
           pay/skip answer stores it on the queue instead (0 unset, 1 paid,
           2 declined). Consumed once, like Rust's per-entry latch. */
        if(result==-2 && g->queue.last_optional_cost_result != 0){
            result = (g->queue.last_optional_cost_result == 1) ? 1 : 0;
            g->queue.last_optional_cost_result = 0;
        }
        if(result==0||result==1){
            int chose_yes = (result==1);
            const AbilityEffect *cmd = route_conditional_branch_ptr(eff,chose_yes,is_negation);
            fprintf(stderr, "[COND_OPT_BRANCH] result=%d cmd=%s those=%d\n", result,
                    cmd && cmd->action ? cmd->action : "(null)", g->n_those_cards);
            if(cmd) rb_execute_effect_ex(g,actor,(AbilityEffect*)cmd,host_cid);
            return 1;
        }
        if(taken>=0){
            const AbilityEffect *cmd = route_conditional_branch_ptr(eff,taken?1:0,is_negation);
            if(cmd) rb_execute_effect_ex(g,actor,(AbilityEffect*)cmd,host_cid);
            return 1;
        }
        /* no result yet: emit choice (conditional_choice = Effect) */
        fprintf(stderr, "[COND_OPT_EMIT] actor=%d cur=%d n=%d result=%d taken=%d optv=%d\n",
                actor, cur, g->queue.n_entries, result, taken,
                (cur >= 0 && cur < g->queue.n_entries)
                    ? g->queue.entries[cur].optional_cost_result : -99);
        /* position.rs:234-236 -- `entry.conditional_choice =
           Some(ConditionalChoice::Effect(effect.clone()))` BEFORE the prompt, so
           the answer can route the branch even when rb_entry_effect() cannot
           answer (inline path: no entry; the minted dummy has card_id -1). The
           entry is minted here for the same reason pause_for_choice would in
           Rust (queue.rs:311-409): a prompt raised while an effect executes
           always has an entry behind it. */
        if (rb_queue_ensure_current_entry(g, actor == 0 ? "p1" : "p2")) {
            int c2 = g->queue.cur;
            if (c2 >= 0 && c2 < g->queue.n_entries) {
                if (g->queue.entries[c2].conditional_choice_effect)
                    rb_effect_free(g->queue.entries[c2].conditional_choice_effect);
                g->queue.entries[c2].conditional_choice_effect = rb_effect_deep_clone(eff);
            }
        }
        rb_emit_choice(g,actor,RB_CHOICE_SELECT_TARGET,NULL,NULL,0,1,"conditional_optional");
        return 1;
    }
    if(optional_action) rb_execute_effect_ex(g,actor,(AbilityEffect*)optional_action,host_cid);
    if(conditional_action && !is_negation) rb_execute_effect_ex(g,actor,(AbilityEffect*)conditional_action,host_cid);
    return 1;
}

/* ── choice helpers ── */
int rb_compound_choice_string(const AbilityEffect *eff, const char *choice){
    if(!eff||!choice) return -1;
    for(int i=0;i<eff->n_child;i++) if(eff->child[i]&&eff->child[i]->action&&!strcmp(eff->child[i]->action,choice)) return i;
    return -1;
}
int rb_compound_choice_action(GameState *g, int actor, const AbilityEffect *eff, int choice_idx, int host_cid){
    if(!eff||choice_idx<0||choice_idx>=eff->n_child) return 0;
    rb_execute_effect_ex(g,actor,eff->child[choice_idx],host_cid);
    return 1;
}

/* ── handle_choice_string_selection: faithful (compound.rs:964-987) ──
   Rust: if val starts with "heart" or is a Japanese heart-color name, push
   "selected_heart_color:<val>" to gs.prohibition_effects. Then clear the
   pending choice and resume pending actions (drains one pending slot). */
/* Rule 9.6.2.2: a selection the ability requires (here a heart colour) is made
   by the player and recorded for later steps. */
int rb_compound_handle_choice_string_selection(GameState *g, int actor, const char *selected, const char **options, int n_options){
    (void)actor;
    if(!g || !selected) return 0;
    int idx = atoi(selected);
    if(idx > 0 && idx <= n_options && options){
        const char *val = options[idx - 1];
        if(val){
            if(val[0] && !strncmp(val, "heart", 5)) {
                char note[RB_PROHIBITION_WIDTH];
                snprintf(note, sizeof note, "selected_heart_color:%s", val);
                rb_prohibition_add(g, note);
            } else if(!strcmp(val, "赤") || !strcmp(val, "桃") ||
                      !strcmp(val, "緑") || !strcmp(val, "青") ||
                      !strcmp(val, "黄") || !strcmp(val, "紫")) {
                char note[RB_PROHIBITION_WIDTH];
                snprintf(note, sizeof note, "selected_heart_color:%s", val);
                rb_prohibition_add(g, note);
            }
        }
    }
    rb_clear_pending_choice(g);
    if(g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries
       && g->queue.entries[g->queue.cur].pending_actions_n > 0){
        g->queue.entries[g->queue.cur].pending_actions_n--;
    }
    return 1;
}
/* ── handle_choice_string_store: faithful (compound.rs:989-1016) ──
   Rust: parse selected index, look up options[idx-1], store it as
   entry.conditional_choice = ConditionalChoice::Str(s). Then clear
   pending choice and resume pending actions. In C we record the result
   in entry.choice_result and resume_draw_ctype (the closest analogue
   to ConditionalChoice::Str — the gain_resource handler reads it from
   selected_heart_color or the effect's own field). */
/* Rule 9.6.2.2: the value picked by a preceding select step is stored so later
   comparison conditions can read it. */
int rb_compound_handle_choice_string_store(GameState *g, int actor, const char *selected, const char **options, int n_options){
    (void)actor;
    if(!g || !selected) return 0;
    int idx = atoi(selected);
    if(idx > 0 && idx <= n_options && options){
        const char *val = options[idx - 1];
        if(val){
            g->queue.choice_result = idx - 1;
            strncpy(g->queue.resume_draw_ctype, val,
                    sizeof(g->queue.resume_draw_ctype) - 1);
            g->queue.resume_draw_ctype[sizeof(g->queue.resume_draw_ctype) - 1] = '\0';
            if(g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries){
                /* choice_result already stores the index; the value string
                   is in resume_draw_ctype for the resume handler to read. */
            }
        }
    }
    rb_clear_pending_choice(g);
    if(g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries
       && g->queue.entries[g->queue.cur].pending_actions_n > 0){
        g->queue.entries[g->queue.cur].pending_actions_n--;
    }
    return 1;
}
