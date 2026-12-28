#include "rabuka_internal.h"
#include "../condition_internal.h"
#include <string.h>
#include <stdlib.h>
#include <stdio.h>

/* R7b: engine/src/ability/condition/comparison.rs family — moved verbatim
 * out of condition.c. */
/* paid_cost_this_turn (comparison.rs:60-70). 1 node: card 449 ab#0, 南ことり.
   The clause is about the PAYER, so membership is tested on the ACTIVATING card
   and not on anything scanned off the board. */
/* Rule 9.6.2.3: a played card's or ability's cost is determined and paid
   (9.6.2.3.1 for a member); this flag records that payment per card. */
int eval_paid_cost_this_turn(const struct GameState *g, int host_cid) {
    int payer = g->activating_card;
    if (payer < 0) {
        int cur = rb_queue_current_entry(g);
        if (cur >= 0) payer = g->queue.entries[cur].card_id;
    }
    int paid = 0;
    for (int i = 0; i < g->n_cards_paid_cost_this_turn && i < RB_MAX_ZONE; i++) {
        if (g->cards_paid_cost_this_turn[i] == payer) { paid = 1; break; }
    }
    return paid ? 1 : 0;
}
/* energy_relative (comparison.rs:170-187). 2 nodes: card 1853 ab#0. Counts how
   far AHEAD the opponent is, floored at zero, then compares with count/op. */
/* Rule 4.7.4: "energy" means the cards in the energy zone, so each side of
   this comparison is that zone's length. */
int eval_relative_energy(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int me = resolve_target_player(actor, c);
    int opp = me ^ 1;
    int mine = g->p[me].energy.n;
    int theirs = g->p[opp].energy.n;
    int ahead = theirs - mine;
    if (ahead < 0) ahead = 0;
    if (ahead > 255) ahead = 255;
    int n = 0; rb_cond_int(c, RB_CF_COUNT, &n);
    const char *op = rb_cond_str(c, RB_CF_OPERATOR);
    return compare_counts_op(op ? op : ">=", ahead, n);
}
/* cost + location "activating_card" (comparison.rs:189-206 via :74-80). 3 nodes:
   cards 705-707. Rust reads `game_state.activating_card`, NOT the activating
   CARD ID, and compares the EFFECTIVE cost. */
int eval_activating_cost(const struct GameState *g, const Condition *c, int act) {
    Card cc;
    int printed = 0;
    if (rb_decode_card_by_index((uint32_t)act, &cc)) { printed = cc.cost; rb_free_card(&cc); }
    int eff = rb_effective_stat((uint8_t)printed, (int16_t)rb_mods_get_cost((RbMods *)&g->mods, act));
    int thr = 0; rb_cond_int(c, RB_CF_COUNT, &thr);
    const char *op = rb_cond_str(c, RB_CF_OPERATOR);
    return compare_counts_op(op ? op : ">=", eff, thr);
}
/* original_value + comparison_type "score" (comparison.rs:208-226 via :81-85).
   2 nodes: cards 2469-2470. "my live card whose CURRENT score exceeds its
   PRINTED one" - a `.any()`, over the LIVE zone only (SuccessLiveZone and every
   other zone answer false, `_ => Vec::new()`). */
int eval_original_score(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int pl = resolve_target_player(actor, c);
    RbCondZoneKind zk = rb_cond_zone_kind(rb_cond_str(c, RB_CF_LOCATION));
    const RbPlayer *P = &g->p[pl];
    int only_success = (zk == RB_CZ_SUCCESS_LIVE_CARD_ZONE || zk == RB_CZ_SUCCESS);
    int only_live    = (zk == RB_CZ_LIVE_CARD_ZONE || zk == RB_CZ_LIVE);
    const char *op = rb_cond_str(c, RB_CF_OPERATOR);
    for (int zone = 0; zone < 2; zone++) {
        /* comparison.rs:208-226 builds the zone list FROM the location: a
           LiveCardZone condition scans the live zone ONLY and a SuccessLiveZone
           one scans the success zone only. The guards were inverted (they
           skipped the zone the location named and scanned the other), so a
           live-zone score comparison always read an empty success zone and
           answered false. */
        if (zone == 0 && only_success) continue;
        if (zone == 1 && only_live) continue;
        const RbBag *b = (zone == 0) ? &P->live : &P->success;
        for (int i = 0; i < b->n; i++) {
            Card cc; int original = 0;
            if (!rb_decode_card_by_index((uint32_t)b->cards[i], &cc)) continue;
            original = cc.score;
            rb_free_card(&cc);
            int cur = rb_effective_stat((uint8_t)original,
                                        (int16_t)rb_mods_get_score((RbMods *)&g->mods, b->cards[i]));
            if (rb_debug_enabled("RB_MOVE_DEBUG"))
                fprintf(stderr, "[ORIG_SCORE] cid=%d printed=%d cur=%d op='%s' pass=%d zone=%d\n",
                        b->cards[i], original, cur, op ? op : "(null)",
                        compare_counts_op(op, cur, original), zone);
            if (compare_counts_op(op, cur, original)) return 1;
        }
    }
    return 0;
}
/* evaluate_front_comparison (comparison.rs:406-433, reached from :86-89).
   2 nodes: cards 844-845 ab#1. The subject is the activating card's own FRONT
   AREA on the OPPONENT's stage, and the comparison is opponent-front-cost vs
   self-cost. The C hardcoded stage[1] and the printed cost, which is a
   different slot and a different quantity. */
int eval_front_comparison(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    (void)actor;
    int act = g->activating_card;
    if (act < 0) return 0;
    /* comparison.rs:412 `gs.resolve_target_player("self")` - the MASTER side is
       always the acting player, NOT the condition's `target`, which is
       "opponent" in both corpus clauses (cards 844-845). */
    const RbPlayer *me = &g->p[actor];
    int idx = -1;
    for (int i = 0; i < RB_STAGE_SIZE; i++) if (me->stage[i] == act) { idx = i; break; }
    if (idx < 0) return 0;
    /* util::pos_to_area(idx).front_area().to_index(): Rule 4.5.7
       (core/zones.rs:224-232) -- left faces the opponent's RIGHT, center faces
       center, right faces the opponent's LEFT. STAGE_SIZE is 3, so the front
       area is the MIRRORED slot (2 - idx). The old line mapped left->left and
       right->right, i.e. it read the opponent's SAME slot. */
    int front = (RB_STAGE_SIZE - 1) - idx;
    int front_id = g->p[actor ^ 1].stage[front];
    if (front_id == RB_EMPTY_SLOT) return 0;
    Card cc;
    int master_cost = 0, front_cost = 0;
    char act_no[64] = "-", front_no[64] = "-";
    if (rb_decode_card_by_index((uint32_t)act, &cc)) {
        master_cost = cc.cost;
        snprintf(act_no, sizeof act_no, "%s", rb_card_string(cc.card_no_idx));
        rb_free_card(&cc);
    }
    if (rb_decode_card_by_index((uint32_t)front_id, &cc)) {
        front_cost = cc.cost;
        snprintf(front_no, sizeof front_no, "%s", rb_card_string(cc.card_no_idx));
        rb_free_card(&cc);
    }
    master_cost = rb_effective_stat((uint8_t)master_cost, (int16_t)rb_mods_get_cost((RbMods *)&g->mods, act));
    front_cost  = rb_effective_stat((uint8_t)front_cost,  (int16_t)rb_mods_get_cost((RbMods *)&g->mods, front_id));
    if (rb_debug_enabled("RB_COND_DEBUG"))
        fprintf(stderr, "[FRONT_CMP] act=%d(%s) idx=%d front=%d front_id=%d(%s) master_cost=%d front_cost=%d op=%s\n",
                act, act_no, idx, front, front_id, front_no, master_cost, front_cost,
                rb_cond_str(c, RB_CF_OPERATOR) ? rb_cond_str(c, RB_CF_OPERATOR) : "(null)");
    return compare_counts_op(rb_cond_str(c, RB_CF_OPERATOR), front_cost, master_cost);
}
/* evaluate_position_cost (comparison.rs:228-256), the arm the C had only half of.
   PRINTED cost of the card in the named slot (not the effective one - the C
   added the modifier), against `count` when comparison_target is not opponent.
   0 corpus nodes reach this shape today (the two 「正面」 clauses go through
   position "front"), so it is ported for shape-completeness and measured
   inert rather than claimed as a corpus fix. */
int eval_position_cost_count(const RbCondCtx *ctx,
                                   const Condition *c, const char *position) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int pl = resolve_target_player(actor, c);
    int cid = rb_card_at_position(g, pl, position);
    if (cid < 0) return 0;
    if (!cond_matches_groups_and_type(g, c, cid)) return 0;
    int card_cost = cond_card_printed_cost(g, cid);
    int thr = 0; rb_cond_int(c, RB_CF_COUNT, &thr);
    const char *op = rb_cond_str(c, RB_CF_OPERATOR);
    return compare_counts_op(op ? op : ">=", card_cost, thr);
}
/* total_effective_cost (card.rs:1101) + sum_condition_costs (comparison.rs:390-404). */
int cond_card_printed_cost(const struct GameState *g, int cid) {
    Card cc; int printed = 0;
    if (cid >= 0 && rb_decode_card_by_index((uint32_t)cid, &cc)) { printed = cc.cost; rb_free_card(&cc); }
    return printed;
}
int cond_total_effective_cost(const struct GameState *g, const int *ids, int n) {
    int total = 0;
    for (int i = 0; i < n; i++) {
        if (ids[i] == RB_EMPTY_SLOT) continue;
        int v = rb_effective_stat((uint8_t)cond_card_printed_cost(g, ids[i]),
                                  (int16_t)rb_mods_get_cost((RbMods *)&g->mods, ids[i]));
        total += v > 0 ? v : 0;
    }
    return total > 255 ? 255 : total;
}
/* matches_condition_groups_and_type (predicates.rs:131-152) */
int cond_matches_groups_and_type(const struct GameState *g, const Condition *c, int cid) {
    const CondValue *gn = cond_group_names(c);
    if (gn && gn->arr_n > 0) {
        int hit = 0;
        for (uint32_t i = 0; i < gn->arr_n && !hit; i++) {
            const char *t = (gn->arr[i].tag == RB_TAG_STR) ? gn->arr[i].s : NULL;
            if (t && rb_card_matches_group_str(cid, t)) hit = 1;
        }
        if (!hit) return 0;
    }
    const char *ct = rb_cond_str(c, RB_CF_CARD_TYPE);
    if (ct && *ct && !card_matches_card_type_filter(cid, ct)) return 0;
    return 1;
}
/* evaluate_cost_total (comparison.rs:341-388). 22 nodes / 13 pairs. The absent
   arm meant every 「コストの合計がN」 fell into the plain numeric path, which
   counts CARDS. `cost_total_operator` is absent from the corpus (0 nodes), so
   the operator always comes from `operator`, and the DEFAULT is "=" - not the
   ">=" compare_counts would have used. */
int eval_cost_total(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int threshold = 0; rb_cond_int(c, RB_CF_COST_TOTAL, &threshold);
    const char *op = rb_cond_str(c, RB_CF_COST_TOTAL_OPERATOR);
    if (!op) op = rb_cond_str(c, RB_CF_OPERATOR);
    if (!op) op = "=";
    const char *src = rb_cond_str(c, RB_CF_SOURCE);
    const char *loc = rb_cond_str(c, RB_CF_LOCATION);
    int sum = 0;
    if ((src && (!strcmp(src, "preceding_moved") || !strcmp(src, "previous_moved_cards"))) || !loc) {
        /* comparison.rs:349-353 — `self.moved_cards`, read through this file's
           own reader for that key (resolve_moved_cards_source, condition.c:3290).
           The C carries that list in TWO fields: `those_cards` is the batch the
           immediately preceding move action left (execute_move_cards assigns it
           in cost.c), while `recently_moved` is the broader movement record that
           the queue drain RESETS at the start of every entry pass
           (ability_queue.c:1567). Reading recently_moved alone lost the cost's
           batch on the re-entry after an optional-cost answer, so
           「コストの合計が8」 saw 0 paid cards (parity_sequential D1). Rust's
           selection.moved_cards survives that round-trip; those_cards is its C
           twin, so prefer it and keep recently_moved as the fallback. */
        int moved[RB_MAX_ZONE];
        int n = rb_cond_moved_batch(ctx, moved, RB_MAX_ZONE);
        int keep[RB_MAX_ZONE]; int nk = 0;
        for (int i = 0; i < n; i++)
            if (cond_matches_groups_and_type(g, c, moved[i])) keep[nk++] = moved[i];
        sum = cond_total_effective_cost(g, keep, nk);
    } else {
        int pl = resolve_target_player(actor, c);
        const RbPlayer *P = &g->p[pl];
        int ids[RB_MAX_ZONE]; int n = 0;
        switch (zone_kind(loc)) {
            case ZK_STAGE:    n = RB_STAGE_SIZE;
                              for (int i = 0; i < n; i++) ids[i] = P->stage[i]; break;
            case ZK_HAND:     n = P->hand.n;
                              for (int i = 0; i < n; i++) ids[i] = P->hand.cards[i]; break;
            case ZK_DISCARD:
            case ZK_WAITROOM: n = P->discard.n;
                              for (int i = 0; i < n; i++) ids[i] = P->discard.cards[i]; break;
            /* comparison.rs:378-386 — every OTHER named location falls to
               `sum_condition_costs(condition, revealed_cards)`, so a
               revealed_cards clause sums the revealed set rather than 0. */
            default:
                n = g->n_revealed;
                for (int i = 0; i < n && i < RB_MAX_ZONE; i++) ids[i] = g->revealed_cards[i];
                break;
        }
        int keep[RB_MAX_ZONE]; int nk = 0;
        for (int i = 0; i < n; i++)
            if (ids[i] != RB_EMPTY_SLOT && cond_matches_groups_and_type(g, c, ids[i])) keep[nk++] = ids[i];
        sum = cond_total_effective_cost(g, keep, nk);
    }
    if (sum > 255) sum = 255;
    return compare_counts_op(op, sum, threshold);
}

/* ── evaluate_highest_cost_on_stage_condition (comparison.rs:458-477) ──
   The C hardcoded `stage[1]` and the PRINTED cost, so 「センターエリアにいる
   メンバーが最も大きいコストを持つ場合」 (cards 2104-2105, 2 nodes) was asked
   about the centre whether or not the condition names the centre, and ignored
   every cost modifier. Rust: the named position, the resolved target's player,
   the EFFECTIVE cost of that one card, and `.all()` over the OTHER members. */
int eval_highest_cost(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    const char *pos = rb_cond_str(c, RB_CF_POSITION);
    if (!pos) return 0;
    int pl = resolve_target_player(actor, c);
    int cid = rb_card_at_position(g, pl, pos);
    if (cid < 0) return 0;
    const char *op = rb_cond_str(c, RB_CF_OPERATOR);
    if (!op) op = ">";
    const RbPlayer *P = &g->p[pl];
    int pos_cost = rb_effective_stat((uint8_t)cond_card_printed_cost(g, cid),
                                     (int16_t)rb_mods_get_cost((RbMods *)&g->mods, cid));
    for (int i = 0; i < RB_STAGE_SIZE; i++) {
        int other = P->stage[i];
        if (other == RB_EMPTY_SLOT || other == cid) continue;
        int oc = rb_effective_stat((uint8_t)cond_card_printed_cost(g, other),
                                   (int16_t)rb_mods_get_cost((RbMods *)&g->mods, other));
        if (!compare_counts_op(op, pos_cost, oc)) return 0;
    }
    return 1;
}

/* Mirror engine/src/ability/condition/card.rs:evaluate_position_condition.
   target defaults to "self"; resolve to a player; check that the player's
   stage slot for the given position is occupied. */
int resolve_target_player(int actor, const Condition *c) {
    const char *t = rb_cond_str(c, RB_CF_TARGET);
    if (rb_target_player_from_str(t) == RB_TARGET_OPPONENT) return 1 - actor;
    return actor; /* "self" or default */
}
int eval_position(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int pl = resolve_target_player(actor, c);
    const RbPlayer *P = &g->p[pl];
    const char *pos = rb_cond_str(c, RB_CF_POSITION);
    if (!pos) return 1;
    switch (rb_cond_pos_kind(pos)) {
        case RB_CPOS_CENTER:     return P->stage[1] != RB_EMPTY_SLOT;
        case RB_CPOS_LEFT_SIDE:  return P->stage[0] != RB_EMPTY_SLOT;
        case RB_CPOS_RIGHT_SIDE: return P->stage[2] != RB_EMPTY_SLOT;
        case RB_CPOS_ANY:
            return P->stage[0] != RB_EMPTY_SLOT || P->stage[1] != RB_EMPTY_SLOT || P->stage[2] != RB_EMPTY_SLOT;
        default: return 1;
    }
}

/* ── both_condition (variant 2 alias) ──
   Mirror engine/src/ability/condition/card.rs:evaluate_both_condition.
    `values` is a list of card scores; the candidate pool is selected BY
    LOCATION (SuccessLiveZone ↁEsuccess only, LiveCardZone ↁElive only, anything
    else ↁEsuccess ⧺ live) and every listed score must be present. Dispatched
    from eval_comparison_inner when no comparison_type=="score" is present
    (variant 2 shared with comparison_condition). */
/* Rule 2.10: a live card's score is the value it contributes when its live
   succeeds; `values` lists score values that must all be present. */
int eval_both_condition(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    const CondValue *vv = rb_cond_val(c, RB_CF_VALUES);
    if (!vv || vv->tag != RB_TAG_ARRAY || vv->arr_n == 0) return 0;
    int pl = target_player_idx(actor, c);
    const RbPlayer *P = &g->p[pl];
    RbCondZoneKind zk = rb_cond_zone_kind(rb_cond_str(c, RB_CF_LOCATION));
    int ids[RB_MAX_ZONE]; int n = 0;
    int only_success = (zk == RB_CZ_SUCCESS_LIVE_ZONE || zk == RB_CZ_SUCCESS_LIVE_CARD_ZONE);
    int only_live    = (zk == RB_CZ_LIVE_CARD_ZONE);
    if (!only_live)    for (int j = 0; j < P->success.n && n < RB_MAX_ZONE; j++) ids[n++] = P->success.cards[j];
    if (!only_success) for (int j = 0; j < P->live.n    && n < RB_MAX_ZONE; j++) ids[n++] = P->live.cards[j];
    for (uint32_t i = 0; i < vv->arr_n; i++) {
        int want = (vv->arr[i].tag == RB_TAG_I64) ? (int)vv->arr[i].i
                 : (vv->arr[i].tag == RB_TAG_STR && vv->arr[i].s) ? atoi(vv->arr[i].s) : 0;
        int found = 0;
        for (int j = 0; j < n && !found; j++) {
            Card cc; if (rb_decode_card_by_index((uint32_t)ids[j], &cc)) {
                if (cc.score == want) found = 1; rb_free_card(&cc);
            }
        }
        if (!found) return 0;
    }
    return 1;
}

/* Rust condition.rs:27-33 — a condition that names neither a location nor a
   card_type defaults its threshold to 0, not 1. */
int comparison_default_count(const Condition *c) {
    return (rb_cond_str(c, RB_CF_LOCATION) || rb_cond_str(c, RB_CF_CARD_TYPE)) ? 1 : 0;
}
/* Rust comparison.rs:276-284 — with comparison_target "self" and a cost/score
   comparison, the threshold is the ACTIVATING card's own printed cost (or
   score), because the clause reads "more than this member". Falls back to the
   plain target count when there is no activating card, or it is not on the
   named player's stage. */
int comparison_self_count(const RbCondCtx *ctx,
                                 const Condition *c, int ctype_kind) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    const char *target = rb_cond_str(c, RB_CF_TARGET);
    if (!target) target = "self";
    int pl = target_player_idx(actor, c);
    if (rb_target_player_from_str(target) == RB_TARGET_OPPONENT) pl = actor ^ 1;
    int act = g->activating_card;
    if (act < 0) return get_count_for_target(ctx, c, target);
    int on_stage = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++) if (g->p[pl].stage[i] == act) { on_stage = 1; break; }
    if (!on_stage) return get_count_for_target(ctx, c, target);
    Card cc;
    if (!rb_decode_card_by_index((uint32_t)act, &cc)) return get_count_for_target(ctx, c, target);
    int base = (ctype_kind == RB_CCT_SCORE) ? cc.score : cc.cost;
    rb_free_card(&cc);
    if (ctype_kind == RB_CCT_COST) {
        int delta = rb_mods_get_cost((RbMods *)&g->mods, act);
        int v = base - delta;
        return v < 0 ? 0 : (v > 255 ? 255 : v);
    }
    return base;
}
/* Truthiness of a condition field, whatever tag the decoder chose for it.
 * vm.c writes a JSON `true` as RB_TAG_BOOL, but `all` is read with
 * `all.unwrap_or(false)` in Rust (condition.rs:463) and a producer that
 * encoded it as an integer or a string would otherwise make get_bool fail and
 * the shape silently route to the wrong evaluator. */
int cond_truthy_field(const Condition *c, const char *key) {
    const CondValue *v = find_val(c, key);
    if (!v) return 0;
    switch (v->tag) {
        case RB_TAG_TRUE:  return 1;
        case RB_TAG_FALSE: return 0;
        case RB_TAG_I64:   return v->i ? 1 : 0;
        case RB_TAG_STR:   return (v->s && (!strcmp(v->s, "true") || !strcmp(v->s, "1"))) ? 1 : 0;
        default:           return 0;
    }
}
/* Rust comparison.rs:232-263. */
int comparison_target_count(const RbCondCtx *ctx, const Condition *c,
                                   int ctype_kind) {
    const struct GameState *g = ctx->g;
    const char *ct = rb_cond_str(c, RB_CF_COMPARISON_TARGET);
    int count = 0;
    if (ct) {
        int ctk = rb_target_player_from_str(ct);
        if (ctk == RB_TARGET_OPPONENT) return get_count_for_target(ctx, c, "opponent");
        if (ctk == RB_TARGET_SELF &&
            (ctype_kind == RB_CCT_COST || ctype_kind == RB_CCT_SCORE))
            return comparison_self_count(ctx, c, ctype_kind);
        if (rb_cond_str(c, RB_CF_RESOURCE_TYPE)) return get_count_for_target(ctx, c, ct);
        return rb_cond_int(c, RB_CF_COUNT, &count) ? count : comparison_default_count(c);
    }
    if (ctype_kind == RB_CCT_COST) {
        int lim = 0;
        if (rb_cond_int(c, RB_CF_COST_LIMIT, &lim)) return lim;
        if (rb_cond_int(c, RB_CF_COUNT, &count)) return count;
        /* comparison.rs:512-518 -- `cost_limit.or(count).or(entry_choice)`:
           the last term is the entry's conditional_choice, i.e. the number the
           player just chose at a select_number prompt. */
        {
            extern const char *rb_rules_get_conditional_choice(GameState *g);
            const char *cc = rb_rules_get_conditional_choice((struct GameState *)g);
            if (cc && *cc) return atoi(cc);
        }
        return 0;
    }
    if (ctype_kind == RB_CCT_SCORE) return rb_cond_int(c, RB_CF_COUNT, &count) ? count : 0;
    if (rb_cond_int(c, RB_CF_COUNT, &count)) return count;
    return comparison_default_count(c);
}
/* Rust util/utility.rs:compare_counts -> compare_with_operator: default ">=",
   u8 operands, unknown operator fails CLOSED (false). */
int cond_ref_compare(int actual, const char *op, int expected) {
    uint8_t a = (uint8_t)(actual < 0 ? 0 : actual > 255 ? 255 : actual);
    uint8_t e = (uint8_t)(expected < 0 ? 0 : expected > 255 ? 255 : expected);
    switch (rb_cond_op_kind(op)) {
        case RB_COP_DEFAULT:
        case RB_COP_GE:
        case RB_COP_ANY:    return a >= e;
        case RB_COP_GT:     return a >  e;
        case RB_COP_LTE:    return a <= e;
        case RB_COP_LT:     return a <  e;
        case RB_COP_EQ:
        case RB_COP_EXACT:  return a == e;
        case RB_COP_NE:     return a != e;
        default:            return 0; /* unknown / condition-only aliases fail closed */
    }
}
int eval_comparison_inner(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int host_cid = ctx->host_cid;
    /* Rust evaluates check_self FIRST and short-circuits on it
       (card.rs:evaluate_comparison_condition line 1). */
    { int cs = eval_check_self(ctx, c); if (cs >= 0) return cs; }
    const char *loc = rb_cond_str(c, RB_CF_LOCATION);
    const char *agg = rb_cond_str(c, RB_CF_AGGREGATE);
    const char *ctype = rb_cond_str(c, RB_CF_COMPARISON_TYPE);
    const char *comparison_target = rb_cond_str(c, RB_CF_COMPARISON_TARGET);
    const char *position = rb_cond_str(c, RB_CF_POSITION);
    const char *ref_card = rb_cond_str(c, RB_CF_REFERENCE_CARD);
    int ctype_kind = rb_cond_cmp_type(ctype);
    RbCondZoneKind loc_kind = rb_cond_zone_kind(loc);
    int ctgt_kind = rb_target_player_from_str(comparison_target); /* NULL -> -1 */
    RbCondPositionKind pos_kind = rb_cond_pos_kind(position);
    /* comparison.rs:219-245 name + reference_card "previous_selected"
       (PL!S-pb2-003 Kanan). Reads RbResolverState.selection.chosen_names via
       Rust's PreviousSelected::last_with_chosen lockstep guard (resolver.rs:267-272),
       falling back to constituent-set intersection of picked vs moved names.
       Early return: negation is folded by the outer post-dispatch guard. */
    if (ctype_kind == RB_CCT_NAME && ref_card && !strcmp(ref_card, "previous_selected")) {
        int sel = (g->n_selected_cards > 0) ? g->selected_cards[g->n_selected_cards - 1] : -1;
        int n_moved = rb_resolver_moved_count(g);
        const int16_t *moved = rb_resolver_moved_cards(g, NULL);
        int mov = (n_moved > 0) ? moved[n_moved - 1]
                : ((g->n_recently_moved > 0) ? g->recently_moved[g->n_recently_moved - 1] : -1);
        if (sel < 0 || mov < 0) return 0;
        const char *chosen = NULL;
        {
            RbResolverState *res = rb_cur_resolver((GameState *)g);
            if (res && res->selection.chosen_names.n > 0 &&
                res->selection.chosen_names.n == g->n_selected_cards) {
                chosen = res->selection.chosen_names.v[res->selection.chosen_names.n - 1];
            }
        }
        char bn[192];
        int nb = rb_card_get_card_names(mov, bn, sizeof bn);
        if (chosen && chosen[0]) {
            const char *pb = bn;
            for (int j = 0; j < nb; j++, pb += strlen(pb) + 1)
                if (!strcmp(pb, chosen)) return 1;
            return 0;
        }
        char an[192];
        int na = rb_card_get_card_names(sel, an, sizeof an);
        if (na <= 0 || nb <= 0) return 0;
        const char *pa = an;
        for (int i = 0; i < na; i++, pa += strlen(pa) + 1) {
            const char *pb = bn;
            for (int j = 0; j < nb; j++, pb += strlen(pb) + 1)
                if (!strcmp(pa, pb)) return 1;
        }
        return 0;
    }
    /* classify_comparison (comparison.rs:51-62): SelectedVsSelfProperty and
       SelectedCostBound precede PaidCostThisTurn and GenericNumeric. */
    if (ref_card && !strcmp(ref_card, "previous_selected") &&
        ctgt_kind == RB_TARGET_SELF &&
        (ctype_kind == RB_CCT_HEARTS || ctype_kind == RB_CCT_COST || ctype_kind == RB_CCT_BLADE)) {
        int sel = (g->n_selected_cards > 0) ? g->selected_cards[g->n_selected_cards - 1] : -1;
        int self_id = g->activating_card;
        if (sel < 0 || self_id < 0) return 0;
        Card scc, mcc;
        if (!rb_decode_card_by_index((uint32_t)sel, &scc)) return 0;
        if (!rb_decode_card_by_index((uint32_t)self_id, &mcc)) { rb_free_card(&scc); return 0; }
        int r = 0;
        const char *op = rb_cond_str(c, RB_CF_OPERATOR);
        if (ctype_kind == RB_CCT_HEARTS) {
            int theirs[RB_MAX_HEARTS], n_th = 0;
            for (int i = 0; i < scc.num_base && i < scc.n_hearts; i++)
                if (scc.heart_count[i] > 0 && n_th < RB_MAX_HEARTS)
                    theirs[n_th++] = (int)scc.heart_color[i];
            if (n_th > 0) {
                for (int j = 0; j < mcc.num_base && j < mcc.n_hearts && !r; j++)
                    if (mcc.heart_count[j] > 0)
                        for (int t = 0; t < n_th; t++)
                            if (theirs[t] == (int)mcc.heart_color[j]) { r = 1; break; }
            }
        } else if (ctype_kind == RB_CCT_COST) {
            r = cond_ref_compare(scc.cost, op, mcc.cost);
        } else {
            r = cond_ref_compare(scc.blade, op, mcc.blade);
        }
        rb_free_card(&scc); rb_free_card(&mcc);
        return r;
    }
    if (ref_card && !strcmp(ref_card, "previous_selected") &&
        ctype_kind == RB_CCT_COST &&
        ctgt_kind != RB_TARGET_SELF) {
        int sel = (g->n_selected_cards > 0) ? g->selected_cards[g->n_selected_cards - 1] : -1;
        if (sel < 0) return 0;
        Card scc;
        if (!rb_decode_card_by_index((uint32_t)sel, &scc)) return 0;
        rb_free_card(&scc);
        int v = rb_effective_stat((uint8_t)cond_card_printed_cost(g, sel),
                                  (int16_t)rb_mods_get_cost((RbMods *)&g->mods, sel));
        if (v < 0) v = 0;
        if (v > 255) v = 255;
        int want = 0; rb_cond_int(c, RB_CF_COUNT, &want);
        return cond_ref_compare(v, rb_cond_str(c, RB_CF_OPERATOR), want);
    }
    /* ── D4: Rust's EARLY RETURNS, in Rust's order (comparison.rs:60-95). Each
       one RETURNS, so none of them folds `negation` itself - the outer
       post-dispatch guard is the single negation for all of them. ── */
    /* :60-70 paid_cost_this_turn. 1 node (card 449). Placed FIRST, ahead of
       every numeric path, exactly as Rust places it: with no comparison_type
       and no bound, the numeric path would answer `cost >= 0`, true for every
       card every turn. */
    if (cond_truthy_field(c, "paid_cost_this_turn")) {
        int need = 1; rb_cond_int(c, RB_CF_COUNT, &need);
        if (need < 1) need = 1;
        return eval_paid_cost_this_turn(g, host_cid) >= need;
    }
    /* :71-73 energy_relative. 2 nodes (card 1853). */
    if (ctype_kind == RB_CCT_ENERGY_RELATIVE)
        return eval_relative_energy(ctx, c);
    /* :74-80 comparison_type "cost" + location "activating_card". 3 nodes
       (cards 705-707). `game_state.activating_card` is the CARD, not the
       activating id, so a missing activating card falls through to the numeric
       path in Rust - which is what the `if` below reproduces. */
    if (ctype_kind == RB_CCT_COST && loc_kind == RB_CZ_ACTIVATING_CARD) {
        if (g->activating_card >= 0)
            return eval_activating_cost(g, c, g->activating_card);
    }
    /* :81-85 original_value + comparison_type "score". 2 nodes (2469-2470). */
    if (cond_truthy_field(c, "original_value") && ctype_kind == RB_CCT_SCORE)
        return eval_original_score(ctx, c);
    /* :86-89 position == "front". 2 nodes (844-845 ab#1). */
    if (pos_kind == RB_CPOS_FRONT)
        return eval_front_comparison(ctx, c);
    /* card_count.rs:1542-1577 -- 「それらがすべて同じユニット名を持つカードの
       場合」 (PL!S-pb2-020-N): the compared quantity is the number of DISTINCT
       unit names among the PRECEDING step's moved cards; a unitless card counts
       as its own name, so any unitless card breaks the all-same verdict. It is
       compared against `count` (1) with `=`. The C had no same_unit_name arm at
       all, so the condition always fell through to a numeric path over an empty
       selection and the heart choice never appeared. `those_cards` is the batch
       the immediately preceding move left; `recently_moved` is the fallback
       (same preference as eval_cost_total above, parity_sequential D1). */
    if (cond_truthy_field(c, "same_unit_name")) {
        const char *msrc = rb_cond_str(c, RB_CF_SOURCE);
        if (msrc && (!strcmp(msrc, "preceding_moved") ||
                     !strcmp(msrc, "previous_moved_cards"))) {
            int moved[RB_MAX_ZONE];
            int n = rb_cond_moved_batch(ctx, moved, RB_MAX_ZONE);
            const char *units[RB_MAX_ZONE];
            int n_units = 0;
            int unitless = 0;
            for (int i = 0; i < n; i++) {
                if (moved[i] == RB_EMPTY_SLOT) continue;
                const char *u = rb_card_unit_name(moved[i]);
                if (!u || !*u) { unitless++; continue; }
                int dup = 0;
                for (int j = 0; j < n_units; j++)
                    if (!strcmp(units[j], u)) { dup = 1; break; }
                if (!dup && n_units < RB_MAX_ZONE) units[n_units++] = u;
            }
            int distinct = n_units + unitless;
            int want = 1;
            rb_cond_int(c, RB_CF_COUNT, &want);
            const char *op = rb_cond_str(c, RB_CF_OPERATOR);
            if (!op) op = "=";
            return eval_operator(distinct, op, want);
        }
    }
    /* :90-94 position + comparison_type "cost" -> evaluate_position_cost. The
       opponent branch below IS that evaluator for comparison_target
       "opponent"; Rust also has a plain-count branch (comparison.rs:246-255)
       whose THRESHOLD is `count` and whose subject is the PRINTED cost, which
       the old body got wrong twice - it summed a modifier into the cost and
       hardcoded max_other as the threshold. */
    if (pos_kind != RB_CPOS_NONE && ctype_kind == RB_CCT_COST && !comparison_target)
        return eval_position_cost_count(ctx, c, position);
    /* condition.rs:456-464 is_all_cost_comparison: comparison_type "cost", no
     * position / count / values, comparison_target absent or "self", and
     * all == true. Rust routes that to evaluate_all_cost_comparison_condition
     * (comparison.rs:409), which compares the SELF stage's costs against the
     * OPPONENT's maximum. The condition carried `location: "ステージ"` (a
     * display string, not a zone name), so with no dispatch arm it fell
     * through to the eval_location tail, resolved zero cards, and answered
     * false unconditionally -- PL!S-bp5-016-N could never trigger. */
    { int all_flag = cond_truthy_field(c, "all");
      if (all_flag && ctype_kind == RB_CCT_COST &&
          !position && !rb_cond_str(c, RB_CF_COUNT) &&
          !(rb_cond_val(c, RB_CF_VALUES) && rb_cond_val(c, RB_CF_VALUES)->tag == RB_TAG_ARRAY &&
            rb_cond_val(c, RB_CF_VALUES)->arr_n > 0) &&
          (!comparison_target || ctgt_kind == RB_TARGET_SELF))
          return eval_all_cost_comparison(ctx, c);
    }
    if (ctype_kind == RB_CCT_COST && pos_kind != RB_CPOS_NONE &&
        ctgt_kind == RB_TARGET_OPPONENT) {
        /* comparison.rs:459-491 evaluate_position_cost, ported exactly:
           the self card must exist; group_names (ANY of the list) and
           card_type filter the SELF card only; both costs are PRINTED
           (base) costs -- no modifiers -- and the opponent's is read
           unconditionally at the same position (0 when absent); the
           operator defaults to ">=". The old body added cost modifiers
           through `rb_mods_get_cost((RbMods *)g, ...)` -- `mods` is not at
           offset 0 of GameState, so that was an out-of-object read -- and it
           filtered the opponent's card too. */
        int self_player = target_player_idx(actor, c);
        int self_id = rb_card_at_position(g, self_player, position);
        if (self_id == RB_EMPTY_SLOT) return 0;
        const CondValue *groups = rb_cond_val(c, RB_CF_GROUP_NAMES);
        if (groups && groups->tag == RB_TAG_ARRAY && groups->arr_n > 0) {
            int any = 0;
            for (uint32_t gi = 0; gi < groups->arr_n; gi++)
                if (groups->arr[gi].tag == RB_TAG_STR &&
                    rb_card_matches_group_str(self_id, groups->arr[gi].s)) { any = 1; break; }
            if (!any) return 0;
        }
        const char *card_type = rb_cond_str(c, RB_CF_CARD_TYPE);
        if (card_type && !card_matches_card_type_filter(self_id, card_type)) return 0;
        Card cc;
        int self_cost = 0;
        if (rb_decode_card_by_index((uint32_t)self_id, &cc)) {
            self_cost = (int)cc.cost;
            rb_free_card(&cc);
        }
        int opponent_cost = 0;
        int opponent_id = rb_card_at_position(g, self_player ^ 1, position);
        if (opponent_id != RB_EMPTY_SLOT &&
            rb_decode_card_by_index((uint32_t)opponent_id, &cc)) {
            opponent_cost = (int)cc.cost;
            rb_free_card(&cc);
        }
        const char *op = rb_cond_str(c, RB_CF_OPERATOR);
        int verdict = eval_operator(self_cost, op ? op : ">=", opponent_cost);
        if (rb_ability_debug_enabled())
            fprintf(stderr, "[POS_COST] actor=%d self_pl=%d self=%d cost=%d opp=%d cost=%d op=%s -> %d\n",
                    actor, self_player, self_id, self_cost, opponent_id, opponent_cost,
                    op ? op : ">=", verdict);
        return verdict;
    }
    /* both_condition: values = required scores that must ALL be present among the
       player's success/live cards. It shares variant 2 with comparison_condition
       but carries NO comparison_type=="score", so route it here. Mirrors
       card.rs:evaluate_both_condition. */
    const CondValue *bvals = rb_cond_val(c, RB_CF_VALUES);
    /* mod.rs:301-304 is_both_condition: values present AND NO operator. The C
       guard omitted the operator test, so a cost-total comparison carrying
       `values` (Chisato PL!SP-bp1-003-P: operator "=", values 10/20/30/40/50,
       comparison_type cost) was routed here instead of the numeric membership
       test and could never match. */
    if (bvals && bvals->tag == RB_TAG_ARRAY && bvals->arr_n > 0 &&
        ctype_kind != RB_CCT_SCORE && !rb_cond_str(c, RB_CF_OPERATOR))
        return eval_both_condition(ctx, c);
    /* hanayo: location=success_live_card_zone, card_type=live_card, count=6, operator=>=, comparison_type=score, aggregate=total
       ↁEsum of card scores in zone, not count. Mirrors engine/src/ability/condition/card.rs evaluate_comparison. */
    /* comparison.rs:302-359 -- the score comparison's LEFT operand is
       get_count_for_condition (my total) and the RIGHT is
       comparison_target_count (the named seat's total). The location branch
       below only covers a NAMED location; with none (「ライブの合計スコアが
       相手より高い場合」, the shape with no dispatch arm of its own) the C
       skipped both and answered from a count of 0. */
    if (!loc && agg && !strcmp(agg, "total") && ctype_kind == RB_CCT_SCORE) {
        const char *tgt = rb_cond_str(c, RB_CF_TARGET);
        int left = get_count_for_target(ctx, c, tgt ? tgt : "self");
        int right = comparison_target_count(ctx, c, ctype_kind);
        const char *op = rb_cond_str(c, RB_CF_OPERATOR);
        if (rb_debug_enabled("RB_MOVE_DEBUG"))
            fprintf(stderr, "[CMP_TOTAL] left=%d op=%s right=%d\n",
                    left, op ? op : ">=", right);
        return eval_operator(left, op ? op : ">=", right);
    }
    if (loc && agg && !strcmp(agg, "total") && ctype_kind == RB_CCT_SCORE) {
        int pl = target_player_idx(actor, c);
        const RbPlayer *P=&g->p[pl];
        const char *ct = rb_cond_str(c, RB_CF_CARD_TYPE);
        /* card_count.rs:1449-1478: a score-total comparison whose target
           resolves to "both" aggregates BOTH seats, because
           resolve_condition_player("both") deliberately collapses to self and
           the opponent's lives would otherwise be silently dropped from the
           sum. Only the literal-threshold shape does this -- when
           comparison_target is set, the right side already supplies the
           opponent's total and the left must stay mine alone
           (PL!S-pb1-022-L 「スコアが相手と等しい場合」). */
        const char *ctgt = rb_cond_str(c, RB_CF_TARGET);
        const char *cscope = rb_cond_str(c, RB_CF_SCOPE);
        /* card.rs:82-89 resolve_target_for_scope: "both" only when the target
           IS "both", or it defaults to self AND the scope is "both". */
        int ctgtk = rb_cond_target_kind(ctgt);
        int both = !rb_cond_str(c, RB_CF_COMPARISON_TARGET) &&
                   (ctgtk == RB_TARGET_BOTH ||
                    (ctgtk == RB_TARGET_SELF &&
                     rb_target_player_from_str(cscope) == RB_TARGET_BOTH));
        int sum=0;
        switch (loc_kind) {
        case RB_CZ_SUCCESS: case RB_CZ_SUCCESS_ZONE:
        case RB_CZ_SUCCESS_LIVE_ZONE: case RB_CZ_SUCCESS_LIVE_CARD_ZONE:
            for(int q=0;q<(both?2:1);q++){
                const RbPlayer *PQ=&g->p[both ? (pl ^ q) : pl];
                for(int i=0;i<PQ->success.n;i++){
                    if(ct && !card_matches_card_type_filter(PQ->success.cards[i], ct)) continue;
                    Card cc; if(!rb_decode_card_by_index((uint32_t)PQ->success.cards[i],&cc)) continue;
                    sum += cc.score;
                    rb_free_card(&cc);
                }
                /* card_count.rs:1284-1302 -- ver.1.09 / PL!-bp8-013-N: while
                   the seat's 常時 reference bonus is active AND its success
                   zone holds at least one card, the referenced total is +2
                   (「自分の成功ライブカード置き場にカードがあるかぎり、その
                   合計の値を＋２する」). It re-prices the REFERENCE only; the
                   live total is untouched. */
                if (PQ->success.n > 0)
                    sum += (PQ == &g->p[0])
                               ? g->mods.p1_success_zone_score_ref_bonus
                               : g->mods.p2_success_zone_score_ref_bonus;
            }
            break;
        case RB_CZ_HAND:
            for(int i=0;i<P->hand.n;i++){
                if(ct && !card_matches_card_type_filter(P->hand.cards[i], ct)) continue;
                Card cc; if(!rb_decode_card_by_index((uint32_t)P->hand.cards[i],&cc)) continue;
                sum += cc.score;
                rb_free_card(&cc);
            }
            break;
        case RB_CZ_LIVE: case RB_CZ_LIVE_CARD_ZONE:
        case RB_CZ_LIVE_ZONE: case RB_CZ_STAGE: {
            /* count_for_player_target's score arm (card.rs:4410-4436 via
               comparison.rs): the live zone's scored cards are SUMMED, not
               counted. Without this a 「ライブカード置き場のスコアの合計が8以上」
               condition counted 3 cards against a threshold of 8 and could
               never pass (measured: PL!-PR-020-PR's Honoka threshold). */
            const RbBag *bag = (loc_kind == RB_CZ_STAGE) ? NULL : &P->live;
            if (bag) {
                for(int i=0;i<bag->n;i++){
                    if(ct && !card_matches_card_type_filter(bag->cards[i], ct)) continue;
                    Card cc; if(!rb_decode_card_by_index((uint32_t)bag->cards[i],&cc)) continue;
                    sum += cc.score;
                    rb_free_card(&cc);
                }
            } else {
                sum = count_in_zone(g,pl,loc);
            }
            break;
        }
        default:
            /* fallback: count */
            sum = count_in_zone(g,pl,loc);
            break;
        }
        int thr=0; rb_cond_int(c, RB_CF_COUNT, &thr);
        const char *op=rb_cond_str(c, RB_CF_OPERATOR);
        /* comparison.rs:355-359: the LEFT operand is this player's total and the
           RIGHT one comes from comparison_target_count(), not the literal
           `count`. PL!S-pb1-022-L 「自分と相手のライブの合計スコアが同じ場合」 is
           exactly this shape: without the arm the right side was the absent
           count (0) and a tied 2-vs-2 live never activated its restriction.
           card_count.rs:1457-1478 says the same for the left side: it must stay
           MINE alone when comparison_target is set. */
        if (comparison_target)
            return eval_operator(sum, op, comparison_target_count(ctx, c, ctype_kind));
        return eval_operator(sum, op, thr);
    }
    const char *resource = rb_cond_str(c, RB_CF_RESOURCE_TYPE);
    if (resource && strncmp(resource, "heart", 5) == 0) {
        int color = atoi(resource[5] == '_' ? resource + 6 : resource + 5);
        const char *heart_pos = rb_cond_str(c, RB_CF_POSITION);
        int pos_idx = stage_index_of_position(heart_pos);
        int start = pos_idx >= 0 ? pos_idx : 0;
        int end = pos_idx >= 0 ? pos_idx + 1 : RB_STAGE_SIZE;
        int actual = 0;
        const RbPlayer *P = &g->p[target_player_idx(actor, c)];
        /* card.rs::heart_count_at_or_all filters the stage by the condition's
           group_names whitelist; without it a non-Liella member with heart02 x3
           satisfied PL!SP-bp4-024-L's 『Liella!』 gate. */
        const CondValue *gv = rb_cond_val(c, RB_CF_GROUP_NAMES);
        for (int i = start; i < end; i++) {
            int cid = P->stage[i];
            if (cid == RB_EMPTY_SLOT) continue;
            if (gv) {
                int ok = 0;
                if (gv->tag == RB_TAG_STR) ok = gv->s && rb_card_matches_group_str(cid, gv->s);
                else if (gv->tag == RB_TAG_ARRAY) {
                    if (gv->arr_n == 0) ok = 1;
                    for (uint32_t k = 0; k < gv->arr_n && !ok; k++)
                        if (gv->arr[k].tag == RB_TAG_STR && gv->arr[k].s &&
                            rb_card_matches_group_str(cid, gv->arr[k].s)) ok = 1;
                } else ok = 1;
                if (!ok) continue;
            }
            Card cc;
            if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
            for (int h = 0; h < cc.n_hearts && h < cc.num_base; h++)
                if ((int)cc.heart_color[h] == color) actual += cc.heart_count[h];
            rb_free_card(&cc);
        }
        int threshold = 0;
        rb_cond_int(c, RB_CF_COUNT, &threshold);
        const char *operator = rb_cond_str(c, RB_CF_OPERATOR);
        return eval_operator(actual, operator ? operator : ">=", threshold);
    }
    /* is_highest_cost_on_stage (condition.rs:447-452): position set, and NO
       count / position_compare / comparison_target. The old gate hardcoded
       `position == "center"` as well, so a clause naming any other slot never
       reached the evaluator at all. */
    if (position && !rb_cond_val(c, RB_CF_COUNT) && !rb_cond_val(c, RB_CF_POSITION_COMPARE) &&
        !rb_cond_val(c, RB_CF_COMPARISON_TARGET)) {
        return eval_highest_cost(ctx, c);
    }
    /* Rust condition.rs:458-470 (route_location_condition): a distinct
       condition that names a `locations` ARRAY is the combined-zone
       evaluator, not the single-zone one. Without this, eval_location only
       ever looked at locations[0]. */
    if (cond_distinct_is_set(c)) {
        const CondValue *locs = rb_cond_val(c, RB_CF_LOCATIONS);
        if (locs && locs->tag == RB_TAG_ARRAY && locs->arr_n > 0)
            return eval_multi_location(ctx, c);
    }
    const CondValue *vv = rb_cond_val(c, RB_CF_VALUES);
    int has_values = (vv && vv->tag == RB_TAG_ARRAY && vv->arr_n > 0);
    /* D4 cost_total (comparison.rs:139-141). Placed where Rust returns: AFTER
       the `values` membership tail, which therefore WINS for the 6 corpus
       nodes that carry both (cards 2031-2034: revealed_cards + values +
       cost_total) - Rust never reaches evaluate_cost_total for those. */
    if (rb_cond_val(c, RB_CF_COST_TOTAL) && !has_values)
        return eval_cost_total(ctx, c);
    /* comparison_target clauses never take the location route: Rust's
       numeric tail compares get_count_for_condition (self side) against
       comparison_target_count (the named seat), while eval_location would
       count the named zone for the condition's own target against the
       literal `count` field -- Tang's 「相手より(エネルギー)多い」 (7v7)
       passed as 7 > 1.

       A `resource_type` clause never takes it either: Rust's
       get_count_for_condition answers resource_type FIRST (card_count.rs:
       1436-1541) and hand_count/energy are plain zone lengths that IGNORE
       `location` and `card_type` -- hand_count is `p.hand.len()`. Routing
       PL!S-bp2-007-R＋'s 「手札が7枚以下の場合」 through eval_location applied
       the clause's `card_type: live_card` to the HAND and counted 0, so the
       <= 7 gate was satisfied at any hand size (measured: 8 hand cards still
       drew). */
    if (loc && !has_values && ctype_kind != RB_CCT_COST && !comparison_target &&
        !rb_cond_val(c, RB_CF_CHARACTERS) && !rb_cond_str(c, RB_CF_RESOURCE_TYPE))
        return eval_location(ctx, c);
    /* `comparison_type: "cost"` deliberately does NOT take the eval_location
       route above. Rust's evaluate_comparison_condition has no
       evaluate_location_condition delegation anywhere in it: a cost clause
       always reaches `get_count_for_condition` (the EFFECTIVE-COST SUM) and then
       compare_counts. Routing it through eval_location made the C COUNT CARDS,
       which is why 「自分のステージにコスト13以上のメンバーがいる」 (cards 77-80,
       count 13 / >=) answered "1 card is not >= 13" and could never pass.
       comparison.rs:47-157 + card.rs:3974-4198. */
    int cnt = get_count_for_condition(ctx, c);
    if (rb_debug_enabled("RB_MOVE_DEBUG") && ctype_kind != RB_CCT_COST)
        fprintf(stderr, "[CMP_NUM] cnt=%d op=%s thr=%d loc=%s ct=%s agg=%s",
                cnt, rb_cond_str(c, RB_CF_OPERATOR) ? rb_cond_str(c, RB_CF_OPERATOR) : ">=",
                comparison_target_count(ctx, c, ctype_kind),
                loc ? loc : "-", ctype ? ctype : "-", agg ? agg : "-");
    if (rb_debug_enabled("RB_MOVE_DEBUG") && ctype_kind == RB_CCT_COST)
        fprintf(stderr, "[CMP_COST] cnt=%d op=%s thr=%d loc=%s ct=%s answer=%s\n",
                cnt, rb_cond_str(c, RB_CF_OPERATOR) ? rb_cond_str(c, RB_CF_OPERATOR) : ">=",
                comparison_target_count(ctx, c, ctype_kind),
                loc ? loc : "-", rb_cond_str(c, RB_CF_CARD_TYPE) ? rb_cond_str(c, RB_CF_CARD_TYPE) : "-",
                rb_rules_get_conditional_choice((GameState *)g)
                    ? rb_rules_get_conditional_choice((GameState *)g) : "-");
    if (vv && vv->tag == RB_TAG_ARRAY) {
        /* Rust comparison.rs:110-136: `values` is a MEMBERSHIP test, not a
           threshold. For comparison_type "score" it asks whether any live or
           success card carries one of the listed scores; otherwise it asks
           whether the computed count is one of the listed values. */
        if (ctype_kind == RB_CCT_SCORE) {
            int pl = target_player_idx(actor, c);
            const RbPlayer *P = &g->p[pl];
            /* comparison.rs:322-333: the pool is the zone the condition NAMES
               (success_live_card_zone or live_card_zone); an unknown location
               yields an empty pool (fail closed). The C scanned success AND
               live, so the live card under test satisfied its own condition
               (saikou: a score-2 card in the success zone still got +1 because
               the score-1 live card itself was in the live zone). */
            const RbBag *bag = NULL;
            if (loc_kind == RB_CZ_SUCCESS_LIVE_CARD_ZONE || loc_kind == RB_CZ_SUCCESS_LIVE_ZONE)
                bag = &P->success;
            else if (loc_kind == RB_CZ_LIVE_CARD_ZONE || loc_kind == RB_CZ_LIVE_ZONE)
                bag = &P->live;
            if (!bag) return 0;
            for (int i = 0; i < bag->n; i++) {
                Card cc;
                if (!rb_decode_card_by_index((uint32_t)bag->cards[i], &cc)) continue;
                int s = cc.score;
                rb_free_card(&cc);
                for (uint32_t k = 0; k < vv->arr_n; k++) {
                    int want = (vv->arr[k].tag == RB_TAG_I64) ? (int)vv->arr[k].i
                             : (vv->arr[k].tag == RB_TAG_STR && vv->arr[k].s) ? atoi(vv->arr[k].s) : -1;
                    if (want == s) return 1;
                }
            }
            return 0;
        }
        for (uint32_t k = 0; k < vv->arr_n; k++) {
            int want = (vv->arr[k].tag == RB_TAG_I64) ? (int)vv->arr[k].i
                     : (vv->arr[k].tag == RB_TAG_STR && vv->arr[k].s) ? atoi(vv->arr[k].s) : -1;
            if (want == cnt) return 1;
        }
        if (rb_debug_enabled("RB_MOVE_DEBUG"))
            fprintf(stderr, "[CMP_VALUES] cnt=%d n=%u ct=%s loc=%s -> no match\n",
                    cnt, (unsigned)vv->arr_n, ctype ? ctype : "-", loc ? loc : "-");
        return 0;
    }
    int res = eval_operator(cnt, rb_cond_str(c, RB_CF_OPERATOR),
                            comparison_target_count(ctx, c, ctype_kind));
    if (cond_truthy_field(c, "original_value") && rb_debug_enabled("RB_MOVE_DEBUG"))
        fprintf(stderr, "[ORIG_CMP] cnt=%d op='%s' thr=%d res=%d ct='%s' loc='%s' grp='%s' host=%d\n",
                cnt, rb_cond_str(c, RB_CF_OPERATOR) ? rb_cond_str(c, RB_CF_OPERATOR) : ">=",
                comparison_target_count(ctx, c, ctype_kind), res,
                ctype ? ctype : "-", loc ? loc : "-",
                rb_cond_str(c, RB_CF_GROUP) ? rb_cond_str(c, RB_CF_GROUP) : "-", host_cid);
    /* comparison.rs:143-152 — the revealed_cards post-check. A card_type'd
       comparison over revealed cards that PASSED with a count of zero is
       forced to false while anything is actually revealed: "the revealed set
       has no card of this type" is not the same as "the threshold was met by
       an empty set". 6 corpus nodes carry card_type + revealed_cards. */
    if (res && rb_cond_str(c, RB_CF_CARD_TYPE) && loc_kind == RB_CZ_REVEALED_CARDS &&
        g->n_revealed > 0 && cnt == 0)
        res = 0;
    /* comparison.rs:153-157 — Rust's OWN second negation, on top of the outer
       post-dispatch guard at condition.rs:643-656. A Comparison condition
       carries no exemption there, so the two cancel: Rust's answer for a
       negated numeric comparison is the UN-negated comparison. The C folded it
       once and therefore answered the opposite for exactly the 3 corpus nodes
       that reach this tail (cards 1212-1214 ab#0, 「自分が余剰ハートを持たない場合」).
       Both halves are reproduced: negated here, negated again on return. */
    if (cond_truthy_field(c, "negation")) res = !res;
    return res;
}
/* ── movement (variant 3) ── */

/* Mirror util.rs's group_names read: the wire field is an ARRAY, and Rust's
   `get_group_names()` therefore yields None for a condition that carries none.
   The C used get_str(), which returns NULL for an array — so the filter was
   silently absent rather than merely empty. */
const CondValue *cond_group_names(const Condition *c) {
    const CondValue *v = rb_cond_val(c, RB_CF_GROUP_NAMES);
    if (!v || v->tag != RB_TAG_ARRAY || v->arr_n == 0) return NULL;
    for (uint32_t i = 0; i < v->arr_n; i++)
        if (v->arr[i].tag == RB_TAG_STR && v->arr[i].s) return v;
    return NULL;
}
