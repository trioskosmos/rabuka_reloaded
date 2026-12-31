/* move_stage.c — stage-placement choice prompts, stage placement choice
 * execution, success-replacement prompt and deck-top/bottom prompt.
 * Split out of src/ability/effects/move.c (mega-file split, R3).
 */

#include "rabuka_internal.h"
#include "../choice/choice_internal.h"
#include <string.h>
#include <stdlib.h>
#include <stdio.h>


/* ── place_card_with_stage_choice ── */
int rb_move_place_card_with_stage_choice(
    GameState *g, int actor, int host_cid, const char *player_target,
    int card_id, const char *destination, int vacated_area,
    int is_max, int count, const char *state_change,
    int deck_position, const char *source_zone,
    int allow_occupied_stage, int under_self) {
    int pl = actor;
    if (player_target && *player_target) {
        int t = rb_resolve_target_player(g, player_target);
        if (t >= 0) pl = t;
    }
    RbPlayer *P = &g->p[pl];
    /* Rust place_card_with_stage_choice (engine/src/ability/move_cards/placement.rs:57-241)
       performs NO success-zone replacement check — maybe_prompt_success_replacement is a
       separate one-shot gate owned by execute_move_cards / execute_selected_cards_from_zone
       (placement.rs:249). Calling it here too could emit a second replacement choice for a
       success-zone destination routed through the stage placement path. */
    /* Rule 9.6.2.1.2: playing a member designates one of your member areas;
       9.6.2.4.2.1 applies the same choice when an ability's resolution places
       a member, and 9.6.2.1.2.1 forbids an area holding a member that arrived
       from a non-stage zone this turn (stage_arrived). */
    if (rb_core_zone_is(destination, RB_CORE_ZONE_EMPTY_AREA) || rb_core_zone_is(destination, RB_CORE_ZONE_STAGE)) {
        int empty_slots[RB_STAGE_SIZE], n_empty = 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (P->stage[i] == RB_EMPTY_SLOT) empty_slots[n_empty++] = i;
        if (is_max && n_empty < count) return -1;
        int avail[RB_STAGE_SIZE], n_avail = 0;
        /* Q76: an occupied area is a legal position too (its member is
           replaced); only an area whose member arrived this turn is excluded. */
        if (allow_occupied_stage) {
            for (int i = 0; i < RB_STAGE_SIZE; i++)
                if (P->stage[i] == RB_EMPTY_SLOT || !g->stage_arrived[pl][i])
                    avail[n_avail++] = i;
        } else {
            for (int i = 0; i < n_empty; i++) avail[i] = empty_slots[i];
            n_avail = n_empty;
        }
        if (rb_debug_enabled("RB_MOVE_DEBUG"))
            RB_DEBUG_LOG( "[STAGE_CHOICE] pl=%d card=%d host=%d allow_occ=%d n_empty=%d "
                            "n_avail=%d vacated=%d is_max=%d count=%d\n",
                    pl, card_id, host_cid, allow_occupied_stage, n_empty, n_avail, vacated_area,
                    is_max, count);
        if (n_avail == 0) return -1;
        if (n_avail > 1) {
            if (vacated_area >= 0 && vacated_area < RB_STAGE_SIZE && P->stage[vacated_area] == RB_EMPTY_SLOT) {
                P->stage[vacated_area] = card_id;
                P->stage_wait[vacated_area] = 0;
                if (!source_zone || !rb_core_zone_is(source_zone, RB_CORE_ZONE_STAGE)) g->stage_arrived[pl][vacated_area] = 1;
                return 0;
            }
            char pos_str[128]; pos_str[0] = '\0';
            for (int i = 0; i < n_avail; i++) {
                if (i > 0) strcat(pos_str, ",");
                switch (avail[i]) {
                    case 0: strcat(pos_str, "left_side"); break;
                    case 1: strcat(pos_str, "center"); break;
                    default: strcat(pos_str, "right_side"); break;
                }
            }
            char card_name[64]; card_name[0] = '\0';
            Card c;
            if (rb_decode_card_by_index((uint32_t)card_id, &c)) {
                if (c.name) strncpy(card_name, c.name, sizeof(card_name) - 1);
                rb_free_card(&c);
            }
            if (card_name[0] == '\0') strcpy(card_name, "card");
            char desc[128];
            snprintf(desc, sizeof(desc), "Choose position for %s", card_name);
            /* Rust placement.rs:122-149 emits `Choice::SelectPosition { position:
               pos_str }` and parks `ExecutionContext::MoveCardsPosition { card_id,
               state_change, target: pos_target, source_zone }` beside it
               (placement.rs:141-147). RB_CHOICE_SELECT_TARGET was the wrong
               Choice twin: it made test_pending_choice_type() report
               "SelectTarget" and left the `case RB_CHOICE_SELECT_POSITION:` arm of
               the answer dispatch unreachable. The handler this prompt belongs to
               is rb_move_handle_select_position (below).

               The context's `target` has no field of its own on RbChoice and
               `pending.target` is already carrying `position`, so it rides in
               target_player_id — the same field the discard SelectCard parks its
               seat in (rb_move_execute_selected_cards_from_zone) and the one
               choice_effect_target_seat / rb_resolver_handle_select_card read.
               state_change rides in resume_move_state, the queue's own copy of it
               (rabuka.h:1214, read by choice_effect_state_change); resume_draw_dest
               is the DRAW destination and must never carry it. Rust's
               SelectPosition variant has no route (types.rs:1005-1023), so
               RB_ROUTE_NONE is stamped. */
            rb_emit_choice(g, actor, RB_CHOICE_SELECT_POSITION, NULL, NULL, 1, 0, pos_str);
            if (player_target && *player_target)
                rb_choice_set_str(&g->queue.pending.target_player_id, player_target);
            rb_choice_set_description(&g->queue.pending, desc);
            rb_choice_set_route(&g->queue.pending, RB_ROUTE_NONE);
            /* The target was copied onto the choice AFTER rb_emit_choice paused,
               so re-run the seat stamping: Rust decides SelectPosition routing
               from the MoveCardsPosition execution context (abilities/mod.rs:
               350-358), and the C reads it back from target_player_id. */
            rb_queue_restamp_choice_seat(g);
            g->queue.pending.resume_route = RB_RESUME_POSITION;
            
            rb_resolver_set_resume_host(g, card_id);
            if (state_change && *state_change)
                rb_resolver_set_move_state(g, state_change);
            if (source_zone && *source_zone)
                rb_choice_set_str(&g->queue.pending.draw_source, source_zone);
            return 1;
        } else {
            int slot = avail[0];
            if (P->stage[slot] != RB_EMPTY_SLOT) rb_waitroom_add(P, P->stage[slot]);
            P->stage[slot] = card_id;
            P->stage_wait[slot] = 0;
            if (!source_zone || !rb_core_zone_is(source_zone, RB_CORE_ZONE_STAGE)) g->stage_arrived[pl][slot] = 1;
            return 0;
        }
    }
    int pos_to_use = -1;
    /* Rule 4.5.5: a card placed "under a member" is stacked beneath that
       member card; the host choice below picks the member. */
    if (rb_core_zone_is(destination, RB_CORE_ZONE_UNDER_MEMBER)) {
        int from_self_displacement = (!source_zone || rb_core_zone_is(source_zone, RB_CORE_ZONE_STAGE) || source_zone[0] == '\0');
        int n_members = 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++) if (P->stage[i] != RB_EMPTY_SLOT) n_members++;
        if (!from_self_displacement && !under_self && n_members > 1 && vacated_area < 0) {
            char card_name[64]; card_name[0] = '\0';
            Card c;
            if (rb_decode_card_by_index((uint32_t)card_id, &c)) {
                if (c.name) strncpy(card_name, c.name, sizeof(card_name) - 1);
                rb_free_card(&c);
            }
            if (card_name[0] == '\0') strcpy(card_name, "card");
            char desc[128];
            snprintf(desc, sizeof(desc), "Choose a member to place %s under", card_name);
            rb_emit_choice(g, actor, RB_CHOICE_SELECT_CARD, "stage", NULL, 1, 0, NULL);
    rb_queue_pause_for_choice(g, &g->queue.pending);
            rb_choice_set_description(&g->queue.pending, desc);
            rb_choice_set_route(&g->queue.pending, RB_ROUTE_SELECT_CARDS);
            /* NOT choice route = 1. That is the POSITION-answer slot (the
               SelectPosition prompt above): the resume dispatcher's mode==1
               arm reads the answer as a position name, so a SelectCard host
               pick sent there never reached rb_resolver_handle_select_card's
               stage+under_member arm. The generic arm (mode 0) routes by
               choice kind, which is what Rust's match on the Choice does. */
            
            rb_resolver_set_resume_host(g, card_id);
            /* The answer arm (choice.c:2391-2405) identifies this prompt by
               "under_member" in pending.target and resolves the seat from
               target_player_id. Parking only the seat in `target` made that arm
               unreachable, so the picked host was discarded and the waitroom
               card was never placed (parity_blade_under B8/B9). */
            rb_choice_set_str(&g->queue.pending.target, "under_member");
            if (player_target && *player_target)
                rb_choice_set_str(&g->queue.pending.target_player_id, player_target);
            /* The same field the SelectPosition prompt above uses, and for the
             * same reason (choice.c:4523, `choice_effect_state_change`, reads
             * ONLY resume_move_state). resume_draw_dest is the DRAW destination
             * — choice.c:4696-4703 hands it straight to the draw resume as the
             * zone a card is placed into — so parking "wait"/"active" there
             * teaches a later draw resume to place a card in a zone named
             * "wait". Rust carries the same value in the SAME field on both
             * prompts: `ExecutionContext::MoveCardsPosition { card_id,
             * state_change, .. }` at placement.rs:200-205 and :144-149. */
            if (state_change && *state_change)
                rb_resolver_set_move_state(g, state_change);
            if (source_zone && *source_zone)
                rb_choice_set_str(&g->queue.pending.draw_source, source_zone);
            return 1;
        }
        pos_to_use = -1;
        /* placement.rs:222-233 -- the host is
           `session.activating_card_id.or(activating_card)`, then the recently
           moved cards. The C callers mostly pass host_cid = -1 and the session
           value is not plumbed, so read the same identity from the two carriers
           this tree has (the published activating card, then the parked resume
           host) before falling to the moved set. The old first-non-empty-stage
           fallback is NOT Rust's and put a debut's under-cards under whichever
           member sat at the LEFT (parity_wave1c A7). */
        {
            int hosts[3];
            hosts[0] = host_cid;
            hosts[1] = g->activating_card;
            hosts[2] = rb_resolver_resume_host(g);
            for (int t = 0; t < 3 && pos_to_use < 0; t++) {
                if (hosts[t] < 0) continue;
                for (int i = 0; i < RB_STAGE_SIZE; i++)
                    if (P->stage[i] == hosts[t]) { pos_to_use = i; break; }
            }
        }
        if (pos_to_use < 0 && vacated_area >= 0) pos_to_use = vacated_area;
        if (pos_to_use < 0) {
            for (int i = g->recently_moved.n - 1; i >= 0; i--) {
                for (int j = 0; j < RB_STAGE_SIZE; j++)
                    if (P->stage[j] == g->recently_moved.v[i]) { pos_to_use = j; break; }
                if (pos_to_use >= 0) break;
            }
        }
    } else if (rb_core_zone_is(destination, RB_CORE_ZONE_DECK) || rb_core_zone_is(destination, RB_CORE_ZONE_DECK_TOP)) {
        pos_to_use = (deck_position >= 0) ? deck_position : vacated_area;
    } else {
        pos_to_use = vacated_area;
    }
    if (rb_core_zone_is(destination, RB_CORE_ZONE_DECK) || rb_core_zone_is(destination, RB_CORE_ZONE_DECK_TOP)) {
        int idx = pos_to_use >= 0 ? pos_to_use : 0;
        if (idx > P->deck.n) idx = P->deck.n;
        if (P->deck.n < RB_MAX_ZONE) {
            for (int k = P->deck.n; k > idx; k--) P->deck.cards[k] = P->deck.cards[k - 1];
            P->deck.cards[idx] = card_id;
            P->deck.n++;
        }
    } else if (rb_core_zone_is(destination, RB_CORE_ZONE_DECK_BOTTOM)) {
        if (P->deck.n < RB_MAX_ZONE) P->deck.cards[P->deck.n++] = card_id;
    } else if (rb_core_zone_is(destination, RB_CORE_ZONE_UNDER_MEMBER)) {
        /* util.rs:2341-2358 place_card_in_zone(UnderMember, pos):
           pos_to_use if Some, else center -> left -> right -> waitroom. The
           C skipped the fallback when no area was resolved, and the removed
           first-non-empty shortcut was the only thing that used to supply one
           (move_cards test_under_member_single_host). */
        rb_move_place_card_under_member(g, pl, card_id, pos_to_use);
    } else if (source_zone && rb_core_zone_is(source_zone, RB_CORE_ZONE_REVEALED_CARDS) &&
               rb_core_zone_is(destination, RB_CORE_ZONE_HAND)) {
        /* placement.rs:262-273: a card revealed from hand is still in hand,
           so moving it from revealed_cards to hand is a no-op. */
        int already_in_hand = 0;
        for (int hi = 0; hi < P->hand.n; hi++) {
            if (P->hand.cards[hi] == card_id) { already_in_hand = 1; break; }
        }
        if (!already_in_hand)
            rb_place_card_in_zone(g, pl, card_id, destination, pos_to_use);
    } else {
        rb_place_card_in_zone(g, pl, card_id, destination, pos_to_use);
    }
    return 0;
}

/* ── execute_stage_placement_choices ── */
int rb_move_execute_stage_placement_choices(GameState *g, int actor,
                                             const int *card_ids, int n_ids,
                                             const char *src_zone,
                                             const char *dest,
                                             int vacated_area,
                                             const char *target,
                                             int allow_occupied_stage,
                                             int *out_ids, int max) {
    if (!g || !card_ids || n_ids <= 0 || !out_ids) return 0;
    int nm = 0;
    for (int pos = 0; pos < n_ids; pos++) {
        int card_id = card_ids[pos];
        int pl = actor;
        if (target && *target) { int t = rb_resolve_target_player(g, target); if (t >= 0) pl = t; }
        rb_remove_card_from_zone(g, pl, card_id, src_zone);
        int placed = rb_move_place_card_with_stage_choice(g, actor, -1, target,
                                                           card_id, dest, vacated_area,
                                                           0, 1, NULL, -1, src_zone,
                                                           allow_occupied_stage, 0);
        if (placed == 1) {
            if (nm < max) out_ids[nm++] = card_id;
        } else if (placed == 0) {
            if (nm < max) out_ids[nm++] = card_id;
            /* The SOURCE is the move's own origin (move/mod.rs:974-975:
               `self.in_flight.spawn_context.source`), not "". Passing NULL
               recorded no appearance source at all, so PL!HS-PR-038-PR's
               「手札以外から登場したとき」 could never match a deploy out of
               the waitroom even though the card really arrived from there. */
            rb_move_fire_debut_side_effects(g, actor, card_id,
                                            target ? target : "self",
                                            src_zone);
        }
    }
    return nm;
}

/* ── maybe_prompt_success_replacement ── */
int rb_move_maybe_prompt_success_replacement(GameState *g, int actor, int card_id,
                                              const char *dest, const char *target,
                                              int from_hand) {
    if (!g || !dest) return 0;
    /* Rust placement.rs:310-322 sets the Q301 "revealed from hand" flag BEFORE
       the destination check: a later replacement prompt reads it. */
    g->pending_success_replacement_return_to_hand = from_hand ? 1 : 0;
    /* Rust placement.rs:256 — `Zone::from_str(dest) != Some(Zone::SuccessLiveZone)`
       gates the whole check. "success_zone" is a DIFFERENT variant
       (Zone::SuccessZone, engine/src/ability/enums.rs:48/92) and must not
       trigger a replacement prompt. "success_live_card_zone" is the same
       variant as "success_live_zone" (enums.rs:94). */
    if (strcmp(dest, "success_live_zone") != 0 &&
        strcmp(dest, "success_live_card_zone") != 0) return 0;
    int pl = actor;
    if (target && *target) {
        int resolved = rb_resolve_target_player(g, target);
        if (resolved >= 0) pl = resolved;
    }
    return rb_try_create_success_replacement_choice(g, card_id, pl);
}

/* ── prompt_deck_top_or_bottom ── */
void rb_move_prompt_deck_top_or_bottom(GameState *g, int actor, int card_id,
                                        const char *target, const char *source_zone,
                                        int allow_skip) {
    if (!g) return;
    /* Rust raises this as `Choice::SelectTarget { target:
       "position|destination", options: [deck_top, deck_bottom] }`
       (move/position.rs:428-528 prompt_deck_order), NOT with a
       "deck_top_or_bottom" label. The label was also the C's routing key; the
       key is now the choice's is_deck_placement flag, so `target` can carry
       Rust's string (parity_jidou_watch riko_q252 asserts it). */
    rb_emit_choice(g, actor, RB_CHOICE_SELECT_TARGET, NULL, NULL, 1, allow_skip,
                   "position|destination");
    g->queue.pending.is_deck_placement = 1;
    rb_queue_pause_for_choice(g, &g->queue.pending);
    rb_choice_set_route(&g->queue.pending, RB_ROUTE_SELECT_TARGET);
    /* Do NOT overwrite the queue entry's card_id with the card being placed:
       the entry is the ABILITY (its card + index are the use-limit key,
       position.rs:412-421 / choice.rs:3479), while the taken card belongs to
       ExecutionContext::MoveCardsPosition (placement.rs:409-414) and is
       already carried by resume_host below. The overwrite made the answer
       tail record 「ターン1回」 under the MOVED card, so the ability stayed
       re-activatable (measured F3: [USE_REC] cid=<moved live> idx=0). */
    g->queue.pending.resume_route = RB_RESUME_POSITION;
    

    rb_resolver_set_resume_host(g, card_id);
    /* The routing key is the is_deck_placement flag set above (read by the
       mode==1 answer arm); `target` carries Rust's own label. The seat goes to
       target_player_id, where every other prompt keeps it. */
    if (target && *target)
        rb_choice_set_str(&g->queue.pending.target_player_id, target);
    if (source_zone && *source_zone)
        rb_choice_set_str(&g->queue.pending.draw_source, source_zone);
}
