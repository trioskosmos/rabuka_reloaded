/* move_execute.c — execute_move_cards_both and
 * execute_selected_cards_from_zone. Split out of src/ability/effects/move.c
 * (mega-file split, R3); mirrors move/mod.rs.
 */

#include "rabuka_internal.h"
#include "move_internal.h"
#include <string.h>
#include <stdlib.h>
#include <stdio.h>


/* ── execute_move_cards_both ──
 *
 * Port of AbilityResolver::execute_move_cards_both
 * (engine/src/ability/move_cards.rs:3411-3445). This is the OPPONENT-FIRST
 * path, and it is deliberately the opposite of rb_misc_handle_both_targets
 * (misc.c, Rust misc.rs:234-301), which is SELF-FIRST: the two are reached
 * through different Rust guards, and only the multi-target-to-deck shape gets
 * here, because execute_move_cards (move_cards.rs:2008-2013) hands it
 * `multiple_targets && target == "deck"`.
 *
 * The previous body just forwarded to rb_move_execute_move_cards, so the
 * opponent's half never ran and the order was never opponent-first — abilities
 * 448 and 828 each moved one card instead of two. Rust's clone rewrites only
 * `target` (no `action_by` rewrite here, unlike misc.rs:283-285), so the clone
 * below does the same.
 *
 * The arms call rb_move_execute_move_cards_ported, NOT the short
 * rb_move_execute_move_cards above: Rust's execute_move_cards_both re-enters
 * Rust's execute_move_cards (move_cards.rs:3425/:3441), and
 * rb_move_execute_move_cards_ported is the C twin of THAT function — it is what
 * move_missing.c:139-142 dispatches here from, in the same prologue position as
 * move_cards.rs:2008-2013. The short sibling is a separate, much weaker
 * implementation with no Rust counterpart on this path, and running the arms
 * through it would move the wrong cards. Each arm carries target
 * "opponent"/"self", so that prologue's `target == "deck"` test is false and the
 * pair cannot recurse. */
void rb_move_execute_move_cards_both(GameState *g, int actor, AbilityEffect *e) {
    if (!g || !e) return;
    /* move_cards.rs:3422-3425 (move/mod.rs:1080) - the opponent half runs with
       spawn_context.target = "opponent"; the C carrier is
       RbQueueEntry.spawn_target (pause_for_choice reads it back). Rust restores
       the original target after the half (:1091/:1101), so do the same. */
    int cur = g->queue.cur;
    char saved_spawn[sizeof(g->queue.entries[0].spawn_target)];
    saved_spawn[0] = '\0';
    if (cur >= 0 && cur < g->queue.n_entries) {
        snprintf(saved_spawn, sizeof(saved_spawn), "%s", g->queue.entries[cur].spawn_target);
        snprintf(g->queue.entries[cur].spawn_target,
                 sizeof(g->queue.entries[cur].spawn_target), "%s", "opponent");
    }
    /* move_cards.rs:3422-3425 — OPPONENT FIRST. */
#ifdef RB_PROFILE_TIGHT
    {
        RB_TIGHT_HEAP_COPY(AbilityEffect, opp_heap, e);
        if (!opp_heap) return;
        opp_heap->target = (char *)"opponent";
        rb_move_execute_move_cards_ported(g, actor, opp_heap);
    }
#else
    AbilityEffect opp_eff = *e;
    opp_eff.target = (char *)"opponent";
    rb_move_execute_move_cards_ported(g, actor, &opp_eff);
#endif
    if (cur >= 0 && cur < g->queue.n_entries)
        snprintf(g->queue.entries[cur].spawn_target,
                 sizeof(g->queue.entries[cur].spawn_target), "%s", saved_spawn);

    /* move_cards.rs:3427-3435 — if the opponent half raised a choice, the self
     * half waits for the answer. Rust REPLACES the pending actions with the one
     * self clone (set_pending_actions(vec![self_eff])), it does not append, so
     * rb_queue_store_pending_actions' clear-then-store is the right twin. */
    if (rb_has_pending_choice(g)) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_COPY(AbilityEffect, self_heap, e);
        if (!self_heap) return;
        self_heap->target = (char *)"self";
        AbilityEffect *parked[1] = { self_heap };
        rb_queue_store_pending_actions(g, parked, 1);
#else
        AbilityEffect self_eff = *e;
        self_eff.target = (char *)"self";
        AbilityEffect *parked[1] = { &self_eff };
        rb_queue_store_pending_actions(g, parked, 1);
#endif
        return;
    }
    /* move_cards.rs:3436-3441 — no choice raised, so self runs now. */
#ifdef RB_PROFILE_TIGHT
    {
        RB_TIGHT_HEAP_COPY(AbilityEffect, self_heap, e);
        if (!self_heap) return;
        self_heap->target = (char *)"self";
        rb_move_execute_move_cards_ported(g, actor, self_heap);
    }
#else
    AbilityEffect self_eff = *e;
    self_eff.target = (char *)"self";
    rb_move_execute_move_cards_ported(g, actor, &self_eff);
#endif
}

/* ── execute_selected_cards_from_zone ── */
void rb_move_execute_selected_cards_from_zone(
    GameState *g, int actor, const char *zone, const int *indices, int n_indices,
    const char *card_type_filter, int cost_limit, const char *cost_limit_op,
    int cost_total, const char *cost_total_op,
    const char *group, const char *const *characters, int n_characters,
    const char *target_player_id) {
    if (!g || !zone || !indices || n_indices <= 0) return;

    /* mod.rs:2666-2676 — the destination is a THREE-link chain:
     *   1. gs.entry_destination()            -> the C twin is rb_entry_destination
     *   2. self.in_flight.spawn_context.destination
     *   3. gs.entry_effect().destination     -> already folded into (1)
     * and only then the zone-dependent default of mod.rs:2718-2724.
     *
     * Link 2 was MISSING here, and it is the link that carries a SEQUENTIAL's
     * sub-action destination. `entry_destination()` reads the CURRENT queue
     * entry's ability effect; for a sequential that effect is the `sequential`
     * node, which names no destination, so link 1 is None and the chain fell
     * straight through to the default. Rust instead re-reads the destination
     * `execute_move_cards` stamped on spawn_context (mod.rs:2196) — the
     * destination of the very move_cards step that raised this prompt.
     *
     * The C slot for it is `queue.resume_move_destination`: rb_move_prompt_
     * carry_resume_context (move.c:662-666) writes it from `e->destination`
     * UNCONDITIONALLY at every card-selection prompt, and it is the SAME value
     * choice.c's own `choice_effect_destination` (choice.c:3126-3130) reads on
     * the discard/live answers. Without it the put-back half of a
     * 「1枚 ℃引き、1枚を山札の下に戻す」 chain answered its hand SelectCard and
     * put the chosen card in the WAITROOM: measured on parity_draw_flat, every
     * deck_bottom chain lost the card's destination
     *   [PROBE_DEST] zone=hand entry_dest=(null) resume_dest=deck_bottom
     * and left the deck one card short (19 where the twin expects 20).
     *
     * mod.rs:2718-2724 — with no destination named anywhere, a selection out
     * of the DISCARD defaults to the HAND and every other source to the
     * DISCARD. The C used "discard" for both, so a discard-sourced prompt with
     * no destination put the cards straight back where they came from. */
    const char *destination = rb_entry_destination(g);
    if (!destination && rb_resolver_move_destination(g)[0])
        destination = rb_resolver_move_destination(g);
    if (!destination)
        destination = rb_move_zone_is(zone, "discard") ? "hand" : "discard";

    const char *target = target_player_id ? target_player_id : "self";
    int pl = rb_resolve_target_player(g, target);
    if (pl < 0) pl = actor;
    /* Clear the answered choice HERE, before the placement can raise a NEW one.
       The old clear sat at the END of this function, so it killed the
       SelectPosition a deploy into a partly-free stage had just emitted
       (measured: [CLEAR_PENDING] kind=5 target=left_side,right_side right after
       [SEL_FROM_ZONE]). The dispatcher usually clears the choice before the
       handler runs, so this is a no-op there; it still does the old cleanup for
       callers that left the choice standing, and it can no longer reach a
       prompt produced below. Rust's execute_selected_cards_from_zone has no
       clear at all. */
    rb_clear_pending_choice(g);
    if (rb_debug_enabled("RB_MOVE_DEBUG"))
        RB_DEBUG_LOG( "[SEL_FROM_ZONE] actor=%d target='%s' pl=%d zone='%s' n_indices=%d dest='%s'\n",
                actor, target, pl, zone, n_indices, destination);

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, filtered, RB_MAX_RECENTLY_MOVED);
    RB_TIGHT_HEAP_ARRAY(int, cards, RB_MAX_ZONE);
    if (!filtered || !cards) return;
#else
    int filtered[RB_MAX_RECENTLY_MOVED];
    int cards[RB_MAX_ZONE];
#endif
    int nf = 0;
    int nc = rb_zone_cards(g, pl, zone, cards, RB_MAX_ZONE);
    for (int i = 0; i < n_indices && nf < RB_MAX_RECENTLY_MOVED; i++) {
        int idx = indices[i];
        if (idx < 0 || idx >= nc) continue;
        int cid = cards[idx];
        if (card_type_filter && !rb_card_matches_type(cid, card_type_filter)) continue;
        if (cost_limit >= 0 && !rb_card_matches_cost_limit(cid, cost_limit, cost_limit_op ? cost_limit_op : "<=")) continue;
        if (cost_total >= 0) {
            Card selected_card;
            if (rb_decode_card_by_index((uint32_t)cid, &selected_card)) {
                int total_ok = cost_total_op ? (cost_total_op[0] == '>' ? selected_card.cost > cost_total :
                                                cost_total_op[0] == '<' ? selected_card.cost < cost_total :
                                                selected_card.cost == cost_total) : selected_card.cost == cost_total;
                rb_free_card(&selected_card);
                if (!total_ok) continue;
            }
        }
        if (group && !rb_card_matches_group_str(cid, group)) continue;
        if (characters && n_characters > 0 && !rb_card_matches_characters(cid, characters, n_characters)) continue;
        filtered[nf++] = idx;
    }

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, card_ids, RB_MAX_RECENTLY_MOVED);
    if (!card_ids) return;
#else
    int card_ids[RB_MAX_RECENTLY_MOVED];
#endif
    int n_ids = rb_resolve_indices_to_ids(g, pl, zone, filtered, nf, card_ids);
    if (rb_debug_enabled("RB_MOVE_DEBUG"))
        RB_DEBUG_LOG( "[SEL_FROM_ZONE] nf=%d n_ids=%d first=%d ct='%s' cl=%d grp='%s'\n",
                nf, n_ids, n_ids > 0 ? card_ids[0] : -1,
                card_type_filter ? card_type_filter : "-", cost_limit,
                group ? group : "-");
    if (n_ids <= 0) return;

    /* handlers.rs:451-488 -- a multi-card move to the deck with
       placement_order=any_order asks for the ORDER first, then removes the
       cards from the zone (the answer places them). The hand path walks the
       indices high-to-low and rb_order_prompt_begin reverses back to prompt
       order (handlers.rs:452-458). */
    if (rb_resolver_move_order_any(g)) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(AbilityEffect, order_view_heap);
        RB_TIGHT_HEAP_ARRAY(int, order_idx, RB_MAX_RECENTLY_MOVED);
        RB_TIGHT_HEAP_ARRAY(int, order_ids, RB_MAX_RECENTLY_MOVED);
        if (!order_view_heap || !order_idx || !order_ids) return;
#define order_view (*order_view_heap)
#else
        AbilityEffect order_view;
        int order_idx[RB_MAX_RECENTLY_MOVED];
        int order_ids[RB_MAX_RECENTLY_MOVED];
#endif
        memset(&order_view, 0, sizeof(order_view));
        rb_effect_set_dest_str(&order_view, destination);
        rb_effect_set_source_str(&order_view, zone);
        rbe_placement_order_set_borrowed(&order_view, "any_order");
        int n_order = nf < RB_MAX_RECENTLY_MOVED ? nf : RB_MAX_RECENTLY_MOVED;
        for (int i = 0; i < n_order; i++) order_idx[i] = filtered[i];
        if (rb_core_zone_is(zone, RB_CORE_ZONE_HAND)) {
            for (int i = 0; i < n_order; i++)
                for (int k = i + 1; k < n_order; k++)
                    if (order_idx[k] > order_idx[i]) {
                        int t = order_idx[i]; order_idx[i] = order_idx[k]; order_idx[k] = t;
                    }
        }
        int n_order_ids = rb_resolve_indices_to_ids(g, pl, zone, order_idx, n_order, order_ids);
        if (rb_move_maybe_prompt_deck_order(g, pl, &order_view, order_ids, n_order_ids)) {
            rb_zone_remove_at_indices(g, pl, zone, filtered, nf);
            return;
        }
#ifdef RB_PROFILE_TIGHT
#undef order_view
#endif
    }

    int dest_is_stage = rb_core_zone_is(destination, RB_CORE_ZONE_STAGE) || rb_core_zone_is(destination, RB_CORE_ZONE_EMPTY_AREA) || rb_core_zone_is(destination, RB_CORE_ZONE_SAME_AREA);
    int dest_is_deck_top_or_bottom = rb_core_zone_is(destination, RB_CORE_ZONE_DECK_TOP_OR_BOTTOM);
    /* Rust move_cards.rs:2607-2688 dispatches on `Zone::from_str(dest)`:
       2607-2619 Stage/EmptyArea/SameArea (guarded by `zone_enum != Some(Zone::Deck)`),
       2620-2649 Deck, 2650-2662 deck_top_or_bottom, 2663-2688 the `_` fallback
       that owns the success-zone replacement check. "deck"/"main_deck" therefore
       never reaches the `_` arm, and a `deck` SOURCE never reaches the stage arm. */
    int source_is_deck = rb_core_zone_is(zone, RB_CORE_ZONE_DECK) || !strcmp(zone, "main_deck");
    int dest_is_deck = rb_core_zone_is(destination, RB_CORE_ZONE_DECK) || !strcmp(destination, "main_deck");
    int dest_is_under_member = rb_core_zone_is(destination, RB_CORE_ZONE_UNDER_MEMBER);
    /* move_cards.rs:2023 — pos_to_use is resolved once for the batch. */
    int um_pos = dest_is_under_member ? rb_move_under_member_pos(g, pl) : -1;

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, moved, RB_MAX_RECENTLY_MOVED);
    if (!moved) return;
#else
    int moved[RB_MAX_RECENTLY_MOVED];
#endif
    int nm = 0;

    if (dest_is_stage && !source_is_deck) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, out_ids, RB_MAX_RECENTLY_MOVED);
        if (!out_ids) return;
#else
        int out_ids[RB_MAX_RECENTLY_MOVED];
#endif
        /* The effect's own allow_occupied_stage rides through to the placement:
           a deploy that may land on an occupied slot (PL!SP-sd1-002-SD
           「既にメンバーがいるエリアにも登場できる」) has to OFFER it, which the
           hardcoded 0 here made impossible (parity_deploy_move_missing
           test_deploy_replaces_occupant). */
        nm = rb_move_execute_stage_placement_choices(g, actor, card_ids, n_ids,
                                                      zone, destination, -1,
                                                      target,
                                                      rb_resolver_move_allow_occupied(g),
                                                      out_ids, RB_MAX_RECENTLY_MOVED);
    } else if (dest_is_deck_top_or_bottom) {
        if (n_ids > 0) {
            rb_move_prompt_deck_top_or_bottom(g, actor, card_ids[0], target, zone, 0);
            /* position.rs:428-444 -- the answer reads the whole batch off
               `gs.looked_at_cards`; the C Choice has no such field, so the
               batch rides the prompt's filtered_indices. The cards are NOT
               removed here: position.rs:469-527 removes each from its source
               zone when the placement answer arrives. */
            { int lim = n_ids < RB_MAX_ZONE ? n_ids : RB_MAX_ZONE;
              rb_i16vec_assign_int(&g->queue.pending.filtered_indices, card_ids, lim); }
            return;
        }
    } else {
        /* Rust move_cards.rs:2671-2681 — the success-zone replacement offer
           (錯覚CROSSROADS and friends) is the FIRST thing the `_` arm does,
           before the cards leave `zone`. This is the second of the two
           construction points named at placement.rs:246-248. */
        if (!dest_is_deck && n_ids > 0) {
            const AbilityEffect *oe = rb_resolver_resume_eff(g);
            if (!oe) oe = rb_entry_effect(g);
            int from_hand = rb_core_zone_is(zone, RB_CORE_ZONE_HAND) || rb_core_zone_is(zone, RB_CORE_ZONE_REVEALED_CARDS) ||
                            (oe && rbe_revealed_from_hand_bool(oe));
            if (rb_move_maybe_prompt_success_replacement(g, pl, card_ids[0],
                                                         destination, target, from_hand))
                return;
        }
        rb_zone_remove_at_indices(g, pl, zone, filtered, nf);
        /* move/mod.rs:1954-1960 -- see place_taken_drop_reveal_provenance. */
        rb_move_drop_reveal_provenance(g, card_ids, n_ids);
        /* handlers.rs:1049-1070 numeric_deck_position: a selected card placed
           into deck/deck_top with a numeric PositionInfo ("4" = 4th from top)
           inserts at (n-1).min(deck.len()), NOT at the top. rb_place_card_in_zone
           takes that insertion index as `vacated_area` for deck destinations. */
        int deck_insert_idx = -1;
        if (rb_core_zone_is(destination, RB_CORE_ZONE_DECK) ||
            rb_core_zone_is(destination, RB_CORE_ZONE_DECK_TOP)) {
            int n = rb_resolver_move_deck_pos(g);
            if (n > 0) deck_insert_idx = n - 1;
        }
        for (int i = 0; i < n_ids; i++) {
            /* util.rs:2341-2359 — placement.rs:307-309, used in place of
               rb_place_card_in_zone, which has no under_member arm and would
               drop the card on the floor between the source and under_cards. */
            if (dest_is_under_member)
                rb_move_place_card_under_member(g, pl, card_ids[i], um_pos);
            else
                rb_place_card_in_zone(g, pl, card_ids[i], destination, deck_insert_idx);
            /* handlers.rs:659-660 util::move_cards -> utility.rs:244
               gs.purge_revealed_snapshot(card_id): the physical transfer
               invalidates any reveal snapshot entry (yell / reveal_until /
               cheer) for this card. Without it the Q125 hand->discard answer
               left 7 stale yell snapshots and the next revealed-source /
               revealed_count read saw cards that had already moved. */
            rb_purge_revealed_snapshot(g, card_ids[i]);
            moved[nm++] = card_ids[i];
        }
    }

    for (int i = 0; i < nm; i++) {
        rb_mods_clear_card(&g->mods, moved[i]);
        if (g->n_selected_cards < RB_MAX_RECENTLY_MOVED)
            g->selected_cards[g->n_selected_cards++] = moved[i];
        /* move/mod.rs:910-935 -- Rust records the movement AND pushes a real
           MovementEvent per moved card (skipped only for `same_area`, an
           internal repositioning):
               for card_id in moved_cards { gs.record_card_movement(*card_id); }
               self.selection.moved_cards.extend(...);
               let cause_pid = current_entry().map(..).unwrap_or_default();
               if destination != "same_area" {
                   for &cid in moved_cards { gs.push_movement_event(cid, source,
                       destination, cause_cid, &cause_pid, true); }
               }
           mc_record_movement only filled the recently-moved ring, so the
           movement batch, the turn-area log and the opponent-cause hook never
           saw a card moved by an ANSWERED selection: the per-move watcher on
           the debut's own discard armed nothing (parity_trigger_paths
           hs_pb1_003_debut_discards_feed_auto_gain). */
        if (rb_core_zone_is(destination, RB_CORE_ZONE_SAME_AREA)) {
            rb_move_record_movement(g, moved[i]);
            /* full record skipped for same_area (mod.rs:922-924): keep the
               two bookkeeping writes the partial record does not do. */
            rb_moved_this_turn_set(g, moved[i]);
            rb_resolver_moved_push(g, moved[i]);
        } else {
            int cause_seat = -1;
            if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
                const char *pid = g->queue.entries[g->queue.cur].player_id;
                if (pid && pid[0] == 'p' && (pid[1] == '1' || pid[1] == '2'))
                    cause_seat = pid[1] - '1';
            }
            /* The entry can be taken by the time the answer runs; the mover
               seat is the ability master (entry player_id, then activating
               card owner), and the moved card's owner is the last resort. */
            if (cause_seat < 0) {
                int master = rb_resolve_master_id(g);
                if (master >= 0 && master <= 1) cause_seat = master;
            }
            if (cause_seat < 0) cause_seat = rb_owner_of_card(g, moved[i]);
            rb_record_card_movement(g, moved[i],
                rb_zone_id_to_movement_zone(rb_core_zone_from_source_str(zone)),
                rb_zone_id_to_movement_zone(rb_core_zone_from_source_str(destination)),
                cause_seat, 1);
        }
    }
    /* Rust execute_selected_cards_from_zone (move/handlers.rs:358-790) does
       not recalculate constants here; constants refresh at the caller/phase
       boundary. Recalculating mid-discard exposed a hand-size constant before
       the opponent's discard prompt (PL!HS-bp8-003-R). */
    /* The movement batch was just recorded above, so arm the 自動 watchers over
       it -- the same call the non-prompt twin makes at move_missing.c:465 and
       the one Rust reaches from the queue's post-loop scan
       (core/game_state/abilities/queue.rs:202-244). The enqueued entries are
       resolved by the caller's following drain; without the scan the batch was
       recorded and never dispatched (parity_trigger_paths
       hs_pb1_003_debut_discards_feed_auto_gain: the per-discard watcher on the
       debut's own discard armed nothing). */
    if (nm > 0)
        rb_trigger_auto_abilities_for_movement(g, actor);
}
