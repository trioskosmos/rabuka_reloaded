/* resolver.c  Efaithful C port of engine/src/ability/resolver.rs
   AbilityResolver orchestrator: use-limit, cost payment, condition gating,
   keyword checks, pending-choice routing, and modify_cost folding.

   The Rust AbilityResolver is a per-resolution holder of transient state
   (pending_choice, selected_cards, etc.). The C engine keeps most of that
   persistent state in GameState (queue, selected_cards, etc.) and threads
   host_cid explicitly. The C AbilityResolver globals here mirror only the
   resolver-only transient bits (condition_cache string hash, last_offered_sig,
   current_ability bookkeeping) that GameState does not already carry.

   Parity notes are tagged with the Rust line or § they mirror so a
   future auditor can diff directly against resolver.rs.
*/

#include "rabuka_internal.h"
#include <string.h>
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>
char *rb_strdup2(const char *s);

/* ── Owned dynamic vectors (Track F) ─────────────────────────────────────────
   See include/rabuka.h. Every zeroed struct is valid. Allocation failure is
   loud ([ALLOC_FAIL] + abort), never a silent truncation. */
static void rb_vec_oom(const char *kind, int need, int cap) {
    fprintf(stderr, "[ALLOC_FAIL] %s need=%d cap=%d\n", kind, need, cap);
    abort();
}

void rb_i16vec_reserve(RbI16Vec *a, int need) {
    if (!a || need <= a->cap) return;
    int cap = a->cap > 0 ? a->cap : 8;
    while (cap < need) {
        if (cap > (1 << 28)) rb_vec_oom("RbI16Vec", need, cap);
        cap *= 2;
    }
    if (cap < 8) cap = 8;
    int16_t *p = (int16_t *)realloc(a->v, (size_t)cap * sizeof(*p));
    if (!p) rb_vec_oom("RbI16Vec", need, cap);
    a->v = p;
    a->cap = cap;
}

void rb_i16vec_clear(RbI16Vec *a) {
    if (a) a->n = 0;
}

void rb_i16vec_free(RbI16Vec *a) {
    if (!a) return;
    free(a->v);
    a->v = NULL;
    a->n = 0;
    a->cap = 0;
}

void rb_i16vec_push(RbI16Vec *a, int value) {
    if (!a) return;
    rb_i16vec_reserve(a, a->n + 1);
    a->v[a->n++] = (int16_t)value;
}

void rb_i16vec_assign(RbI16Vec *a, const int16_t *src, int n) {
    if (!a) return;
    if (n < 0) n = 0;
    a->n = 0;
    if (n == 0 || !src) return;
    rb_i16vec_reserve(a, n);
    memcpy(a->v, src, (size_t)n * sizeof(*a->v));
    a->n = n;
}

void rb_i16vec_assign_int(RbI16Vec *a, const int *src, int n) {
    if (!a) return;
    if (n < 0) n = 0;
    a->n = 0;
    if (n == 0 || !src) return;
    rb_i16vec_reserve(a, n);
    for (int i = 0; i < n; i++) a->v[i] = (int16_t)src[i];
    a->n = n;
}

void rb_i16vec_copy(RbI16Vec *dst, const RbI16Vec *src) {
    if (!dst || !src || dst == src) return;
    rb_i16vec_assign(dst, src->v, src->n);
}

void rb_strvec_reserve(RbStrVec *a, int need) {
    if (!a || need <= a->cap) return;
    int cap = a->cap > 0 ? a->cap : 8;
    while (cap < need) {
        if (cap > (1 << 28)) rb_vec_oom("RbStrVec", need, cap);
        cap *= 2;
    }
    if (cap < 8) cap = 8;
    char **p = (char **)realloc(a->v, (size_t)cap * sizeof(*p));
    if (!p) rb_vec_oom("RbStrVec", need, cap);
    a->v = p;
    a->cap = cap;
}

void rb_strvec_clear(RbStrVec *a) {
    if (!a) return;
    for (int i = 0; i < a->n; i++) {
        free(a->v[i]);
        a->v[i] = NULL;
    }
    a->n = 0;
}

void rb_strvec_free(RbStrVec *a) {
    if (!a) return;
    rb_strvec_clear(a);
    free(a->v);
    a->v = NULL;
    a->cap = 0;
}

void rb_strvec_push_dup(RbStrVec *a, const char *s) {
    if (!a) return;
    if (!s) s = "";
    size_t len = strlen(s) + 1;
    char *copy = (char *)malloc(len);
    if (!copy) rb_vec_oom("RbStrVec string", (int)len, a->cap);
    memcpy(copy, s, len);
    rb_strvec_reserve(a, a->n + 1);
    a->v[a->n++] = copy;
}

void rb_strvec_copy(RbStrVec *dst, const RbStrVec *src) {
    if (!dst || !src || dst == src) return;
    rb_strvec_clear(dst);
    for (int i = 0; i < src->n; i++) rb_strvec_push_dup(dst, src->v[i]);
}

/* Non-owning AbilityEffect* view vectors (resolver.awaiting). P2 step 7: the
   GameState.effect_arena owns every element, so clear/free only drop the
   pointer list (freeing an element here would double-free against the arena). */
void rb_effectptrvec_clear(RbEffectPtrVec *a) {
    if (!a) return;
    for (int i = 0; i < a->n; i++) a->v[i] = NULL;
    a->n = 0;
}

void rb_effectptrvec_free(RbEffectPtrVec *a) {
    if (!a) return;
    rb_effectptrvec_clear(a);
    free(a->v);
    a->v = NULL;
    a->cap = 0;
}

int rb_effectptrvec_reserve(RbEffectPtrVec *a, int need) {
    if (!a || need < 0) return 0;
    if (need <= a->cap) return 1;
    int c = a->cap > 0 ? a->cap : 8;
    while (c < need) {
        if (c > (1 << 29)) return 0;
        c *= 2;
    }
    AbilityEffect **p = (AbilityEffect **)realloc(a->v, (size_t)c * sizeof(*p));
    if (!p) return 0;
    for (int i = a->cap; i < c; i++) p[i] = NULL;
    a->v = p;
    a->cap = c;
    return 1;
}

/* Resolver scalar defaults (shared by reset/free/move). */
static void resolver_state_defaults(RbResolverState *r) {
    r->carried.last_move_moved_any = -1;
    r->carried.order_player = -1;
    r->carried.order_actor = -1;
    r->look.look_owner = -1;
    r->draw.self_id = -1;
    r->carried.both_activation_pending_self = 0;
    r->carried.both_activation_spent = 0;
}

/* ── R3f inline per-resolution resolver state ──
   One storage location per resolution; list storage is heap-owned by the
   resolver (RbI16Vec/RbStrVec). Rust's `Option<Box<AbilityResolver>>`
   (turn/actions/mod.rs:1707-1716,1884) is created once per ability resolution
   and moved into its queue entry; C does the same by embedding RbResolverState
   in RbQueueEntry and moving g->inline_resolver on the first push
   (rb_resolver_handoff_to_entry). */
/* P2 step 6: single owner for the decoded ability trees a parked continuation
   points into. activation_act is a plain wrapper (free(), never
   rb_effect_free()); activation and cont own their cost/effect subtrees.
   P2 step 7: the awaiting pointer vectors are non-owning views into
   GameState.effect_arena, so reset/free only release their pointer arrays. */
static void resolver_trees_clear(RbResolverTrees *t) {
    if (!t) return;
    if (t->activation_valid) {
        rb_free_ability(&t->activation);
        t->activation_valid = 0;
    }
    if (t->activation_act) {
        extern void rb_ledger_effect_freed(const AbilityEffect *e, const void *ra);
        rb_ledger_effect_freed(t->activation_act, __builtin_return_address(0));
        free(t->activation_act);
        t->activation_act = NULL;
    }
    if (t->cont_valid) {
        rb_free_ability(&t->cont);
        t->cont_valid = 0;
    }
    if (t->entry_valid) {
        rb_free_ability(&t->entry);
        t->entry_valid = 0;
        t->entry_cid = -1;
        t->entry_aidx = -1;
    }
}

void rb_resolver_state_reset(RbResolverState *r) {
    if (!r) return;
    resolver_trees_clear(&r->trees);
    /* Preserve the heap allocations for reuse (Rust clear()), zero the rest
       of the struct and restore the absence sentinels. */
    RbI16Vec cards = r->selection.cards;
    RbStrVec names = r->selection.chosen_names;
    RbI16Vec moved = r->selection.moved_cards;
    RbI16Vec changed = r->selection.changed_state_members;
    RbI16Vec reveal = r->selection.reveal_picked;
    RbI16Vec order = r->carried.order_cards;
    RbI16Vec dcosts = r->awaiting.deferred_costs;
    RbI16Vec rep = r->awaiting.repeat_actions;
    RbEffectPtrVec pdc = r->awaiting.pending_deferred_costs;
    RbEffectPtrVec pra = r->awaiting.pending_repeat_actions;
    RbEffectPtrVec pck = r->awaiting.paused_cmd_keep;
    AbilityEffect **copt = r->awaiting.choice_options;
    int copt_cap = r->awaiting.choice_options_cap;
    int copt_n = r->awaiting.choice_options_n;
    rb_strvec_clear(&names);
    rb_effectptrvec_clear(&pdc);
    rb_effectptrvec_clear(&pra);
    rb_effectptrvec_clear(&pck);
    for (int i = 0; i < copt_n; i++)
        if (copt && copt[i]) rb_effect_free(copt[i]);
    if (copt && copt_cap > 0)
        memset(copt, 0, (size_t)copt_cap * sizeof(*copt));
    memset(r, 0, sizeof(*r));
    cards.n = 0;
    moved.n = 0;
    changed.n = 0;
    reveal.n = 0;
    order.n = 0;
    dcosts.n = 0;
    rep.n = 0;
    pdc.n = 0;
    pra.n = 0;
    pck.n = 0;
    r->selection.cards = cards;
    r->selection.chosen_names = names;
    r->selection.moved_cards = moved;
    r->selection.changed_state_members = changed;
    r->selection.reveal_picked = reveal;
    r->carried.order_cards = order;
    r->awaiting.deferred_costs = dcosts;
    r->awaiting.repeat_actions = rep;
    r->awaiting.pending_deferred_costs = pdc;
    r->awaiting.pending_repeat_actions = pra;
    r->awaiting.paused_cmd_keep = pck;
    r->awaiting.choice_options = copt;
    r->awaiting.choice_options_n = 0;
    r->awaiting.choice_options_cap = copt_cap;
    r->awaiting.choice_reprompt_pending = 0;
    resolver_state_defaults(r);
}

void rb_resolver_state_free(RbResolverState *r) {
    if (!r) return;
    resolver_trees_clear(&r->trees);
    rb_i16vec_free(&r->selection.cards);
    rb_strvec_free(&r->selection.chosen_names);
    rb_i16vec_free(&r->selection.moved_cards);
    rb_i16vec_free(&r->selection.changed_state_members);
    rb_i16vec_free(&r->selection.reveal_picked);
    rb_i16vec_free(&r->carried.order_cards);
    rb_i16vec_free(&r->awaiting.deferred_costs);
    rb_i16vec_free(&r->awaiting.repeat_actions);
    rb_effectptrvec_free(&r->awaiting.pending_deferred_costs);
    rb_effectptrvec_free(&r->awaiting.pending_repeat_actions);
    rb_effectptrvec_free(&r->awaiting.paused_cmd_keep);
    for (int i = 0; i < r->awaiting.choice_options_n; i++)
        if (r->awaiting.choice_options && r->awaiting.choice_options[i])
            rb_effect_free(r->awaiting.choice_options[i]);
    free(r->awaiting.choice_options);
    r->awaiting.choice_options = NULL;
    r->awaiting.choice_options_n = 0;
    r->awaiting.choice_options_cap = 0;
    r->awaiting.choice_reprompt_pending = 0;
    memset(r, 0, sizeof(*r));
    resolver_state_defaults(r);
}

void rb_resolver_state_move(RbResolverState *dst, RbResolverState *src) {
    if (!dst || !src || dst == src) return;
    rb_resolver_state_free(dst);
    *dst = *src;
    memset(src, 0, sizeof(*src));
    resolver_state_defaults(src);
}

void rb_resolver_handoff_to_entry(GameState *g, int entry_idx) {
    if (!g || entry_idx < 0 || entry_idx >= RB_QUEUE_DEPTH) return;
    RbQueueEntry *e = &g->queue.entries[entry_idx];
    if (g->inline_resolver_active) {
        /* MOVE, not copy: the unqueued resolution's state becomes this entry's
           state (Rust Option::take), and inline_resolver starts clean again. */
        rb_resolver_state_move(&e->resolver, &g->inline_resolver);
        g->inline_resolver_active = 0;
    } else {
        rb_resolver_state_reset(&e->resolver);
    }
}
RbResolverState *rb_cur_resolver(GameState *g) {
    if (!g) return NULL;
    /* Zero-initialised GameState fixtures may reach resolution without
       rb_game_init/test_game_new; lazily seed the working selection pool so
       direct writer paths never dereference a NULL pool. */
    if (!g->selected_cards) rb_selected_cards_reserve(g, RB_MAX_RECENTLY_MOVED);
    int cur = g->queue.cur;
    if (cur >= 0 && cur < g->queue.n_entries)
        return &g->queue.entries[cur].resolver;
    g->inline_resolver_active = 1;
    return &g->inline_resolver;
}

/* ── owned decoded-ability tree accessors (P2 step 6) ── */
int rb_resolver_activation_valid(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->trees.activation_valid : 0;
}
Ability *rb_resolver_activation(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return (r && r->trees.activation_valid) ? &r->trees.activation : NULL;
}
void rb_resolver_publish_activation(GameState *g, const Ability *ab) {
    RbResolverState *r = rb_cur_resolver(g);
    if (!r || !ab) return;
    if (r->trees.activation_valid) rb_free_ability(&r->trees.activation);
    r->trees.activation = *ab;
    r->trees.activation_valid = 1;
}
void rb_resolver_clear_activation(GameState *g) {
    RbResolverState *r = rb_cur_resolver(g);
    if (!r) return;
    if (r->trees.activation_valid) {
        rb_free_ability(&r->trees.activation);
        r->trees.activation_valid = 0;
    }
    if (r->trees.activation_act) {
        extern void rb_ledger_effect_freed(const AbilityEffect *e, const void *ra);
        rb_ledger_effect_freed(r->trees.activation_act, __builtin_return_address(0));
        free(r->trees.activation_act);
        r->trees.activation_act = NULL;
    }
}
AbilityEffect *rb_resolver_activation_act(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->trees.activation_act : NULL;
}
void rb_resolver_set_activation_act(GameState *g, AbilityEffect *act) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->trees.activation_act = act;
}
int rb_resolver_cont_valid(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->trees.cont_valid : 0;
}
Ability *rb_resolver_cont(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return (r && r->trees.cont_valid) ? &r->trees.cont : NULL;
}
void rb_resolver_publish_cont(GameState *g, const Ability *ab) {
    RbResolverState *r = rb_cur_resolver(g);
    if (!r || !ab) return;
    if (r->trees.cont_valid) rb_free_ability(&r->trees.cont);
    r->trees.cont = *ab;
    r->trees.cont_valid = 1;
}
void rb_resolver_clear_cont(GameState *g) {
    RbResolverState *r = rb_cur_resolver(g);
    if (!r) return;
    if (r->trees.cont_valid) {
        rb_free_ability(&r->trees.cont);
        r->trees.cont_valid = 0;
    }
}

/* ── P2 step 9: resolver-owned conditional-choice options ──
   Rust's resolver.awaiting.choice carries ConditionalChoice::Effects(opts) and
   the reprompt flag for the whole resolution. The C keeps the same ownership
   on RbResolverAwaiting so a nested prompt cannot clobber another resolution's
   option list (the old queue.choice_options was shared queue scratch). */
static const RbResolverState *resolver_ro(const GameState *g) {
    if (!g) return NULL;
    int cur = g->queue.cur;
    if (cur >= 0 && cur < g->queue.n_entries)
        return &g->queue.entries[cur].resolver;
    return &g->inline_resolver;
}
int rb_resolver_choice_options_count(const GameState *g) {
    const RbResolverState *r = resolver_ro(g);
    return r ? r->awaiting.choice_options_n : 0;
}
const AbilityEffect *rb_resolver_choice_option(const GameState *g, int idx) {
    const RbResolverState *r = resolver_ro(g);
    if (!r || !r->awaiting.choice_options ||
        idx < 0 || idx >= r->awaiting.choice_options_n)
        return NULL;
    return r->awaiting.choice_options[idx];
}
AbilityEffect *rb_resolver_choice_option_mut(GameState *g, int idx) {
    RbResolverState *r = rb_cur_resolver(g);
    if (!r || !r->awaiting.choice_options ||
        idx < 0 || idx >= r->awaiting.choice_options_n)
        return NULL;
    return r->awaiting.choice_options[idx];
}
void rb_resolver_choice_options_clear(GameState *g) {
    RbResolverState *r = rb_cur_resolver(g);
    if (!r) return;
    for (int i = 0; i < r->awaiting.choice_options_n; i++) {
        if (r->awaiting.choice_options && r->awaiting.choice_options[i]) {
            rb_effect_free(r->awaiting.choice_options[i]);
            r->awaiting.choice_options[i] = NULL;
        }
    }
    r->awaiting.choice_options_n = 0;
    r->awaiting.choice_reprompt_pending = 0;
}
int rb_resolver_choice_options_build(GameState *g, const AbilityEffect *e) {
    RbResolverState *r = rb_cur_resolver(g);
    if (!r || !e) return 0;
    rb_resolver_choice_options_clear(g);
    if (e->n_options <= 0) return 0;
    if (!rb_effect_vec_reserve(&r->awaiting.choice_options,
                               &r->awaiting.choice_options_cap, e->n_options)) {
        fprintf(stderr, "[ALLOC_FAIL] choice_options need=%d\n", e->n_options);
        return 0;
    }
    for (int i = 0; i < e->n_options; i++) {
        r->awaiting.choice_options[i] = rb_effect_deep_clone(e->options[i]);
        if (r->awaiting.choice_options[i]) r->awaiting.choice_options_n++;
    }
    return r->awaiting.choice_options_n;
}
void rb_resolver_choice_options_remove(GameState *g, int idx) {
    RbResolverState *r = rb_cur_resolver(g);
    if (!r || !r->awaiting.choice_options) return;
    if (idx < 0 || idx >= r->awaiting.choice_options_n) return;
    for (int i = idx; i + 1 < r->awaiting.choice_options_n; i++)
        r->awaiting.choice_options[i] = r->awaiting.choice_options[i + 1];
    r->awaiting.choice_options_n--;
    r->awaiting.choice_options[r->awaiting.choice_options_n] = NULL;
}
int rb_resolver_choice_reprompt_pending(const GameState *g) {
    const RbResolverState *r = resolver_ro(g);
    return r ? r->awaiting.choice_reprompt_pending : 0;
}
void rb_resolver_set_choice_reprompt_pending(GameState *g, int v) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->awaiting.choice_reprompt_pending = v ? 1 : 0;
}

int rb_resolver_look_owner(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->look.look_owner : -1;
}
void rb_resolver_set_look_owner(GameState *g, int owner) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->look.look_owner = owner;
}
AbilityEffect *rb_resolver_after_look(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->look.after_look : NULL;
}
void rb_resolver_set_after_look(GameState *g, AbilityEffect *e) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->look.after_look = e;
}
const char *rb_resolver_filter_group(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->look.filter_group : "";
}
void rb_resolver_set_filter_group(GameState *g, const char *group) {
    RbResolverState *r = rb_cur_resolver(g);
    if (!r) return;
    r->look.filter_group[0] = '\0';
    if (group && *group)
        snprintf(r->look.filter_group, sizeof(r->look.filter_group), "%s", group);
}
int rb_resolver_filter_heart(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->look.filter_heart : -1;
}
void rb_resolver_set_filter_heart(GameState *g, int heart) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->look.filter_heart = heart;
}
void rb_resolver_look_reset(GameState *g) {
    RbResolverState *r = rb_cur_resolver(g);
    if (!r) return;
    r->look.look_owner = -1;
    r->look.after_look = NULL;
}
int rb_resolver_draw_count(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->draw.count : 0;
}
void rb_resolver_set_draw_count(GameState *g, int count) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->draw.count = count;
}
int rb_resolver_draw_target(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->draw.target : 0;
}
void rb_resolver_set_draw_target(GameState *g, int target) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->draw.target = target;
}
const char *rb_resolver_draw_source(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->draw.source : "";
}
void rb_resolver_set_draw_source(GameState *g, const char *source) {
    RbResolverState *r = rb_cur_resolver(g);
    if (!r) return;
    r->draw.source[0] = '\0';
    if (source && *source)
        snprintf(r->draw.source, sizeof(r->draw.source), "%s", source);
}
const char *rb_resolver_draw_dest(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->draw.dest : "";
}
void rb_resolver_set_draw_dest(GameState *g, const char *dest) {
    RbResolverState *r = rb_cur_resolver(g);
    if (!r) return;
    r->draw.dest[0] = '\0';
    if (dest && *dest)
        snprintf(r->draw.dest, sizeof(r->draw.dest), "%s", dest);
}
const char *rb_resolver_draw_ctype(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->draw.ctype : "";
}
void rb_resolver_set_draw_ctype(GameState *g, const char *ctype) {
    RbResolverState *r = rb_cur_resolver(g);
    if (!r) return;
    r->draw.ctype[0] = '\0';
    if (ctype && *ctype)
        snprintf(r->draw.ctype, sizeof(r->draw.ctype), "%s", ctype);
}
int rb_resolver_draw_self_id(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->draw.self_id : -1;
}
void rb_resolver_set_draw_self_id(GameState *g, int self_id) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->draw.self_id = self_id;
}
const char *rb_resolver_move_destination(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->move.destination : "";
}
void rb_resolver_set_move_destination(GameState *g, const char *dest) {
    RbResolverState *r = rb_cur_resolver(g);
    if (!r) return;
    r->move.destination[0] = '\0';
    if (dest && *dest)
        snprintf(r->move.destination, sizeof(r->move.destination), "%s", dest);
}
const char *rb_resolver_move_state(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->move.state : "";
}
void rb_resolver_set_move_state(GameState *g, const char *state) {
    RbResolverState *r = rb_cur_resolver(g);
    if (!r) return;
    r->move.state[0] = '\0';
    if (state && *state)
        snprintf(r->move.state, sizeof(r->move.state), "%s", state);
}
int rb_resolver_move_order_any(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->move.order_any : 0;
}
void rb_resolver_set_move_order_any(GameState *g, int v) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->move.order_any = v;
}
int rb_resolver_move_allow_occupied(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->move.allow_occupied : 0;
}
void rb_resolver_set_move_allow_occupied(GameState *g, int v) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->move.allow_occupied = v;
}
void rb_resolver_move_reset(GameState *g) {
    RbResolverState *r = rb_cur_resolver(g);
    if (!r) return;
    r->move.destination[0] = '\0';
    r->move.state[0] = '\0';
}
int rb_resolver_is_select(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->session.is_select : 0;
}
void rb_resolver_set_is_select(GameState *g, int v) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->session.is_select = (int8_t)(v ? 1 : 0);
}
int rb_resolver_active(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->session.active : 0;
}
void rb_resolver_set_active(GameState *g, int v) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->session.active = (int8_t)(v ? 1 : 0);
}
int rb_resolver_actor(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->session.actor : 0;
}
void rb_resolver_set_actor(GameState *g, int actor) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->session.actor = actor;
}
AbilityEffect *rb_resolver_resume_eff(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->in_flight.resume_eff : NULL;
}
void rb_resolver_set_resume_eff(GameState *g, AbilityEffect *eff) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->in_flight.resume_eff = eff;
}
AbilityEffect *rb_resolver_deferred_eff(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->in_flight.deferred_eff : NULL;
}
void rb_resolver_set_deferred_eff(GameState *g, AbilityEffect *eff) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->in_flight.deferred_eff = eff;
}
AbilityEffect *rb_resolver_target_selection_eff(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->in_flight.target_selection_eff : NULL;
}
void rb_resolver_set_target_selection_eff(GameState *g, AbilityEffect *eff) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->in_flight.target_selection_eff = eff;
}
int rb_resolver_last_action_result(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->carried.last_action_result : 0;
}
void rb_resolver_set_last_action_result(GameState *g, int v) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->carried.last_action_result = v;
}
int rb_resolver_choice_result(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->carried.choice_result : 0;
}
void rb_resolver_set_choice_result(GameState *g, int v) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->carried.choice_result = v;
}
int rb_resolver_snapshot_requested(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->carried.snapshot_requested : 0;
}
void rb_resolver_set_snapshot_requested(GameState *g, int v) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->carried.snapshot_requested = v;
}
int rb_resolver_both_activation_pending_self(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->carried.both_activation_pending_self : 0;
}
void rb_resolver_set_both_activation_pending_self(GameState *g, int v) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->carried.both_activation_pending_self = (int8_t)(v ? 1 : 0);
}
int rb_resolver_both_activation_spent(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->carried.both_activation_spent : 0;
}
void rb_resolver_set_both_activation_spent(GameState *g, int v) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->carried.both_activation_spent = (int8_t)(v ? 1 : 0);
}
int rb_resolver_resume_host(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->in_flight.resume_host : 0;
}
void rb_resolver_set_resume_host(GameState *g, int host) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->in_flight.resume_host = host;
}

/* ── R3f: ONE per-resolution moved-card carrier ──
   Rust's `Selection.moved_cards` (resolver.rs:235) is appended by every move
   the current resolution performs (move/mod.rs:914, choice/payment.rs:93, ...)
   and cleared once per fresh resolution. It now lives on
   RbResolverState.selection.moved_cards, inheriting the resolver's lifetime. */
int rb_resolver_moved_count(const struct GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->selection.moved_cards.n : 0;
}
const int16_t *rb_resolver_moved_cards(const struct GameState *g, int *n) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    if (n) *n = r ? r->selection.moved_cards.n : 0;
    return r ? r->selection.moved_cards.v : NULL;
}
void rb_resolver_moved_push(struct GameState *g, int cid) {
    RbResolverState *r = rb_cur_resolver(g);
    if (!r || cid < 0 || cid > 32767) return;
    /* Rust's Selection.moved_cards is a list of moved CARD INSTANCES, not a
       deduplicated set: three copies of the same card_no milled together are
       three entries and grant three blades. The C pushes once per card at
       rb_place_card_in_zone (move.c:3485), so no dedupe here. */
    rb_i16vec_push(&r->selection.moved_cards, cid);
    if (rb_debug_enabled("RB_MOVE_DEBUG"))
        fprintf(stderr, "[RES_MOVED_PUSH] cid=%d n=%d r=%p\n",
                cid, r->selection.moved_cards.n, (void *)r);
}
void rb_resolver_moved_assign(struct GameState *g, const int *ids, int n) {
    RbResolverState *r = rb_cur_resolver(g);
    if (!r) return;
    rb_i16vec_clear(&r->selection.moved_cards);
    for (int i = 0; i < n; i++)
        if (ids[i] >= 0 && ids[i] <= 32767)
            rb_i16vec_push(&r->selection.moved_cards, ids[i]);
}
void rb_resolver_moved_clear(struct GameState *g) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) rb_i16vec_clear(&r->selection.moved_cards);
}

void rb_resolver_clear_chosen_names(GameState *g) {
    RbResolverState *res = rb_cur_resolver(g);
    if (res) rb_strvec_clear(&res->selection.chosen_names);
}

/* R3c: mirror engine/src/ability/choice/select_card.rs:141-188 (Q359).
   Records the chosen constituent name(s) on RbResolverState.selection.chosen_names
   at deck name-pick time so condition.c reads PreviousSelected::last_with_chosen
   directly instead of reconstructing from leftover pending.filtered_indices. */
void rb_resolver_record_deck_chosen_names(GameState *g, const RbChoice *pd,
                                          const int *prompt_ords, const int *mapped_pos,
                                          int n_picks, int sel_before) {
    if (!g || !pd || !prompt_ords || !mapped_pos || n_picks <= 0) return;
    if (strcmp(pd->zone, "deck") != 0) return;
    if (g->n_selected_cards <= sel_before) return;
    RbResolverState *res = rb_cur_resolver(g);
    if (!res) return;
    if (sel_before <= 0) rb_strvec_clear(&res->selection.chosen_names);
    /* select_card.rs:134-136: target = target_player_id.unwrap_or("self");
       try_resolve_target_player(target) -- "self" resolves through the ability
       master (current entry player_id, else activating card owner), and an
       unresolvable target refuses the whole answer. */
    const char *target = pd->target_player_id[0] ? pd->target_player_id : "self";
    int seat = rb_resolve_target_player(g, target);
    if (seat < 0 || seat > 1) return;
    int ids_now[RB_MAX_ZONE];
    int zn_now = rb_zone_cards(g, seat, "deck", ids_now, RB_MAX_ZONE);
    int nfi = pd->n_filtered_indices > RB_MAX_ZONE ? RB_MAX_ZONE : pd->n_filtered_indices;
    const char *grp = pd->filter_group;
    uint32_t total_db = rb_num_cards();
    for (int ord = 0; ord < n_picks; ord++) {
        int deck_pos = mapped_pos[ord];
        int prompt_ord = prompt_ords[ord];
        if (deck_pos < 0 || deck_pos >= zn_now) continue;
        int cid = ids_now[deck_pos];
        int newly_added = 0;
        for (int s = sel_before; s < g->n_selected_cards; s++) {
            if (g->selected_cards[s] == cid) { newly_added = 1; break; }
        }
        if (!newly_added) continue;
        int occ = 0;
        if (nfi > 0 && prompt_ord >= 0) {
            int lim = prompt_ord < nfi ? prompt_ord : nfi;
            for (int q = 0; q < lim; q++) {
                if (pd->filtered_indices[q] == deck_pos) occ++;
            }
        }
        char snames[192];
        int ns = rb_card_get_card_names(cid, snames, sizeof snames);
        const char *nm = snames;
        int idx_seen = 0;
        for (int k = 0; k < ns; k++, nm += strlen(nm) + 1) {
            int qualifies = 0;
            for (uint32_t d = 0; d < total_db && !qualifies; d++) {
                char dn[192];
                if (rb_card_get_card_names((int)d, dn, sizeof dn) != 1) continue;
                if (strcmp(dn, nm)) continue;
                if (grp && *grp && !rb_card_matches_group_str((int)d, grp)) continue;
                qualifies = 1;
            }
            if (!qualifies) continue;
            if (idx_seen == occ) {
                rb_strvec_push_dup(&res->selection.chosen_names, nm);
                break;
            }
            idx_seen++;
        }
    }
}

/* ── Forward declarations from other subsystems ── */
int rb_ability_uses_used(const GameState *g, int cid, int idx);
void rb_record_ability_use(GameState *g, int cid, int idx);
int rb_eval_condition_for_host(const GameState *g, int actor, int host_cid, const Condition *c);
int rb_ability_has_remaining_uses(const GameState *g, int cid, int idx);
int rb_pay_cost(GameState *g, int actor, const AbilityEffect *cost);
int rb_distinct_stage_groups(const GameState *g, int pl);
int rb_target_player_index(const char *target, const char *master);
/* rb_effect_group_name is declared in include/rabuka.h and takes a caller-owned
 * scratch buffer: (e, buf, bufsz). The old 1-arg forward declaration here was a
 * leftover from when util.c's version was static and invisible; it is a
   conflicting declaration for a now-exported symbol. Do not re-add it — and do not
 * satisfy it. Callers must pass their own buffer. */
const char *rb_effect_position_any(const AbilityEffect *e);
void rb_execute_effect_ex(GameState *g, int actor, AbilityEffect *e, int host_cid);
int rb_activation_position_index(const char *p);
int rb_find_card_stage_position(const GameState *g, int cid);
#if RB_FEAT_RULE_LOG
void rb_log_push_verdict(const char *text, const char *kind, int passed);
#endif
int rb_log_buffer_len(void);
void rb_log_clear_verdicts(void);
/* log.rs:213 — the real signature drains into a caller buffer. The previous
 * one-arg prototype here did not match src/ability/log.c and would have linked
 * against garbage if it were ever called. */
int rb_log_drain_verdicts(RbAbilityLogItem *out, int max);
int rb_log_drain_verdicts_since(int start_index, RbAbilityLogItem *out, int max);
void rb_log_free_item(RbAbilityLogItem *item);
int rb_ability_debug_enabled(void);
/* cost.c: energy_count_any() — the PayEnergy amount rb_pay_cost actually charges. */
int rb_cost_energy_count_any(const AbilityEffect *e);
/* Defined at the foot of this file; used by the condition gate above. */
void rb_resolver_drain_verdicts(GameState *g);
void rb_resolver_drain_verdicts_since(GameState *g, int snapshot);
void rb_resolver_push_verdict(GameState *g, const char *text, const char *kind, int passed);
/* trigger helpers (rb_ability_has_trigger declared in rabuka.h) */
int rb_resolve_target_player(const GameState *g, const char *target);
/* condition field accessors (defined in src/core/card.c, not yet in rabuka.h) */
int rb_condition_get_cache(const Condition *c, int *out);
const char *rb_condition_get_group_names(const Condition *c);
const char *rb_condition_get_position(const Condition *c);
const char *rb_condition_get_activation_position(const Condition *c);
int rb_condition_get_distinct(const Condition *c);
/* Defined in src/ability/vm.c, beside the positions_characters decoder that
   produces the field this reads (the other accessors live in src/core/card.c,
   which this wave did not own). */
int rb_condition_get_positions_characters(const Condition *c);

/* ── Card helpers ── */
int rb_card_has_blade_heart(const Card *c);

/* ── Helpers ── */

/* effect helpers: read extra_kv by key (mirrors effect.*_any()) */
static const char *rb_effect_activation_position(const AbilityEffect *e) {
    return rbe_activation_position_str(e);
}
static const char *rb_effect_group_names_any(const AbilityEffect *e) {
    const char *v = rbe_group_names_str(e);
    if (v) return v;
    return rbe_group_name_str(e);
}

int rb_find_card_stage_position(const GameState *g, int cid) {
    if (!g) return -1;
    for (int pl = 0; pl < 2; pl++) for (int s = 0; s < RB_STAGE_SIZE; s++) if (g->p[pl].stage[s] == cid) return s;
    return -1;
}
/* condition helpers */
static int cond_get_cache(const Condition *c) {
    int out = 0;
    return rb_condition_get_cache(c, &out) ? out : 0;
}
static const char *cond_get_group_names(const Condition *c) {
    return rb_condition_get_group_names(c);
}
static const char *cond_get_position(const Condition *c) {
    return rb_condition_get_position(c);
}
static int cond_get_positions_characters(const Condition *c) {
    return rb_condition_get_positions_characters(c);
}
static int cond_get_distinct(const Condition *c) {
    return rb_condition_get_distinct(c);
}
static int cond_is_appearance(const Condition *c) {
    if (!c) return 0;
    return c->variant == RB_COND_APPEARANCE;
}

/* ── Top-level activation-position overlay (resolver.rs:401-405, 421-422,
      461-468 and the identical application at 509-...) ──
   Rust's `condition_needs_position_overlay` decides whether the patched copy
   is worth making at all: cond.get_position().is_none()
   && cond.get_positions_characters().is_none()
   && (effect.position_any().is_some() || effect.activation_position_any().is_some()).
   Both `is_none()` clauses are live in Rust; positions_characters used to have
   no C accessor at all, so the second clause was vacuous here and an effect
   that declared `position` would patch a position onto a condition that had
   already pinned its own slots through positions_characters, overriding the
   per-pair area names the card actually declared.

   Returns `cond` unchanged when the overlay would not write; otherwise a
   patched shallow copy in caller storage `scratch` with the effect's position
   (else its activation_position) appended as a top-level field, and
   *injected set so the caller can release it with overlay_release().

   THE KEY IS NOT ALWAYS "position". Rust writes `set_position(pos)` in the
   first arm and `set_activation_position(act_pos)` in the `else if` arm
   (resolver.rs:653-655), i.e. the two overlays land on DIFFERENT condition
   fields, and the two fields are read by different gates with different
   semantics:

     - "position" is a single PositionInfo. condition.c's `position` arm runs
       it through stage_index_of_position(), which accepts exactly one of
       "center" / "left_side" / "right_side" and returns -1 for anything else,
       so a value the other arm would have accepted fails outright here.
     - "activation_position" is a single string but may be a COMMA LIST, and
       condition.c's `activation_position` arm splits on ',' before mapping
       each entry (condition.c:1378-1389).

   Writing the activation_position value under "position" therefore broke
   every effect that declares a comma list. MEASURED over the whole card
   database (probe: 3689 effects), 6 effect nodes carry activation_position
   with no position and a comma list -- "center,left_side,right_side" and
   "left_side,right_side" -- and every one of them evaluated to FALSE in the C
   because stage_index_of_position() returned -1, where Rust evaluates the
   list membership and succeeds. Both overlay arms now write the key Rust
   writes for that arm. */

static const Condition *position_overlay(const AbilityEffect *eff, const Condition *cond,
                                         Condition *scratch, int *injected) {
    *injected = 0;
    if (!cond) return cond;
    if (cond_get_position(cond) || cond_get_positions_characters(cond)) return cond;
    const char *eff_pos = rb_effect_position_any(eff);
    const char *eff_act_pos = rb_effect_activation_position(eff);
    if (!eff_pos && !eff_act_pos) return cond;
    if (cond->n_fields >= RB_MAX_COND_FIELD) return cond;
    *scratch = *cond;
    /* resolver.rs:653-655 -- first arm `position`, else-if arm
       `activation_position`. */
    const char *key = eff_pos ? "position" : "activation_position";
    const char *val = eff_pos ? eff_pos : eff_act_pos;
    scratch->fields[scratch->n_fields].key = rb_strdup2(key);
    scratch->fields[scratch->n_fields].v.tag = RB_TAG_STR;
    scratch->fields[scratch->n_fields].v.s = rb_strdup2(val);
    scratch->n_fields++;
    scratch->typed_valid = 0; /* overlay invalidates typed projection/slots */
    *injected = 1;
    return scratch;
}

/* Release the field position_overlay() appended. Only the trailing field is
   ever ours, and only when it is one of the overlay keys, so this never
   frees anything owned by the decoded condition. */
static void overlay_release(Condition *scratch) {
    if (!scratch || scratch->n_fields == 0) return;
    CondField *f = &scratch->fields[scratch->n_fields - 1];
    if (!f->key) return;
    if (strcmp(f->key, "position") != 0 &&
        strcmp(f->key, "activation_position") != 0 &&
        strcmp(f->key, "group_names") != 0) return;
    free(f->key);
    if (f->v.tag == RB_TAG_STR) free(f->v.s);
    f->key = NULL;
    memset(&f->v, 0, sizeof(f->v));
    scratch->typed_valid = 0;
}

/* R2 condition cache: NO pointer-hash key. Rust's `condition_cache` is
   SmallVec<[(Condition, bool); 2]> compared with structural PartialEq and
   updated with `retain` + `push` (replace-and-move-to-end). Both the decoded
   Condition* gate and the legacy text-keyed entry points share the ONE pair
   below; a text-keyed slot has cond == NULL and text != NULL. */

/* ── choice_offer_sig (resolver.rs:44) ── */
static void choice_offer_sig(const RbChoice *ch, char *out, size_t sz) {
    if (!out || sz == 0) return;
    out[0] = '\0';
    if (!ch) return;
    int pos = snprintf(out, sz, "skip=%d;", ch->allow_skip);
    if (pos < 0 || (size_t)pos >= sz) return;
    /* in Rust: for (i, o) in offered.iter().enumerate() write!(sig, "[{i}]{o}") .
       In C the offered labels are not materialized at store_pending_choice time except
       via description; use description + target as proxy. */
    snprintf(out + pos, sz - pos, "[0]%s", ch->description);
}

/* ── resolver.rs::zone_for_card ── */
const char *rb_resolver_zone_for_card(const GameState *g, int card_id) {
    if (!g) return "?";
    for (int pl = 0; pl < 2; pl++) {
        const RbPlayer *P = &g->p[pl];
        for (int s = 0; s < RB_STAGE_SIZE; s++) if (P->stage[s] == card_id) return "stage";
        for (int i = 0; i < P->live.n; i++) if (P->live.cards[i] == card_id) return "live_card_zone";
        for (int i = 0; i < P->success.n; i++) if (P->success.cards[i] == card_id) return "success_live_card_zone";
        for (int i = 0; i < P->hand.n; i++) if (P->hand.cards[i] == card_id) return "hand";
        for (int i = 0; i < P->discard.n; i++) if (P->discard.cards[i] == card_id) return "waitroom";
        for (int i = 0; i < P->energy.n; i++) if (P->energy.cards[i] == card_id) return "energy_zone";
    }
    return "?";
}

/* ── resolver.rs::check_use_limit_reached ── */
int rb_resolver_use_limit_reached(const GameState *g, int card_id, int ability_index, int use_limit) {
    if (!g || use_limit <= 0) return 0;
    return rb_ability_uses_used(g, card_id, ability_index) >= use_limit;
}

/* ── resolver.rs internal: check_use_limit_reached (self) ── */
static int check_use_limit_reached_self(const GameState *g, int card_id, int ability_index, int use_limit) {
    return rb_resolver_use_limit_reached(g, card_id, ability_index, use_limit);
}

/* ── resolver.rs::get_pending_choice / pending_choice index ── */
const RbChoice *rb_resolver_get_pending_choice(const GameState *g) {
    if (!g || !g->queue.has_pending) return NULL;
    return &g->queue.pending;
}
int rb_resolver_pending_choice(const GameState *g) {
    if (!g || !g->queue.has_pending) return -1;
    return (int)g->queue.pending.route;
}

/* ── resolver.rs::current_ability_is_activation ── */
int rb_resolver_current_ability_is_activation(const Ability *ab) {
    return ab && rb_ability_has_trigger(ab, 0); /* RB_TRIGGER_ACTIVATION = 0 */
}
static int ability_is_activation(const Ability *ab) {
    return rb_resolver_current_ability_is_activation(ab);
}

/* ── resolver.rs:563-590 cached_condition_verdict / store_condition_verdict ──
   ONE implementation for both the decoded-Condition gate and the legacy
   text-keyed test entry points. Equality is structural (rb_condition_equal) or
   exact text; update is `retain` + `push` (replace-and-move-to-end). */
static int cond_cache_slot_eq(const RbQueueEntry *e, int i,
                              const Condition *cond, const char *text) {
    if (cond) return e->cond_cache[i].cond && rb_condition_equal(e->cond_cache[i].cond, cond);
    if (text) return e->cond_cache[i].text && strcmp(e->cond_cache[i].text, text) == 0;
    return 0;
}
static int cond_cache_find(const RbQueueEntry *e, const Condition *cond, const char *text) {
    if (!e) return -1;
    for (int i = 0; i < e->cond_cache_n; i++)
        if (cond_cache_slot_eq(e, i, cond, text)) return i;
    return -1;
}
static void entry_cond_cache_reserve(RbQueueEntry *e, int need) {
    if (!e || need <= e->cond_cache_cap) return;
    int cap = e->cond_cache_cap > 0 ? e->cond_cache_cap : 4;
    while (cap < need) {
        if (cap > (1 << 28)) rb_vec_oom("cond_cache", need, cap);
        cap *= 2;
    }
    RbCondCacheEntry *p = (RbCondCacheEntry *)realloc(e->cond_cache,
                                                      (size_t)cap * sizeof(*p));
    if (!p) rb_vec_oom("cond_cache", need, cap);
    e->cond_cache = p;
    e->cond_cache_cap = cap;
}
static int cached_condition_verdict_impl(const GameState *g,
                                         const Condition *cond, const char *text, int *out) {
    if (!g || !out || (!cond && !text)) return 0;
    int cur = g->queue.cur;
    if (cur < 0 || cur >= g->queue.n_entries) return 0;
    int idx = cond_cache_find(&g->queue.entries[cur], cond, text);
    if (idx < 0) return 0;
    *out = g->queue.entries[cur].cond_cache[idx].val;
    return 1;
}
static void store_condition_verdict_impl(GameState *g,
                                         const Condition *cond, const char *text, int passed) {
    if (!g || (!cond && !text)) return;
    int cur = g->queue.cur;
    if (cur < 0 || cur >= g->queue.n_entries) return;
    RbQueueEntry *e = &g->queue.entries[cur];
    /* entry.condition_cache.retain(|(c, _)| c != condition); then push.
       Dynamically grown: no fixed cap and no oldest-entry eviction. */
    int w = 0;
    for (int i = 0; i < e->cond_cache_n; i++) {
        if (cond_cache_slot_eq(e, i, cond, text)) continue;
        if (w != i) e->cond_cache[w] = e->cond_cache[i];
        w++;
    }
    entry_cond_cache_reserve(e, w + 1);
    e->cond_cache[w].cond = cond;
    e->cond_cache[w].text = text;
    e->cond_cache[w].val = passed ? 1 : 0;
    e->cond_cache_n = w + 1;
}
int rb_cached_condition_verdict(const GameState *g, const Condition *cond, int *out) {
    if (!cond || !cond_get_cache(cond)) return 0;
    return cached_condition_verdict_impl(g, cond, NULL, out);
}
void rb_store_condition_verdict(GameState *g, const Condition *cond, int passed) {
    if (!cond || !cond_get_cache(cond)) return;
    store_condition_verdict_impl(g, cond, NULL, passed);
}
static int cached_condition_verdict(const GameState *g, const Condition *cond, int *out) {
    return rb_cached_condition_verdict(g, cond, out);
}
static void store_condition_verdict(GameState *g, const Condition *cond, int passed) {
    rb_store_condition_verdict(g, cond, passed);
}
int rb_resolver_cached_condition_verdict(const GameState *g, int actor, const char *cond_text, int *result) {
    (void)actor;
    if (result) *result = 0;
    return cached_condition_verdict_impl(g, NULL, cond_text, result);
}
void rb_resolver_store_condition_verdict(GameState *g, int actor, const char *cond_text, int result) {
    (void)actor;
    store_condition_verdict_impl(g, NULL, cond_text, result);
}

/* ── resolver.rs::store_pending_choice (dedup + snapshot_requested) ── */
/* Rule 9.6.2.2 / 9.6.3: a selection required while playing or resolving a
   card/ability is made by the player; a pending choice parks it. */
void rb_resolver_store_pending_choice(GameState *g) {
    if (!g) return;
    g->queue.has_pending = 1;
    rb_resolver_set_snapshot_requested(g, 1);
    g->queue.state = RB_QUEUE_AWAITING_CHOICE;
    /* Rust Carried.last_offered_sig (resolver.rs:996-999): the dedup signature
       lives on the resolver, not in file-static storage. */
    RbResolverState *r = rb_cur_resolver(g);
    if (!r) return;
    char sig[RB_CHOICE_SIG_MAX];
    choice_offer_sig(&g->queue.pending, sig, sizeof(sig));
    if (r->carried.has_last_offered_sig && !strcmp(sig, r->carried.last_offered_sig)) return;
    strncpy(r->carried.last_offered_sig, sig, sizeof(r->carried.last_offered_sig)-1);
    r->carried.last_offered_sig[sizeof(r->carried.last_offered_sig)-1] = '\0';
    r->carried.has_last_offered_sig = 1;
    /* In Rust this pushes choice_offered structured log and debug trace; C logs via rule_log elsewhere */
    if (rb_ability_debug_enabled()) {
        /* log pending choice at debug level - part of fix, stays as diagnostic */
        /* printf("[PENDING_CHOICE] %s skip=%d\n", g->queue.pending.description, g->queue.pending.allow_skip); */
    }
}

/* resolver.rs::emit_pay_skip_gate wrapper deleted 2026-12-28: zero callers,
   and it was an approximation (memset the choice, ignore route, and write the
   resolver actor into the queue.actor relay). Rust resolver.rs:456-486 stores
   only resolver.awaiting.choice + entry.choice_card_no, both done by the live
   resume paths through rb_resolver_store_pending_choice. */

/* ── resolver.rs::check_keywords (faithful) ── */
static int check_keywords(const GameState *g, const Ability *ability, int activating_card) {
    if (!ability || !ability->triggers) return 1;
    const char *trig = ability->triggers;

    /* Rule 11.2 / 11.3: Turn1/Turn2 are per-turn USE LIMITS (Rust routes them
       through use_limit, resolver.rs:893-899), not turn-number restrictions. */
    /* Turn keywords gate on turn number */
    if (strstr(trig, "Turn1") || strstr(trig, "turn1") || strstr(trig, "1ターン目")) {
        if (g->turn != 1) return 0;
    }
    if (strstr(trig, "Turn2") || strstr(trig, "turn2") || strstr(trig, "2ターン目")) {
        if (g->turn != 2) return 0;
    }

    /* Position keywords: determine the card's stage position (if on stage) */
    int pos = -1;
    int card_on_stage = 0;
    if (activating_card >= 0) {
        pos = rb_find_card_stage_position(g, activating_card);
        if (pos >= 0) card_on_stage = 1;
    }

    /* Rules 11.8-11.10: Center / LeftSide / RightSide abilities apply only
       while the member is in the matching area. */
    /* Center / LeftSide / RightSide keywords */
    int need_pos = -1; /* -1 = no position keyword found */
    if (strstr(trig, "Center")) need_pos = 1;
    else if (strstr(trig, "LeftSide") || strstr(trig, "左側")) need_pos = 0;
    else if (strstr(trig, "RightSide") || strstr(trig, "右側")) need_pos = 2;
    if (need_pos >= 0) {
        if (!card_on_stage || pos != need_pos) return 0;
    }

    /* Rule 11.5: Debut is the auto ability triggered by a member being placed
       in the member area. */
    /* Debut keyword: card must be at the center position on the active player's stage.
       The Rust code uses MemberArea::Center (stage[1]) on the resolver's player. */
    if (strstr(trig, "Debut") || strstr(trig, " debut")) {
        if (!card_on_stage || pos != 1) return 0;
    }

    /* LiveStart keyword — resolver.rs:773-780:
         Keyword::LiveStart => {
             if !matches!(gs.current_phase,
                 Phase::LiveCardSetFirstAttacker | Phase::LiveCardSetSecondAttacker)
             { return false; }
         }
       Rust names BOTH live-card-set phases, and phase.c now STORES both
       (RB_PHASE_LIVE_SET / RB_PHASE_LIVE_SET_SECOND, phase.c:131/:151). So the
       faithful C predicate is a positive membership test over the PAIR, not
       "RB_PHASE_LIVE_SET minus whatever the second one is": the second
       attacker's window is a real LiveStart window, and dropping it here
       rejected every ライブ開始時 ability owned by the second seat. */
    /* Rule 11.6: LiveStart triggers at the start of the live in the
       performance phase (11.6.2; see 8.3.7). */
    if (strstr(trig, "LiveStart") || strstr(trig, "ライブ開始")) {
        if (g->phase != RB_PHASE_LIVE_SET && g->phase != RB_PHASE_LIVE_SET_SECOND) return 0;
    }

    /* LiveSuccess keyword — resolver.rs:781-785:
         Keyword::LiveSuccess => {
             if !matches!(gs.current_phase, Phase::LiveVictoryDetermination) { return false; }
         }
       Rust gates on ONE phase. The C reaches that same moment under THREE
       stored values, so the faithful C predicate is the positive membership
       test over the set — never a subtraction, because a subtraction would
       silently drop a phase the engine actually runs the determination under:
         * RB_PHASE_VICTORY           phase.c:1165, the steady state after
                                     rb_execute_live_victory_determination() returns.
         * RB_PHASE_PERFORMANCE       phase.c:1162 — the C calls
         * RB_PHASE_PERFORMANCE_SECOND rb_execute_live_victory_determination()
                                     from the tail of rb_execute_performance_phase()
                                     while g->phase is STILL the performance value
                                     it is about to overwrite, and the LiveSuccess
                                     abilities fire INSIDE that call. So the
                                     SECOND attacker's window presents as
                                     RB_PHASE_PERFORMANCE_SECOND. */
    /* Rule 11.7: LiveSuccess triggers when your live succeeds (11.7.2; 8.4.4). */
    if (strstr(trig, "LiveSuccess") || strstr(trig, "ライブ成功")) {
        if (g->phase != RB_PHASE_PERFORMANCE && g->phase != RB_PHASE_PERFORMANCE_SECOND &&
            g->phase != RB_PHASE_VICTORY) return 0;
    }

    /* PositionChange keyword: a position change must have occurred this turn */
    /* Rule 11.11: PositionChange moves a member to a different area. */
    if (strstr(trig, "PositionChange") || strstr(trig, "position_change")) {
        if (!g->position_change_occurred_this_turn) return 0;
    }

    /* FormationChange keyword: a formation change must have occurred this turn */
    /* Rule 11.12: FormationChange moves every staged member to a chosen area. */
    if (strstr(trig, "FormationChange") || strstr(trig, "formation_change")) {
        if (!g->formation_change_occurred_this_turn) return 0;
    }

    return 1;
}

/* ── resolver.rs::check_post_cost_position_keywords (faithful) ── */
static int check_post_cost_position_keywords(const GameState *g, const Ability *ability, int activating_card, char *err_out, size_t err_sz) {
    if (activating_card < 0) return 1;
    int pos = rb_find_card_stage_position(g, activating_card);
    if (!ability || !ability->triggers) return 1;
    const char *trig = ability->triggers;

    int need = -1;
    if (strstr(trig, "Center")) need = 1;
    else if (strstr(trig, "LeftSide") || strstr(trig, "左側")) need = 0;
    else if (strstr(trig, "RightSide") || strstr(trig, "右側")) need = 2;
    else return 1; /* no position keyword */

    int ok = (pos == need);
    if (!ok) {
        /* VERIFIED AGAINST RUST: there is NO auto/debut exemption here.
           `post_cost_position_gate` (gates.rs:167-191) filters the ability's
           keywords down to Center / LeftSide / RightSide and then does exactly
           one thing with them:

               if !position_keywords.is_empty()
                   && !resolver.check_keywords(gs, &position_keywords, position)
               { GateResult::stop("position requirement not met", "position_fail") }

           There is no branch on the trigger kind, no suppression for an auto
           or debut ability, and no "silently skip" path — a position mismatch
           is a Stop for EVERY trigger kind. This body used to carry an
           `is_activation` test whose non-activation arm was an empty block
           marked "silently skip for auto abilities (Rust behavior)", i.e. it
           claimed an exemption Rust does not have while changing nothing: both
           arms fell through to the same `return 0`. The claim was removed and
           the dead test with it; the stop below is the whole body. */
        if (err_out && err_sz) snprintf(err_out, err_sz, "position requirement not met - effect skipped");
        return 0;
    }
    return 1;
}

/* ── resolver.rs::apply_modify_cost_to_ability_cost (faithful subset) ──
   Rule 9.6.2.3.2: cost-increasing/decreasing effects are applied to determine
   the total cost to play; Rule 9.4 governs costs and their payment.
   Handles: group_name per-unit reduction on PayEnergy, success_live count reduction on MoveCards.
   Mirrors util::find_modify_cost search inside ability.effect tree. */
static const AbilityEffect *find_modify_cost_in_effect(const AbilityEffect *eff) {
    if (!eff) return NULL;
    if (rb_effect_action_type(eff) == RB_ACTION_MODIFY_COST) return eff;
    for (int i = 0; i < eff->n_child; i++) {
        const AbilityEffect *found = find_modify_cost_in_effect(eff->child[i]);
        if (found) return found;
    }
    if (eff->primary_effect) { const AbilityEffect *f = find_modify_cost_in_effect(eff->primary_effect); if (f) return f; }
    if (eff->alternative_effect) { const AbilityEffect *f = find_modify_cost_in_effect(eff->alternative_effect); if (f) return f; }
    if (eff->look_action) { const AbilityEffect *f = find_modify_cost_in_effect(eff->look_action); if (f) return f; }
    if (eff->select_action) { const AbilityEffect *f = find_modify_cost_in_effect(eff->select_action); if (f) return f; }
    return NULL;
}
static void clone_cost_into(const AbilityEffect *c, AbilityEffect *out) {
    memset(out, 0, sizeof(*out));
    if (!c) return;
    *out = *c; /* shallow clone; extra strings are shared (read-only) */
}

/* resolver.rs::per_unit_reduction (1191-1193) — ONE definition of the
 * `(units / per_unit_count.max(1)) * amount` math. */
static int per_unit_reduction(int total_units, int per_unit_count, int unit_amount) {
    if (per_unit_count < 1) per_unit_count = 1;
    return (total_units / per_unit_count) * unit_amount;
}

/* Write `value` into the cloned cost's `key` extra, inserting the pair when the
 * key is absent. Rust's `cost.set_energy_count(Some(n))` always leaves a
 * readable value behind; the previous C code only rewrote an EXISTING
 * "energy_count" pair and silently dropped the whole reduction when the key
 * had never been decoded.
 *
 * The clone is SHALLOW, so an existing value string is still owned by the
 * decoded ability effect and must NOT be freed here. Returns the index of a
 * pair this call allocated (owned solely by the clone, released by
 * cost_clone_release), or -1 when nothing was allocated. */
static int cost_set_energy_count(AbilityEffect *cost, int value) {
    if (!cost) return -1;
    char buf[16];
    snprintf(buf, sizeof(buf), "%d", value);
    int had = rbe_energy_count_has(cost);
    rbe_energy_count_set(cost, buf);
    return had ? -1 : RB_EX_ENERGY_COUNT;
}

static void cost_clone_release(AbilityEffect *cost, int inserted_index) {
    rb_effect_release_extra_slot(cost, inserted_index);
}

/* resolver.rs::apply_per_unit_cost_reduction (1196-1253). */
static void apply_per_unit_cost_reduction(GameState *g, AbilityEffect *cost,
                                          const AbilityEffect *mod_cost,
                                          int *inserted_index) {
    int per_unit_count = 1;
    /* resolver.rs:1497 reads `mod_cost.per_unit_count_any()` — a TYPED field.
       vm.c:1040-1043 stores `per_unit_count` in AbilityEffect::per_unit_count and
       `continue`s, so it is NEVER in the extras table (MEASURED 0 of 155 effect
       nodes across 136 abilities carry it as an extra). This read was therefore
       permanently NULL and every per-unit cost reduction divided by 1. The
       struct field is authoritative and wins; the extras read is kept only as
       the fallback so a future decoder change cannot lose the value. */
    const char *puc = mod_cost->per_unit_count > 0 ? NULL : rbe_per_unit_count_str(mod_cost);
    if (mod_cost->per_unit_count > 0) per_unit_count = mod_cost->per_unit_count;
    else if (puc) per_unit_count = atoi(puc);
    if (per_unit_count < 1) per_unit_count = 1;
    int unit = mod_cost->count >= 0 ? mod_cost->count : 1;
    const char *per_unit_type = rbe_per_unit_type_str(mod_cost);

    if (per_unit_type && !strcmp(per_unit_type, "group_name")) {
        /* Rust only folds the reduction into an energy cost. The C port used to
         * subtract from `count` for ANY cost, and rb_pay_cost charges
         * pay_energy from `energy_count` (cost.c:828) — so on a pay_energy
         * cost carrying a decoded `count` the reduction landed on a field the
         * engine never reads and the discount was silently lost. */
        if (rb_effect_action_type(cost) != RB_ACTION_PAY_ENERGY) return;
        int groups = rb_distinct_stage_groups(g, g->active);
        int reduction = per_unit_reduction(groups, per_unit_count, unit);
        int current = rb_cost_energy_count_any(cost);
        if (current < 0) current = 0;
        int next = current - reduction;
        if (next < 0) next = 0;
        if (inserted_index) *inserted_index = cost_set_energy_count(cost, next);
        if (rb_ability_debug_enabled())
            fprintf(stderr, "[COST_REDUCE_ENERGY] groups=%d per_unit_cnt=%d unit=%d "
                            "reduction=%d energy_count=%d->%d\n",
                    groups, per_unit_count, unit, reduction, current, next);
        return;
    }
    if (per_unit_type && (!strcmp(per_unit_type, "success_live_card_zone") ||
                          !strcmp(per_unit_type, "success_live_zone") ||
                          !strcmp(per_unit_type, "live_card_zone") ||
                          !strcmp(per_unit_type, "live_zone"))) {
        /* PB1-007: hand discard 3 reduced by 1 per success live. Rust gates
         * this branch on a move_cards cost as well. */
        if (rb_effect_action_type(cost) != RB_ACTION_MOVE_CARDS) return;
        /* resolver.rs:1229-1233 — the success zone belongs to the queue
         * entry's player (defaulting to player 1), NOT to g->active. */
        int pl = 0;
        int cur_entry = g->queue.cur;
        if (cur_entry >= 0 && cur_entry < g->queue.n_entries) {
            const char *pid = g->queue.entries[cur_entry].player_id;
            if (pid && pid[0] == 'p' && (pid[1] == '1' || pid[1] == '2'))
                pl = pid[1] - '1';
        }
        int success_len = g->p[pl].success.n;
        int reduction = per_unit_reduction(success_len, per_unit_count, unit);
        int current = cost->count >= 0 ? cost->count : 0;
        int next = current - reduction;
        if (next < 0) next = 0;
        cost->count = next;
        if (rb_ability_debug_enabled())
            fprintf(stderr, "[COST_REDUCE_HAND] pl=%d success_len=%d per_unit_cnt=%d "
                            "unit=%d reduction=%d new_count=%d\n",
                    pl, success_len, per_unit_count, unit, reduction, next);
    }
}

static void apply_modify_cost_to_ability_cost_into(GameState *g, const AbilityEffect *cost, const Ability *ability, int *inserted_index, AbilityEffect *out) {
    clone_cost_into(cost, out);
    if (inserted_index) *inserted_index = -1;
    if (!ability || !ability->effect) return;
    const AbilityEffect *mod = find_modify_cost_in_effect(ability->effect);
    if (!mod) return;
    const char *op = rbe_operation_str(mod);
    int per_unit = rbe_per_unit_int(mod) == 1;
    if (!op || strcmp(op, "subtract") != 0) return;
    if (!per_unit) return;
    apply_per_unit_cost_reduction(g, out, mod, inserted_index);
}

/* In-place twin of apply_modify_cost_to_ability_cost for callers that OWN the
   cost structure (the inline activation path keeps its decode in
   RbResolverState.trees.activation across the prompt, so the folded extras are released
   by rb_free_ability like any other decoded field). Rust folds into a copy
   only because the Ability is Arc-shared and immutable there
   (resolver.rs:1396-1408); the arithmetic is the same
   `apply_per_unit_cost_reduction`. */
void rb_resolver_fold_cost_reduction(GameState *g, AbilityEffect *cost,
                                     const Ability *ability) {
    if (!g || !cost || !ability || !ability->effect) return;
    const AbilityEffect *mod = find_modify_cost_in_effect(ability->effect);
    if (!mod) return;
    const char *op = rbe_operation_str(mod);
    int per_unit = rbe_per_unit_int(mod) == 1;
    if (!op || strcmp(op, "subtract") != 0) return;
    if (!per_unit) return;
    int inserted_index = -1;
    apply_per_unit_cost_reduction(g, cost, mod, &inserted_index);
}

/* ── Card helpers delegation ── */
int rb_resolver_card_matches_type(int cid, const char *filter) {
    return rb_card_matches_type(cid, filter);
}
int rb_resolver_card_matches_cost_limit(int card_id, int cost_limit, const char *op) {
    if (cost_limit < 0) return 1;
    return rb_card_matches_cost_limit(card_id, cost_limit, op);
}
void rb_resolver_fmt_card(int cid, char *out, size_t out_sz) {
    if (!out || out_sz == 0) return;
    out[0] = '\0';
    Card c;
    if (rb_decode_card_by_index((uint32_t)cid, &c)) {
        if (c.name) { strncpy(out, c.name, out_sz - 1); out[out_sz - 1] = '\0'; }
        rb_free_card(&c);
    }
}
const char *rb_resolver_fmt_ids(const int *ids, int n) {
    static char buf[1024];
    buf[0] = '\0';
    int pos = 0;
    for (int i = 0; i < n && pos < (int)sizeof(buf) - 4; i++) {
        if (i > 0) buf[pos++] = ',';
        pos += snprintf(buf + pos, sizeof(buf) - pos, "%d", ids[i]);
    }
    return buf;
}
const char *rb_resolver_merge_group_names(const char **groups, int n) {
    static char buf[1024];
    buf[0] = '\0';
    int pos = 0;
    for (int i = 0; i < n && pos < 1000; i++) {
        if (groups[i]) {
            int len = strlen(groups[i]);
            if (pos > 0) buf[pos++] = ',';
            if (pos + len < 1000) { memcpy(buf + pos, groups[i], len); pos += len; }
        }
    }
    buf[pos] = '\0';
    return buf;
}

/* ── can_activate_effect (faithful, resolver.rs:278) ──
   Rule 9.6.2: ability play/resolution procedure; the activation condition and
   the effect condition decide whether 9.6.2.4 executes the effect.
   Mirrors Rust control flow: activation_condition gate (with position merge),
   condition cache, condition merge (position + group_names), standalone activation_position check.
*/
int rb_can_activate_effect(const GameState *g, int actor, const AbilityEffect *eff, int host_cid) {
    if (!g || !eff) return 1;

    /* resolver.rs:581-582 — `let mut dbg = AbDebug::new(); dbg.effect(effect);`, the
       FIRST thing can_activate_effect does, before the activation-condition
       gate. A per-effect AbDebug, separate from the one resolve_ability owns,
       exactly as in Rust: both write to the same global trace buffer. */
    RbAbDebug eff_dbg;
    rb_abdebug_init(&eff_dbg);
    rb_abdebug_effect(&eff_dbg, eff);

    /* ── Activation condition check (resolver.rs:451-493) ──
       Only evaluated when cost has not already been paid. This is a SEPARATE
       gate from `condition`: Rust reads effect.activation_condition_parsed_any()
       (resolver.rs:458) and, on failure, returns false BEFORE the main gate is
       ever reached (resolver.rs:488-490). Abilities that carry both must
       satisfy both — an early return here used to skip the has_moved gate.

       The gate is the ACTIVATION tree, not eff->condition. 13 abilities carry
       one and on 9 of them eff->condition is NULL, and
       rb_eval_condition_for_host returns 1 for NULL (condition.c:1581) — so
       evaluating eff->condition here was live-but-vacuous: on those 9 the
       ability was never actually gated. */
    int cost_already_paid = 0;
    int cur = g->queue.cur;
    if (cur >= 0 && cur < RB_QUEUE_DEPTH && g->queue.entries[cur].cost_paid) cost_already_paid = 1;

    if (!cost_already_paid && eff->activation_condition) {
        /* resolver.rs:461-482 — the patched copy is only made when the position
           overlay would actually write; the plain path evaluates the decoded
           tree as-is. The verdict drain rides with the clone in Rust, so it is
           reproduced verbatim: drained on success, kept on failure. */
        Condition act_tmp;
        int act_injected = 0;
        const Condition *act_eval =
            position_overlay(eff, eff->activation_condition, &act_tmp, &act_injected);
        int act_passed;
        if (act_injected) {
            int act_snapshot = rb_log_buffer_len();
            act_passed = rb_eval_condition_for_host(g, actor, host_cid, act_eval);
            if (act_passed) rb_resolver_drain_verdicts_since((GameState *)g, act_snapshot);
        } else {
            act_passed = rb_eval_condition_for_host(g, actor, host_cid, eff->activation_condition);
        }
        if (act_injected) overlay_release(&act_tmp);
        /* Fail closed rather than vacuously pass (resolver.rs:488-490). */
        if (!act_passed) return 0;
    }

    /* ── Main condition gate (resolver.rs:335-404) ── */
    if (eff->condition) {
        if (rb_effect_action_type(eff) == RB_ACTION_CONDITIONAL_ALTERNATIVE) return 1; /* branch selector, not gate */

        /* Check cache first (resolver.rs:341) */
        int cached = 0;
        if (cached_condition_verdict(g, eff->condition, &cached)) return cached;

        /* Build a temporary condition for evaluation, injecting position/group_names */
        Condition tmp_cond;
        int injected = 0;
        const Condition *cond_for_eval = eff->condition;

        /* Merge effect position into condition if condition lacks position info
           (same overlay the activation pre-check above uses). */
        cond_for_eval = position_overlay(eff, cond_for_eval, &tmp_cond, &injected);

        /* Merge group_names: only for AppearanceCondition or conditions with distinct=true */
        const char *eff_group = rb_effect_group_names_any(eff);
        int needs_group = 0;
        if (cond_for_eval) {
            needs_group = cond_is_appearance(cond_for_eval) || cond_get_distinct(cond_for_eval);
        }
        if (needs_group && cond_for_eval) {
            const char *cond_group = cond_get_group_names(cond_for_eval);
            if ((!cond_group || !cond_group[0]) && eff_group && eff_group[0]) {
                if (!injected) {
                    tmp_cond = *cond_for_eval;
                    cond_for_eval = &tmp_cond;
                    injected = 1;
                }
                if (tmp_cond.n_fields < RB_MAX_COND_FIELD) {
                    tmp_cond.fields[tmp_cond.n_fields].key = rb_strdup2("group_names");
                    tmp_cond.fields[tmp_cond.n_fields].v.tag = RB_TAG_STR;
                    tmp_cond.fields[tmp_cond.n_fields].v.s = rb_strdup2(eff_group);
                    tmp_cond.n_fields++;
                    tmp_cond.typed_valid = 0;
                }
            }
        }

        /* resolver.rs:466-476 — drain the gate's own verdicts on success (the
           condition is re-evaluated during execution); keep them on failure. */
        int cond_snapshot = rb_log_buffer_len();
        int passed = rb_eval_condition_for_host(g, actor, host_cid, cond_for_eval);

        /* Free injected fields (same release the overlay's own caller uses). */
        if (injected) overlay_release(&tmp_cond);

        store_condition_verdict((GameState *)g, eff->condition, passed);
        if (passed) rb_resolver_drain_verdicts_since((GameState *)g, cond_snapshot);
        if (rb_debug_enabled("RB_MOVE_DEBUG"))
            fprintf(stderr, "[CAN_ACTIVATE] host=%d actor=%d action=%s passed=%d\n",
                    host_cid, actor, rb_effect_action_str(eff) ? rb_effect_action_str(eff) : "-", passed);
        if (!passed) return 0;
    }

    /* ── Standalone activation_position check for effects with no condition (resolver.rs:409-430) ── */
    if (!eff->condition) {
        /* Q240 (resolver.rs:840): activation_position is checked against the
           activating card's OWN stage area; no matching area means the effect
           does not apply. */
        const char *actpos = rb_effect_activation_position(eff);
        if (actpos && actpos[0] && host_cid >= 0) {
            int pos = rb_find_card_stage_position(g, host_cid);
            if (rb_debug_enabled("RB_MOVE_DEBUG"))
                fprintf(stderr, "[ACT_POS] host=%d actpos='%s' pos=%d\n",
                        host_cid, actpos ? actpos : "-", pos);
            if (pos < 0) return 0;
            int passes = 0;
            char buf[64]; strncpy(buf, actpos, sizeof(buf)-1); buf[sizeof(buf)-1]='\0';
            char *tok = strtok(buf, ",");
            while (tok) {
                int idx = rb_activation_position_index(tok);
                if (idx >= 0 && idx < RB_STAGE_SIZE && idx == pos) { passes = 1; break; }
                tok = strtok(NULL, ",");
            }
            if (!passes) return 0;
        }
    }
    return 1;
}

/* ── get_trigger_ability_infos (resolver.rs::get_trigger_ability_infos) ── */
int rb_resolver_trigger_infos(const GameState *g, int actor, const char *trigger, AbilityInfo *out, int max) {
    if (!g || !trigger || !out || max <= 0) return 0;
    int n = 0;
    const RbPlayer *P = &g->p[actor];
    int zone[RB_STAGE_SIZE + 32];
    int zn = 0;
    for (int s = 0; s < RB_STAGE_SIZE; s++) if (P->stage[s] >= 0) zone[zn++] = P->stage[s];
    for (int i = 0; i < P->success.n && zn < (int)(sizeof(zone)/sizeof(zone[0])); i++) zone[zn++] = P->success.cards[i];
    for (int i = 0; i < P->live.n && zn < (int)(sizeof(zone)/sizeof(zone[0])); i++) zone[zn++] = P->live.cards[i];
    for (int i = 0; i < P->hand.n && zn < (int)(sizeof(zone)/sizeof(zone[0])); i++) zone[zn++] = P->hand.cards[i];
    for (int i = 0; i < P->energy.n && zn < (int)(sizeof(zone)/sizeof(zone[0])); i++) zone[zn++] = P->energy.cards[i];
    for (int z = 0; z < zn && n < max; z++) {
        int cid = zone[z];
        int nab = rb_card_num_abilities((uint32_t)cid);
        for (int a = 0; a < nab && n < max; a++) {
            Ability ab; if (!rb_decode_card_ability((uint32_t)cid, a, &ab)) continue;
            if (rb_ability_matches_trigger(&ab, trigger)) {
                out[n].cid = cid; out[n].ability_idx = a; out[n].trigger = trigger; n++;
            }
            rb_free_ability(&ab);
        }
    }
    return n;
}

/* ── player_prefix (resolver.rs:1512) ──
   The Rust resolver carries its OWN player_prefix, and it is NOT the one in
   game_state_core (rb_gsc_player_prefix_id, which reads the activating card's
   owner off the stage and its `under_cards`) nor the one in cost.c (which also
   scans the ENERGY zone). Rust's resolver twin reads three zones in this order:

       activating_card in p1.stage | p1.live_card_zone | p1.hand -> "P1"
       activating_card in p2.stage | p2.live_card_zone | p2.hand -> "P2"
       otherwise the ACTIVE player's index

   The zone set matters: a card that is in nobody's hand or stage (a waited
   member is still in stage, but a card in the success zone or the deck is in
   NEITHER) falls through to the active-player arm here, where the game_state_core
   twin would return the active player too but the cost.c twin would return "??".
   Implemented as a twin rather than aliased so this file keeps a body for every
   Rust function it ports; it is exercised through push_ability_result below. */
static const char *player_prefix(const GameState *g) {
    if (!g) return "??";
    int cid = g->activating_card;
    if (cid >= 0) {
        for (int pl = 0; pl < 2; pl++) {
            const RbPlayer *P = &g->p[pl];
            for (int s = 0; s < RB_STAGE_SIZE; s++)
                if (P->stage[s] == cid) return pl == 0 ? "P1" : "P2";
            for (int i = 0; i < P->live.n; i++)
                if (P->live.cards[i] == cid) return pl == 0 ? "P1" : "P2";
            for (int i = 0; i < P->hand.n; i++)
                if (P->hand.cards[i] == cid) return pl == 0 ? "P1" : "P2";
        }
    }
    return g->active == 0 ? "P1" : "P2";
}

/* ── push_ability_result (resolver.rs:971-1039) ──
   Rust builds the structured LogMetadata::AbilityResolution here, and its FIRST
   step is `let pp = gs.player_prefix();` (resolver.rs:992). This C body used to
   be a `(void)` no-op for all three parameters, so player_prefix had no caller
   in this file at all. It now emits the prefix, the result word, the activating
   card and any error on the debug channel, which is where Rust's own
   log::debug! in the same function writes and which every other C file in this
   tree gates on with rb_ability_debug_enabled(). The canonical trigger, the
   ability text and the zone stay out: they are inputs to the STRUCTURED record,
   and C's rb_log_push_verdict takes a plain verdict line rather than a metadata
   record, so emitting them would invent a format no reader here consumes. */
static void push_ability_result(GameState *g, const char *result, const char *error_msg) {
    if (!g || !rb_ability_debug_enabled()) return;
    fprintf(stderr, "[ABILITY_RESULT] %s %s card=%d%s%s\n",
            player_prefix(g), result ? result : "?",
            g->activating_card,
            error_msg ? " error=" : "", error_msg ? error_msg : "");
}

/* ── record_ability_use_guarded (resolver.rs:755) ── */
static void record_ability_use_guarded(GameState *g, int card_id, int ability_idx, int turn, const Ability *ability, int unconditional) {
    if (!ability || ability->use_limit < 0) return; /* no use_limit = no guard needed */
    int can = unconditional;
    if (!can) {
        if (!ability->effect) can = 1;
        else can = rb_can_activate_effect(g, g->active, ability->effect, card_id);
    }
    if (can) rb_record_ability_use(g, card_id, ability_idx);
}

/* ── resolve_ability orchestrator (resolver.rs:821) ──
   Rule 9.6.2: the play/resolve procedure for an ability (9.6.2.1 specify,
   9.6.2.2 choose, 9.6.2.3 determine and pay cost, 9.6.2.4 resolve the effect).
   Faithful C translation: early current_ability set, use_limit guard, keyword gate,
   cost payment with modify_cost folding, pending_choice branch, post-cost keywords,
   optional-cost skip, effect condition, execute_effect, pending_choice handling,
   final use recording.
   Returns 0 on error (caller should surface), 1 on Ok.
   *resolved = 1 when effect executed or choice emitted.

   The BODY lives in resolve_ability_body so the AbDebug trace buffer is flushed
   on EVERY exit, exactly once. Rust never has to think about this: `dbg` is a
   local, and its lines sit in the process-global ABILITY_LOG_BUFFER drained by
   AbDebug::flush_to_* — which C only reaches through this one seam. Collapsing
   the body's eleven early returns into a single flush would mean a goto chain;
   a wrapper leaves every one of them untouched. */
/* Rust keeps `use_limit_recorded` on the ENTRY, so one activation records one
   use. The C entry flag covers the queued path, but on the no-entry path the
   same activation records at several sites (measured [USE_REC] cid=1417
   idx=1 before=0 then before=1). This pair is the last recorded key for ONE
   activation; it lives on the C stack of rb_resolve_ability, so nested
   resolutions naturally have their own scope with no save/restore statics. */
typedef struct { int cid; int idx; } RbUseKey;

/* Record ONE use for this activation: the first site wins, later sites for the
   same (card, ability) are no-ops. */
static int use_record_once(GameState *g, int cid, int idx, RbUseKey *last) {
    if (!g || cid < 0) return 0;
    if (last->cid == cid && last->idx == idx) return 0;
    int before = rb_use_count(&g->queue, cid, idx, g->turn);
    rb_record_ability_use(g, cid, idx);
    int after = rb_use_count(&g->queue, cid, idx, g->turn);
    if (after > before) { last->cid = cid; last->idx = idx; }
    return after > before;
}
/* The guarded variant decides internally whether a use is spent; the key is
   only claimed when the count really moved. */
static void use_record_guarded_once(GameState *g, int cid, int idx, int turn,
                                    const Ability *ab, RbUseKey *last) {
    if (!g || cid < 0) return;
    if (last->cid == cid && last->idx == idx) return;
    int before = rb_use_count(&g->queue, cid, idx, turn);
    record_ability_use_guarded(g, cid, idx, turn, ab, 0);
    if (rb_use_count(&g->queue, cid, idx, turn) > before) {
        last->cid = cid; last->idx = idx;
    }
}
static int resolve_ability_body(GameState *g, int actor, const Ability *ab, int ability_idx,
                                int host_cid, int *resolved, RbUseKey *last_use) {
    if (resolved) *resolved = 0;
    if (!g || !ab) return 0;
    if (rb_ability_debug_enabled() && host_cid == 1049)
        fprintf(stderr, "[RESOLVE_MERMAID] cur=%d state=%d pending=%d cost=%d started=%d effect=%s\n",
                g->queue.cur, g->queue.state, g->queue.has_pending,
                g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries ? g->queue.entries[g->queue.cur].cost_paid : -1,
                g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries ? g->queue.entries[g->queue.cur].effect_started : -1,
                ab->effect && rb_effect_action_str(ab->effect) ? rb_effect_action_str(ab->effect) : "none");

    /* resolver.rs:1273 — `let mut dbg = AbDebug::new();`, then passed by &mut to
       pay_ability_cost (:1095) and run_ability_effect (:1150), both of which C
       has inlined into this body. One local therefore serves every site below,
       which is the same object Rust threads through those two helpers. */
    RbAbDebug dbg;
    rb_abdebug_init(&dbg);

    /* resolver.rs:1280-1303 — the three identity Strings, built only when a
       tracer is on (Rust's `debug_on`) and EMPTY when there is no activating
       card (`unwrap_or_default()`), not "?": a card-less resolution must print
       `"" [] ()` exactly as Rust does. */
    char card_name[256];
    char card_no[64];
    char card_id[24];
    card_name[0] = '\0'; card_no[0] = '\0'; card_id[0] = '\0';
    if (rb_ability_debug_enabled() && host_cid >= 0) {
        Card cd;
        if (rb_decode_card_by_index((uint32_t)host_cid, &cd)) {
            if (cd.name) { strncpy(card_name, cd.name, sizeof(card_name) - 1); card_name[sizeof(card_name) - 1] = '\0'; }
            const char *no = rb_card_string(cd.card_no_idx);
            if (no) { strncpy(card_no, no, sizeof(card_no) - 1); card_no[sizeof(card_no) - 1] = '\0'; }
            rb_free_card(&cd);
        }
        snprintf(card_id, sizeof(card_id), "%d", host_cid);
    }
    /* resolver.rs:1316 */
    rb_abdebug_ability(&dbg, card_name, card_no, card_id, ab);

    /* compute ability_key = (host_cid, ability_idx, g->turn) for use-limit recording */
    int ability_key_valid = (host_cid >= 0);
    int ability_key_cid = host_cid;
    int ability_key_idx = ability_idx;
    int ability_key_turn = g->turn;

    /* ── use_limit pre-check (Rust line 861-874) ── */
    if (ab->use_limit >= 0 && host_cid >= 0) {
        if (check_use_limit_reached_self(g, host_cid, ability_idx, ab->use_limit)) {
            int used = rb_ability_uses_used(g, host_cid, ability_idx);
            char msg[128];
            snprintf(msg, sizeof(msg), "Ability already used %d of %d times this turn", used, ab->use_limit);
            push_ability_result(g, "skipped", msg);
            return 0;
        }
    }

    /* ── activation keyword pre-check (Rust line 877-892) ── */
    if (host_cid >= 0) {
        if (!check_keywords(g, ab, host_cid)) {
            push_ability_result(g, "position_fail", "Activation keywords not satisfied");
            return 0;
        }
    }

    int cost_already_paid = 0;
    int cur = g->queue.cur;
    if (cur >= 0 && cur < RB_QUEUE_DEPTH && g->queue.entries[cur].cost_paid) cost_already_paid = 1;

    /* ── pay cost (Rust line 899-926) ── */
    if (!cost_already_paid && ab->cost) {
        int inserted_index = -1;
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(AbilityEffect, eff_cost_heap);
        if (!eff_cost_heap) return 0;
        apply_modify_cost_to_ability_cost_into(g, ab->cost, ab, &inserted_index, eff_cost_heap);
#define eff_cost (*eff_cost_heap)
#else
        AbilityEffect eff_cost;
        apply_modify_cost_to_ability_cost_into(g, ab->cost, ab, &inserted_index, &eff_cost);
#endif
        int paid = rb_pay_cost(g, actor, &eff_cost);
        cost_clone_release(&eff_cost, inserted_index);
#ifdef RB_PROFILE_TIGHT
#undef eff_cost
#endif
        if (!paid) {
            /* Rule 9.4.2.3: if any part of a cost cannot be paid, none of it
               can be paid. */
            /* resolver.rs:1108 — `dbg.p("RESULT", "COST FAILED: {e}")`. Rust
               formats the Err string its pay_cost returned; C's rb_pay_cost
               returns a bare int, so the SAME literal C already hands
               push_ability_result is used rather than a second invented one. */
            rb_abdebug_p(&dbg, "RESULT", "COST FAILED: cost payment failed");
            push_ability_result(g, "cost_fail", "cost payment failed");
            return 0;
        }
        /* resolver.rs:1113 — `dbg.p("RESULT", "cost paid")`, emitted on the
           success side of pay_cost and BEFORE the pending-choice check. */
        rb_abdebug_p(&dbg, "RESULT", "cost paid \xE2\x9C\x93");

        /* cost paid log is handled inside rb_pay_cost */
        /* check if cost emitted a pending choice */
        if (g->queue.has_pending) {
            /* mark cost_paid on entry */
            if (cur >= 0 && cur < RB_QUEUE_DEPTH) g->queue.entries[cur].cost_paid = 1;
            /* INLINE resolution (no queue entry owns this ability): the
               effect must survive the cost prompt. Rust resumes it from the
               ENTRY after the cost answer (resolver.rs:1344-1346 stores the
               prompt and returns; turn/actions/mod.rs:103-128 re-enters
               resolve_ability, which runs run_ability_effect because
               cost_already_paid short-circuits the payment at
               resolver.rs:1096-1098). With no entry the C had no owner for
               the effect at all, so after the discard answer the
               conditional_alternative never executed ([CONT_SIB] cont=0x0
               keep_valid=0). Park it exactly as the inline 登場 loop does
               (engine.c:1236-1238): the answer path re-runs queue.deferred
               when a non-cost prompt is answered. */
            if (!(cur >= 0 && cur < g->queue.n_entries) && ab->effect) {
                rb_resolver_set_deferred_eff(g, ab->effect);
                rb_resolver_set_resume_host(g, host_cid);
                rb_resolver_set_resume_eff(g, ab->effect);
            }
            rb_resolver_store_pending_choice(g);
            if (resolved) *resolved = 1;
            return 1;
        }
    }

    /* ── record use_limit early (Rust line 944-952) ──
       Only when: not cost_already_paid, no pending_choice, not conditional_on_optional,
       not optional_effect. */
    int is_cond_opt = ab->effect && rb_effect_action_type(ab->effect) == RB_ACTION_CONDITIONAL_ON_OPTIONAL;
    int is_optional_effect = ab->effect && ab->effect->is_optional;
    if (!cost_already_paid && !g->queue.has_pending && !is_cond_opt && !is_optional_effect) {
        if (ability_key_valid) {
            use_record_guarded_once(g, ability_key_cid, ability_key_idx, ability_key_turn, ab, last_use);
        }
    }

    /* pending choice from cost payment: store and return */
    if (g->queue.has_pending) {
        if (!cost_already_paid && cur >= 0 && cur < g->queue.n_entries) g->queue.entries[cur].cost_paid = 1;
        /* Same inline-resolution park as the arm above (see the long note
           there): with no entry owning the ability, the effect has no other
           owner across the prompt round trip. */
        if (!(cur >= 0 && cur < g->queue.n_entries) && ab->effect &&
            !rb_resolver_deferred_eff(g)) {
            rb_resolver_set_deferred_eff(g, ab->effect);
            rb_resolver_set_resume_host(g, host_cid);
            rb_resolver_set_resume_eff(g, ab->effect);
        }
        rb_resolver_store_pending_choice(g);
        if (resolved) *resolved = 1;
        return 1;
    }

    /* ── post-cost position keyword check (Rust line 966-976) ── */
    if (host_cid >= 0) {
        char err[128] = {0};
        if (!check_post_cost_position_keywords(g, ab, host_cid, err, sizeof(err))) {
            push_ability_result(g, "position_fail", NULL);
            if (resolved) *resolved = 1;
            return 1; /* Ok(()) but effect skipped */
        }
    }

    /* mark cost_paid when auto-resolved without creating a pending choice */
    if (!cost_already_paid && ab->cost && !g->queue.has_pending) {
        if (cur >= 0 && cur < g->queue.n_entries) g->queue.entries[cur].cost_paid = 1;
    }

    /* ── optional cost was skipped -> effect not executed (Rust line 988-1007) ── */
    int cur2 = g->queue.cur;
    int cost_was_skipped = 0;
    if (cur2 >= 0 && cur2 < g->queue.n_entries && g->queue.entries[cur2].optional_cost_result == 0) cost_was_skipped = 1;
    if (cost_was_skipped) {
        if (cur2 >= 0 && cur2 < g->queue.n_entries) g->queue.entries[cur2].effect_started = 1;
        push_ability_result(g, "skipped", "optional cost not paid");
        if (resolved) *resolved = 1;
        return 1;
    }

    /* ── effect condition gate + execute (Rust line 1009-1088) ── */
    if (ab->effect) {
        int needs_gate = (ab->effect->condition != NULL) ||
                         (ab->effect->activation_condition != NULL) ||
                         rbe_activation_condition_parsed_has(ab->effect);
        if (needs_gate) {
            int passed = rb_can_activate_effect(g, actor, ab->effect, host_cid);
            if (!passed) {
                /* For 起動 abilities, the player deliberately paid the cost,
                   so the attempt counts toward the turn limit. */
                if (ab->use_limit >= 0 && ability_is_activation(ab) && host_cid >= 0) {
                    use_record_once(g, host_cid, ability_idx, last_use);
                }
                /* resolver.rs:1183 — `dbg.p("RESULT", "effect condition not met
                   — skipped")`, on the `!passed` arm of run_ability_effect. */
                rb_abdebug_p(&dbg, "RESULT", "effect condition not met \xE2\x80\x94 skipped");
                push_ability_result(g, "failure", NULL);
                if (resolved) *resolved = 1;
                return 1;
            }
        }
        /* execute effect - carry host_cid for per-card attribution */
        rb_execute_effect_ex(g, actor, ab->effect, host_cid);
        /* resolver.rs:1189-1190 — `if let Err(e) = self.execute_effect(..) {
           dbg.p("RESULT", "EFFECT FAILED: {e}") }` — is NOT reproduced, and the
           blocker is a type difference, not an oversight: Rust's execute_effect
           returns Result<(), String>, and this line is the only C-visible
           consequence of the Err arm. C's rb_execute_effect_ex returns void —
           an execution failure is reported by the handlers themselves, not
           returned — so there is no `e` to format and no way to know at this
           point whether the Err arm was taken. Emitting an unconditional
           "EFFECT FAILED" here would print a failure Rust does not print on
           every successful resolution. It becomes wireable the moment
           rb_execute_effect_ex grows a Result-shaped return, and until then
           this comment is the record of the gap. */

        if (g->queue.has_pending) {
            if (!cost_already_paid && cur >= 0 && cur < g->queue.n_entries) g->queue.entries[cur].cost_paid = 1;
            /* defer use_limit for conditional_optional / optional position choice */
            int skip_use = 0;
            if (g->queue.pending.kind == RB_CHOICE_SELECT_TARGET && g->queue.pending.target[0]) {
                if (!strcmp(g->queue.pending.target, "conditional_optional")) skip_use = 1;
                if (!strcmp(g->queue.pending.target, "position|destination") && is_optional_effect) skip_use = 1;
            }
            if (host_cid >= 0 && ab->use_limit >= 0 && !skip_use) {
                use_record_once(g, host_cid, ability_idx, last_use);
            }
            /* Mark effect as started when a pending choice comes from effect execution (not cost) */
            int is_paid = cost_already_paid;
            if (!is_paid) {
                int c = g->queue.cur;
                if (c >= 0 && c < g->queue.n_entries && g->queue.entries[c].cost_paid) is_paid = 1;
            }
            if (is_paid) {
                if (cur >= 0 && cur < g->queue.n_entries) g->queue.entries[cur].effect_started = 1;
            }
            rb_resolver_store_pending_choice(g);
            if (resolved) *resolved = 1;
            return 1;
        }
        /* resolver.rs:1202 — `dbg.p("RESULT", "effect applied")`, guarded in
           Rust by `self.awaiting.choice.is_none()`, which is exactly the branch
           this is: the pending-choice arm returned above. */
        rb_abdebug_p(&dbg, "RESULT", "effect applied \xE2\x9C\x93");
        push_ability_result(g, "success", NULL);
    }

    /* ── final use_limit recording (Rust line 1094-1120) ── */
    /* The pending arm above may have recorded THIS activation already (the
       no-entry path has no entry flag to dedupe it); skip a second record for
       the same (card, ability). */
    if (!cost_already_paid && host_cid >= 0 && ab->use_limit >= 0) {
        use_record_guarded_once(g, host_cid, ability_idx, ability_key_turn, ab, last_use);
    }
    if (ability_key_valid && ab->use_limit >= 0) {
        int is_cond_opt2 = ab->effect && rb_effect_action_type(ab->effect) == RB_ACTION_CONDITIONAL_ON_OPTIONAL;
        int guard_ok = 1;
        if (!(cost_already_paid && is_cond_opt2)) {
            if (ab->effect) guard_ok = rb_can_activate_effect(g, actor, ab->effect, host_cid);
        }
        if (guard_ok)
            use_record_once(g, ability_key_cid, ability_key_idx, last_use);
    }

    if (resolved) *resolved = 1;
    return 1;
}

/* ── AbDebug::flush_to_rule_log / flush_to_structured_log (debug.rs:77-97) ──
   Rust calls these from ONE place, game/display.rs:1405 and :1413, while
   building a display state: it drains the process-global ABILITY_LOG_BUFFER
   into game_state.rule_log, caps the result at LOG_BOUND_RULE, then drains the
   (now empty) buffer again into structured_log as category "debug".

   C HAS NO DISPLAY PATH — there is no game_state_to_display in this port, and
   grepping the tree for one returns nothing outside the phase/card-name
   helpers. So the display seam does not exist to wire into, and leaving the
   flush unwired is what made BOTH functions dead: every [AB] line produced by
   the calls above would have sat in the 256-line trace buffer and been
   discarded. The resolution end is therefore the C point at which a buffered
   trace line can reach the log AT ALL, and it is also where Rust's own
   `push_ability_result` writes, so the ordering matches.

   Both drains are called, in Rust's order, even though the second necessarily
   finds the buffer already empty. That is true of Rust too — display.rs:1413
   drains a buffer :1405 just emptied — and calling only the first would leave
   rb_abdebug_flush_to_structured_log dead, which is the very defect class this
   work is closing. */

/* The activation-condition gate with Rust's position OVERLAY, for callers
   outside this file (the inline 登場 loop). resolver.rs:695-734 evaluates
   effect.activation_condition_parsed after merging the effect's own
   position/activation_position into it when the condition names no position of
   its own; a bare evaluation regressed two suites when it was tried inline. */
int rb_activation_condition_ok(GameState *g, int actor, const AbilityEffect *e, int host_cid) {
    if (!g || !e || !e->activation_condition) return 1;
    Condition scratch;
    int injected = 0;
    const Condition *cond = position_overlay(e, e->activation_condition, &scratch, &injected);
    int ok = rb_eval_condition_for_host(g, actor, host_cid, cond);
    if (injected) overlay_release(&scratch);
    return ok;
}

int rb_resolve_ability(GameState *g, int actor, const Ability *ab, int ability_idx, int host_cid, int *resolved) {
    /* One activation = one use, scoped to this stack frame so a nested
       resolution cannot clobber its caller's dedupe key. */
    RbUseKey last_use = { -1, -1 };
    int r = resolve_ability_body(g, actor, ab, ability_idx, host_cid, resolved, &last_use);
    rb_abdebug_flush_to_rule_log(NULL);
    rb_abdebug_flush_to_structured_log(NULL);
    return r;
}

/* ── log.rs verdict-buffer drains (were `(void)` no-ops) ──
   Rust drains the buffered AbilityLogItems into the ability-resolution entry;
   the C keeps the buffer in src/ability/log.c, so these forward to it and
   release the drained items. Bounded by the buffer cap: a drain never grows
   the C heap. */
#define RB_RESOLVER_DRAIN_CAP 64
void rb_resolver_drain_verdicts(GameState *g) {
    (void)g;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(RbAbilityLogItem, items, RB_RESOLVER_DRAIN_CAP);
    if (!items) return;
#else
    RbAbilityLogItem items[RB_RESOLVER_DRAIN_CAP];
#endif
    int n = rb_log_drain_verdicts(items, RB_RESOLVER_DRAIN_CAP);
    for (int i = 0; i < n; i++) rb_log_free_item(&items[i]);
}
void rb_resolver_drain_verdicts_since(GameState *g, int snapshot) {
    (void)g;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(RbAbilityLogItem, items, RB_RESOLVER_DRAIN_CAP);
    if (!items) return;
#else
    RbAbilityLogItem items[RB_RESOLVER_DRAIN_CAP];
#endif
    int n = rb_log_drain_verdicts_since(snapshot, items, RB_RESOLVER_DRAIN_CAP);
    for (int i = 0; i < n; i++) rb_log_free_item(&items[i]);
}
void rb_resolver_push_verdict(GameState *g, const char *text, const char *kind, int passed) {
    (void)g;
    rb_log_push_verdict(text, kind, passed);
}
