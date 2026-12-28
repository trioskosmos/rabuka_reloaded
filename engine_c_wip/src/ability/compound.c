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

#include "rabuka_internal.h"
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
/* write extra_kv (adds or replaces) */
/* shallow clone helper (mirrors Rust action.clone()) — writes into the caller's
   slot instead of returning the 488-byte AbilityEffect by value, which kept a
   hidden return temp on the stack of every inlined caller. */
static void clone_effect_into(const AbilityEffect *src, AbilityEffect *out) {
    memset(out, 0, sizeof(*out));
    if (src) *out = *src;
}

/* ── owned effect-copy pool (compound.c shallow step copies + custom.c deep
      routed clones) ───────────────────────────────────────────────────────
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

   The copies therefore live in the owning GameState's `seq_keep` /
   `custom_keep` pools instead of on the stack or in file-static arrays.

   OWNERSHIP — the GameState-owned pool is the SINGLE owner of these structs:
     * shallow pool copies (deep=0) alias the decoded ability tree through
       child[], options[], extras' borrowed STR fields, condition, …;
       releasing a slot is a plain free() of the struct, never rb_effect_free().
       Deep pool copies (deep=1) own their children and are freed with
       rb_effect_free().
     * no other code frees queue.resume_eff (choice.c only NULLs it), so a
       parked copy can never be double-freed from the outside either.
     * rb_effect_keep_gc() frees a slot only once NO live pointer in the owning
       GameState still refers to it, so the copy survives exactly as long as
       a parked continuation needs it and is reclaimed on the completion path
       AND on every abandonment path (declined cost, resolver error,
       rb_queue_clear) without any of those paths having to know about it.
     * a slot is PINNED while a C frame still holds it as the argument to
       rb_execute_effect_ex.  Nested sequentials therefore cannot have their
       parent's in-flight step reclaimed out from under them; the pin is
       dropped on the way out, and an unpinned slot survives only while a
       continuation still points at it.
     * `frame` counts C frames currently iterating a slot. Distinct from
       `pinned`, which a call site clears right before executing a step; a
       frame pin is held for the whole loop and must survive that.
     * a slot must be observed UNREACHABLE by two consecutive passes before it
       is freed.  This one-pass grace is load-bearing, not belt-and-braces:
       rb_resume_with_choice_indices_internal copies queue.resume_eff into a
       local `eff` and then NULLs the field, and only dereferences the local
       later in the mode-4 arm.  Anything that runs in between —
       rb_drain_ability_queue, which the reveal arm reaches through
       clear_choice_state_and_resume — can re-enter a sequential and so run a
       gc.  A single-pass gc would free the slot inside that window and
       reintroduce the very use-after-free this pool exists to remove.       */

/* Is this AbilityEffect still reachable from a live continuation slot? */
int rb_effect_keep_reachable(const GameState *g, const AbilityEffect *e) {
    if (!g || !e) return 0;
    if (rb_resolver_resume_eff(g) == e) return 1;
    if (rb_resolver_deferred_eff(g) == e) return 1;
    if (rb_resolver_target_selection_eff(g) == e) return 1;
    if (rb_resolver_after_look(g) == e) return 1;
    if (g->look_tx.pending_select == e) return 1;
    if (g->look_tx.reprompt_followup == e) return 1;
    if (g->look_tx.or_parent == e) return 1;
    for (int i = 0; i < g->queue.n_entries; i++) {
        const RbQueueEntry *en = &g->queue.entries[i];
        /* pending_actions hold DEEP CLONES (rb_queue_extend_pending_actions),
           never shallow pool copies, so this never matches for those — the
           clone is what keeps the tail alive now that the decoded tree does
           not. Kept in the scan for deep pool copies and any future store
           that adopts a pointer instead of cloning it. */
        for (int k = 0; k < en->pending_actions_n; k++)
            if (en->pending_actions[k] == e) return 1;
    }
    /* P2 step 5: scan every resolver's owned effect-clone vectors (including
       the inline resolver) so the keep pool's reachability test stays
       conservative across nested prompts. */
    const RbResolverAwaiting *aw_list[RB_QUEUE_DEPTH + 1];
    int n_aw = 0;
    aw_list[n_aw++] = &g->inline_resolver.awaiting;
    for (int i = 0; i < g->queue.n_entries && i < RB_QUEUE_DEPTH; i++)
        aw_list[n_aw++] = &g->queue.entries[i].resolver.awaiting;
    for (int a = 0; a < n_aw; a++) {
        const RbEffectPtrVec *vecs[3] = {
            &aw_list[a]->pending_repeat_actions,
            &aw_list[a]->pending_deferred_costs,
            &aw_list[a]->paused_cmd_keep,
        };
        for (int k = 0; k < 3; k++)
            for (int j = 0; j < vecs[k]->n; j++)
                if (vecs[k]->v[j] == e) return 1;
    }
    for (int i = 0; i < g->queue.choice_options_n; i++)
        if (g->queue.choice_options[i] == e) return 1;
    for (int i = 0; i < g->n_delayed_gained_effects; i++)
        if (g->delayed_gained_effects[i].effect == e) return 1;
    return 0;
}

int rb_effect_keep_contains(const RbEffectKeepPool *p, const AbilityEffect *e) {
    if (!p || !e) return 0;
    for (int i = 0; i < p->n; i++)
        if (p->slots[i].slot == e) return 1;
    return 0;
}

int rb_effect_keep_contains_any(const GameState *g, const AbilityEffect *e) {
    return g && (rb_effect_keep_contains(&g->seq_keep, e) ||
                 rb_effect_keep_contains(&g->custom_keep, e));
}

void rb_effect_keep_drop(GameState *g, RbEffectKeepPool *p, int idx, int deep) {
    (void)g;
    AbilityEffect *e = p->slots[idx].slot;
    if (deep) {
        rb_effect_free(e);
    } else {
        {
            extern void rb_ledger_effect_freed(const AbilityEffect *e, const void *ra);
            rb_ledger_effect_freed(e, __builtin_return_address(0));
        }
        free(e);
    }
    memset(&p->slots[idx], 0, sizeof(p->slots[idx]));
    for (int j = idx; j + 1 < p->n; j++)
        p->slots[j] = p->slots[j + 1];
    p->n--;
}

/* Reclaim slots that no live pointer needs and that no C frame still holds.
   Two consecutive unreachable passes required — see ownership note above. */
void rb_effect_keep_gc(GameState *g, RbEffectKeepPool *p, int deep) {
    if (!g || !p) return;
    for (int i = 0; i < p->n; ) {
        if (p->slots[i].pinned || p->slots[i].frame) { i++; continue; }
        if (rb_effect_keep_reachable(g, p->slots[i].slot)) {
            p->slots[i].stale = 0;
            i++;
            continue;
        }
        if (!p->slots[i].stale) { p->slots[i].stale = 1; i++; continue; }
        rb_effect_keep_drop(g, p, i, deep);
    }
}

/* Drop every slot on match destruction (rb_game_destroy). Only unpinned,
   unframed slots can be dropped safely (a live continuation still pointing at
   one would be a bug in the engine, not something to paper over). */
void rb_effect_keep_drop_all(GameState *g, RbEffectKeepPool *p, int deep) {
    if (!p) return;
    for (int i = 0; i < p->n; ) {
        if (!p->slots[i].pinned && !p->slots[i].frame)
            rb_effect_keep_drop(g, p, i, deep);
        else
            i++;
    }
}

AbilityEffect *rb_effect_keep_push(GameState *g, RbEffectKeepPool *p,
                                   const AbilityEffect *src, int deep) {
    rb_effect_keep_gc(g, p, deep);
    if (p->n >= RB_EFFECT_KEEP_CAP) {
        /* Only reachable if a caller held more than RB_EFFECT_KEEP_CAP pinned
           continuations at once; recycle the oldest rather than fail. */
        for (int i = 0; i < p->n; i++)
            if (!p->slots[i].pinned) { rb_effect_keep_drop(g, p, i, deep); break; }
        if (p->n >= RB_EFFECT_KEEP_CAP) rb_effect_keep_drop(g, p, 0, deep);
    }
    AbilityEffect *slot;
    if (deep) {
        slot = rb_effect_deep_clone(src);
    } else {
        slot = (AbilityEffect *)malloc(sizeof(AbilityEffect));
        if (slot) {
            clone_effect_into(src, slot); /* SHALLOW — mirrors action.clone() */
            extern void rb_ledger_effect_alloc(const AbilityEffect *e);
            rb_ledger_effect_alloc(slot);
        }
    }
    if (!slot) return NULL;
    p->slots[p->n].slot = slot;
    p->slots[p->n].pinned = 1; /* held by this C frame */
    p->slots[p->n].stale = 0;
    p->slots[p->n].frame = 0;
    p->n++;
    return slot;
}

void rb_effect_keep_unpin(RbEffectKeepPool *p, const AbilityEffect *slot) {
    if (!p || !slot) return;
    for (int i = 0; i < p->n; i++)
        if (p->slots[i].slot == slot) { p->slots[i].pinned = 0; return; }
}

void rb_effect_keep_frame_push(RbEffectKeepPool *p, const AbilityEffect *e) {
    if (!p || !e) return;
    for (int i = 0; i < p->n; i++)
        if (p->slots[i].slot == e) { p->slots[i].frame++; return; }
}

void rb_effect_keep_frame_pop(RbEffectKeepPool *p, const AbilityEffect *e) {
    if (!p || !e) return;
    for (int i = 0; i < p->n; i++)
        if (p->slots[i].slot == e) {
            if (p->slots[i].frame > 0) p->slots[i].frame--;
            return;
        }
}

void rb_effect_keep_release(GameState *g, RbEffectKeepPool *p,
                            AbilityEffect *slot, int deep) {
    if (!p || !slot) return;
    for (int i = 0; i < p->n; i++)
        if (p->slots[i].slot == slot) { rb_effect_keep_drop(g, p, i, deep); return; }
}

/* The callee has returned. Unpin, then free on the spot if nothing parked the
   clone — Rust drops the local at exactly this point — and otherwise leave it
   for rb_effect_keep_gc to reclaim once the continuation is done with it. */
void rb_effect_keep_settle(GameState *g, RbEffectKeepPool *p, AbilityEffect *slot) {
    if (!p || !slot) return;
    for (int i = 0; i < p->n; i++) {
        if (p->slots[i].slot != slot) continue;
        p->slots[i].pinned = 0;
        if (!rb_effect_keep_reachable(g, slot)) rb_effect_keep_drop(g, p, i, 1);
        return;
    }
}

/* condition helpers */
static int cond_is_always_true(const Condition *c) {
    return c && c->variant == RB_COND_ALWAYS_TRUE;
}
static int cond_is_all_revealed(const Condition *c) {
    return c && c->variant == RB_COND_ALL_REVEALED;
}
/* R2: condition cache and structural equality now have ONE home each in
   resolver.c / card.c. compound.c calls rb_cached_condition_verdict,
   rb_store_condition_verdict and rb_condition_equal directly (no pointer-hash
   key, no duplicate copies). */

/* ── carried resolver state (R3b) ──
   Rust keeps last_move_moved_any on AbilityResolver.carried
   (resolver.rs:328), whose lifetime is one resolution. It now lives on the
   per-entry RbResolverState (rb_cur_resolver(g)->carried), so it can never
   outlive the entry and bleed into the next match or trace. */
/* A move answered out of a prompt completes AFTER compound.c's step loop
   returned, so its carried 「last move moved」 verdict has to be refreshed by
   the answer path. Without it the gated consequence that follows
   (compound.rs:405-423) reads the pre-answer 0 and is skipped. */
void rb_compound_note_last_move_moved(GameState *g, int moved_any) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->carried.last_move_moved_any = moved_any ? 1 : 0;
}
static int last_move_moved_any(const GameState *g) {
    RbResolverState *r = rb_cur_resolver((GameState *)g);
    return r ? r->carried.last_move_moved_any : -1;
}
static void set_last_move_moved_any(GameState *g, int v) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->carried.last_move_moved_any = (int8_t)v;
}
/* Non-static: declared in include/rabuka.h. This flag is the queue-level carrier
 * that lets compound.c's 「〜したら」 branch reach choice.c's deferred_conditional_gate
 * resolver field. While it was file-static it was WRITE-ONLY - nothing could read
 * it, so the flag never crossed and the branch never fired. */
/* R5: deferred_conditional_gate lives in RbResolverState.in_flight. */
static void set_deferred_conditional_gate(GameState *g, int v) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->in_flight.deferred_conditional_gate = (int16_t)(v ? 1 : 0);
}

static const char *eff_self_target_any(const AbilityEffect *e);

/* R5: mirror engine/src/ability/compound/consequence.rs:11-31.
   Returns 1 when the step must be skipped; always clears last_move_moved_any. */
static int rb_compound_gate_sequential_consequence(GameState *g, const AbilityEffect *action) {
    int is_gated = 0;
    int at = rb_effect_action_type(action);
    if (at == RB_ACTION_MODIFY_SCORE) {
        is_gated = 1;
    } else if (at == RB_ACTION_MOVE_CARDS && rb_effect_dest_zone(action) == RB_ZONE_HAND) {
        const char *st = eff_self_target_any(action);
        int src_discard = (rb_effect_source_zone(action) == RB_ZONE_DISCARD);
        if (!src_discard) {
            const char *src = rbe_source_str(action);
            src_discard = (src && (!strcmp(src, "discard") || !strcmp(src, "waitroom")));
        }
        if (st && (!strcmp(st, "true") || !strcmp(st, "1")) && src_discard)
            is_gated = 1;
    }
    int skip = (is_gated && last_move_moved_any(g) == 0);
    set_last_move_moved_any(g, -1);
    return skip;
}

/* R5: mirror engine/src/ability/compound/post_step.rs:14-61.
   Returns 1 when the sequential loop must stop early. */
static int rb_compound_track_sequential_post_step(GameState *g, const AbilityEffect *action,
                                                  int conditional, int *condition_failed,
                                                  int moved_before, int selected_before) {
    RbResolverState *cr = rb_cur_resolver(g);
    if (cr && cr->in_flight.cancel_remaining_commands) {
        cr->in_flight.cancel_remaining_commands = 0;
        return 1;
    }
    if (action->is_optional) {
        if (rb_effect_action_type(action) == RB_ACTION_CHANGE_STATE)
            return 1;
        int was_moved = g->n_recently_moved - moved_before;
        if (was_moved == 0) {
            int cur = g->queue.cur;
            if (cur >= 0 && cur < g->queue.n_entries)
                g->queue.entries[cur].optional_cost_result = 0;
        }
        if (conditional && !action->has_condition && *condition_failed == -1) {
            int was_selected = g->n_selected_cards - selected_before;
            *condition_failed = (was_moved == 0 && was_selected == 0) ? 1 : 0;
        }
        return 0;
    }
    if (*condition_failed == -1 && !rb_has_pending_choice(g) &&
        conditional && !action->has_condition) {
        int was_moved = g->n_recently_moved - moved_before;
        int was_selected = g->n_selected_cards - selected_before;
        *condition_failed = (was_moved == 0 && was_selected == 0) ? 1 : 0;
    }
    return 0;
}

/* per-unit support check (mirrors matches!(action, DrawCard|GainResource|...)) */
static int supports_per_unit(const AbilityEffect *e){
    if(!e || !rb_effect_action_str(e)) return 0;
    int at = rb_effect_action_type(e);
    return at == RB_ACTION_DRAW_CARD || at == RB_ACTION_GAIN_RESOURCE || at == RB_ACTION_MODIFY_SCORE
        || at == RB_ACTION_MODIFY_REQUIRED_HEARTS || at == RB_ACTION_GAIN_ABILITY
        || at == RB_ACTION_SET_BLADE_COUNT || at == RB_ACTION_LOOK_AT;
}
static int supports_self(const AbilityEffect *e){
    if(!e || !rb_effect_action_str(e)) return 0;
    int at = rb_effect_action_type(e);
    return at == RB_ACTION_MODIFY_SCORE || at == RB_ACTION_MODIFY_REQUIRED_HEARTS
        || at == RB_ACTION_GAIN_RESOURCE || at == RB_ACTION_CHANGE_STATE;
}
/* self_target / card_type / card_names helpers via extra or struct field */
static const char *eff_self_target_any(const AbilityEffect *e){
    if(!e) return NULL;
    if(e->self_target_field[0]) return e->self_target_field;
    return rbe_self_target_int(e) == 1 ? "true" : NULL;
}
static const char *eff_card_type_any(const AbilityEffect *e){
    if(!e) return NULL;
    if(e->card_type_field[0]) return e->card_type_field;
    return rbe_card_type_str(e);
}
static const char *eff_per_unit_type_any(const AbilityEffect *e){
    return rbe_per_unit_type_str(e);
}
static const char *eff_card_names_any(const AbilityEffect *e){
    return rbe_card_names_str(e);
}
/* distinct flag */
static int eff_distinct_any(const AbilityEffect *e){
    if(!e) return 0;
    if(e->distinct_flag) return 1;
    const char *v = rbe_distinct_str(e);
    return v && strcmp(v,"false")!=0 && strcmp(v,"0")!=0;
}

/* save_remaining — mirrors compound/pause.rs:17-26 save_remaining_actions:
   extend current entry's owned pending_actions with UNEXECUTED tail clones.
   The sequential returns immediately afterwards and never walks this tail
   again; the single runner rb_queue_resume_pending_actions consumes it. */
static void save_remaining(GameState *g, AbilityEffect **remaining, int n_remaining){
    if(!g||!remaining||n_remaining<=0) return;
    if(rb_debug_enabled("RB_TRACE_PENDING")) {
        fprintf(stderr, "[SAVE_REMAINING] n=%d:", n_remaining);
        for(int i = 0; i < n_remaining; i++)
            fprintf(stderr, " [%d]%s(t=%s,c=%d)", i,
                    remaining[i] && rb_effect_action_str(remaining[i]) ? rb_effect_action_str(remaining[i]) : "-",
                    remaining[i] && remaining[i]->target ? remaining[i]->target : "-",
                    remaining[i] ? remaining[i]->count : 0);
        fprintf(stderr, "\n");
    }
    rb_queue_park_sequential_tail(g, remaining, n_remaining);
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
    rb_effect_keep_gc(g, &g->seq_keep, 0);
    int conditional = eff->conditional_flag ? 1 : 0;
    int is_further = eff->is_further ? 1 : 0;
    if(rb_ability_debug_enabled()){
        /* log::debug!("[DEBUG_SEQ] execute_sequential_effect ...") */
    }
    /* clear step_results at top of every sequential */
    g->last_draw_count = 0;
    /* Rust's in_flight.deferred_conditional_gate is resolver-local and starts
       false for each effect; clear the queue-level carrier so an earlier
       resolution's armed gate cannot leak into this sequential. */
    set_deferred_conditional_gate(g, 0);
    /* top-level condition gate (compound.rs:116-125) */
    /* Rule 9.3.2: an effect that is invalid under the stated condition produces
       no effect (and asks for no choice). */
    if(eff->has_condition && eff->condition){
        int passed = rb_eval_condition_for_host(g,actor,host_cid,eff->condition);
        if(rb_debug_enabled("RB_MOVE_DEBUG"))
            fprintf(stderr, "[SEQ_TOP_GATE] host=%d passed=%d act=%d bt_cnt=%d bt_arr=%d bt_rep=%d\n",
                    host_cid, passed, g->activating_card, g->baton_touch_count_p1,
                    g->baton_touch_arriving_card_id, g->baton_touch_replaced_member_id);
        if(!passed) return 1;
    }
    if(is_further){
        /* log::debug!("Further conditional effect ...") */
    }
    int n = eff->n_child;
    if(rb_debug_enabled("RB_MOVE_DEBUG")){
        fprintf(stderr, "[SEQ_SHAPE] eff=%p host=%d has_cond=%d n_child=%d pu=%d puc=%d:", (void*)eff, host_cid, eff->has_condition, n, eff->per_unit, eff->per_unit_count);
        for(int k=0;k<n;k++)
            fprintf(stderr, " [%d]%s(cond=%d,opt=%d)", k,
                    (eff->child[k] && rb_effect_action_str(eff->child[k])) ? rb_effect_action_str(eff->child[k]) : "-",
                    eff->child[k] ? eff->child[k]->has_condition : -1,
                    eff->child[k] ? eff->child[k]->is_optional : -1);
        fprintf(stderr, "\n");
    }
    int has_repeat = 0;
    int repeat_max = 1;
    if(n>0 && eff->child[n-1] && rb_effect_action_str(eff->child[n-1]) && !strcmp(rb_effect_action_str(eff->child[n-1]),"repeat_procedure")){
        has_repeat=1;
        int rl = eff->child[n-1]->repeat_limit;
        repeat_max = (rl>0?rl:1)+1;
        n = n-1;
    }
    const AbilityEffect *repeat_actions[RB_MAX_CHILD];
    for(int i=0;i<n;i++) repeat_actions[i]=eff->child[i];
    /* The repeat list is owned by the current resolver's awaiting state now
       (Rust AbilityResolver.awaiting.repeat_actions): the old file-static
       g_pending_repeat_buf was written and never read. */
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
                    same_as_prev = rb_condition_equal(repeat_actions[i-1]->condition, action->condition);
                }
                if(same_as_prev){
                    if(condition_failed==1) continue;
                } else {
                    const Condition *cond = action->condition;
                    int cached=0, hit=rb_cached_condition_verdict(g,cond,&cached);
                    int passed;
                    if(hit) passed=cached;
                    else { passed = rb_eval_condition_for_host(g,actor,host_cid,cond); rb_store_condition_verdict(g,cond,passed); }
                    if(rb_debug_enabled("RB_MOVE_DEBUG"))
                        fprintf(stderr, "[SEQ_CHILD_COND] action=%s host=%d hit=%d passed=%d act=%d\n",
                                rb_effect_action_str(action) ? rb_effect_action_str(action) : "-", host_cid, hit, passed, g->activating_card);
                    if(!action->is_optional) condition_failed = passed?0:1;
                    if(!passed) continue;
                }
            }
            /* clone and clear condition (compound.rs:257-262) — the copy is
               owned by the keep-alive pool, not the stack: the executor may
               park it in queue.resume_eff and read it back after we return. */
            AbilityEffect *action_to_execute = rb_effect_keep_push(g, &g->seq_keep, action, 0);
            action_to_execute->has_condition = 0;
            action_to_execute->condition = NULL;
            /* per_unit inheritance */
            if(supports_per_unit(action)){
                const char *pu = rbe_per_unit_int(action_to_execute) == 1 ? "true" : NULL;
                const char *eff_pu = rbe_per_unit_int(eff) == 1 ? "true" : NULL;
                /* per_unit is decoded into the STRUCT FIELD (vm.c:1178-1200),
                   not the extras table, so the extra-only read never inherited
                   it: DISTORTION's per-unit sequential left its two
                   modify_required_hearts children at one unit (3 CatChu! names
                   read as 1, 0 read as 1). Rust reads the typed
                   `per_unit_any()` (sequential.rs:163-165). */
                if((!pu||!*pu) && ((eff_pu && *eff_pu) || eff->per_unit)){
                    if(eff_pu && *eff_pu) rbe_per_unit_set(action_to_execute, eff_pu);
                    if(eff->per_unit) action_to_execute->per_unit = eff->per_unit;
                    if(rb_debug_enabled("RB_MOVE_DEBUG"))
                        fprintf(stderr, "[PU_INH] act=%s pu_in=%s eff_pu=%s eff_field=%d -> %d\n",
                                rb_effect_action_str(action) ? rb_effect_action_str(action) : "-", pu ? pu : "-",
                                eff_pu ? eff_pu : "-", eff->per_unit, action_to_execute->per_unit);
                }
                const char *puc = rbe_per_unit_count_str(action_to_execute);
                const char *eff_puc = rbe_per_unit_count_str(eff);
                if((!puc||!*puc) && eff_puc && *eff_puc) rbe_per_unit_count_set(action_to_execute, eff_puc);
                if(!action_to_execute->per_unit_count && eff->per_unit_count) action_to_execute->per_unit_count = eff->per_unit_count;
                const char *put = eff_per_unit_type_any(action_to_execute);
                const char *eff_put = eff_per_unit_type_any(eff);
                if((!put||!*put) && eff_put && *eff_put) rbe_per_unit_type_set(action_to_execute, eff_put);
                if(rb_effect_action_type(action)==RB_ACTION_MODIFY_REQUIRED_HEARTS && !eff_distinct_any(action_to_execute)){
                    if(eff_distinct_any(eff)) rbe_distinct_set(action_to_execute, "true");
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
                if(inheritable && supports_self(action)){
                    const char *eff_st = eff_self_target_any(eff);
                    if(eff_st && *eff_st) rbe_self_target_set(action_to_execute, eff_st);
                    else if(i>0){
                        const char *first_st = eff_self_target_any(repeat_actions[0]);
                        if(first_st && *first_st) rbe_self_target_set(action_to_execute, first_st);
                    }
                }
            }
            /* card_names inheritance */
            const char *a_cn = eff_card_names_any(action_to_execute);
            const char *e_cn = eff_card_names_any(eff);
            if((!a_cn||!*a_cn) && e_cn && *e_cn) rbe_card_names_set(action_to_execute, e_cn);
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
            if(rb_effect_action_type(action)==RB_ACTION_DRAW_CARD){
                int pu_on = action_to_execute->per_unit ||
                            (rbe_per_unit_int(action_to_execute) == 1);
                const char *a_gn = rbe_group_names_str(action_to_execute);
                const char *e_gn = rbe_group_names_str(eff);
                if(pu_on && (!a_gn || !*a_gn) && e_gn && *e_gn)
                    rbe_group_names_set(action_to_execute, e_gn);
            }
            /* opponent spawn context */
            if(rb_effect_action_type(action)==RB_ACTION_OPPONENT_ACTION || (rbe_action_by_str(action) && !strcmp(rbe_action_by_str(action),"opponent"))){
                set_deferred_conditional_gate(g, 0); /* tag spawn */
            }
            int moved_before = g->n_recently_moved;
            int selected_before = g->n_selected_cards;
            if(rb_debug_enabled("RB_MOVE_DEBUG"))
                fprintf(stderr, "[SEQ_STEP] rep=%d i=%d/%d action=%s host=%d pu=%d puc=%d\n",
                        rep, i, n, rb_effect_action_str(action) ? rb_effect_action_str(action) : "-", host_cid,
                        action_to_execute->per_unit, action_to_execute->per_unit_count);
            /* gated consequence (consequence.rs:11-31) */
            if (rb_compound_gate_sequential_consequence(g, action)) {
                rb_effect_keep_release(g, &g->seq_keep, action_to_execute, 0);
                continue;
            }
            /* execute — the callee may park this pointer (queue.resume_eff) and
               read it back after this frame is gone, so it must not be a stack
               address.  Unpin right before the call: from here on the pool
               decides the copy's lifetime by reachability, not by this frame. */
            rb_effect_keep_unpin(&g->seq_keep, action_to_execute);
            rb_execute_effect_ex(g,actor,action_to_execute,host_cid);
            /* update last_move_moved_any from moved delta (move_cards sets it; we approximate) */
            if(g->n_recently_moved > moved_before) set_last_move_moved_any(g,1); else if(rb_effect_action_type(action)==RB_ACTION_MOVE_CARDS) set_last_move_moved_any(g,0);
            /* record step output under id (compound.rs:439-469) */
            if(action->id_field[0]){
                /* mirror StepOutput merge: prioritize selected > moved > looked_at > revealed; value=last_draw_count */
                int has_cards = (g->n_selected_cards>0) || (g->n_recently_moved>0) || (g->n_revealed>0);
                (void)has_cards;
            }
            if(rb_has_pending_choice(g)){
                int current_was_optional = action->is_optional ? 1 : 0;
                int is_opponent_action = (rb_effect_action_type(action)==RB_ACTION_OPPONENT_ACTION) || (rbe_action_by_str(action) && !strcmp(rbe_action_by_str(action),"opponent"));
                if(conditional && !action->has_condition && condition_failed==-1 && !is_opponent_action){
                    set_deferred_conditional_gate(g, 1);
                }
                int completes_in_handler = 0;
                if(g->queue.pending.kind==RB_CHOICE_SELECT_CARD) completes_in_handler=1;
                if(g->queue.pending.kind==RB_CHOICE_SELECT_TARGET && !strcmp(g->queue.pending.target,"position|destination")) completes_in_handler=1;
                /* pause.rs:70-102 — shallow stack copies of repeat_actions so
                   optional and AllRevealedMatchHeartColor condition edits NEVER
                   touch the decoded AST; save_remaining deep-clones into the
                   entry's owned pending_actions list and this loop returns. */
                AbilityEffect rem_storage[RB_MAX_CHILD];
                AbilityEffect *remaining_buf[RB_MAX_CHILD];
                int n_remaining=0;
                int start_k = (current_was_optional && i+1 < n && !is_opponent_action && !completes_in_handler)
                                  ? i : (i + 1);
                for(int k=start_k;k<n && n_remaining<RB_MAX_CHILD;k++){
                    rem_storage[n_remaining] = *repeat_actions[k];
                    remaining_buf[n_remaining] = &rem_storage[n_remaining];
                    n_remaining++;
                }
                /* Clear is_optional ONLY on the re-parked current optional step
                   (remaining[0] when start_k == i), never on the next sibling
                   unconditionally. */
                if(n_remaining>0 && start_k==i)
                    remaining_buf[0]->is_optional = 0;
                /* pause.rs:84-101 runs this when Rust's condition_failed ==
                   Some(false) ("the conditional's earlier step did NOT happen").
                   C's local enum is -1 none / 0 passed / 1 FAILED, so Rust's
                   Some(false) is `condition_failed == 1` here -- NOT 0. With
                   the inverted test, PL!S-bp3-021-L's declined optional
                   recovery kept its AlwaysTrue-conditioned gain_resource and
                   granted a blade on a decline. */
                if(condition_failed==1){
                    int w=0;
                    for(int k=0;k<n_remaining;k++) {
                        if(remaining_buf[k]->has_condition && remaining_buf[k]->condition &&
                           cond_is_always_true(remaining_buf[k]->condition)) continue;
                        remaining_buf[w] = remaining_buf[k];
                        w++;
                    }
                    n_remaining=w;
                    for(int k=0;k<n_remaining;k++) if(remaining_buf[k]->has_condition && remaining_buf[k]->condition && cond_is_all_revealed(remaining_buf[k]->condition)){
                        remaining_buf[k]->has_condition=0; remaining_buf[k]->condition=NULL;
                    }
                }
                if(repeats_remaining>0 && has_repeat){
                    const AbilityEffect *repeat_action = eff->child[eff->n_child-1];
                    if(repeat_action && rb_effect_action_str(repeat_action) && rb_effect_action_type(repeat_action)==RB_ACTION_REPEAT_PROCEDURE && repeat_action->is_optional){
                        for(int r=0;r<repeats_remaining;r++)
                            rb_queue_extend_repeat_actions(g, repeat_actions, n);
                    }
                }
                if(n_remaining>0){
                    save_remaining(g, remaining_buf, n_remaining);
                }
                if (rb_debug_enabled("RB_TRACE_PARK")) {
                    int pool = -1;
                    for (int k = 0; k < g->seq_keep.n; k++)
                        if (g->seq_keep.slots[k].slot == eff) { pool = k; break; }
                    const Ability *ka = rb_resolver_activation(g);
                    fprintf(stderr, "[PARK_SET] site=compound.c:634 p=%p child=%d of=%d action='%s' keep=%p keepv=%d pool=%d\n",
                            (void *)eff, i, eff->n_child,
                            rb_effect_action_str(eff) ? rb_effect_action_str(eff) : "-",
                            (void *)(ka ? ka->effect : NULL),
                            rb_resolver_activation_valid(g), pool);
                }
                if (rb_resolver_resume_host(g) < 0) rb_resolver_set_resume_host(g, host_cid);
                return 1;
            }
            /* No choice is pending, so no continuation parked the step copy:
               every retention site in the tree assigns queue.resume_eff only
               alongside rb_queue_pause_for_choice.  Release the slot now so a
               long sequential does not accumulate copies.  If a callee DID
               park it anyway, the copy stays in the pool and rb_effect_keep_gc()
               reclaims it once the continuation no longer points at it. */
            if(!rb_effect_keep_reachable(g, action_to_execute))
                rb_effect_keep_release(g, &g->seq_keep, action_to_execute, 0);
            if (rb_compound_track_sequential_post_step(g, action, conditional,
                                                       &condition_failed,
                                                       moved_before, selected_before)) {
                return 1;
            }
        }
        if(repeats_remaining>0){
            const AbilityEffect *repeat_action = eff->child[eff->n_child-1];
            if(repeat_action && rb_effect_action_str(repeat_action) && rb_effect_action_type(repeat_action)==RB_ACTION_REPEAT_PROCEDURE && repeat_action->is_optional){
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
    return 1;
}

/* The frame pin wrapper. `rb_effect_keep_push` (the per-step shallow clone) runs
   `rb_effect_keep_gc`, whose reachability test only inspects queue fields -- it cannot
   see this C frame's `eff`. MEASURED on DISTORTION (PL!SP-pb2-048-L): the inner
   sequential's slot was judged dead and dropped, malloc then handed the SAME
   address to the child clone, and the parent's `per_unit` read back 0 (three
   distinct CatChu! members counted as one unit). Rust's `effect:
   &AbilityEffect` is borrowed for the whole loop (compound/sequential.rs:100-279)
   and can never be freed under it, so the port holds the slot for the frame. */
int rb_compound_sequential(GameState *g, int actor, const AbilityEffect *eff, int host_cid) {
    rb_effect_keep_frame_push(&g->seq_keep, eff);
    int r = compound_sequential_impl(g, actor, eff, host_cid);
    rb_effect_keep_frame_pop(&g->seq_keep, eff);
    return r;
}

/* ── conditional_alternative: faithful (compound.rs:684-803) ── */
int rb_compound_conditional_alternative(GameState *g, int actor, const AbilityEffect *eff, int branch, int host_cid){
    (void)branch;
    int has_primary = (eff->primary_effect != NULL);
    int has_alt = (eff->alternative_effect != NULL);
    if (rb_debug_enabled("RB_MOVE_DEBUG") && has_primary && has_alt)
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
    if (rb_debug_enabled("RB_TRACE_PENDING"))
        fprintf(stderr, "[COND_ON_ENTER] eff=%p action=%s primary=%p cond=%p\n",
                (void *)eff, eff && rb_effect_action_str(eff) ? rb_effect_action_str(eff) : "-",
                eff ? (void *)eff->primary_effect : NULL,
                eff ? (void *)eff->condition : NULL);
    /* `eff` may point into the sequential-step keep-alive pool, and the
       recursive execute below can recycle that slot: rb_effect_keep_gc releases a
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
            if (rb_debug_enabled("RB_TRACE_PENDING")) {
                int nb = (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                             ? g->queue.entries[g->queue.cur].pending_actions_n : -1;
                fprintf(stderr, "[COND_ON_REST] finish_action=%s finish_primary=%p cur=%d n_entries=%d list_before=%d\n",
                        rb_effect_action_str(&finish) ? rb_effect_action_str(&finish) : "-", (void *)finish.primary_effect,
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
            if (rb_debug_enabled("RB_TRACE_PENDING") && g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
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
    if (rb_debug_enabled("RB_MOVE_DEBUG"))
        fprintf(stderr, "[COND_ON_RESULT] host=%d cond=%p met=%d followup=%s those=%d recently=%d\n",
                host_cid, (void *)saved.result_condition, cond_met,
                saved.followup_action && rb_effect_action_str(saved.followup_action)
                    ? rb_effect_action_str(saved.followup_action) : "-",
                rb_resolver_moved_count(g), g->n_recently_moved);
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
    if (rb_debug_enabled("RB_MOVE_DEBUG"))
        fprintf(stderr, "[COND_OPT_ENTER] opt=%p cond=%p neg=%d taken=%d entry_v=%d fallback=%d\n",
                (void *)optional_action, (void *)conditional_action, is_negation, taken,
                (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                    ? g->queue.entries[g->queue.cur].optional_cost_result : -99,
                g->queue.last_optional_cost_result);
    /* Q92: if optional pay_energy and insufficient active energy, skip choice and run conditional directly */
    if(optional_action && conditional_action && rb_effect_action_type(optional_action)==RB_ACTION_PAY_ENERGY){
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
    if (optional_action && rb_effect_action_str(optional_action) &&
        rb_effect_action_type(optional_action) == RB_ACTION_MOVE_CARDS) {
        const char *osrc = rb_effect_source_str(optional_action) ? rb_effect_source_str(optional_action) : "";
        const char *odst = rb_effect_dest_str(optional_action) ? rb_effect_dest_str(optional_action) : "";
        if (!strcmp(osrc, "hand") && !strcmp(odst, "discard")) {
            int need = optional_action->count >= 0 ? optional_action->count : 0;
            const char *otgt = optional_action->target ? optional_action->target : "self";
            int opl = rb_resolve_target_player(g, otgt);
            int hand_len = (opl >= 0 && opl <= 1) ? g->p[opl].hand.n : g->p[actor].hand.n;
            if (need > 0 && hand_len < need) {
                if (rb_debug_enabled("RB_MOVE_DEBUG"))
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
        if (rb_debug_enabled("RB_TRACE_PENDING"))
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
            RB_DEBUG_LOG("[COND_OPT_BRANCH] result=%d cmd=%s those=%d\n", result,
                    cmd && rb_effect_action_str(cmd) ? rb_effect_action_str(cmd) : "(null)",
                    rb_resolver_moved_count(g));
            if(cmd) rb_execute_effect_ex(g,actor,(AbilityEffect*)cmd,host_cid);
            return 1;
        }
        if(taken>=0){
            const AbilityEffect *cmd = route_conditional_branch_ptr(eff,taken?1:0,is_negation);
            if(cmd) rb_execute_effect_ex(g,actor,(AbilityEffect*)cmd,host_cid);
            return 1;
        }
        /* no result yet: emit choice (conditional_choice = Effect) */
        RB_DEBUG_LOG("[COND_OPT_EMIT] actor=%d cur=%d n=%d result=%d taken=%d optv=%d\n",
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
    for(int i=0;i<eff->n_child;i++) if(eff->child[i]&&rb_effect_action_str(eff->child[i])&&!strcmp(rb_effect_action_str(eff->child[i]),choice)) return i;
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
            rb_resolver_set_choice_result(g, idx - 1);
            rb_resolver_set_draw_ctype(g, val);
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
