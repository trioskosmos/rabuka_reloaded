#include "../condition_internal.h"
#include <string.h>
#include <stdlib.h>
#include <stdio.h>

/* R7b: engine/src/ability/condition/movement.rs family — moved verbatim
 * out of condition.c. */
/* state.rs:157-162 / :120-125 — which condition supplies the group filter for
   the nested has_moved gate: the NESTED one when it carries a `group_names` key
   at all, otherwise the OUTER one.
     nested_condition.get_group_names().map(|g| g.to_vec())
         .or_else(|| condition.get_group_names().map(|g| g.to_vec()))
   `Option<&[String]>` makes "key absent" and "key present but empty" DIFFERENT,
   so the presence test goes through find_val rather than cond_group_names()
   (which collapses both to NULL). */
const Condition *cond_group_filter_source(const Condition *nested,
                                                  const Condition *outer) {
    if (rb_cond_val(nested, RB_CF_GROUP_NAMES)) return nested;
    return outer;
}

/* state.rs:142 — `groups.as_ref().is_none_or(|g| g.iter().any(|name|
   card_matches_group_str(db, card_id, Some(name))))`: no list filters nothing,
   a list (even an EMPTY one, where `any` is false) must match. The old body of
   the has_moved branch read the list with get_str(), which always yields NULL for
   the RB_TAG_ARRAY that vm.c stores — so the filter could never reject anything. */
int cond_group_filter_ok(int card_id, const Condition *src) {
    const CondValue *gn = rb_cond_val(src, RB_CF_GROUP_NAMES);
    if (!gn) return 1;
    if (gn->tag != RB_TAG_ARRAY) return 1;
    for (uint32_t i = 0; i < gn->arr_n; i++) {
        const char *t = (gn->arr[i].tag == RB_TAG_STR) ? gn->arr[i].s : NULL;
        if (t && rb_card_matches_group_str(card_id, t)) return 1;
    }
    return 0;
}

/* state.rs:696-707 — which card a baton-touch condition's group/cost filter
   describes. `location` decides: if SELF is in the discard/waitroom then SELF is
   the replaced member and the filter names the ARRIVING member; otherwise SELF
   is arriving and the filter names the REPLACED member. */
static int baton_touch_check_card(const struct GameState *g, const char *location) {
    RbCondZoneKind lk = rb_cond_zone_kind(location);
    int loc_discard = (lk == RB_CZ_DISCARD || lk == RB_CZ_WAITROOM);
    return loc_discard ? g->baton_touch_arriving_card_id
                       : g->baton_touch_replaced_member_id;
}

/* ── movement:"position_change" — the READER g->position_change_events never had.
 *
 * Rust ability/condition/state.rs:869-908 (inside evaluate_movement_condition):
 *
 *     "position_change" => {
 *         let pce_match = self.position_event_matches_filters(
 *             &self.game_state.position_change_events, condition);
 *         let tm_match = if !pce_match && self.activating_card_id.is_some() {
 *             let entry_snapshot = self.game_state.entry_trigger_moved_cards();
 *             let in_current_batch = |cid: i16| {
 *                 cid == self.activating_card_id.unwrap_or(-1)
 *                     && (self.moved_cards.contains(&cid)
 *                         || entry_snapshot.as_ref().is_some_and(|v| v.contains(&cid))
 *                         || self.game_state.recently_moved_cards.as_ref()
 *                                .is_some_and(|v| v.contains(&cid)))
 *             };
 *             self.game_state.turn_area_movements.iter().any(|m| {
 *                 self.activating_card_id == Some(m.moved_card_id)
 *                     && m.effect_only
 *                     && in_current_batch(m.moved_card_id)
 *             })
 *         } else { false };
 *         (pce_match || tm_match) && self.moved_cards_match_cost_limit(condition)
 *     }
 *
 * BEFORE THIS, `g->position_change_events[]` had exactly ONE reference in the
 * whole C tree — the reset at src/core/game_state_abilities.c:589. Its writer
 * (rb_record_stage_position_swap, src/core/modifiers.c:1033-1050) had landed, so
 * the array was filled every area change and read by nobody: an event log with
 * no consumer. Rust reads it in THREE places (state.rs:871, :938, :1162) and
 * two of the three need only `moved_card_id`. This function is the first of the
 * three.
 *
 * REACHABILITY, measured with the engine's own decoder over the shipped bytecode
 * (tools/census_fx.c, 2116 card-ability pairs, 0 decode fallbacks):
 * `movement:"position_change"` is carried by **26 condition nodes on 26 distinct
 * card-ability pairs** — 21 with `self_target`, 3 with `group_names`,
 * 4 naming a `position`, 2 with `area_direction:"from"`, 0 negated. The C
 * previously answered all 26 with `g->n_recently_moved > 0`, which is a
 * different predicate entirely. */
static const char *const RB_POS_NAMES[RB_STAGE_SIZE] = {
    "left_side", "center", "right_side"
};

/* state.rs:524-568 `position_event_matches_filters`. Rust takes `events` as a
   parameter so the same filter can be pointed at any event list; the C has one
   list and inlines it. `RbPositionChangeEvent.card_id` is Rust's
   `moved_card_id` and `.position` is Rust's `new_position` (modifiers.c:1038
   writes `target_index` for the source event, :1046+ writes `source_index` for
   the target event — exactly modifiers.rs:1822/:1833 inverted per side). */
static int position_event_matches_filters(const struct GameState *g,
                                          const Condition *c) {
    if (g->n_position_change_events <= 0) return 0;   /* state.rs:529-531 */
    const char *ad = rb_cond_str(c, RB_CF_AREA_DIRECTION);    /* state.rs:534 */
    int is_from = (ad && !strcmp(ad, "from"));
    int self_target = 0; rb_cond_bool(c, RB_CF_SELF_TARGET, &self_target);   /* :536 */
    const CondValue *gn = rb_cond_val(c, RB_CF_GROUP_NAMES);               /* :541 */
    const char *req_pos = rb_cond_str(c, RB_CF_POSITION);                    /* :554 */
    if (req_pos && !*req_pos) req_pos = NULL;
    for (int i = 0; i < g->n_position_change_events; i++) {
        const RbPositionChangeEvent *e = &g->position_change_events[i];
        if (self_target && g->activating_card != e->card_id) continue;  /* :536-540 */
        if (gn && gn->tag == RB_TAG_ARRAY && gn->arr_n > 0) {         /* :541-553 */
            int any = 0;
            for (uint32_t k = 0; k < gn->arr_n && !any; k++) {
                const char *gname = (gn->arr[k].tag == RB_TAG_STR) ? gn->arr[k].s : NULL;
                if (gname && *gname &&
                    rb_card_matches_group_str(e->card_id, gname)) any = 1;
            }
            if (!any) continue;
        }
        if (req_pos) {                                              /* :554-565 */
            /* state.rs:555-559 -- `area_direction:"from"` compares the event's
               OLD position and everything else its NEW one. The field the first
               half needs is RbPositionChangeEvent.old_position, which
               rb_record_stage_swap now writes (modifiers.rs:1821 / :1832). */
            int check_pos = is_from ? e->old_position : e->position;
            if (check_pos < 0 || check_pos >= (int)(sizeof(RB_POS_NAMES) /
                                                    sizeof(RB_POS_NAMES[0])) ||
                strcmp(RB_POS_NAMES[check_pos], req_pos)) continue;
        }
        if (rb_debug_enabled("RB_COND_DEBUG"))
            fprintf(stderr, "[PCE_MATCH] i=%d card=%d new=%d old=%d self_t=%d -> match\n",
                    i, e->card_id, e->position, e->old_position, self_target);
        return 1;                                                    /* :566 */
    }
    if (rb_debug_enabled("RB_COND_DEBUG"))
        fprintf(stderr, "[PCE_MATCH] no match: n=%d self_t=%d req_pos=%s gn=%s act=%d\n",
                g->n_position_change_events, self_target, req_pos ? req_pos : "-",
                (gn && gn->tag == RB_TAG_ARRAY) ? "array" : "-", g->activating_card);
    return 0;
}

/* state.rs:574-591 `moved_cards_match_cost_limit`. `Some(recently_moved_cards)`
   is the C's `g->recently_moved[]` (rb_record_card_movement appends to both,
   modifiers.c:756). Returns TRUE for a condition with no `cost_limit`, which is
   MEASURED rather than assumed: `cost_limit` appears on **0 of the 26**
   `movement:"position_change"` nodes and **0 of the 18** `movement:"moves"`
   nodes (tools/census_fx.c section E), so this conjunct cannot change any
   corpus verdict today — it is ported so the reader is whole, not because it
   fires. */
static int moved_cards_match_cost_limit(const struct GameState *g,
                                        const Condition *c) {
    int lim;
    if (!rb_cond_int(c, RB_CF_COST_LIMIT, &lim)) return 1;            /* state.rs:575-577 */
    const char *op = rb_cond_str(c, RB_CF_COST_LIMIT_OPERATOR);    /* :578-581 */
    if (!op) op = ">=";
    if (g->n_recently_moved <= 0) return 0;                /* :582-584 */
    for (int i = 0; i < g->n_recently_moved; i++)           /* :585-590 */
        if (rb_card_matches_cost_limit(g->recently_moved[i], lim, op)) return 1;
    return 0;
}

/* state.rs:988-995 `is_watched_placement` — the destination gate a
   `movement:"moves"` energy watcher applies to ONE batch_movements entry.
   Rust compares `m.dest_zone` as a String; the C stores the same field as an
   RbZoneId (rabuka.h:1476), so the comparison goes through the canonical zone
   table with rb_zone_equivalent (core/data.c:1029) — the same idiom the
   destination filter at condition.c:3573 already uses. An unrecognised
   want_dest can never equal a real zone, so it must resolve to "no match"
   rather than letting RB_ZONEID_UNKNOWN match everything. */
static int moves_watched_placement(const RbBatchMovement *m,
                                   const char *want_dest, RbZoneId want_zone) {
    /* Rule 7.5.2: during the energy phase the turn player moves the top card
       of the energy deck into the energy zone -- the arrival these watchers
       filter. */
    int dz_ok;
    if (want_dest[0]) {
        dz_ok = (want_zone != RB_ZONEID_UNKNOWN) &&
                rb_zone_equivalent((RbZoneId)m->dest_zone, want_zone);
    } else {
        /* A bare 「置き場に置かれた」 watches ONLY energy arrivals. Rust tests
           the two SPELLINGS "energy" / "energy_zone" as a STRING disjunction
           (movement.rs:1404-1406):
               m.dest_zone == "energy" || m.dest_zone == "energy_zone"
           The C stores dest_zone as an RbZoneId, and RB_ZONEID_ENERGY and
           RB_ZONEID_ENERGY_ZONE are distinct enum values naming the same
           physical zone (data.c rb_zone_equivalent declares exactly that pair),
           so the comparison goes through the equivalence: a raw `==` against
           either spelling drops events recorded with the other. */
        dz_ok = rb_zone_equivalent((RbZoneId)m->dest_zone, RB_ZONEID_ENERGY);
    }
    return dz_ok && m->effect_only;
}

/* state.rs:1012-1035 `dest_ok` — the destination re-check inside energy_ok. NOTE
   this one does NOT require effect_only (unlike moves_watched_placement), and
   Rust writes the zone as a bare `(energy || energy_zone || under_member) &&
   == want_dest`. The set-membership conjunct is implied by the equality that
   follows it, so only the equality is load-bearing; it is kept explicit here so
   the shape still matches the Rust if the set is ever widened. */
static int moves_dest_ok(const RbBatchMovement *m, const char *want_dest, RbZoneId want_zone) {
    if (!want_dest[0]) return 1;                  /* state.rs:1012-1014 */
    if (want_zone == RB_ZONEID_UNKNOWN) return 0;
    RbZoneId d = (RbZoneId)m->dest_zone;
    /* movement.rs:1447-1452 tests the string set
       energy || energy_zone || under_member, then equality with want_dest. */
    int in_set = (d == RB_ZONEID_ENERGY ||
                  rb_zone_equivalent(d, RB_ZONEID_ENERGY_ZONE) ||
                  d == RB_ZONEID_UNDER_MEMBER);
    return in_set && rb_zone_equivalent(d, want_zone);
}

int eval_movement(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int host_cid = ctx->host_cid;
    const char *mv = rb_cond_str(c, RB_CF_MOVEMENT);
    if (!mv) mv = rb_cond_str(c, RB_CF_SOURCE); /* some use source */
    /* Inline (enqueue-time) evaluation has NO queue entry, so g->activating_card
       is a leftover (measured 0). The host card the caller names IS the card
       whose ability is being evaluated, which is what Rust's activating_card_id
       holds during resolution. Rust checks conditions only with the resolver
       attached, so this restores the same identity without inventing one. */
    int act_cid = g->activating_card;
    if (g->queue.n_entries == 0 && host_cid >= 0) act_cid = host_cid;

    /* movement=="position_change" — state.rs:869-908. Dispatched FIRST, before
       the baton_touch group gate below, because Rust's `match movement` has
       `"position_change"` as its own arm and the baton_touch group filter is
       inside the baton_touch arm only. The old body had NO arm for this value,
       so all 26 corpus nodes fell through to `return has_any ? 1 : 0`. */
    if (mv && !strcmp(mv, "position_change")) {
        int pce_match = position_event_matches_filters(g, c);        /* :870-873 */
        int tm_match = 0;
        /* Rust movement.rs:1220-1229: the turn_area_movements fallback has
           only zones, not stage-slot information, so it must NOT claim a
           position / area_direction match. A move INTO center must not arm
           a move-OUT-of-center condition (PL!SP-pb2-011). */
        const char *req_pos = rb_cond_str(c, RB_CF_POSITION);
        const char *area_dir = rb_cond_str(c, RB_CF_AREA_DIRECTION);
        int fallback_can_judge = !(req_pos && *req_pos) && !(area_dir && *area_dir);
        if (!pce_match && act_cid >= 0 && fallback_can_judge) {   /* :874-906 */
            int ec = 0;
            const int16_t *ev = rb_entry_trigger_moved_cards(g, &ec);   /* :881 */
            int in_batch = 0;
            for (int i = 0; i < g->n_turn_area_movements && !in_batch; i++) {
                const RbBatchMovement *m = &g->turn_area_movements[i];
                if (m->moved_card_id != act_cid) continue;  /* :900 */
                if (!m->effect_only) continue;                       /* :901 */
                /* in_current_batch: the ACTIVATING card must be in this
                   batch's moved set. The C has one such set, not three, so the
                   three Rust disjuncts collapse onto the C's own
                   rb_entry_trigger_moved_cards / recently_moved pair — the same
                   pair every other "the cards just moved" reader in this file
                   uses (condition.c:3290-3301, :3727-3732). */
                for (int q = 0; q < ec; q++)
                    if (ev[q] == m->moved_card_id) { in_batch = 1; break; }
                if (in_batch) break;
                for (int q = 0; q < g->n_recently_moved; q++)
                    if (g->recently_moved[q] == m->moved_card_id) { in_batch = 1; break; }
            }
            tm_match = in_batch;
        }
        return (pce_match || tm_match) && moved_cards_match_cost_limit(g, c);  /* :907 */
    }

    /* movement=="moved" — state.rs:865-868 routes this value to
     * `evaluate_has_moved` (:1140-1178), which is the SECOND of the three
     * `position_change_events` readers:
     *
     *     moved_cards_match_cost_limit(condition, gs)
     *         && current_entry()
     *               .and_then(|e| e.triggering_member_id)
     *               .or(self.activating_card)
     *               .is_some_and(|cid| gs.position_change_events.iter()
     *                                 .any(|event| event.moved_card_id == cid))
     *
     * `moved_card_id` is `event.card_id` -- C's RbPositionChangeEvent
     * (rabuka.h:1478-1494). It is a MEMBERSHIP test on one card id, not a filter:
     * no position, no group, no self_target, and NO `area_direction`. That is
     * deliberately narrower than the `position_change` arm above, which is why it
     * needs its own case rather than falling into `has_any`.
     *
     * Before this the C had no arm for the value, so `movement:"moved"` fell
     * through to `return has_any ? 1 : 0` -- true whenever ANY card had moved
     * recently, false whenever none had. Corpus reachability, measured on
     * cards/abilities.json: exactly **1** of the 46 `dynamic_count` nodes and 9 of
     * the movement-condition nodes carry it ("moves" 8, "moved" 1), so this is a
     * narrow fix.
     *
     * `triggering_member_id` is read from the current queue entry
     * (RbQueueEntry.triggering_member_id, rabuka.h:1029); -1 is Rust's `None`,
     * which is also what `queue_mint_dummy_entry` sets
     * (ability_queue.c:485), so a minted dummy correctly falls through to
     * `activating_card` exactly as Rust's `.or(...)` does. */
    if (mv && !strcmp(mv, "moved")) {
        int cid = -1;
        if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
            cid = g->queue.entries[g->queue.cur].triggering_member_id;
        if (cid < 0) cid = g->activating_card;                   /* .or(activating) */
        int hit = 0;
        for (int i = 0; i < g->n_position_change_events; i++)    /* :1162 */
            if (g->position_change_events[i].card_id == cid) { hit = 1; break; }
        return hit && moved_cards_match_cost_limit(g, c);       /* :1164 */
    }

    /* movement=="live_success" -- movement.rs:1319
       `"live_success" => self.game_state.live_success_triggered_this_turn`.
       The C has no global determination flag; live_success[pl] is the per-seat
       record the determination writes (live.c:822/943/1965) and the same
       signal RB_COND_OPPONENT_LIVE_SUCCESS reads for the other seat. Without
       this arm the value fell to the has_any tail below, which asks about
       recently_moved cards and never about a succeeded live (measured:
       parity_int_gaps c1's live-success arm failed while the area-move arm of
       the same OR condition passed). */
    if (mv && !strcmp(mv, "live_success"))
        return g->live_success_triggered_this_turn ? 1 : 0;

    /* movement=="baton_touch" routes to state.rs::evaluate_baton_touch_condition,
       whose group_names gate is the discriminator on PL!SP-bp4-005-R＋ (Ren):
       「『Liella!』のメンバーからバトンタッチして登場しており」. Applied HERE, in
       addition to whatever has_any resolves to, so the existing (looser)
       recently-moved behaviour is preserved for every condition that does not
       name a group. */
    const CondValue *bt_groups = cond_group_names(c);
    if (mv && !strcmp(mv, "baton_touch")) {
        /* movement.rs:840-849 — evaluate_baton_touch_condition starts with
           `if !condition.get_baton_touch_trigger().unwrap_or(false) return false`.
           The C arm only required a recorded baton touch, so a condition that
           names movement=baton_touch without the trigger flag passed on any
           baton touch. */
        int bt_trig = 0;
        if (!rb_cond_bool(c, RB_CF_BATON_TOUCH_TRIGGER, &bt_trig) || !bt_trig)
            return 0;
        /* movement.rs:706-710 -- `if baton_touch_count == 0 return false`.
           Without this a plain play with NO baton touch still satisfied Q229
           (measured I4: the ability drew 3). */
        int bt_cnt = baton_touch_count_for(g, target_player_idx(actor, c));
        if (bt_cnt == 0) return 0;
        const Condition *bt_te = rb_cond_obj(c, RB_CF_TRIGGER_EVENT);
        /* movement.rs:861-868: min_baton_touch_count / trigger_event.min_count */
        int bt_min = 0;
        int has_bt_min = rb_cond_int(c, RB_CF_MIN_BATON_TOUCH_COUNT, &bt_min);
        if (!has_bt_min && bt_te)
            has_bt_min = rb_cond_int(bt_te, RB_CF_MIN_COUNT, &bt_min);
        if (has_bt_min && bt_cnt < bt_min) return 0;
        /* movement.rs:1238-1241 -- `location` is the condition field OR the
           trigger_event fallback (`.or_else(|| te.location)`). The C read only
           the top-level field, so PL!-pb2-009-PP (location lives in
           trigger_event=discard) checked the REPLACED member instead of the
           arriving one and a cost-9 non-μ's baton touch passed the gate. */
        const char *bt_loc = rb_cond_str(c, RB_CF_LOCATION);
        if (!bt_loc && bt_te) bt_loc = rb_cond_str(bt_te, RB_CF_LOCATION);
        /* movement.rs:868-908 — multi-member gates (「メンバー2人からバトン
           タッチして登場」): when this arrival recorded its displaced set, that
           set is authoritative for the count and group checks; the singular
           replaced-member check below only ever sees the LAST replaced member. */
        int bt_loc_discard = bt_loc &&
            (!strcmp(bt_loc, "discard") || !strcmp(bt_loc, "waitroom"));
        if (!bt_loc_discard && has_bt_min && bt_min >= 2) {
            int bt_repl[4];
            int bt_nr = rb_baton_touch_arrival_replaced(g, g->activating_card,
                                                        bt_repl, 4);
            if (bt_nr >= 0) {
                int bt_count_ok = bt_nr >= bt_min;
                int bt_group_ok = 1;
                if (bt_groups) {
                    for (int i = 0; i < bt_nr; i++)
                        if (!cond_group_names_match(bt_repl[i], bt_groups)) {
                            bt_group_ok = 0;
                            break;
                        }
                }
                if (rb_debug_enabled("RB_MOVE_DEBUG"))
                    fprintf(stderr,
                            "[BATON_ARRIVAL] activating=%d replaced_n=%d min=%d count_ok=%d group_ok=%d\n",
                            g->activating_card, bt_nr, bt_min, bt_count_ok,
                            bt_group_ok);
                if (!bt_count_ok || !bt_group_ok) return 0;
            }
        }
        /* movement.rs:908-925 — a baton touch always moves the replaced member
           to the owner's waitroom; missing/unowned replaced id fails closed. */
        int bt_replaced_id = g->baton_touch_replaced_member_id;
        if (bt_replaced_id < 0) return 0;
        {
            const RbPlayer *bt_pl = &g->p[target_player_idx(actor, c)];
            int bt_owned = 0;
            for (int i = 0; i < bt_pl->discard.n; i++)
                if (bt_pl->discard.cards[i] == bt_replaced_id) { bt_owned = 1; break; }
            if (!bt_owned) return 0;
        }
        /* movement.rs:1001-1012 -- discard/waitroom means SELF was replaced, so
           group/cost describe the ARRIVING member; otherwise they describe the
           REPLACED one. */
        int check_id = baton_touch_check_card(g, bt_loc);
        if (bt_groups) {
            if (check_id < 0) return 0;               /* state.rs:722 -- no such card → fail */
            if (!cond_group_names_match(check_id, bt_groups)) {
                if (rb_debug_enabled("RB_MOVE_DEBUG")) {
                    const char *bt_want =
                        (bt_groups->tag == RB_TAG_STR && bt_groups->s) ? bt_groups->s
                        : (bt_groups->tag == RB_TAG_ARRAY && bt_groups->arr_n > 0 &&
                           bt_groups->arr[0].tag == RB_TAG_STR && bt_groups->arr[0].s)
                            ? bt_groups->arr[0].s : "(group_names)";
                    fprintf(stderr, "[BT_ARM] group gate FAILED for %d; want '%s' (card unit '%s' group '%s')\n",
                            check_id, bt_want, rb_card_unit_name(check_id),
                            rb_card_group_name(check_id));
                }
                return 0;  /* state.rs:718 */
            }
        }
        /* movement.rs:1107-1131 -- cost_limit applies to the SAME card, with
           the operator defaulting to ">=" and the EFFECTIVE cost compared
           (Q304/Q319: a 常時 ability may have shifted it). */
        int bt_cost_limit = 0;
        if (rb_cond_int(c, RB_CF_COST_LIMIT, &bt_cost_limit)) {
            if (check_id < 0) return 0;
            const char *cl_op = rb_cond_str(c, RB_CF_COST_LIMIT_OPERATOR);
            if (!cl_op || !*cl_op) cl_op = ">=";
            int eff = rb_effective_stat((uint8_t)cond_card_printed_cost(g, check_id),
                                        (int16_t)rb_mods_get_cost((RbMods *)&g->mods, check_id));
            if (rb_debug_enabled("RB_MOVE_DEBUG"))
                fprintf(stderr, "[BT_ARM] check=%d eff_cost=%d op=%s limit=%d\n",
                        check_id, eff, cl_op, bt_cost_limit);
            if (!compare_counts_op(cl_op, eff, bt_cost_limit)) return 0;
        }
        /* movement.rs:1132-1146 -- card_property, evaluated on the SAME card
           with negation as an XOR: `if negation == has_prop return false`.
           The C had no property gate here at all, so a baton-touch condition
           naming a property passed on any card. */
        const char *bt_prop = rb_cond_str(c, RB_CF_CARD_PROPERTY);
        if (bt_prop && check_id >= 0 && !strcmp(bt_prop, "has_blade_heart")) {
            Card cc;
            int bt_decoded = rb_decode_card_by_index((uint32_t)check_id, &cc);
            int bt_has_bh = bt_decoded ? rb_card_has_blade_heart(&cc) : 0;
            if (bt_decoded) rb_free_card(&cc);
            int bt_neg = 0; rb_cond_bool(c, RB_CF_NEGATION, &bt_neg);
            if (bt_neg == bt_has_bh) return 0;
        }
        /* movement.rs:1031-1074 -- ability_filter + card_type, applied to the
           SAME card as group_names (the replaced member when self is arriving).
           PL!S-bp5-001-R＋ 「能力を持たないメンバーからバトンタッチして登場した
           場合」 is the shape: without this filter the draw fired on ANY baton
           touch, including one that replaced an abled member. */
        {
            const char *bt_af = rb_cond_str(c, RB_CF_ABILITY_FILTER);
            const char *bt_ct = rb_cond_str(c, RB_CF_CARD_TYPE);
            if (bt_af || bt_ct) {
                if (check_id < 0) return 0;          /* movement.rs:1071-1073 */
                int na = rb_card_num_abilities((uint32_t)check_id);
                if (bt_af) {
                    if (!strcmp(bt_af, "no_ability")) {
                        if (na != 0) return 0;       /* movement.rs:1037-1041 */
                    } else if (!strcmp(bt_af, "has_ability")) {
                        if (na == 0) return 0;       /* movement.rs:1042-1045 */
                    } else {
                        return 0;                   /* :1046-1051 fail closed */
                    }
                }
                if (bt_ct) {
                    int ok = 0;
                    if (!strcmp(bt_ct, "member_card") || !strcmp(bt_ct, "member"))
                        ok = rb_card_is_member(check_id);
                    else if (!strcmp(bt_ct, "live_card"))
                        ok = rb_card_is_live(check_id);
                    if (!ok) return 0;               /* movement.rs:1054-1070 */
                }
            }
        }
        /* movement.rs:1075-1088 -- the baton-touch SOURCE character. Field
           first, trigger_event fallback. Rust tests
           `card.name_key.contains(source_name)` on the REPLACED member; the C
           name matcher is the normalized containment of util.rs::card_matches_
           characters (util.c:762-776), so it is the same question. PL!N-pb1-022-
           P＋ 「「三船栞子」からバトンタッチして登場した場合」 is the shape: the
           arm had no source gate, so replacing ANY member fired it. */
        {
            const char *bt_source = rb_cond_str(c, RB_CF_BATON_TOUCH_SOURCE);
            if (!bt_source && bt_te) bt_source = rb_cond_str(bt_te, RB_CF_SOURCE_CHARACTER);
            if (bt_source && *bt_source) {
                if (check_id < 0) return 0;           /* movement.rs:1085-1087 */
                if (!rb_card_matches_characters(check_id, &bt_source, 1)) return 0;
            }
            /* movement.rs:1089-1106 -- 「「X」以外の…からバトンタッチ」: the
               REPLACED member must NOT be X. */
            const CondValue *bt_exc = rb_cond_val(c, RB_CF_EXCLUDE_CHARACTERS);
            if (bt_exc && bt_exc->tag == RB_TAG_ARRAY) {
                for (uint32_t k = 0; k < bt_exc->arr_n; k++) {
                    const char *ex = bt_exc->arr[k].tag == RB_TAG_STR ? bt_exc->arr[k].s : NULL;
                    if (ex && rb_card_matches_characters(check_id, &ex, 1)) return 0;
                }
            }
        }
        /* movement.rs:1176-1199 (has_cost_comparison): compare the REPLACED
           member's cost against the ACTIVATING card's PRINTED cost. `relative_to`
           is not consulted -- Rust always uses the activating card. The old arm
           ignored this entirely, so an EQUAL-cost baton touch fired Q229
           (measured I3: got 6 expected 3). */
        const Condition *bt_cc = bt_te ? rb_cond_obj(bt_te, RB_CF_COST_COMPARISON) : NULL;
        const char *bt_ctype = rb_cond_str(c, RB_CF_COMPARISON_TYPE);
        if ((bt_ctype && rb_cond_cmp_type(bt_ctype) == RB_CCT_COST) || bt_cc) {
            int replaced_cost = g->baton_touch_replaced_member_cost;
            int act = g->activating_card;
            if (replaced_cost >= 0 && act >= 0) {
                int current_cost = cond_card_printed_cost(g, act);
                const char *bt_op = rb_cond_str(c, RB_CF_OPERATOR);
                if (!bt_op && bt_cc) bt_op = rb_cond_str(bt_cc, RB_CF_OPERATOR);
                if (!compare_counts_op(bt_op, replaced_cost, current_cost)) return 0;
            }
        }
        /* movement.rs:1171 -- the baton_touch arm ends with `true`. The C had no
           return here, so the verdict fell through to the generic
           `has_any = n_recently_moved > 0` tail: at ENQUEUE time the batch was
           non-empty (verdict 1) but at EXECUTION time recently_moved is already
           cleared (verdict 0), and rb_execute_effect_ex's top-level condition
           gate then silently skipped the whole sequential (trigger_paths
           Miyamiya: energy +2 and the draw never ran). Every gate above has
           already returned 0 on failure, so reaching here means the arm
           matched. */
        return 1;
    }

    /* movement=="moves" — condition/state.rs:917-1103. The C had NO arm for this
       value at all, so all 8 corpus `movement:"moves"` nodes fell through to
       `return has_any ? 1 : 0` below.
       MEASURED here over cards/abilities.json (own count, not inherited):
       8 nodes; energy_placed 5, self_effect_only 3, watches_area_move 2,
       destination 1, cost_limit 0. CRUCIALLY every one of those flags lives in
       the NESTED `trigger_event` object, not at the condition's top level — so a
       top-level-only read silently drops all of them and the arm degenerates to
       this_card_moved. That nested object is exactly Rust's `te`
       (state.rs:856, :920/:922/:984/:1084) and the C already carries it as a
       nested Condition (vm.c:1644 cond_add_cond "trigger_event"; fetched with
       get_cond, condition.c:127). */
    if (mv && !strcmp(mv, "moves")) {
        const Condition *te = rb_cond_obj(c, RB_CF_TRIGGER_EVENT);
        /* Rust `player` is the resolved condition player (state.rs:861-862
           resolve_condition_player(target)), NOT the raw actor. */
        const int pl = target_player_idx(actor, c);

        /* movement.rs:1174-1233 evaluate_revealed_card_moved -- PL!HS-bp8-018-L
           Holiday∞Holiday is the ONE corpus condition with location
           "revealed_cards": the subject is a card revealed by THIS player's
           yell, not the live card carrying the ability, so the generic
           this_card_moved path below can never match it. Rust takes this
           dedicated branch FIRST, before reading self_effect_only. */
        {
            const char *rloc = rb_cond_str(c, RB_CF_LOCATION);
            if (!rloc && te) rloc = rb_cond_str(te, RB_CF_LOCATION);
            if (rb_cond_zone_kind(rloc) == RB_CZ_REVEALED_CARDS) {
                int hist[RB_MAX_REVEALED_CARDS * 4];
                int n_hist = rb_revealed_history_for_seat(
                    g, pl, hist, (int)(sizeof(hist) / sizeof(hist[0])));
                if (n_hist == 0) return 0;                 /* :1189-1192 */
                int verdict = 0;
                for (int src = 0; src < 2 && !verdict; src++) {
                    const RbBatchMovement *arr =
                        src == 0 ? g->batch_movements : g->turn_area_movements;
                    int n = src == 0 ? g->n_batch_movements : g->n_turn_area_movements;
                    for (int i = 0; i < n && !verdict; i++) {
                        const RbBatchMovement *m = &arr[i];
                        if (!m->effect_only) continue;             /* :1204 */
                        if (m->source_zone == m->dest_zone) continue; /* :1205 */
                        int is_revealed = 0;
                        for (int k = 0; k < n_hist; k++)
                            if (hist[k] == m->moved_card_id) { is_revealed = 1; break; }
                        if (!is_revealed) continue;                /* :1206 */
                        if (m->cause_player_id != pl) continue;    /* :1207 */
                        /* in_current_batch (:1193-1202). */
                        int in_batch = 0;
                        for (int k = 0; k < g->n_recently_moved && !in_batch; k++)
                            if (g->recently_moved[k] == m->moved_card_id) in_batch = 1;
                        int ec = 0;
                        const int16_t *ev = rb_entry_trigger_moved_cards(g, &ec);
                        for (int k = 0; k < ec && !in_batch; k++)
                            if (ev[k] == m->moved_card_id) in_batch = 1;
                        if (!in_batch) continue;                   /* :1208 */
                        verdict = 1;
                    }
                }
                if (rb_debug_enabled("RB_MOVE_DEBUG"))
                    fprintf(stderr, "[REVEALED_MOVE] pl=%d revealed=%d verdict=%d "
                            "n_batch=%d n_turn=%d\n", pl, n_hist, verdict,
                            g->n_batch_movements, g->n_turn_area_movements);
                return verdict;                                   /* :1222 */
            }
        }

        /* state.rs:918-923 — condition first, trigger_effect as the fallback.
           -1 is Rust's None; 0/1 are a present true/false. */
        int self_effect_only = -1, energy_placed = -1, watches_area_move = 0;
        int t = 0;
        if (rb_cond_bool(c, RB_CF_SELF_EFFECT_ONLY, &t))                             self_effect_only = t;
        else if (te && rb_cond_bool(te, RB_CF_SELF_EFFECT_ONLY, &t))                  self_effect_only = t;
        if (rb_cond_bool(c, RB_CF_ENERGY_PLACED, &t))                                 energy_placed = t;
        else if (te && rb_cond_bool(te, RB_CF_ENERGY_PLACED, &t))                     energy_placed = t;
        if (rb_cond_bool(c, RB_CF_WATCHES_AREA_MOVE, &t))                             watches_area_move = t;
        else if (te && rb_cond_bool(te, RB_CF_WATCHES_AREA_MOVE, &t))                 watches_area_move = t;

        /* state.rs:979-982 — destination, condition first then te, "" if neither. */
        const char *want_dest = rb_cond_str(c, RB_CF_DESTINATION);
        if (!want_dest && te) want_dest = rb_cond_str(te, RB_CF_DESTINATION);
        if (!want_dest) want_dest = "";
        const RbZoneId want_zone = rb_zone_id_from_str(want_dest);

        /* state.rs:935-961 `this_card_moved`:
             in_pce || (in_tam && in_current_batch) || in_trigger_batch        */
        int this_card_moved = 0;
        /* act_cid, not the raw field: an inline enqueue-time scan has NO queue
           entry, so g->activating_card is a leftover (measured 0) -- the same
           convention the position_change arm above uses. */
        if (act_cid >= 0) {
            const int cid = act_cid;
            for (int i = 0; i < g->n_position_change_events; i++)   /* :936-940 in_pce */
                if (g->position_change_events[i].card_id == cid) { this_card_moved = 1; break; }
            if (!this_card_moved) {
                int in_tam = 0;
                for (int i = 0; i < g->n_turn_area_movements; i++)  /* :941-945 */
                    if (g->turn_area_movements[i].moved_card_id == cid) { in_tam = 1; break; }
                if (in_tam) {
                    /* in_current_batch (:946-951). Rust's `self.moved_cards` is the
                       evaluator's borrowed effect slice (ability/condition.rs:59)
                       and the C has no counterpart field. The already-landed
                       `position_change` arm above (condition.c:1446-1457) collapses
                       the same three Rust disjuncts onto the C's own
                       entry-trigger / recently_moved pair, so this arm follows that
                       established convention rather than inventing a second one. */
                    int ec = 0;
                    const int16_t *ev = rb_entry_trigger_moved_cards(g, &ec);
                    for (int q = 0; q < ec; q++)
                        if (ev[q] == cid) { this_card_moved = 1; break; }
                    for (int q = 0; q < g->n_recently_moved && !this_card_moved; q++)
                        if (g->recently_moved[q] == cid) this_card_moved = 1;
                }
            }
            /* in_trigger_batch (:956-959). Deferred cross-seat resolutions run AFTER
               the movement batch is cleared, so the enqueue-time snapshot of the
               triggering batch is the durable record that THIS card's move caused
               this very trigger. */
            if (!this_card_moved) {
                int ec = 0;
                const int16_t *ev = rb_entry_trigger_moved_cards(g, &ec);
                for (int q = 0; q < ec; q++)
                    if (ev[q] == cid) { this_card_moved = 1; break; }
            }
        }

        /* state.rs:962-976 `area_ok`. A DIFFERENT card moving does not satisfy
           「このメンバーがエリアを移動する」 — Rust's explicit `false` arm, so the
           self_effect_only shortcut is gated on this_card_moved, NOT on its own. */
        int area_ok = 0;
        if (rb_debug_enabled("RB_MOVE_DEBUG"))
            fprintf(stderr, "[AREA_CHECK] act=%d this_moved=%d n_pce=%d n_tam=%d self_only=%d\n",
                    act_cid, this_card_moved, g->n_position_change_events,
                    g->n_turn_area_movements, self_effect_only);
        if (this_card_moved) {
            if (self_effect_only < 0) {
                area_ok = 1;                       /* is_none_or -> vacuously true */
            } else {
                /* :969-975. Rust's `area_by` is last_area_move_by_player, which is
                   the LAST turn_area_movements entry's cause_player_id
                   (core/game_state/mod.rs:1005-1008); the C stores cause_player_id
                   as a player index, so the identity test is an index equality
                   against the resolved condition player. */
                int area_by = -1, area_id = rb_entry_snapshot_last_area_move_card_id(g);
                if (g->n_turn_area_movements > 0) {
                    const RbBatchMovement *last = &g->turn_area_movements[g->n_turn_area_movements - 1];
                    if (area_id < 0) area_id = last->moved_card_id;
                    area_by = last->cause_player_id;
                }
                area_ok = (area_id >= 0) && (area_by == pl);
            }
        }

        /* state.rs:977 `let energy_ok = energy_placed.is_none_or(|_| { ... })`.
           is_none_or is vacuously TRUE when the flag is absent, which is why
           energy_ok starts at 1 and is only recomputed when the flag is present. */
        int energy_ok = 1;
        if (energy_placed >= 0) {
            energy_ok = 0;
            int energy_player = -1, seen_placement = 0;
            /* :1002-1009 live_has / energy_val. Rust ORs a per-entry
               snapshot_movements scan with this live scan; RbQueueEntry
               (rabuka.h:1001-1041) carries trigger_moved_cards but NO movement
               snapshot, so only the live half is representable here and energy_val
               is evaluated over the live batch alone. */
            for (int i = g->n_batch_movements - 1; i >= 0; i--) {
                const RbBatchMovement *m = &g->batch_movements[i];
                if (!moves_watched_placement(m, want_dest, want_zone)) continue;
                energy_ok = 1;
                if (!seen_placement) {             /* :1047-1057: MOST RECENT wins,
                                                    so a mixed batch whose latest
                                                    placement is opponent-caused
                                                    must not satisfy the flag. */
                    energy_player = m->cause_player_id;
                    seen_placement = 1;
                }
            }
            /* :1060 `energy_val && dest_ok && player_ok` */
            if (energy_ok) {
                int dest_ok = 0;
                for (int i = 0; i < g->n_batch_movements && !dest_ok; i++)
                    if (moves_dest_ok(&g->batch_movements[i], want_dest, want_zone)) dest_ok = 1;
                energy_ok = dest_ok;
            }
            /* :1058-1059 player_ok — note the `unwrap_or(false)`, so an ABSENT
               self_effect_only is already true here; only a present TRUE one
               constrains the placer. */
            /* Rust `!self_effect_only.unwrap_or(false)`: an ABSENT flag is
               false. The C spells absent as -1, which is TRUTHY in C, so the
               old `if (self_effect_only)` applied the placer filter to every
               watcher that never asked for it. */
            if (energy_ok && self_effect_only > 0) energy_ok = (energy_player == pl);
            /* Permanent diagnostic, same shape as Rust's [ENERGY_PLACED_VERDICT]
               (ability/condition/movement.rs:1483-1493). */
            if (rb_debug_enabled("RB_MOVE_DEBUG"))
                fprintf(stderr, "[ENERGY_PLACED_VERDICT] dest='%s' n_batch=%d "
                        "energy_player=%d pl=%d self_only=%d verdict=%d\n",
                        want_dest, g->n_batch_movements, energy_player, pl,
                        self_effect_only, energy_ok);
        }

        /* state.rs:1085-1089 the disambiguation, then the four-way verdict.
           watches_area_move separates pure-energy texts (Ren bp7-005 ab#1, no move
           language) from 〜か compounds (Sumire bp5-004 ab#0, either disjunct).

           ON THE PEER PATCH'S TAUTOLOGY: it wrote
               (energy_placed.is_none() && (self_effect_only.is_some() || 1))
           where Rust (state.rs:1086-1088) writes
               energy_placed.is_none() && (self_effect_only.is_some()
                                           || condition.get_movement().unwrap_or("") == "moves")
           The `|| 1` IS a tautology, but Rust's own disjunct it replaced is ALSO
           constant-true: the arm is only ever entered through
           `match condition.get_movement() { "moves" => ... }` (state.rs:864-917),
           so `get_movement() == "moves"` cannot be false here. The peer line was
           therefore VALUE-CORRECT and merely redundant — not a bug. It is written
           here in the reduced, non-tautological form `energy_placed.is_none()`,
           with the reason recorded so the dropped disjunct is not re-added. */
        int has_area_check  = watches_area_move || (energy_placed < 0);
        int has_energy_check = (energy_placed >= 0);
        if (rb_debug_enabled("RB_MOVE_DEBUG"))
            fprintf(stderr, "[MOVES_INPUT] mv=%s act=%d energy_placed=%d self_only=%d "
                    "watches_area=%d area_ok=%d n_batch=%d n_recent=%d\n",
                    mv, act_cid, energy_placed, self_effect_only, watches_area_move,
                    area_ok, g->n_batch_movements, g->n_recently_moved);
        if (!has_area_check && !has_energy_check)      return 1;   /* :1094-1095 */
        if (has_area_check && has_energy_check)        return (area_ok || energy_ok); /* :1096 */
        if (has_area_check)                            return area_ok;             /* :1098 */
        return energy_ok;                                                    /* :1100 */
    }

    int has_any = g->n_recently_moved > 0;
    /* If condition specifies a card filter (e.g. group), check if any recently
       moved matches. The group goes through rb_card_matches_group_str, the
       canonical unit-first / series-derived matcher: the raw `group` record
       index this used to read is "" for all 2,639 cards, so the test rejected
       every card unconditionally. */
    if (has_any) {
        const char *group = NULL;
        const CondValue *gn = cond_group_names(c);
        if (gn) group = gn->arr[0].s;
        const char *ctype = rb_cond_str(c, RB_CF_CARD_TYPE);
        if (group || ctype) {
            has_any = 0;
            for(int i=0;i<g->n_recently_moved;i++){
                int cid=g->recently_moved[i];
                if(ctype && !card_matches_card_type_filter(cid, ctype)) continue;
                if(group && !rb_card_matches_group_str(cid, group)) continue;
                has_any=1; break;
            }
        }
    }
    if (mv && (!strcmp(mv,"has_moved") || !strcmp(mv,"hasMoved") || !strcmp(mv,"has_moved_stage"))) {
        return has_any ? 1 : 0;
    }
    /* movement.rs:1315-1318 — standalone "not_moved"/"notmoved" is the
       PER-CARD "this activating card has not moved this turn" test, NOT the
       global recently_moved ring. PL!N-pb1-004-R ab#0 (常時: 「このターンに
       このメンバーが移動していないかぎり、ブレード2を得る」) was denied its
       2 blades on deployment because ANY card moving (even the opponent's)
       flipped has_any and made this arm false. The C twin of
       has_card_moved_this_turn is card_moved_this_turn(g, act_cid), with
       Rust's None => true when there is no activating card. */
    if (mv && (!strcmp(mv,"not_moved") || !strcmp(mv,"notMoved") || !strcmp(mv,"notmoved")))
        return (act_cid < 0) ? 1 : !card_moved_this_turn(g, act_cid);
    return has_any ? 1 : 0;
}

