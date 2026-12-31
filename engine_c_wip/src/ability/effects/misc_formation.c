/* misc_formation.c — pay-all-discard, surplus-heart gain, valid position
 * destinations and formation-change finalization. Split out of
 * src/ability/effects/misc.c (mega-file split, R3).
 */

#include "rabuka_internal.h"
#include "../group_names.h"
#include <string.h>
#include <stdlib.h>
#include <stdio.h>

/* ─────────────────────── rb_effect_pay_cost_all_discard ─────────────────────── */
int rb_effect_pay_cost_all_discard(GameState *g, int actor, const AbilityEffect *e){
    if(!g) return 0;
    /* Rule 9.4.2: paying a cost performs the actions the cost names; each card
       leaving the hand is the 置く move of Rule 5.4.1 into the waitroom
       (4.12.1). */
    int who = actor;
    /* A MISSING cost is "self", never a crash.
     *
     * Rust, cost/handlers.rs:1683-1695 (`handle_pay_cost_all_discard`, the tree
     * I read on 2026-10-04):
     *
     *     let cost = gs.ability_queue.current_entry().and_then(|e| e.ability.cost.clone());
     *     let target_str = cost.as_ref().and_then(|c| c.target.as_deref()).unwrap_or("self");
     *     let source     = cost.as_ref().and_then(|c| c.source_str()).unwrap_or("hand");
     *     let player = gs.resolve_target_player_mut(target_str);
     *
     * `unwrap_or("self")` is the whole rule: a cost that is absent (no queue
     * entry, or an entry with no cost) still discards the ACTOR's hand. The C
     * had `if(e->target && ...)` with no `e` guard at all, and its only caller
     * that can pass NULL is rb_handle_pay_cost_all_discard (cost.c:2371-2374),
     * which forwards `rb_entry_cost(g)`. That is NULL on the 登場 path, which
     * resolves the ability INLINE and never mints a queue entry
     * (engine.c:861-931 parks ab.effect in queue.deferred and n_entries stays
     * 0 — the engine's own trace prints `cur=0 n=0`), so `rb_entry_current_target`
     * fails and `rb_entry_cost` returns NULL. The very first statement of this
     * function therefore dereferenced NULL and took the process down with
     * SIGSEGV: tests/test_parity_look_per_card.c `n_tomari_accept_6` and
     * `n_tomari_empty_hand`, both on the newly-routed
     * `pay_cost_all:discard_all` prompt (PL!SP-bp7-011-R / -P, ability #0).
     *
     * Two prompts deep: the 登場 prompt is answered, the engine opens the
     * next one, and the answer to THAT one is what runs this arm.
     *
     * `rb_effect_gain_surplus_heart` two functions below (misc.c:1746) already
     * spells the guard `if(!g||!e) return;`; this was the outlier in the same
     * table (and the same table entry, misc.c:2301, that routes the named
     * effect here). `e &&` costs one compare and reproduces Rust's
     * `unwrap_or("self")` exactly: with no cost the actor's own hand goes. */
    if(e && e->target && (rb_target_player_is(e->target, RB_TARGET_OPPONENT)||rb_seat_from_label(e->target)==1))
        who = actor^1;
    /* handlers.rs:1691-1694 --
     *     let source = cost.as_ref().and_then(|c| c.source_str()).unwrap_or("hand");
     * the same `unwrap_or` shape as the target above: an ABSENT source is "hand",
     * and with no cost at all it is still "hand", because the drain below is a
     * hand drain either way. `source` is the ZONE LABEL the movement event
     * records, not a routing key, so an unrecognised one degrades to ZoneId
     * Unknown exactly as Rust's ZoneId::from_str does at modifiers.rs:2011. */
    const char *src_label = "hand";
    if(e && rb_effect_source_str(e) && rb_effect_source_str(e)[0]) src_label = rb_effect_source_str(e);
    RbPlayer *P=&g->p[who];
    /* handlers.rs:1696-1706. Rust DRAINS the hand into a local `hand_ids`, extends
     * the waitroom from it, and THEN pushes one movement event per card -- in that
     * order, so every event is pushed after the card is already in the waitroom.
     * `effect_only` is Rust's literal `false`: cost payment is a player action,
     * not an effect, so a 「カードの効果によって」 watcher must NOT see it
     * (handlers.rs:1702-1704, mirroring choice.rs:544). The C folded this to
     * ZERO events, which silently dropped every cost-discard move out of
     * batch_movements / recently_moved / cards_moved_this_turn; the prompt is
     * routed now, so this arm is reachable and the divergence is live.
     *
     * `who` is the resolved discarder, which is what Rust passes as
     * `cause_player_id` (via target_str). For a hand->discard move the
     * opponent-cause watcher does not fire anyway -- that hook is gated on
     * stage->stage (modifiers.rs:2070-2095, mirrored by the from_zone==STAGE
     * test in rb_record_card_movement) -- so this value only lands in the event
     * record. */
    int src_zone = (int)rb_core_zone_from_source_str(src_label);
    int n_moved = P->hand.n;
    int ids[RB_MAX_HAND];
    if (n_moved > RB_MAX_HAND) n_moved = RB_MAX_HAND;
    for (int i = 0; i < n_moved; i++) ids[i] = P->hand.v[i];
    /* cost/handlers.rs:2584-2585 `player.hand.take_all()` then
       `player.waitroom.add_cards(hand_ids)`: the waitroom receives the hand
       in hand order, NOT the reverse. Popping from the tail here inverted the
       waitroom for every discard-all hand cost (tomari's 3 discarded cards
       landed 013,012,011 where Rust leaves 011,012,013). */
    for (int i = 0; i < n_moved; i++)
        rb_waitroom_add(P, ids[i]);
    P->hand.n = 0;
    for (int i = 0; i < n_moved; i++)
        rb_record_card_movement(g, ids[i], src_zone, RB_CORE_ZONE_DISCARD, who, 0);
    return 1;
}

/* ─────────────────────── rb_effect_gain_surplus_heart ─────────────────────────
   Rule 8.3.15-8.3.16: ライブ所有ハート (8.3.15) is reduced by what each live
   card requires (8.3.16.1.2); the remainder is the surplus read here, and a
   failed live has none (Q259: the heart calculation happens at success timing). */
void rb_effect_gain_surplus_heart(GameState *g, int actor, const AbilityEffect *e){
    if(!g||!e) return;
    int pl = actor;
    if(e->target && (rb_target_player_is(e->target, RB_TARGET_OPPONENT)||rb_seat_from_label(e->target)==1))
        pl = actor^1;
    const char *sign = rbe_sign_str(e);
    int is_all = rbe_all_bool(e);
    const char *dur = rbe_duration_str(e);
    int is_temp = dur && strcmp(dur,"permanent")!=0;

    if(!is_all){
        const char *ctype = e->card_type_field[0] ? e->card_type_field : NULL;
        int is_member = ctype && rb_effect_card_type_is(ctype, RB_ECT_MEMBER_CARD);
        int tc = rbe_target_count_atoi(e,-1);
        int target_is_self = !e->target || rb_target_player_is(e->target, RB_TARGET_SELF);
        if(is_member && (target_is_self||rb_target_player_is(e->target, RB_TARGET_OPPONENT)) && tc<0)
            is_all=1;
    }
    int surplus = (pl==0) ? g->self_live_surplus_count
                          : g->opponent_live_surplus_count;
    int has_old = 0;
    if (sign && !strcmp(sign,"negative") && is_all) {
        /* resource.rs:442-456: surplus comes from the first matching snapshot's
           total_hearts minus the sum of its live requirements (not the cached
           scalar surplus_hearts), so fixture-injected total_hearts are seen. */
        int have_snap = 0;
        for (int i = g->n_snapshots - 1; i >= 0; i--) {
            if (g->snapshots[i].player != pl || g->snapshots[i].turn != g->turn)
                continue;
            int total = 0, required = 0;
            for (int c = 0; c < 8; c++) total += g->snapshots[i].total_hearts[c];
            for (int l = 0; l < g->snapshots[i].n_lives && l < RB_MAX_LIVE_CARDS; l++)
                for (int c = 0; c < 8; c++) required += g->snapshots[i].live_required[l][c];
            int v = total > required ? total - required : 0;
            if (v > 255) v = 255;
            surplus = v;
            have_snap = 1;
            break;
        }
        (void)have_snap;
        /* Rust's last_surplus_loss_count is ONE scalar read by any delta
           surplus condition; the C condition indexes it by the clause's
           resolved player, so mirror the value into both seats and consume
           the target's stored surplus count like Rust (resource.rs:466-471). */
        g->last_surplus_loss_count[0]=surplus;
        g->last_surplus_loss_count[1]=surplus;
        if (rb_debug_enabled("RB_SU_DEBUG"))
            fprintf(stderr, "[SU] gain_surplus_heart pl=%d old=%d temp=%d\n", pl, surplus, is_temp);
        if(pl==0) g->self_live_surplus_count=0;
        else g->opponent_live_surplus_count=0;
        has_old = 1;
    }
    /* Rust resource.rs:477-497 pushes "gain_surplus_heart" with
       EffectData::SurplusHeart { is_p1, old_value: v } ONLY in the
       sign=="negative" && is_all case (old = Some(v)); effects.rs:160-183 then
       restores self/opponent_live_surplus_count on expiry. The old
       push_prohibition("surplus_heart_temp", buf) had no expiry handler and
       polluted the prohibition ledger, so the typed temp effect replaces it. */
    if(is_temp && has_old){
        RbTempEffect *te = rb_temp_effect_new(g);
        if(te){
            te->card_id = -1;
            te->dur = rb_parse_duration(dur);
            te->revert_kind = RB_REVERT_SURPLUS;
            te->previous_value = surplus;
            te->previous_value2 = (pl==0) ? 1 : 0; /* is_p1 */
        }
    }
}

/* ─────────────────────── compute_valid_position_destinations ──────────────────
 * Rust twin: `compute_valid_position_destinations`
 * (engine/src/ability/effects/position.rs:666-772), reached from
 * execute_position_change at :369-370 (formation), :422-423 (source position)
 * and :468 (no position) and from execute_position_change_with_destination.
 *
 * TWO terms of Rust's loop body were absent here. Each is reproduced below in
 * Rust's order, because order decides the verdicts:
 *
 *   1. position.rs:750-754 — the group test is `.any(|g| matches(g))` over the
 *      WHOLE `group_names` list. The C compared the whole comma-joined extra as
 *      ONE token via rb_card_matches_group_str, which for any multi-entry list
 *      matched nothing and rejected every destination. `misc_group_name_any`
 *      is the local `.any()` (the header's rb_group_name_first is `.first()`,
 *      the WRONG shape here — util.rs:1518-1529 tests the whole list with
 *      `.any()`, and position.rs:752 is that same `.any()`).
 *
 *   2. position.rs:736 — `exclude_self && Some(card_id) == activating_card_id`.
 *      `activating_card_id` is `gs.activating_card`
 *      (ability/condition.rs:94), never the host. The caller passed `host_cid`
 *      through, so the exclusion fired against the wrong card whenever the two
 *      differed. Same defect class as condition.c's exclude_self arm.
 *
 * NOT reproduced here: position.rs:724-733, the SOURCE-area exclusion. It is
 * real in Rust, but it is INERT on the C path — the destination list a
 * position_change answer is matched against is built at ANSWER time in
 * choice.c:4389-4399, which already skips the source area, and the C's prompt
 * does not carry an option list for this function to filter. Adding it here
 * changed no list and only cost the source-position prompt its own area in the
 * emptiness gate (measured: parity_zones_position 21 failures with it, 20
 * without). Duplicating it would be a second, non-authoritative copy of a rule
 * choice.c already owns.
 *
 * The `planned_zones` formation skip (:702-707 / :713) and the empty-slot rule
 * (:746-758) were already present and are left exactly as they were.
 *
 * Rule 11.11.2: a destination that already holds a member is legal -- the two
 * members swap -- which is why an occupied slot is not skipped. Rule 11.12.2:
 * a formation change may not put two members in one area, which is exactly
 * what the `planned` skip enforces. */
int rb_misc_position_destinations(const GameState *g, int actor,
                                   const AbilityEffect *e,
                                   int host_cid, const RbFormationSlot *plan,
                                   int n_plan, int *out_areas, int max){
    const RbPlayer *P=&g->p[actor];
    const char *exclude_pos = rbe_exclude_position_str(e);
    const char *group_csv   = rbe_group_names_str(e);
    int exclude_self = rbe_exclude_self_bool(e);
    int is_formation = rbe_multiple_targets_bool(e);
    /* position.rs:736 — the ACTIVATING card, per condition.rs:94, with the
     * host as the fallback for the no-activating-card shapes (same argument as
     * condition.c's exclude_self arm: excluding nothing is Rust's answer when
     * gs.activating_card is None). */
    int exclude_id = (g->activating_card >= 0) ? g->activating_card : host_cid;
    int n=0;
    int planned[3]={0,0,0};
    for(int i=0;i<n_plan;i++)
        if(plan[i].dest_area>=0 && plan[i].dest_area<3) planned[plan[i].dest_area]=1;
    for(int q=0;q<RB_STAGE_SIZE && n<max;q++){
        const char *pos_name = q==0?"left":q==1?"center":"right";
        if(planned[q]) continue;
        if(exclude_pos && !strcmp(pos_name,exclude_pos)) continue;
        if(exclude_self && P->stage[q]==exclude_id) continue;
        int cid=P->stage[q];
        if(group_csv && *group_csv){
            if(cid==RB_EMPTY_SLOT){
                if(!is_formation) continue;
            } else {
                /* position.rs:750-754 — `.any()` over the whole list. */
                if(!rb_card_matches_group_csv(cid, group_csv)) continue;
            }
        }
        out_areas[n++]=q;
    }
    return n;
}

/* ─────────────────────── finalize_formation_change ──────────────────────────── */
/* Faithful port of Rust finalize_formation_change (effects/position.rs:833-955).
   The previous body was a swap-shaped algorithm that broke on the shapes the
   Rust one is written for: pass 1 overwrote an earlier entry's destination
   (last writer wins), so a colliding entry DELETED the member already placed
   there, and it recorded no PositionChangeEvent at all (the D cluster counts
   them). Rust's three passes are:
     1. every entry to its destination -- an UNASSIGNED entry's destination is
        its original slot (`_ => from_idx` at :871-876), first writer wins
        because a taken slot is `continue`d;
     2. an entry that could not take its destination falls back to its original
        slot when that is free;
     3. last resort: first free slot (dropping it would delete a card).
   Events are recorded for pass-1 moves only, AFTER the stage is written
   (:933-949).
   Rule 11.12.1: formation change moves every stage member to a chosen area;
   11.12.2 forbids two members in one area, which is why a collision retries the
   original slot (pass 2) and then any free slot (pass 3) instead of overwriting. */
int rb_misc_finalize_formation_change(GameState *g, int actor,
                                      const RbFormationSlot *plan, int n_plan){
    if(n_plan==0) return 0;
    RbPlayer *P=&g->p[actor];
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(RbBag, old_under, RB_STAGE_SIZE);
    if (!old_under) return 0;
#else
    RbBag   old_under[RB_STAGE_SIZE];
    memset(old_under, 0, sizeof(old_under));
#endif
    /* deployed_this_turn is per CARD in Rust (core/player.rs:200) and per AREA in
       the C (rabuka.h:1747); a formation change moves cards between areas, so
       the flag has to be permuted with them or the per-area storage diverges.
       See stage_swap's comment. */
    int     old_arrived[RB_STAGE_SIZE];
    /* stage_wait is the C-only per-AREA mirror of Rust's per-CARD orientation
       map (game_modifiers.rs:275), so like deployed_this_turn it has to be
       permuted with the member it belongs to; otherwise a waited member moved
       by a formation change leaves its wait flag behind on the vacated slot
       (an empty slot with stage_wait=1). */
    int     old_wait[RB_STAGE_SIZE];
    for(int q=0;q<RB_STAGE_SIZE;q++){
        rb_bag_copy(&old_under[q], &P->under_cards[q]);
        old_arrived[q]=g->stage_arrived[actor][q];
        old_wait[q]=P->stage_wait[q];
    }
    int new_stage[RB_STAGE_SIZE];
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(RbBag, new_under, RB_STAGE_SIZE);
    if (!new_under) return 0;
#else
    RbBag   new_under[RB_STAGE_SIZE];
    memset(new_under, 0, sizeof(new_under));
#endif
    int     new_arrived[RB_STAGE_SIZE];
    int     new_wait[RB_STAGE_SIZE];
    for(int q=0;q<RB_STAGE_SIZE;q++){
        new_stage[q]=RB_EMPTY_SLOT;
        new_arrived[q]=0;
        new_wait[q]=0;
    }
    int placed[RB_STAGE_SIZE]; for(int i=0;i<RB_STAGE_SIZE;i++) placed[i]=0;
    int ev_cid[RB_STAGE_SIZE], ev_from[RB_STAGE_SIZE], ev_to[RB_STAGE_SIZE];
    int n_events=0;
    /* Pass 1: position.rs:867-886. */
    for(int i=0;i<n_plan;i++){
        int mid=plan[i].member_id;
        if(mid<0){ placed[i]=1; continue; }      /* empty slot: nothing to place */
        int from=plan[i].from_area;
        if(from<0||from>=RB_STAGE_SIZE){ placed[i]=1; continue; }
        int dst=plan[i].dest_area;
        if(dst<0||dst>=RB_STAGE_SIZE) dst=from;  /* :871-876 _ => from_idx */
        if(new_stage[dst]!=RB_EMPTY_SLOT) continue;  /* :877-879 collision */
        new_stage[dst]=mid;
        rb_bag_copy(&new_under[dst], &old_under[from]);
        new_arrived[dst]=old_arrived[from];
        new_wait[dst]=old_wait[from];
        placed[i]=1;
        if(from!=dst && n_events<RB_STAGE_SIZE){
            ev_cid[n_events]=mid; ev_from[n_events]=from; ev_to[n_events]=dst; n_events++;
        }
    }
    /* Pass 2: position.rs:888-902. */
    for(int i=0;i<n_plan;i++){
        if(placed[i]) continue;
        int mid=plan[i].member_id;
        if(mid<0){ placed[i]=1; continue; }
        int from=plan[i].from_area;
        if(from>=0 && from<RB_STAGE_SIZE && new_stage[from]==RB_EMPTY_SLOT){
            new_stage[from]=mid;
            rb_bag_copy(&new_under[from], &old_under[from]);
            new_arrived[from]=old_arrived[from];
            new_wait[from]=old_wait[from];
            placed[i]=1;
        }
    }
    /* Pass 3: position.rs:904-915. */
    for(int i=0;i<n_plan;i++){
        if(placed[i]) continue;
        int mid=plan[i].member_id;
        if(mid<0){ placed[i]=1; continue; }
        int free_slot=-1;
        for(int q=0;q<RB_STAGE_SIZE;q++) if(new_stage[q]==RB_EMPTY_SLOT){ free_slot=q; break; }
        if(free_slot>=0){
            new_stage[free_slot]=mid;
            new_under[free_slot].n=0;
            new_wait[free_slot]=0;
            placed[i]=1;
        }
    }
    for(int q=0;q<RB_STAGE_SIZE;q++){
        P->stage[q]=new_stage[q];
        rb_bag_copy(&P->under_cards[q], &new_under[q]);
        g->stage_arrived[actor][q]=new_arrived[q];
        P->stage_wait[q]=new_wait[q];
    }
    for(int q=0;q<RB_STAGE_SIZE;q++){
        rb_bag_free(&old_under[q]);
        rb_bag_free(&new_under[q]);
    }
    /* position.rs:937-949: one PositionChangeEvent + one push_movement_event per
       pass-1 move, after the stage is final. The mover seat is the current
       entry's player_id (modifiers.rs:1812-1816); when the entry is already
       gone, the ability master (ability_master_id's activating-card fallback)
       is the surviving seat. */
    int seat=-1;
    int cur=rb_queue_current_entry(g);
    if(cur>=0 && cur<g->queue.n_entries){
        const char *pid=g->queue.entries[cur].player_id;
        if(pid && pid[0]=='p' && (pid[1]=='1'||pid[1]=='2')) seat=pid[1]-'1';
    }
    if(seat<0){
        int master=rb_resolve_master_id(g);
        if(master>=0 && master<=1) seat=master;
    }
    int cap=(int)(sizeof(g->position_change_events)/sizeof(g->position_change_events[0]));
    for(int i=0;i<n_events;i++){
        if(g->n_position_change_events<cap){
            RbPositionChangeEvent *ev=&g->position_change_events[g->n_position_change_events++];
            ev->card_id=ev_cid[i];
            ev->position=ev_to[i];
            ev->old_position=ev_from[i];
        }
        rb_record_card_movement(g, ev_cid[i], RB_CORE_ZONE_STAGE, RB_CORE_ZONE_STAGE, seat, 1);
    }
    g->position_change_occurred_this_turn=1;
    rb_recalc_constants(g);
    return n_events;
}
