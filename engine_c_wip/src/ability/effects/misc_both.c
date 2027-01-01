/* misc_both.c — handle_both_targets arm cloning, master seat selection and
 * both-target dispatch. Split out of src/ability/effects/misc.c
 * (mega-file split, R3); mirrors misc.rs:272-298.
 */

#include "rabuka_internal.h"
#include <string.h>
#include <stdlib.h>
#include <stdio.h>


/* ─────────────────────── handle_both_targets ────────────────────────────────── */

/* Shallow copy of `e` with `target` (and, when present, the `action_by` extra)
   retargeted. Rust's handle_both_targets (misc.rs:272-298) clones the effect
   and rewrites exactly those two bindings, so the copy is the faithful
   analogue; nothing in the dispatch path frees it.

   The copy lives on the caller's stack, so a handler that RETAINS the effect
   pointer across a pause must not be reached through here. The only such
   handler is h_play_baton_touch (`queue.resume_eff = e`), and no card in
   cards/abilities.json pairs action=play_baton_touch with target="both" (the
   only "both" effects are position_change x2, restriction x2,
   discard_until_count x1 and gain_resource x1). */
/* Writes the arm clone INTO *out instead of returning AbilityEffect by value:
   a 488-byte return value costs a hidden stack temp in every caller, and
   h_execute_position_change holds two arms at once (976 B on m68k). */
void both_variant_into(const AbilityEffect *e, const char *target, AbilityEffect *out){
    *out = *e;
    out->target = (char *)target;
    /* Rust target.rs:165 / :204 calls `set_action_by(Some("self"))` and
       `set_action_by(Some("opponent"))` UNCONDITIONALLY on the two arms, not
       only when the original effect already carried action_by. Several shared
       rules read it (change_state.rs:414/769 combined activation budget,
       change_state.rs:458 wait-immunity), so the C split must stamp it too. */
    rbe_action_by_set_borrowed(out, target);
}

/* The player index "self" is measured FROM (Rust's `resolve_target_player`,
   core/game_state/abilities.rs:2675-2702, takes its master from
   `ability_master_id()` = the queue entry's `player_id`, NOT from whoever is
   answering the prompt in flight). The C parks the ANSWERER in `Choice.actor`
   (h_choice stamps `who` via rb_emit_choice), so a both-arm that
   trusted the caller's `actor` would read target="self" as the answerer's
   side. Resolve the master from the entry, falling back to `actor`.
   Rule 3.1.2.3-3.1.2.4: an automatic ability's master is the card that has it
   (or the effect that produced it), and an effect's master is its ability's
   master -- the queue entry's player_id. */
int both_master(const GameState *g, int actor){
    int cur = g->queue.cur;
    if(cur >= 0 && cur < g->queue.n_entries){
        int seat = rb_seat_from_label(g->queue.entries[cur].player_id);
        if (seat >= 0) return seat;
    }
    return actor;
}

/* Rust's `self.in_flight.spawn_context.target` (target.rs:122/124/137), whose
   C carrier is RbQueueEntry.spawn_target. Only the CURRENT entry is written:
   Rust hangs the spawn context on the resolver, and the resolver is the current
   entry's (queue.rs `entry.resolver`), so a both-split always has an entry to
   write — rb_queue_ensure_current_entry mints one before the first arm runs. */
static void both_set_spawn_target(GameState *g, const char *target){
    int cur = g->queue.cur;
    if(cur < 0 || cur >= g->queue.n_entries) return;
    if(!target) target = "self";
    snprintf(g->queue.entries[cur].spawn_target,
             sizeof(g->queue.entries[cur].spawn_target), "%s", target);
}

/* engine/src/ability/effects/misc.rs:248-259 — the two halves of the
   multi-target-to-deck exemption, kept as ONE predicate because the exemption
   is a single `||` over the two.

   BOTH of the Rust conjuncts are required. The previous C copy tested only
   `action == "move_cards" && multiple_targets`, so it exempted FOUR MORE
   abilities than Rust — including every multi-target target="both" move_cards
   (愛♡スクリ～ム！'s shape among them), whose two arms then silently never ran.

   `is_move_cards_both` (the `effect` half) is DEAD in Rust, and correctly so:
   the guard in rb_misc_handle_both_targets has already required
   target == "both" and this half requires target == "deck", so the two can
   never both hold. Only the `primary_effect` half can fire, and that is the
   shape that keeps a compound wrapper from being split in two when its primary
   effect already runs opponent-first through execute_move_cards_both
   (engine/src/ability/effects/move/mod.rs:3521-3554
   `execute_move_cards_both`). The dead half is kept anyway:
   matching Rust's predicate exactly is what makes the live half the only one
   that can decide, which is the whole point of the check. */
static int is_multi_target_move_cards_to_deck(const AbilityEffect *e){
    return e && rb_effect_action_str(e) && rb_effect_action_type(e) == RB_ACTION_MOVE_CARDS &&
           rbe_multiple_targets_bool(e) &&
           e->target && !strcmp(e->target,"deck");
}

/* misc.rs:279 / :298 — `self.execute_effect(gs, &for_self)` and
   `self.execute_effect(gs, &for_opponent)`. rb_executor_execute (executor.c:303)
   is the C twin of Rust's execute_effect, and that match is EXHAUSTIVE over
   ActionType, so re-dispatching BOTH arms through it serves every action kind
   from one implementation — including `move_cards`, which the misc action table
   (below) has no arm for at all, so an arm routed there would hit `else r = 0`
   and move nothing. The arms carry target "self"/"opponent", never "both", so
   rb_misc_handle_both_targets returns 0 for them and the split cannot recurse.

   The two actions the misc table claims but the executor table does not
   (gain_surplus_heart, pay_cost_all:discard_all) still go to the misc table:
   rb_executor_execute would report them through its unsupported arm. */
static int both_dispatch_arm(GameState *g, int master, AbilityEffect *arm){
    int host = g->activating_card;
    int r;
    /* target.rs:122 / :124 / :137 — Rust writes the arm's seat into
       `self.in_flight.spawn_context.target` BEFORE `execute_effect` runs it, and
       pause_for_choice reads it back off the entry to decide which human the
       prompt goes to (queue.rs:335-339). The C's carrier for that field is
       RbQueueEntry.spawn_target (include/rabuka.h:987), which is otherwise only
       written by rb_resolver_spawn_target — and nothing calls that. So without
       this the opponent arm's prompt is stamped with the MASTER's seat by
       pause_for_choice's universal default and never reaches the opponent.
       Written per arm, because a both-split changes seat between the two. */
    both_set_spawn_target(g, arm->target);
    if(rb_executor_has_executor(rb_effect_action_str(arm)))
        r = rb_executor_execute(g, master, arm, host);
    else
        r = rb_execute_misc_effect(g, master, &g->p[master], arm, NULL);
    /* Nested execution may republish g->activating_card for its own host; the
       ambient activating card belongs to the OUTER dispatch and has to survive
       the split. */
    g->activating_card = host;
    return r;
}

/* Mirror AbilityResolver::handle_both_targets (engine/src/ability/effects/
   misc.rs:234-301, invoked from effects/mod.rs:333 BEFORE effect dispatch).
   Rule 9.8 / Q158: an effect with target="both" is executed once with
   target="self" and once with target="opponent" — never once for a single
   collapsed player. Rust rewrites `target` (and `action_by`, so the right
   human makes any resulting choice) on a clone for each arm; because the
   rewrite makes `target` "self"/"opponent", the downstream `is_all` test
   (misc.rs:859-877) and the `take(final_count)` clamp in the blade applier
   (misc.rs:1760-1768) both see a plain single-player effect and credit every
   member of that stage, which is what 「自分のステージにいるメンバー」 means.

   Returns 1 when the effect was fully handled here, 0 when the caller must
   dispatch it normally.

   Exclusion list copied verbatim from Rust:
     - position_change handles "both" internally (misc.rs:240-244, and
       execute_position_change's own both branch at misc.rs:2625-2651).
     - a multi-target move_cards to deck is handled by
       execute_move_cards_both in opponent-first order (misc.rs:246-270).

   This is now the ONE implementation of the split, for every action kind.
   rb_execute_misc_effect calls it for the misc table, and rb_executor_execute's
   move_cards branch calls it too (the Rust mod.rs:333 seam sits above BOTH
   dispatch tables, not just one of them), so the `target="both"` split no
   longer exists twice. Both callers get the same three properties: the arms
   are non-recursive, the master comes from the queue ENTRY's player_id, and a
   self arm that opens a choice parks the opponent arm instead of running it. */
int rb_misc_handle_both_targets(GameState *g, int actor, const AbilityEffect *e){
    if(!g || !e || !rb_target_player_is(e->target, RB_TARGET_BOTH)) return 0;
    if(rb_effect_action_str(e) && rb_effect_action_type(e) == RB_ACTION_POSITION_CHANGE) return 0;
    if(is_multi_target_move_cards_to_deck(e) ||
       is_multi_target_move_cards_to_deck(e->primary_effect)) return 0;
    /* target.rs:98-100 -- `picker: most_hearts` (PL!N-bp8-031-L Eutopia) names
       ONE search space spanning the two stages, not two independent effects.
       The picker walks both stages itself; splitting would register the gained
       常時 twice (live total +2 instead of the printed +1). */
    const char *picker = rbe_picker_str(e);
    if(picker && !strcmp(picker, "most_hearts")) return 0;

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(AbilityEffect, for_self);
    RB_TIGHT_HEAP_VAR(AbilityEffect, for_opponent);
    if (!for_self || !for_opponent) return 1;
#else
    AbilityEffect for_self_buf;
    AbilityEffect *for_self = &for_self_buf;
    AbilityEffect for_opponent_buf;
    AbilityEffect *for_opponent = &for_opponent_buf;
#endif
    both_variant_into(e, "self", for_self);
    both_variant_into(e, "opponent", for_opponent);

    /* Rust target.rs:145-190 -- combined-pool member activation across both
       stages is ONE choice, not two independent activations. Reset the carried
       budget at the head of the split, and force the self half to emit a
       skippable prompt whenever the opponent also has a waited member: with
       only one own candidate, auto-applying it would deny the printed
       cross-stage choice. */
    const char *bs_state = rbe_state_change_str(e);
    if (!bs_state) bs_state = rbe_state_str(e);
    const char *bs_ct = e->card_type_field[0] ? e->card_type_field : rbe_card_type_str(e);
    int is_both_activation = (rb_effect_action_type(e) == RB_ACTION_CHANGE_STATE
        && bs_state && rb_effect_state_is(bs_state, RB_ES_ACTIVE)
        && bs_ct && rb_effect_card_type_is(bs_ct, RB_ECT_MEMBER_CARD));
    if (is_both_activation) {
        rb_resolver_set_both_activation_pending_self(g, 0);
        rb_resolver_set_both_activation_spent(g, 0);
        /* "opponent" is the opponent of the ability MASTER (target.rs:144-166
           resolves it through the master), not always seat 1: a P2 master's
           opponent is seat 0. */
        int opp_seat = 1 - both_master(g, actor);
        int opp_has_waited = 0;
        for (int q = 0; q < RB_STAGE_SIZE && !opp_has_waited; q++) {
            int cid = g->p[opp_seat].stage[q];
            if (cid != RB_EMPTY_SLOT) {
                const char *ori = rb_mods_get_orientation((RbMods *)&g->mods, cid);
                if (ori && rb_effect_state_is(ori, RB_ES_WAIT)) opp_has_waited = 1;
            }
        }
        if (opp_has_waited) {
            for_self->extras.x_max = 1;
            for_self->extras.has[RB_EX_MAX >> 3] |= (uint8_t)(1u << (RB_EX_MAX & 7));
        }
    }

    /* master FIRST, from whatever entry already exists: that IS
       `ability_master_id()` (abilities.rs:2675-2702), and it is also what
       names the entry minted just below, so the two cannot disagree. */
    int master = both_master(g, actor);

    /* THE MISSING ENTRY. Rust reaches this split from inside execute_effect,
       which runs from run_ability_effect for a queue entry whose resolver holds
       the in_flight spawn context — so at target.rs:129-137 there is ALWAYS a
       current entry, `set_pending_actions` always lands, and the self arm's
       prompt always has an entry to stamp `choice_player_id` on. The C reaches
       the same line with n_entries == 0 (the resolver's spawn context, [the
       engine's own RESUME_CAPTURE line reports `cur=0 n=0` here]), and every
       pending-action accessor is gated on `cur < n_entries`. Both halves of the
       failure come from that one gap, so it is closed once, here, BEFORE the
       first arm runs: minting it later would leave the self prompt unstamped,
       because rb_emit_choice's pause (choice.c:4763) is what fills the field and
       it only fires while a live entry is current. */
    rb_queue_ensure_current_entry(g, master == 0 ? "p1" : "p2");

    int had_choice_before = g->queue.has_pending;
    both_dispatch_arm(g, master, for_self);

    /* If the self arm opened a NEW choice, the opponent arm is deferred until
       that answer arrives (misc.rs:281-291): keep the already-parked actions
       and append ours so the opponent's half runs right after. */
    if(g->queue.has_pending && !had_choice_before){
        int cur = g->queue.cur;
        int cap = 1 + ((cur >= 0 && cur < g->queue.n_entries) ? g->queue.entries[cur].pending_actions_n : 0);
        AbilityEffect **actions = (AbilityEffect **)malloc((size_t)cap * sizeof(*actions));
        if(!actions) return 0;
        int n = 0;
        if(cur >= 0 && cur < g->queue.n_entries){
            RbQueueEntry *en = &g->queue.entries[cur];
            for(int i = 0; i < en->pending_actions_n; i++){
                AbilityEffect *p = en->pending_actions[i];
                en->pending_actions[i] = NULL;   /* detach: store_pending_actions frees the slot */
                if(!p) continue;
                actions[n++] = p;
            }
            en->pending_actions_n = 0;
        }
        /* store_pending_actions deep-clones every element itself; hand it the
           stack-built arm directly instead of cloning twice (R4). */
        int stack_at = n;
        actions[n++] = for_opponent;
        /* target.rs:135-137 — the spawn context becomes "opponent" as part of
           arming the deferred run, BEFORE the park. Nothing reads spawn_target
           between here and the answer (rb_queue_pause_for_choice is its only
           reader, and the self prompt has already paused), so the parked arm's
           prompt is the first thing the new seat is read for. */
        both_set_spawn_target(g, "opponent");
        rb_queue_store_pending_actions(g, actions, n);
        /* store_pending_actions took its own deep clones; drop the detached
           originals, not the stack-built arm. */
        for(int i = 0; i < n; i++) if (i != stack_at) rb_effect_free(actions[i]);
        free(actions);
        return 1;
    }

    both_dispatch_arm(g, master, for_opponent);
    return 1;
}
