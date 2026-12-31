/* live_success.c — success-zone choice, replacement choice, deferred re-yell
 * and pre-trigger live result recording. Split out of src/turn/live.c
 * (mega-file split, R3); mirrors live.rs / resolution.rs success handling.
 */

#include "rabuka_internal.h"
#include <string.h>
#include <stdlib.h>
#include <stdio.h>

/* Mirror live.rs::TurnEngine::try_take_success_zone_choice — when a player won
    and holds >1 live card, prompt them to choose which one goes to the success
    zone (any card that cannot be placed is filtered out by the caller). Returns
    1 if a choice was emitted. */
/* Rule 8.4.7: the winner chooses ONE live card to move to the success zone;
   8.4.7.1: when both players won and two cards are in the live zone, no card
   moves (`must_skip`). Q125: a card with a printed 常時 cannot_place
   restriction is not offered. */
int rb_try_take_success_zone_choice(GameState *g, int won, int must_skip,
                                     int cards_count, const int16_t *cards, int player_pl){
    if(!won || must_skip || cards_count <= 1) return 0;
    int filtered[RB_MAX_ZONE];
    int n_filtered = 0;
    for(int i=0;i<cards_count && n_filtered<RB_MAX_ZONE;i++){
        /* resolution.rs:1604-1611 — options require BOTH is_live() and
           can_place_card_in_zone(), and options.len() <= 1 means NO choice is
           raised (the single legal card is placed directly by the caller).
           Raising a prompt with only one legal option desynchronised the
           answer channel from Rust's SelectLiveSuccess, leaving REV and the
           live zone stranded on Q125 (PL!S-bp2-024-L). */
        if(rb_card_is_live(cards[i]) &&
           rb_can_place_card_in_zone(g, cards[i], "success_live_zone"))
            filtered[n_filtered++] = i;
    }
    if(n_filtered <= 1) return 0;
    rb_emit_choice(g, player_pl, RB_CHOICE_SELECT_CARD, "live_card_zone", "live_card",
                   1, 0, "select_live_success");
    /* live.rs:1570-1579 is TWO statements and the second is the load-bearing one:
     *
     *     game_state.ability_queue.pause_for_choice(choice);
     *     if let Some(entry) = game_state.ability_queue.current_entry_mut() {
     *         entry.choice_player_id = Some(player_id.to_string());
     *     }
     *
     * It stamps the ANSWERING player onto whatever entry is current --
     * *including the dummy entry `pause_for_choice` mints on the Idle branch*
     * (queue.rs:367-409, whose `player_id` is ""). That is what makes
     * `get_pending_choice_player_id` (abilities.rs:2457-2469) answer for this seat
     * on a fresh queue: it is a bare `.and_then(|e| e.choice_player_id)` with no
     * fallback, so without the statement the prompt reaches it UNSTAMPED and
     * `rb_gsc_can_player_act` cannot say who may answer. The old C line here wrote
     * `g->queue.pending.actor` -- the FLAT choice's field, which the getter does
     * not read at all.
     *
     * Rust's second statement has NO "is empty" guard, so it overwrites the
     * universal default the pause just wrote (queue.rs:354-361): the ANSWERING
     * seat wins even when the entry's owner is the other player.
     *
     * `current_entry_mut` (src/ability/ability_queue.c:184-190) is the mutator
     * this needs; include/rabuka.h exports only the `const` rb_queue_get_entry
     * (rabuka.h:3496), so it is declared file-scope above with the same precedent
     * as rb_restore_performance_need_heart_modifiers. The token is spelled
     * "p1"/"p2" literally -- NOT test_seat_id(), which lives in src/test_game.c
     * and is not linked into $(WEB_TARGET).
     *
     * When there is NO entry yet (the queue is empty -- rb_emit_choice's own
     * `n_entries == 0` branch now mints Rust's dummy and stamps it from
     * `ch.actor`, src/ability/choice/choice_emit.c), so this `if` is just the
     * live-entry case
     * and the two paths agree. It must NOT mint here: `queue_mint_dummy_entry`
     * assigns `queue.cur = idx` (ability_queue.c:489), so minting over a
     * non-empty queue would orphan every entry behind `cur` and the resume would
     * read the dummy's `card_id == -1`. That was measured -- doing it here cost
     * 10 lines in parity_sequential (G1/G3/G4/G5 + g_*_niji_*) before it was
     * moved into rb_emit_choice's empty-queue branch. */
    {
        RbQueueEntry *ce = rb_queue_current_entry_mut(g);
        if (ce)
            snprintf(ce->choice_player_id, sizeof(ce->choice_player_id),
                     "%s", player_pl == 1 ? "p2" : "p1");
    }
    g->queue.pending.actor = player_pl;
    rb_i16vec_assign_int(&g->queue.pending.filtered_indices, filtered, n_filtered);
    RB_DEBUG_LOG("[LIVE_SUCCESS_PROMPT] pl=%d live=%d legal=%d\n",
            player_pl, cards_count, n_filtered);
    return 1;
}

/* Mirror live.rs::TurnEngine::get_success_replacement_info — scan a card's
    constant abilities for a ConditionalAlternative whose condition targets the
    success zone and whose alternative moves a live card from discard. Returns
    the group name (static buffer) or NULL. */
static const char* get_success_replacement_info(const GameState *g, int card_id){
    static char group_buf[64];
    int nab = rb_card_num_abilities((uint32_t)card_id);
    for(int a=0;a<nab;a++){
        const Ability *ab = rb_card_ability_get((uint32_t)card_id, a);
        if(!ab) continue;
        if(!rb_ability_has_trigger(ab, RB_TK_CONSTANT)) continue;
        AbilityEffect *e = ab->effect;
        if(!e || !rb_effect_action_str(e) || rb_effect_action_type(e) != RB_ACTION_CONDITIONAL_ALTERNATIVE) continue;
        int success_condition = 0;
        if(e->condition) {
            for(int i=0;i<(int)e->condition->n_fields;i++) {
                const CondField *field = &e->condition->fields[i];
                if(field->key && !strcmp(field->key, "location") && field->v.s &&
                   (!strcmp(field->v.s, "success_live_zone") ||
                    !strcmp(field->v.s, "success_live_card_zone"))) {
                    success_condition = 1;
                    break;
                }
            }
        }
        if(!success_condition) continue;
        AbilityEffect *alt = e->alternative_effect;
        if(!alt || !rb_effect_action_str(alt) || rb_effect_action_type(alt) != RB_ACTION_MOVE_CARDS ||
           !rb_effect_source_str(alt) || strcmp(rb_effect_source_str(alt),"discard")) continue;
        { const char *rb_xv = rbe_group_names_str(e); if (rb_xv && rb_xv[0]) {
                strncpy(group_buf, rb_xv, sizeof(group_buf)-1);
                group_buf[sizeof(group_buf)-1]=0;
                return group_buf;
            } }
        { const char *rb_xv = rbe_group_names_str(alt); if (rb_xv && rb_xv[0]) {
                strncpy(group_buf, rb_xv, sizeof(group_buf)-1);
                group_buf[sizeof(group_buf)-1]=0;
                return group_buf;
            } }
    }
    return NULL;
}

/* Mirror live.rs::TurnEngine::try_create_success_replacement_choice — if the
    card has a success-replacement ability and the player's waitroom holds a
    matching live card, emit a select_cards choice from discard. Returns 1 if a
    choice was emitted. */
/* Rule 8.4.7: only a LIVE card may be placed in the success zone
   (resolution.rs:1576). Q213: a member card left in the zone (eviction
   skipped for a seat) is not a live card and is rejected here too. */
int rb_try_create_success_replacement_choice(GameState *g, int card_id, int player_pl){
    const char *group_name = get_success_replacement_info(g, card_id);
    if(!group_name || player_pl < 0 || player_pl > 1) return 0;
    const RbPlayer *P = &g->p[player_pl];
    int filtered[RB_MAX_ZONE];
    int n_filtered = 0;
    for(int i=0;i<P->discard.n && n_filtered<RB_MAX_ZONE;i++){
        int cid = P->discard.cards[i];
        if(rb_card_is_live(cid) && rb_card_matches_group_str(cid, group_name) &&
           rb_can_place_card_in_zone(g, cid, "success_live_zone"))
            filtered[n_filtered++] = i;
    }
    if(n_filtered == 0) return 0;
    rb_emit_choice(g, player_pl, RB_CHOICE_SELECT_CARD, "discard", "live_card",
                   1, 1, "success_replacement");
    /* live.rs:1775-1783 is the same TWO-statement shape as
     * `pause_success_zone_choice`, but stamps FOUR fields rather than one:
     *
     *     game_state.ability_queue.pause_for_choice(choice);
     *     if let Some(entry) = game_state.ability_queue.current_entry_mut() {
     *         entry.card_id  = Some(card_id);
     *         entry.player_id = player_id.to_string();
     *         entry.choice_player_id = Some(player_id.to_string());
     *         entry.card_no = card.card_no;
     *     }
     *
     * Rust runs the second statement UNCONDITIONALLY (no "is empty" guard), so it
     * overwrites the universal default the pause just wrote (queue.rs:354-361):
     * the ANSWERING seat wins even when the entry's owner is the other player.
     * `get_pending_choice_player_id` (abilities.rs:2457-2469) is a bare
     * `current_entry().and_then(|e| e.choice_player_id)` with no fallback, so the
     * prompt reached it UNSTAMPED and it answered None where Rust answered
     * Some("player1")/Some("player2"). The old C line `g->queue.actor = player_pl`
     * did not help: that is the MOVING seat, and this getter deliberately does not
     * read it (see the note above rb_get_pending_choice_player_id).
     *
     * This statement must NOT mint an entry: `queue_mint_dummy_entry` assigns
     * `queue.cur = idx` (ability_queue.c:489), so minting over a non-empty queue
     * orphans every entry behind `cur`. Measured: minting here cost 10 lines in
     * parity_sequential (G1/G3/G4/G5 + g_*_niji_*) before it was moved into
     * rb_emit_choice's empty-queue branch (src/ability/choice/choice_emit.c),
     * which is the only place a dummy is safe because there is nothing to orphan.
     *
     * `target` keeps its C spelling "success_replacement": Rust spells this the
     * other way round (`target_player_id("self")` at live.rs:1773 plus a separate
     * `pending_success_replacement_card_id`), and the C's resume handler keys on
     * the literal in src/ability/choice/choice_resume.c. Changing it would break the resume
     * half of this same pair.
     *
     * The token is "p1"/"p2", the canonicalisation build_ability_queue_entry
     * already applies to player_id (src/core/game_state_abilities.c:1849-1857);
     * NOT test_seat_id(), which is not linked into $(WEB_TARGET).
     *
     * live.rs:1780-1782 -- `entry.card_no = card.card_no` is NOT ported and NOT
     * landsable as written: RbQueueEntry (include/rabuka.h:1001-1041) has no
     * `card_no` member, and adding one grows GameState past the 1 090 264 B pinned
     * by tests/test_harness_self.c A4. It is safe to leave out: Rust reads
     * `entry.card_no` only on the describe/trace path, and the C's describe layers
     * take the card id and decode on demand. `choice_route_raw` is deliberately
     * NOT borrowed for it -- that field carries Rust's `ChoiceRoute::Raw` and is
     * matched on the "position_change:opponent:" prefix by queue.rs:340-345, so a
     * card number written there would silently re-route an opponent movement
     * choice. */
    {
        RbQueueEntry *ce = rb_queue_current_entry_mut(g);
        if (ce) {
            ce->card_id = card_id;
            snprintf(ce->player_id, sizeof(ce->player_id), "%s",
                     player_pl == 1 ? "p2" : "p1");
            snprintf(ce->choice_player_id, sizeof(ce->choice_player_id), "%s",
                     player_pl == 1 ? "p2" : "p1");
        }
    }
    g->queue.pending.actor = player_pl;
    /* The entry stamp above is the Rust carrier, but when no entry is
       current (the queue is Idle at a live-phase replacement) there is
       nothing to stamp and the getter had no seat at all. Keep the same seat
       on the PROMPT: rb_get_pending_choice_player_id reads it as the
       explicit-picker fallback (core/game_state/abilities/mod.rs:369-390). */
    rb_choice_set_str(&g->queue.pending.picker, player_pl == 1 ? "p2" : "p1");
    /* live.rs:1761 `game_state.pending_success_replacement_card_id = Some(card_id)`.
     *
     * The replaced card is carried in the DEDICATED field, exactly as Rust does,
     * and NOT in the shared `resume_host`. `resume_host` is still written on the
     * line below because other resume paths read it legitimately and its meaning
     * is unchanged; what changed is that the success-replacement RESUME no longer
     * DEPENDS on it. It was measured clobbered between this prompt being raised
     * and the answer arriving -- 7 of 13 prompt/result pairs on the corpus carried
     * prompt_original=293 but result_original=494 -- so the replacement was
     * applied to the wrong card. Rust's `Option<i16>` is `-1` here, and 0 is a
     * LEGAL card index, so presence is tested with `>= 0`, never `!= 0`. */
    g->pending_success_replacement_card_id = card_id;
    rb_resolver_set_resume_host(g, card_id);
    /* placement.rs (ability/debut path, return_to_hand=1) publishes
       filtered_indices; resolution.rs:1933 (live-phase path, return_to_hand=0)
       leaves filtered_indices None and accepts raw waitroom indices. */
    if (g->pending_success_replacement_return_to_hand) {
        rb_i16vec_assign_int(&g->queue.pending.filtered_indices, filtered, n_filtered);
        g->queue.pending.has_filtered_indices = 1;
    }
    rb_choice_set_str(&g->queue.pending.filter_group, group_name);
    rb_resolver_set_move_destination(g, "success_live_zone");
    RB_DEBUG_LOG("[SUCCESS_REPLACEMENT_PROMPT] pl=%d original=%d legal=%d group=%s\n",
            player_pl, card_id, n_filtered, group_name);
    return 1;
}

/* Rule 8.4.7-8.4.8: the accepted replacement takes the success-zone slot and
   the remaining live cards go to the waitroom. */
void rb_handle_success_replacement_choice(GameState *g, int player_pl,
                                          int original_card_id,
                                          int selected_discard_index,
                                          int accepted) {
    if (!g || player_pl < 0 || player_pl > 1) return;
    RbPlayer *P = &g->p[player_pl];
    /* Q301: a card revealed from hand returns concealed to hand when its
       replacement is accepted; clear the flag with the answer (actions/mod.rs
       :1027-1028). */
    int returns_to_hand = g->pending_success_replacement_return_to_hand;
    g->pending_success_replacement_return_to_hand = 0;
    int replacement_id = -1;
    if (accepted && selected_discard_index >= 0 && selected_discard_index < P->discard.n) {
        replacement_id = P->discard.cards[selected_discard_index];
        for (int i = selected_discard_index; i < P->discard.n - 1; i++)
            P->discard.cards[i] = P->discard.cards[i + 1];
        P->discard.n--;
        if (!rb_card_is_live(replacement_id) ||
            !rb_can_place_card_in_zone(g, replacement_id, "success_live_zone")) {
            rb_waitroom_add(P, replacement_id);
            replacement_id = -1;
        }
    }

    int original_index = -1;
    for (int i = 0; i < P->live.n; i++) {
        if (P->live.cards[i] == original_card_id) {
            original_index = i;
            break;
        }
    }
    if (original_index >= 0) {
        for (int i = original_index; i < P->live.n - 1; i++)
            P->live.cards[i] = P->live.cards[i + 1];
        P->live.n--;
    }

    if (replacement_id >= 0) {
        if (original_card_id >= 0) {
            if (returns_to_hand) rb_hand_add(P, original_card_id);
            else rb_waitroom_add(P, original_card_id);
        }
        if (P->success.n < RB_MAX_ZONE) rb_success_add(P, replacement_id);
        else rb_waitroom_add(P, replacement_id);
    } else if (original_card_id >= 0) {
        if (P->success.n < RB_MAX_ZONE) rb_success_add(P, original_card_id);
        else rb_waitroom_add(P, original_card_id);
    }

    while (P->live.n > 0) {
        int cid = P->live.cards[0];
        for (int i = 0; i < P->live.n - 1; i++)
            P->live.cards[i] = P->live.cards[i + 1];
        P->live.n--;
        rb_waitroom_add(P, cid);
    }
    RB_DEBUG_LOG("[SUCCESS_REPLACEMENT_RESULT] pl=%d original=%d replacement=%d accepted=%d success=%d waitroom=%d\n",
            player_pl, original_card_id, replacement_id, accepted,
            P->success.n, P->discard.n);
}

/* Mirror live.rs::enrich_from_applications (live.rs:3032-3100), restricted to the
    half whose target fields the C now HAS.

    Rust's body has four effects:
      1. mc.ability_heart_bonuses / ability_blade_bonuses.push(...) for the member
         matching app.target_card_id           (live.rs:3043-3066)
      2. breakdown.scores.push / breakdown.transforms.push   (:3067-3084)
      3. triggered_abilities.push(...) for each new (source_card_id,
         ability_text) pair                        (:3085-3098)
      4. (not here) finalize_snapshot_fields later derives
         mc.transform_delta[i] = bonus_hearts[i].saturating_sub(ability_per_color[i])
         from the vectors effect 1 built          (live.rs:783-800)

    (2) and (3) are pure DISPLAY projections onto PerformanceSnapshot.breakdown /
    .triggered_abilities, and RbLiveSnapshot still has neither field, so those two
    remain unwritten: there is nowhere to put them, and the header owner has not
    added them. See the BLOCKED-ON note in PARITY_CHECKLIST.md I1.

    Effects (1)+(4) ARE landable and are landed here, because their output field
    already exists: `RbMemberContribution.transform_delta` (rabuka.h:1283) and
    `RbLiveSnapshot.member_contributions` (rabuka.h:1348, A18). The C has no
    `AbilityBonus` vector to push into — the header deliberately does not carry
    one — so effect (1) is not materialised as a list; it is CONSUMED directly
    into the per-colour accumulator that effect (4) needs, which is the same
    arithmetic on the same data. `sourrce`/`ability_text` (the AbilityBonus
    payload Rust stores) are debug-only labels gated on ABILITY_DEBUG
    (bonus_source, live.rs:3116-3127) and have no reader, so they are not
    reconstructed.

    The applications themselves are the C's trace ring
    (`RbMods.trace` / `n_trace`, rabuka.h:264-265), which is the fold of Rust's
    `GameState::ability_applications` and is what
    rb_gsc_record_ability_application (game_state_core.c:787) pushes into. The
    ring is read as a plain array: modifiers.c exports only
    rb_mods_trace_len, and that file is not this one's to edit.

    The per-performer SPLIT that phases.rs:556-582 performs before calling
    enrich_from_applications is not needed for effects (1)+(4): every application
    that names one of this performer's stage members as its target already
    belongs to that member, so filtering by member id selects the same
    applications the split would. That split exists so the OTHER player's
    snapshot is not enriched from the first performer's applications, and a
    member card id is on exactly one stage, so `source_id == target_card_id`
    cannot cross seats.

    Signature changed from `const GameState *` to `GameState *`: the port writes
    the snapshot. No prototype existed in any header (the only mentions were in
    comments), so nothing else could break. */
/* R4c-live: the input is the caller's own member_contributions vector (Rust
   passes `&mut snap.member_contributions` to enrich_from_applications), so
   transform_delta is computed in place — no latest-per-seat mirror static. */
void rb_enrich_from_applications(GameState *g,
                                 RbMemberContribution contrib[2][RB_STAGE_SIZE],
                                 const int n_contrib[2]) {
    if (!g || !contrib || !n_contrib) return;
    for (int pl = 0; pl < 2; pl++) {
        int n = n_contrib[pl];
        if (n < 0) n = 0;
        if (n > RB_STAGE_SIZE) n = RB_STAGE_SIZE;
        {
            /* live.rs:783-800 — for each member, ability_per_color[c] is the sum
               of every HeartBonus application's amount for that member's colour,
               then transform_delta[c] = bonus_hearts[c].saturating_sub(that). */
            for (int m = 0; m < n; m++) {
                RbMemberContribution *mc = &contrib[pl][m];
                int ability_per_color[8] = {0,0,0,0,0,0,0,0};
                for (int e = 0; e < g->mods.n_trace; e++) {
                    const RbAbilityTraceEntry *te = &g->mods.trace[e];
                    if (te->target_card_id != mc->source_id) continue;
                    if (te->effect_type != RB_EFFECT_HEART_BONUS) continue;
                    if (te->heart_color < 0 || te->heart_color >= 8) continue;
                    ability_per_color[te->heart_color] += (te->amount < 0) ? -te->amount : te->amount;
                }
                for (int c = 0; c < 8; c++) {
                    int bh = mc->bonus_hearts[c];
                    int apc = ability_per_color[c];
                    int d = bh - apc;
                    if (d < 0) d = 0;              /* saturating_sub */
                    if (d > 255) d = 255;
                    mc->transform_delta[c] = (uint8_t)d;
                }
            }
        }
    }
}

void rb_apply_deferred_reyell(GameState *g) {
     if (!g || !g->re_yell_pending) return;
     int owner = g->re_yell_owner;
     if (owner < 0 || owner > 1) {
          g->re_yell_pending = 0;
          return;
     }
     int stage[8];
     rb_stage_hearts_pipeline(g, owner, stage);
     for (int s = g->n_snapshots - 1; s >= 0; s--) {
          RbLiveSnapshot *snapshot = &g->snapshots[s];
          if (snapshot->player != owner || snapshot->turn != g->turn) continue;
          snapshot->n_yell_cards = 0;
          for (int i = 0; i < g->n_revealed && i < RB_MAX_LIVE_CARDS * 3; i++)
               snapshot->yell_cards[snapshot->n_yell_cards++] = g->revealed_cards[i];
          for (int c = 0; c < 8; c++) {
               snapshot->yell_blade_hearts[c] = (int16_t)g->re_yell_blade_hearts[c];
               snapshot->total_hearts[c] = (uint8_t)rb_saturate_u8(stage[c] + g->re_yell_blade_hearts[c]);
          }
          snapshot->note_icons = (int16_t)g->re_yell_note_icons;
          break;
     }
     g->re_yell_pending = 0;
     g->re_yell_occurred = 0;
}

void rb_rebuild_stage_hearts_with_yell(GameState *g) {
    if (!g) return;
    int stage[2][8];
    for (int pl = 0; pl < 2; pl++) {
        rb_stage_hearts_pipeline(g, pl, stage[pl]);
        if (rb_debug_enabled("RB_LIVE_TRACE"))
            fprintf(stderr, "[REBUILD_STAGE_HEARTS] pl=%d base=[%d,%d,%d,%d,%d,%d,%d,%d] n_snap=%d\n",
                    pl, stage[pl][0], stage[pl][1], stage[pl][2], stage[pl][3],
                    stage[pl][4], stage[pl][5], stage[pl][6], stage[pl][7], g->n_snapshots);
        for (int i = 0; i < g->n_snapshots; i++) {
            RbLiveSnapshot *s = &g->snapshots[i];
            if (s->player != pl) continue;
            /* resolution.rs:917 filters `.filter(|s| s.turn == turn)`: only
               THIS live's yell contributes to this live's hearts. Without the
               filter every previous live's yell blade hearts were re-added at
               each check (mebius_restriction_expires_next_live: colour 3 was
               24 instead of 12, and seat 2 inherited seat 1's old yell). */
            if ((int)s->turn != g->turn) continue;
            if (rb_debug_enabled("RB_LIVE_TRACE"))
                fprintf(stderr, "[REBUILD_STAGE_HEARTS] pl=%d snap=%d turn=%d yb=[%d,%d,%d,%d,%d,%d,%d,%d]\n",
                        pl, i, s->turn, s->yell_blade_hearts[0], s->yell_blade_hearts[1],
                        s->yell_blade_hearts[2], s->yell_blade_hearts[3],
                        s->yell_blade_hearts[4], s->yell_blade_hearts[5],
                        s->yell_blade_hearts[6], s->yell_blade_hearts[7]);
            for (int c = 0; c < 8; c++) stage[pl][c] += s->yell_blade_hearts[c];
        }
    }
    for (int pl = 0; pl < 2; pl++) {
        for (int c = 0; c < 8; c++) g->stage_hearts[pl][c] = stage[pl][c];
        g->stage_hearts_valid[pl] = 1;
    }
    /* Rust's rebuild_stage_hearts_with_yell (resolution.rs:903-959) sets
       player{1,2}.stage_hearts but does NOT set live_surplus_ready_this_turn;
       that flag is owned solely by compute_snapshot_surplus (:1050) and
       compute_surplus_and_flags (:810). */
}

/* Mirror live.rs::record_pretrigger_live_results (live.rs:213-384) — BUG#5
   fix: each seat's ライブ成功時 outcome is recorded BEFORE the trigger block
   runs, so a condition like Strawberry Trapper's
   「相手が余剰のハートを持たずにライブを成功させていた場合」 sees real state.

   The `no_excess` term is faithful: Rust (live.rs:317-320) is
   `snap.total_hearts[c] >= ft && snap.total_hearts[c] - ft == 0` for every
   colour, i.e. exact equality, which is what the loop below tests.

   TWO RUST TERMS ARE ABSENT BY STRUCTURE, not by oversight:
     * `won = all_passed && pre_score > 0` (live.rs:336). The score half needs
       `calculate_live_score` over the PRE-trigger modifier flat map, which this
       port represents as `g->live_pre_score[pl]` — and that map is not populated
       yet when this runs (rb_perform_live captures it at :520-525, but that is
       skipped on the `live_batch_mode` path's early return... it is in fact
       captured before this point; the real gap is that the C has no
       `seat_cheer_count` / `seat_score_bonus` accessors to feed the second
       argument). Omitting it makes `won` equal `all_passed`. For the
       no_excess flag, which is what this function is FOR, the two agree: a seat
       with no excess hearts but total score 0 has no surplus only if it filled
       nothing, and `live_passed[]` is already false in that case. For
       `g->live_success[pl]` — which rb_determine_live_winners also reads — Rust
       does NOT use the score term either (it re-derives all-passed from the
       snapshot), so the winner decision is unaffected.
     * the `snap.lives.is_empty() || seat.live_card_zone.cards.is_empty() =>
       continue` skip (live.rs:240-242). The C iterates snapshots, and every
       snapshot this port pushes was pushed by rb_perform_live AFTER a non-empty
       live-zone check, so `s->n_lives > 0` already implies Rust's condition on
       every path that reaches here. */
void rb_record_pretrigger_live_results(GameState *g) {
    if (!g) return;
    /* Mirror cheer.rs:187-303: compute each seat's verdict from the snapshot's
       RAW allocations (breakdown.allocations, C's alloc_filled) because
       populate_live_verdicts runs later in Rust's order. */
    for (int pl = 0; pl < 2; pl++) {
        const RbLiveSnapshot *s = NULL;
        for (int i = g->n_snapshots - 1; i >= 0; i--)
            if (g->snapshots[i].player == pl) { s = &g->snapshots[i]; break; }
        if (!s || s->n_lives == 0 || g->p[pl].live.n == 0) continue;
        int all_passed = 1;
        int filled_total[8] = {0};
        for (int li = 0; li < s->n_lives && li < RB_MAX_LIVE_CARDS; li++) {
            int cid = s->lives[li];
            int filled[8], req[8];
            for (int c = 0; c < 8; c++) {
                filled[c] = s->alloc_filled[li][c];
                filled_total[c] += filled[c];
            }
            memset(req, 0, sizeof req);
            rb_effective_need_heart(g, cid, req);
            int icon_all = filled[7];
            int total_filled = 0, total_req = 0;
            for (int c = 0; c < 8; c++) { total_filled += filled[c]; total_req += req[c]; }
            int ok = total_filled >= total_req;
            if (ok && req[0] > 0) {
                int any = filled[0];
                for (int c = 1; c < 7; c++) any += filled[c];
                if (any + icon_all < req[0]) ok = 0;
                else {
                    int used = req[0] - any; if (used < 0) used = 0;
                    icon_all -= used; if (icon_all < 0) icon_all = 0;
                }
            }
            if (ok) {
                for (int c = 1; c < 7; c++) {
                    if (filled[c] < req[c]) {
                        int deficit = req[c] - filled[c];
                        if (icon_all >= deficit) icon_all -= deficit;
                        else { ok = 0; break; }
                    }
                }
            }
            if (!ok) all_passed = 0;
        }
        int no_excess = all_passed;
        for (int c = 0; c < 8 && no_excess; c++) {
            if ((int)s->total_hearts[c] != filled_total[c]) no_excess = 0;
        }
        g->live_success[pl] = all_passed;
        if (pl == 0) g->p1_live_success_no_excess = no_excess;
        else g->p2_live_success_no_excess = no_excess;
        RB_DEBUG_LOG("[EARLY_SEAT] pl=%d won=%d no_excess=%d surplus=%d\n",
                pl, all_passed, no_excess, s->surplus_hearts);
    }
}

/* Mirror live.rs::drain_pending_live_success_choices (live.rs:387-407):

       game_state.process_pending_auto_abilities(p1_id);
       if game_state.has_pending_choice() { return true; }
       game_state.process_pending_auto_abilities(p2_id);
       if game_state.has_pending_choice() { return true; }
       false

   The C collapses both seat passes into one queue drain and leaves the
   mid-function pending check to the caller, which does perform it —
   rb_execute_live_victory_determination does
   `rb_drain_pending_live_success_choices(g); if (rb_has_pending_choice(g)) return;`
   (the C spelling of Rust's `if Self::drain_pending_live_success_choices(..) {
   return; }` at live.rs:1354-1356). The seat-by-seat early return INSIDE the
   helper is not reproduced because the C queue is not seat-partitioned:
   rb_drain_ability_queue (ability/ability_queue.c:1315) resolves whatever is
   queued and stops on a pending choice itself, whereas Rust's per-player_id
   passes are the ones that keep a p2 entry from being resolved during p1's
   pass — a difference the per-seat block in rb_resolve_live_success_side
   (which calls rb_process_player_abilities(g, pl), the seat-scoped variant)
   already handles. */
void rb_drain_pending_live_success_choices(GameState *g) {
    if (!g) return;
    rb_drain_ability_queue(g);
}

