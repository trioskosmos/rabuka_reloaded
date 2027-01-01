#include "rabuka_internal.h"
#include "../condition_internal.h"
#include <string.h>
#include <stdlib.h>
#include <stdio.h>

/* R7b: engine/src/ability/condition/group.rs + appearance.rs family — moved
 * verbatim out of condition.c. */
/* ── stage_members_share_heart_colour (Rust variant 20) ── */
/* condition.rs:790-861 evaluate_stage_members_share_heart_colour -- collect
   the STAGE members matching `target` and `group_names`, require `count` of
   them (「3人以上おり、かつ」 rides on the same set), then intersect their
   PRINTED base-heart colour sets; an empty stage or an empty intersection
   fails. Base hearts, not current: the clause is about the members
   themselves, and modifiers belong to the effects this gate checks. */
int eval_stage_members_share_heart_colour(const RbCondCtx *ctx,
                                                 const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int pl = target_player_idx(actor, c);
    const RbPlayer *P = &g->p[pl];
    const CondValue *gv = rb_cond_val(c, RB_CF_GROUP_NAMES);
    int ids[RB_STAGE_SIZE]; int n = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++) {
        int cid = P->stage[i];
        if (cid == RB_EMPTY_SLOT) continue;
        Card cc;
        if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
        int is_member = cond_card_is_member(&cc);
        rb_free_card(&cc);
        if (!is_member) continue;
        if (gv && gv->tag == RB_TAG_ARRAY && gv->arr_n > 0) {
            int hit = 0;
            for (uint32_t k = 0; k < gv->arr_n && !hit; k++)
                if (gv->arr[k].tag == RB_TAG_STR && gv->arr[k].s &&
                    rb_card_matches_group_str(cid, gv->arr[k].s)) hit = 1;
            if (!hit) continue;
        }
        ids[n++] = cid;
    }
    if (n == 0) return 0;
    int need = 0;
    if (rb_cond_int(c, RB_CF_COUNT, &need) && n < need) return 0;
    unsigned shared = 0xFFu;   /* colours 0..7 */
    for (int i = 0; i < n; i++) {
        Card cc;
        if (!rb_decode_card_by_index((uint32_t)ids[i], &cc)) return 0;
        unsigned mask = 0;
        for (int col = 0; col < 8; col++)
            if (card_base_has_colour(&cc, col)) mask |= 1u << col;
        rb_free_card(&cc);
        shared &= mask;
        if (!shared) return 0;
    }
    return shared != 0;
}

/* ── group (variant 4) ── */
/* card.rs:4333 get_group_card_count. Defined at the bottom of this file with
   the rest of the card.rs count twins; declared here because
   evaluate_group_condition's tail (card.rs:1660) calls it. */
int get_group_card_count(const RbCondCtx *ctx, const Condition *c);
int count_group_cards_in_cards(const int16_t *cards, int n, const char *group_name,
                                      const char *ct, const CondValue *exc);
int eval_group_multi(const RbCondCtx *ctx, const Condition *c);

/* location.rs:1437-1547 evaluate_all_members_condition -- 「〜がすべて『X』」 is
   emitted on whichever variant matches where the text looks, so the marker is
   NOT a property of either variant: PL!-pb2-037-L's three-way
   「すべて『Printemps』か、すべて『lily white』か、すべて『BiBi』」 lands two
   branches on Group and one on Location. Handling it in only one of them made
   the same 「すべて」 mean two different things inside a single `or`.
   Returns -1 when the marker is absent, so the caller falls through to its
   ordinary path; otherwise 0/1.
   Rust reads only the parser-stamped `all_members` field; the old C text
   sniff ("のみの場合") is gone.
   `empty_group_list_fails` preserves the Group caller's historical answer for
   a marker with no group list; the Location caller follows Rust, where an
   empty group list makes matches() true for every card.
   `rust_zones_only` restricts the zone set to Rust's four enumerated zones
   (Stage / LiveCardZone / SuccessLiveZone / RevealedCards); any other zone
   falls through, as Rust's `_ => return None` does. */
int eval_all_members(const RbCondCtx *ctx, const Condition *c,
                            const char *loc, int infer_from_text,
                            int empty_group_list_fails, int rust_zones_only)
{
    (void)infer_from_text; /* Rust reads only the parsed all_members field */
    const GameState *g = ctx->g;
    int actor = ctx->actor;
    int all_members_val = 0;
    int all_members = rb_cond_int(c, RB_CF_ALL_MEMBERS, &all_members_val) ? all_members_val : 0;
    if (!all_members) return -1;
    if (rust_zones_only) {
        int lk = rb_cond_zone_from_str(loc);
        if (!loc || (lk != RB_CORE_ZONE_STAGE && lk != RB_CORE_ZONE_LIVE_CARD_ZONE &&
                     lk != RB_CORE_ZONE_SUCCESS_LIVE_ZONE &&
                     lk != RB_CORE_ZONE_REVEALED_CARDS))
            return -1;
    }
    const CondValue *gv = rb_cond_val(c, RB_CF_GROUP_NAMES);
    if ((!gv || gv->tag != RB_TAG_ARRAY || gv->arr_n == 0) && empty_group_list_fails) {
        /* no group list with all_members: ambiguous -> treat as no-match */
        return 0;
    }
    int pl = target_player_idx(actor, c);
    int ids[RB_MAX_ZONE]; int n = zone_ids(g, pl, loc, ids, RB_MAX_ZONE);
    /* location.rs:1518-1527 -- in the revealed pool `card_type` selects
       which cards the 「すべて」 is about (a revealed live card must not
       count against a group every revealed member satisfies). */
    if (rb_cond_zone_from_str(loc) == RB_CORE_ZONE_REVEALED_CARDS) {
        const char *rct = rb_cond_str(c, RB_CF_CARD_TYPE);
        if (rct && *rct) {
            int w = 0;
            for (int i = 0; i < n; i++)
                if (card_matches_card_type_filter(ids[i], rct)) ids[w++] = ids[i];
            n = w;
        }
    }
    /* location.rs:1474-1481 -- an explicit `count` with no operator is an
       EQUALITY on the number of cards in the zone: 「2人の…のみ」 means
       exactly two. Without it one member and three members both passed. */
    int want_n = 0, has_want = rb_cond_int(c, RB_CF_COUNT, &want_n);
    if (has_want && !rb_cond_str(c, RB_CF_OPERATOR) && n != want_n)
        return 0;
    /* VACUOUS TRUTH over an empty pool when no exact count governs
       (location.rs:1532-1536). */
    for (int i = 0; i < n; i++) {
        int matched = 0;
        if (!gv || gv->tag != RB_TAG_ARRAY || gv->arr_n == 0) {
            matched = 1;   /* location.rs:1453-1455 `groups.is_empty() || …` */
        } else {
            for (uint32_t gi = 0; gi < gv->arr_n; gi++) {
                const char *t = (gv->arr[gi].tag == RB_TAG_STR) ? gv->arr[gi].s : NULL;
                if (t && rb_card_matches_group_str(ids[i], t)) { matched = 1; break; }
            }
        }
        if (!matched) return 0;
    }
    return 1;
}

int eval_group(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    const char *loc = rb_cond_str(c, RB_CF_LOCATION);
    if (!loc) loc = "stage";
    int pl = target_player_idx(actor, c);
    /* all_members branch: "…のみがいめE  Eevery card in the zone must belong
       to ONE of the listed groups (e.g. 『Aqours』か『SaintSnow、E. */
    { int am = eval_all_members(ctx, c, loc, 1, 1, 0);
      if (am >= 0) return am; }
    /* card.rs:1532-1562 — the `all_areas` arm, which sits BETWEEN all_members
       and the aggregate arm and was missing entirely. It is a per-SLOT
       conjunction over the RAW three-slot stage array, so an EMPTY slot fails
       it (`card_id != -1` is part of the conjunction) — 「すべてのエリアに
       μ'sのメンバーがいる」 requires all three areas filled. The group list is
       an OR; `exclude_characters` uses the same normalize-name / card_no test
       as count_group_cards_in_cards. */
    /* Rule 4.5.2: a player has three member areas, so "all areas" is a
       three-slot conjunction. */
    if (cond_truthy_field(c, "all_areas") && zone_kind(loc) == ZK_STAGE) {
        const CondValue *ag = rb_cond_val(c, RB_CF_GROUP_NAMES);
        const char *act = rb_cond_str(c, RB_CF_CARD_TYPE);
        const CondValue *aexc = rb_cond_val(c, RB_CF_EXCLUDE_CHARACTERS);
        for (int i = 0; i < RB_STAGE_SIZE; i++) {
            int cid = g->p[pl].stage[i];
            if (cid == RB_EMPTY_SLOT) return 0;
            if (ag && ag->tag == RB_TAG_ARRAY && ag->arr_n > 0) {
                int hit = 0;
                for (uint32_t gi = 0; gi < ag->arr_n && !hit; gi++) {
                    const char *t = (ag->arr[gi].tag == RB_TAG_STR) ? ag->arr[gi].s : NULL;
                    if (t && rb_card_matches_group_str(cid, t)) hit = 1;
                }
                if (!hit) return 0;
            }
            if (act && *act && !card_matches_card_type_filter(cid, act)) return 0;
            if (aexc && aexc->tag == RB_TAG_ARRAY) {
                Card cc;
                if (rb_decode_card_by_index((uint32_t)cid, &cc)) {
                    int hit = 0;
                    for (uint32_t gi = 0; gi < aexc->arr_n && !hit; gi++) {
                        const char *t = (aexc->arr[gi].tag == RB_TAG_STR) ? aexc->arr[gi].s : NULL;
                        if (t && card_excluded_by_character(&cc, t)) hit = 1;
                    }
                    rb_free_card(&cc);
                    if (hit) return 0;
                }
            }
        }
        return 1;
    }
    /* Aggregate total check. Rust card.rs:1565 calls the SAME
       check_aggregate_total every other evaluator does, with the group's own
       raw location — this branch used to carry a third copy of it
       (eval_group_aggregate) that read `aggregate_total` /
       `aggregate_total_operator`, two fields the wire never carries, so its
       threshold and operator were always the fallbacks. Deleted; the shared
       twin is the call. */
    { int agg = check_aggregate_total_at(ctx, c, NULL); if (agg >= 0) return agg; }
    /* Heart colors check: collective cards cover all required colors.
       Rust card.rs:1525-1559 counts the DISTINCT required colours actually
       printed across the zone's cards (group- and card_type-filtered) and
       requires present >= required_colors.len(). The port used
       `atoi(hc->arr[k].s)`, which turns "heart01" into 0, so every entry
       compared against Heart00. */
    const CondValue *hc = rb_cond_val(c, RB_CF_HEART_COLORS);
    if (hc && hc->tag == RB_TAG_ARRAY && hc->arr_n > 0) {
        int req[RB_MAX_HEARTS];
        int nreq = cond_heart_colors(c, req, RB_MAX_HEARTS);
        if (nreq > 0) {
            int ids[RB_MAX_ZONE]; int n = 0;
            if (rb_cond_zone_from_str(loc) == RB_CORE_ZONE_REVEALED_CARDS) { n = g->revealed.n; for (int i=0;i<n;i++) ids[i]=g->revealed.v[i].card; }
            else n = zone_ids(g, pl, loc, ids, RB_MAX_ZONE);
            if (n == 0) return 0;
            const CondValue *gnc = rb_cond_val(c, RB_CF_GROUP_NAMES);
            const char *gn0 = (gnc && gnc->tag == RB_TAG_ARRAY && gnc->arr_n > 0 &&
                               gnc->arr[0].tag == RB_TAG_STR) ? gnc->arr[0].s : NULL;
            const char *ctc = rb_cond_str(c, RB_CF_CARD_TYPE);
            int is_blade = 0;
            { const char *hs = rb_cond_str(c, RB_CF_HEART_SOURCE); is_blade = (hs && !strcmp(hs, "blade")); }
            int present[RB_MAX_HEARTS]; int npres = 0;
            for (int i = 0; i < n; i++) {
                if (ids[i] < 0) continue;
                if (gn0 && !rb_card_matches_group_str(ids[i], gn0)) continue;
                if (ctc && !card_matches_card_type_filter(ids[i], ctc)) continue;
                Card cc;
                if (!rb_decode_card_by_index((uint32_t)ids[i], &cc)) continue;
                int from = is_blade ? cc.num_base : 0;
                int to   = is_blade ? (cc.num_base + cc.num_blade) : cc.num_base;
                for (int h = from; h < to && h < cc.n_hearts; h++) {
                    int col = (int)cc.heart_color[h];
                    int wanted = 0;
                    for (int q = 0; q < nreq; q++) if (req[q] == col) { wanted = 1; break; }
                    if (!wanted) continue;
                    int already = 0;
                    for (int q = 0; q < npres; q++) if (present[q] == col) { already = 1; break; }
                    if (!already) present[npres++] = col;
                }
                if (is_blade && blade_grant_orange(g, pl, ids[i], &cc)) {
                    int wanted = 0, already = 0;
                    /* Orange in the wire/card-blob space is 11 (see
                       RB_WIRE_HEART_ORANGE in condition_internal.h): the C
                       enum's RB_HEART_ORANGE (6) is heart06 there. */
                    for (int q = 0; q < nreq; q++) if (req[q] == RB_WIRE_HEART_ORANGE) { wanted = 1; break; }
                    for (int q = 0; q < npres; q++) if (present[q] == RB_WIRE_HEART_ORANGE) { already = 1; break; }
                    if (wanted && !already && npres < RB_MAX_HEARTS) present[npres++] = RB_WIRE_HEART_ORANGE;
                }
                rb_free_card(&cc);
            }
            return npres >= nreq;
        }
    }
    /* Multiple group_names: each group must have >= count members */
    { int multi = eval_group_multi(ctx, c); if (multi >= 0) return multi; }
    /* Temporal this_turn + self_target + group_names + card_type=="member_card".
       Rust ability/condition/card.rs:1632-1658 — the ONLY reader of
       RbBatchMovement.cause_card_id in the whole Rust tree:

         if condition.get_temporal() == Some("this_turn")
             && condition.get_self_target().unwrap_or(false)
             && condition.get_group_names().is_some_and(|g| !g.is_empty())
             && condition.get_card_type().map(|ct| ct.as_str()) == Some("member_card")
         {
             if let Some(activating_card_id) = self.activating_card_id {
                 let target = condition.get_target().unwrap_or("self");
                 let player = self.resolve_condition_player(target);
                 let groups = condition.get_group_names().unwrap();
                 return self.game_state.turn_area_movements.iter().any(|m| {
                     m.moved_card_id == activating_card_id
                         && m.effect_only
                         && m.cause_player_id == player.id
                         && m.cause_card_id.is_some_and(|cause_cid| {
                             groups.iter().any(|g|
                                 card_matches_group_str(card_db, cause_cid, Some(g)))
                         })
                 });
             }
             return false;
         }

       The body this replaces was wrong on FIVE counts, not merely missing:
         1. it scanned the MOVED-CARDS set (`rb_entry_trigger_moved_cards`, else
            `g->recently_moved`) instead of `g->turn_area_movements`;
         2. it never tested `m.moved_card_id == activating_card`;
         3. it never tested `m.effect_only`;
         4. it never tested `m.cause_player_id == <resolved seat>`;
         5. it matched the group against the MOVED card using `group_names[0]`,
            where Rust matches the whole list with `.any()` against the CAUSING
            card (`m.cause_card_id`);
       and its gate was a strict SUPERSET of Rust's: it accepted an ABSENT
       `card_type`, which Rust's `== Some("member_card")` rejects.

       Measured over the shipped bytecode with the engine's own decoder
       (tools/census_fx.c, 2116 card-ability pairs): this arm is reachable at
       exactly 2 condition nodes — card 2467 and 2468 ab#0, both
       「このターン、自分の『Liella!』のカードの効果によってこのメンバーがエリアを移動していた場合」 —
       and BOTH carry `card_type:"member_card"` and a ONE-element
       `group_names:["Liella!"]`, so counts 5 (the `.any()`) and the gate
       superset are invisible on the corpus while 1-4 are not. The `.first()`
       narrowing is therefore latent rather than currently wrong, and is ported
       anyway because Rust's `.any()` is the rule.

       `cause_card_id`'s WRITER is `rb_record_card_movement` (src/core/modifiers.c
       :752, `event.cause_card_id = g->activating_card`, twin of
       game_state/modifiers.rs:1843/1851). `cause_player_id` is that function's
       `causer`, which the C uses as a SEAT (it is compared to a seat at
       condition.c:3316 and produced from `rb_queue_current_entry(g)` at
       modifiers.c:1019), so the seat-for-seat compare below is the faithful
       shape of Rust's `player.id` compare. */
    const char *temporal = rb_cond_str(c, RB_CF_TEMPORAL);
    int self_target = 0; rb_cond_bool(c, RB_CF_SELF_TARGET, &self_target);
    const CondValue *gn = rb_cond_val(c, RB_CF_GROUP_NAMES);
    const char *ct_arm = rb_cond_str(c, RB_CF_CARD_TYPE);
    if (temporal && !strcmp(temporal, "this_turn") && self_target &&
        ct_arm && rb_effect_card_type_is(ct_arm, RB_ECT_MEMBER_CARD) &&
        gn && gn->tag == RB_TAG_ARRAY && gn->arr_n > 0) {
        if (g->activating_card < 0) return 0;   /* card.rs:1637 + :1657 */
        int pl_arm = target_player_idx(actor, c);
        if (rb_debug_enabled("RB_MOVE_DEBUG")) {
            fprintf(stderr, "[TURN_AREA] act=%d n=%d seat=%d:", g->activating_card,
                    g->turn_area_movements.n, pl_arm);
            for (int i = 0; i < g->turn_area_movements.n; i++)
                fprintf(stderr, " #%d{moved=%d eff=%d cp=%d cc=%d}", i,
                        g->turn_area_movements.v[i].moved_card_id,
                        g->turn_area_movements.v[i].effect_only,
                        g->turn_area_movements.v[i].cause_player_id,
                        g->turn_area_movements.v[i].cause_card_id);
            fprintf(stderr, "\n");
        }
        for (int i = 0; i < g->turn_area_movements.n; i++) {
            const RbBatchMovement *m = &g->turn_area_movements.v[i];
            if (m->moved_card_id != g->activating_card) continue;  /* :1643 */
            if (!m->effect_only) continue;                          /* :1644 */
            if (m->cause_player_id != pl_arm) continue;             /* :1645 */
            if (m->cause_card_id < 0) continue;   /* is_some_and, :1646 */
            for (uint32_t k = 0; k < gn->arr_n; k++) {  /* .any(), :1647 */
                const char *grp = (gn->arr[k].tag == RB_TAG_STR) ? gn->arr[k].s : NULL;
                if (grp && *grp &&
                    rb_card_matches_group_str(m->cause_card_id, grp)) return 1;
            }
        }
        return 0;                              /* card.rs:1655 */
    }
    /* group.rs:170-233 -- group_condition carrying `blade_limit` counts the
       stage members whose CURRENT effective blade satisfies the bound (and
       position / group / card_type filters), as an existence test. */
    {
        int blade_bound = 0;
        if (rb_cond_int(c, RB_CF_BLADE_LIMIT, &blade_bound)) {
            const char *pos = rb_cond_str(c, RB_CF_POSITION);
            const CondValue *groups = rb_cond_val(c, RB_CF_GROUP_NAMES);
            const char *ct = rb_cond_str(c, RB_CF_CARD_TYPE);
            const char *blade_op = rb_cond_str(c, RB_CF_BLADE_LIMIT_OPERATOR);
            if (!blade_op || !*blade_op) blade_op = ">=";
            int matching = 0;
            for (int i = 0; i < RB_STAGE_SIZE; i++) {
                int cid = g->p[pl].stage[i];
                if (cid == RB_EMPTY_SLOT) continue;
                if (pos && *pos && rb_card_at_position(g, pl, pos) != cid)
                    continue;
                if (groups && groups->tag == RB_TAG_ARRAY && groups->arr_n > 0) {
                    int hit = 0;
                    for (uint32_t gi = 0; gi < groups->arr_n; gi++) {
                        const char *t = (groups->arr[gi].tag == RB_TAG_STR)
                                            ? groups->arr[gi].s : NULL;
                        if (t && rb_card_matches_group_str(cid, t)) { hit = 1; break; }
                    }
                    if (!hit) continue;
                }
                if (ct && *ct && !card_matches_card_type_filter(cid, ct))
                    continue;
                if (compare_counts_op(blade_op, effective_blade(g, cid), blade_bound))
                    matching++;
            }
            return matching >= 1;
        }
    }
    /* group.rs:235-312 -- `same_unit_name`: the threshold counts the LARGEST
       same-unit bucket among the group/card_type-filtered stage members, with
       `distinct: card_name` scoring the bucket by distinct printed names.
       Unitless members are their own singleton bucket. */
    {
        int same_unit = 0;
        if (rb_cond_bool(c, RB_CF_SAME_UNIT_NAME, &same_unit) && same_unit) {
            const CondValue *groups = rb_cond_val(c, RB_CF_GROUP_NAMES);
            const char *ct = rb_cond_str(c, RB_CF_CARD_TYPE);
            int distinct_names = cond_distinct_is_set(c);
            int cand[RB_STAGE_SIZE];
            char keys[RB_STAGE_SIZE][192];
            int nc = 0;
            for (int i = 0; i < RB_STAGE_SIZE; i++) {
                int cid = g->p[pl].stage[i];
                if (cid == RB_EMPTY_SLOT) continue;
                if (groups && groups->tag == RB_TAG_ARRAY && groups->arr_n > 0) {
                    int hit = 0;
                    for (uint32_t gi = 0; gi < groups->arr_n; gi++) {
                        const char *t = (groups->arr[gi].tag == RB_TAG_STR)
                                            ? groups->arr[gi].s : NULL;
                        if (t && rb_card_matches_group_str(cid, t)) { hit = 1; break; }
                    }
                    if (!hit) continue;
                }
                if (ct && *ct && !card_matches_card_type_filter(cid, ct))
                    continue;
                const char *un = rb_card_unit_name(cid);
                if (un && *un)
                    snprintf(keys[nc], sizeof keys[nc], "%s", un);
                else
                    snprintf(keys[nc], sizeof keys[nc], "#unitless-%d", cid);
                cand[nc++] = cid;
            }
            int best = 0;
            for (int i = 0; i < nc; i++) {
                int bucket[RB_STAGE_SIZE];
                int nb = 0;
                for (int j = 0; j < nc; j++)
                    if (!strcmp(keys[i], keys[j]) && nb < RB_STAGE_SIZE)
                        bucket[nb++] = cand[j];
                int score;
                if (!distinct_names) {
                    score = nb;
                } else {
                    char seen[RB_STAGE_SIZE][192];
                    int nseen = 0;
                    for (int j = 0; j < nb; j++) {
                        char nm[192];
                        nm[0] = '\0';
                        Card cc;
                        if (rb_decode_card_by_index((uint32_t)bucket[j], &cc)) {
                            rb_card_normalize_name(cc.name ? cc.name : "", nm, sizeof nm);
                            rb_free_card(&cc);
                        }
                        int dup = 0;
                        for (int k = 0; k < nseen; k++)
                            if (!strcmp(seen[k], nm)) { dup = 1; break; }
                        if (!dup && nseen < RB_STAGE_SIZE)
                            snprintf(seen[nseen++], sizeof seen[0], "%s", nm);
                    }
                    score = nseen;
                }
                if (score > best) best = score;
            }
            int target_count = 1; rb_cond_int(c, RB_CF_COUNT, &target_count);
            const char *gop = rb_cond_str(c, RB_CF_OPERATOR); if (!gop) gop = ">=";
            return compare_counts_op(gop, best, target_count);
        }
    }
    /* card.rs:1660-1672 — the shared tail of evaluate_group_condition is a COUNT
       comparison, not a presence test:
         let mut count = self.get_group_card_count(condition);
         if condition.get_exclude_self().unwrap_or(false) {
             if let Some(aid) = self.activating_card_id {
                 let player = self.resolve_condition_player(target);
                 if player.stage.stage.contains(&aid) { count = count.saturating_sub(1); }
             }
         }
         let target_count = condition.get_count().unwrap_or(1);
         let operator = condition.get_operator().or(Some(">="));
         compare_counts(operator, count, target_count)
       The presence loop this replaces answered "any 1 member", so
       「『Aqours』のメンバーが2人以上のとき」 (count 2, operator >=) was satisfied by
       a single member.

       The count comes from the get_group_card_count twin, ported whole at the
       bottom of this file. Two earlier attempts failed for the same reason and
       the reason is now gone rather than worked around: the count's card set is
       NOT this branch's `zone_ids` scan. The twin carries the moved-source arm
       (card.rs:4371-4386, which six negated corpus group_conditions use), the
       multi-`locations` arm (card.rs:4390-4399), the `exclude_characters` filter
       (card.rs:3736-3750), and the `position`-conditional stage default
       (card.rs:4404-4408) that Rust applies ONLY when `position` is set where
       this branch's `loc` defaulted to "stage" unconditionally. `loc` is
       therefore no longer consulted here at all — the branch reads its own
       `location` only for the all_members / heart_colors arms above.

       `compare_counts_op` is util.rs:2210: an operator Rust does not know
       resolves to MET, not to a `>=` comparison, so it is deliberately not
       eval_operator (whose terminal default is `actual >= threshold`). */
    int count = get_group_card_count(ctx, c);
    if (cond_truthy_field(c, "exclude_self") && g->activating_card >= 0) {
        const char *ctarget = rb_cond_str(c, RB_CF_TARGET); if (!ctarget) ctarget = "self";
        int cpl = target_player_idx(actor, c);
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (g->p[cpl].stage[i] == g->activating_card) { if (count > 0) count--; break; }
        (void)ctarget;
    }
    int target_count = 1; rb_cond_int(c, RB_CF_COUNT, &target_count);
    const char *gop = rb_cond_str(c, RB_CF_OPERATOR); if (!gop) gop = ">=";
    return compare_counts_op(gop, count, target_count);
}

/* Mirror evaluate_group_condition: multiple group_names branch.
   card.rs:1606-1631. Each listed group must have at least `count` members in
   the zone. The zone is `get_location().unwrap_or("")` matched through
   Zone::from_str with `_ => return false` — NOT defaulted to the stage, and an
   unrecognised zone FAILS the condition rather than falling through. Each
   group is counted on its own through count_group_cards_in_cards with a
   single-element slice, so `card_type` and `exclude_characters` apply here too
   (the previous body applied neither). */
/* Rule 2.4.3.1: 『』 in card text names cards of that group -- each listed
   group is counted on its own here. */
int eval_group_multi(const RbCondCtx *ctx, const Condition *c) {
    const GameState *g = ctx->g;
    int actor = ctx->actor;
    const CondValue *gv = rb_cond_val(c, RB_CF_GROUP_NAMES);
    if (!gv || gv->tag != RB_TAG_ARRAY || gv->arr_n <= 1) return -1;
    const char *agg = rb_cond_str(c, RB_CF_AGGREGATE);
    if (agg && !strcmp(agg, "total")) return -1; /* handled by the aggregate arm */
    int target_count = 1; rb_cond_int(c, RB_CF_COUNT, &target_count);
    int pl = target_player_idx(actor, c);
    const char *ct = rb_cond_str(c, RB_CF_CARD_TYPE);
    const CondValue *exc = rb_cond_val(c, RB_CF_EXCLUDE_CHARACTERS);
    const char *loc = rb_cond_str(c, RB_CF_LOCATION); if (!loc) loc = "";
    const RbPlayer *P = &g->p[pl];
    const int16_t *cards; int n;
    switch (zone_kind(loc)) {
        case ZK_STAGE:        cards = P->stage;         n = RB_STAGE_SIZE; break;
        case ZK_HAND:         cards = P->hand.v;    n = P->hand.n;      break;
        case ZK_DISCARD:
        case ZK_WAITROOM:     cards = P->discard.v; n = P->discard.n;   break;
        case ZK_LIVE:         cards = P->live.v;    n = P->live.n;      break;
        case ZK_SUCCESS_LIVE: cards = P->success.v; n = P->success.n;   break;
        case ZK_ENERGY:       cards = P->energy.v;  n = P->energy.n;    break;
        default:              return 0;   /* card.rs:1619 `_ => return false` */
    }
    for (uint32_t gi = 0; gi < gv->arr_n; gi++) {
        const char *t = (gv->arr[gi].tag == RB_TAG_STR) ? gv->arr[gi].s : NULL;
        if (!t) continue;
        if (count_group_cards_in_cards(cards, n, t, ct, exc) < target_count) return 0;
    }
    return 1;
}

/* Mirror engine/src/ability/condition/card.rs::evaluate_appearance_condition_inner
   + evaluate_appearance_stage. Handles:
     • baton_touch_trigger (get_baton_touch_count + min_baton_touch_count)
     • presence/absence (不在) routing by location (stage/hand/discard/other)
     • self-trigger guard: when there are no card-targeting filters, the ability
       only fires if the ACTIVATING card (host_cid) actually appeared this turn
       and is on stage
     • all_areas, cost_limit, card_type, group_names/characters (+verify an
       appeared card matches), exclude_self, activation_position, position. */
static int card_appeared_this_turn(const GameState *g, int cid) {
    if (cid < 0) return 0;
    for (int i = 0; i < g->n_cards_appeared_this_turn; i++)
        if (g->cards_appeared_this_turn[i] == cid) return 1;
    return 0;
}
/* Mirror appearance.rs:81-96 `appeared_in_current_batch`: did `cid` appear in
   the CURRENT movement batch? An appearance is a discrete event, so the
   current event is the identity, never "appeared at some point this turn".
   Sources, in Rust's order:
     1. the live batch signals: recently_appeared_cards (C g->recently_appeared),
        moved_cards (C g->those_cards, the scan's published batch) and
        recently_moved_cards (C g->recently_moved);
     2. the enqueue-time appearance snapshot (C entry.trigger_appeared_cards,
        filled by rb_build_ability_queue_entry).
   The turn-scoped has_card_appeared_this_turn fallback is deliberately NOT
   here: appearance.rs:76-80 removed it because it let a self-scoped 自動
   re-fire on a LATER, unrelated appearance in the same turn (きな子 gained
   ブレード when a DIFFERENT きな子 debuted). */
static int appeared_in_current_batch(const RbCondCtx *ctx, int cid) {
    if (cid < 0) return 0;
    const GameState *g = ctx->g;
    for (int i = 0; i < g->recently_appeared.n; i++)
        if (g->recently_appeared.v[i] == cid) return 1;
    int moved[RB_MAX_ZONE];
    int nm = rb_cond_moved_batch(ctx, moved, RB_MAX_ZONE);
    for (int i = 0; i < nm; i++)
        if (moved[i] == cid) return 1;
    /* appearance.rs:81-96 ORs recently_moved_cards independently of
       self.moved_cards / entry trigger_moved_cards; rb_cond_moved_batch uses a
       precedence chain, so a non-empty resolver/entry batch can shadow it. */
    for (int i = 0; i < g->recently_moved.n; i++)
        if (g->recently_moved.v[i] == cid) return 1;
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
        const RbQueueEntry *e = &g->queue.entries[g->queue.cur];
        for (int i = 0; i < e->trigger_appeared_cards.n; i++)
            if (e->trigger_appeared_cards.v[i] == cid) return 1;
    }
    return 0;
}
int baton_touch_count_for(const GameState *g, int pl) {
    return pl ? g->baton_touch_count_p2 : g->baton_touch_count_p1;
}
/* ── positions_characters ──
   Mirror engine/src/ability/condition/card.rs:2680-2734
   (stage_satisfies_positioned_characters).

   The field is a LIST of {character, position} pairs, and the Rust loop is an
   all-entries-must-hold conjunction: every named position must hold the named
   card, and the first entry that fails rejects the whole condition. Reading
   it as "any entry matches" would accept PL!HS-bp2-026-L with only one of its
   three characters in the right slot, which is the passing-for-the-wrong-reason
   failure this port has to avoid. The C decoder (vm.c, "positions_characters")
   flattens each object into the string {"position":"<p>","character":"<c>"},
   so the two halves are pulled back out of that text here. */
static int pos_char_field(const char *entry, const char *key, char *out, size_t out_sz) {
    if (!entry || !key || !out || out_sz == 0) return 0;
    char pat[32];
    snprintf(pat, sizeof(pat), "\"%s\":\"", key);
    const char *p = strstr(entry, pat);
    if (!p) return 0;
    p += strlen(pat);
    size_t w = 0;
    while (*p && *p != '"') {
        if (w + 1 < out_sz) out[w++] = *p;
        p++;
    }
    out[w] = '\0';
    return (*p == '"');
}

/* Rule 2.3.2.2: a name written in 「」 means a card whose card name CONTAINS
   it -- the normalized containment compare below is that rule. */
static int stage_satisfies_positioned_characters(const struct GameState *g, int pl,
                                                 const Condition *c) {
    const CondValue *pc = rb_cond_val(c, RB_CF_POSITIONS_CHARACTERS);
    /* Rust: `let Some(pos_chars) = ... else { return true }`. */
    if (!pc) return 1;
    if (pc->tag != RB_TAG_ARRAY || !pc->arr || pc->arr_n == 0) return 1;
    const RbPlayer *P = &g->p[pl];
    for (uint32_t i = 0; i < pc->arr_n; i++) {
        /* A malformed entry (not a string, or an empty one) is a requirement
           the evaluator cannot check, so it is NOT a requirement it may treat
           as met: the condition is rejected rather than the entry skipped.
           Skipping would make the whole gate vacuous and award the effect for
           the wrong reason. Rust cannot produce this state because
           Vec<PositionCharacter> always has both fields. */
        if (pc->arr[i].tag != RB_TAG_STR || !pc->arr[i].s) return 0;
        char pos[64]; char want_raw[192];
        if (!pos_char_field(pc->arr[i].s, "position", pos, sizeof(pos))) return 0;
        if (!pos_char_field(pc->arr[i].s, "character", want_raw, sizeof(want_raw))) return 0;
        int idx = stage_index_of_position(pos);
        /* Unknown spelling, or an index past the stage: both are Rust's
           `player.stage.stage.get(pos_idx)` returning None. */
        if (idx < 0 || idx >= RB_STAGE_SIZE) return 0;
        int cid = P->stage[idx];
        if (cid == RB_EMPTY_SLOT) return 0;          /* 「<pos>にカードなし」 */
        Card cc;
        if (!rb_decode_card_by_index((uint32_t)cid, &cc)) return 0;
        char have[192]; char want[192];
        rb_card_normalize_name(cc.name ? cc.name : "", have, sizeof(have));
        rb_free_card(&cc);
        rb_card_normalize_name(want_raw, want, sizeof(want));
        /* Rust compares normalize_name(card.name).contains(&normalize_name(pc.character)) */
        if (!strstr(have, want)) return 0;
    }
    return 1;
}

int eval_appearance_stage(const RbCondCtx *ctx,
                                  const Condition *c, int pl) {
    const struct GameState *g = ctx->g;
    int host_cid = ctx->host_cid;
    const RbPlayer *P = &g->p[pl];
    int ids[RB_STAGE_SIZE]; int n = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++) if (P->stage[i] != RB_EMPTY_SLOT) ids[n++] = P->stage[i];
    if (n == 0) return 0;

    int has_group = 0; const CondValue *gv = rb_cond_val(c, RB_CF_GROUP_NAMES);
    if (gv && gv->tag == RB_TAG_ARRAY && gv->arr_n > 0) has_group = 1;
    int has_chars = 0; const CondValue *chars = rb_cond_val(c, RB_CF_CHARACTERS);
    if (chars && chars->tag == RB_TAG_ARRAY && chars->arr_n > 0) has_chars = 1;
    int has_cost_limit = 0; rb_cond_int(c, RB_CF_COST_LIMIT, &has_cost_limit);
    int has_card_type = 0; const char *ct = rb_cond_str(c, RB_CF_CARD_TYPE); if (ct) has_card_type = 1;
    int has_card_filters = has_group || has_chars || has_cost_limit || has_card_type;

    /* Rule 9.6.2.3.3.1: sending a member to the waitroom to reduce a member's
       play cost is a baton touch, and causes the baton-touch event. */
    int baton_trigger = 0; rb_cond_bool(c, RB_CF_BATON_TOUCH_TRIGGER, &baton_trigger);

    /* Self-trigger guard: no card filters ↁEonly "this member appeared". */
    if (!baton_trigger && !has_card_filters) {
        if (host_cid < 0) return 0;
        int on_stage = 0;
        for (int i = 0; i < n; i++) if (ids[i] == host_cid) { on_stage = 1; break; }
        if (!on_stage || !appeared_in_current_batch(ctx, host_cid)) return 0;
    }

    /* exclude_self with cost_limit/card_type: require ANOTHER appeared card matches. */
    int excl = 0; rb_cond_bool(c, RB_CF_EXCLUDE_SELF, &excl);
    if (!baton_trigger && excl && (has_cost_limit || has_card_type) &&
        g->n_cards_appeared_this_turn > 0) {
        int other = 0;
        for (int i = 0; i < n; i++) {
            int cid = ids[i];
            if (host_cid >= 0 && cid == host_cid) continue;
            if (card_appeared_this_turn(g, cid)) { other = 1; break; }
        }
        if (!other) return 0;
    }

    int all_areas = 0; rb_cond_bool(c, RB_CF_ALL_AREAS, &all_areas);
    if (all_areas && n != RB_STAGE_SIZE) return 0;

    /* "appeared" names an EVENT: cost_limit / card_type filters must be
       satisfied by the card(s) that actually ARRIVED, not by a member parked
       on stage from an earlier turn (appearance.rs:455-505). Two shapes keep
       the whole stage as the subject set: all_areas (a state check, not an
       event), and the identity-unknown fallback where the appearance batch
       was already consumed by an earlier ability in the same resolution and
       the turn-scoped appearance record is still live. */
    int arrived[RB_STAGE_SIZE]; int n_arrived = 0;
    for (int i = 0; i < n; i++)
        if (appeared_in_current_batch(ctx, ids[i])) arrived[n_arrived++] = ids[i];
    const int *subjects = ids;
    int n_subjects = n;
    if (!all_areas && n_arrived > 0) {
        subjects = arrived;
        n_subjects = n_arrived;
    }
    if (rb_debug_enabled("RB_MOVE_DEBUG")) {
        int dbg_moved[RB_MAX_ZONE];
        int dbg_nm = rb_cond_moved_batch(ctx, dbg_moved, RB_MAX_ZONE);
        fprintf(stderr, "[APPEARANCE] subject split host=%d stage=%d arrived=%d "
                        "all_areas=%d identity_known=%d turn_appeared=%d "
                        "recent_app=%d recent_moved=%d moved_n=%d moved_first=%d\n",
                host_cid, n, n_arrived, all_areas, n_arrived > 0,
                g->n_cards_appeared_this_turn, g->recently_appeared.n,
                g->recently_moved.n, dbg_nm, dbg_nm > 0 ? dbg_moved[0] : -1);
    }

    /* cost_limit (e.g. コスチE0のメンバ�E) */
    if (has_cost_limit) {
        const char *op = rb_cond_str(c, RB_CF_OPERATOR); if (!op) op = "=";
        int cost_match = 0;
        for (int i = 0; i < n_subjects; i++) {
            Card cc; if (!rb_decode_card_by_index((uint32_t)subjects[i], &cc)) continue;
            int cost = (int)cc.cost;
            rb_free_card(&cc);
            if (eval_operator(cost, op, has_cost_limit)) { cost_match = 1; break; }
        }
        if (!cost_match) return 0;
    }

    /* card_type (member_card / live_card / energy_card) */
    if (has_card_type) {
        int type_match = 0;
        for (int i = 0; i < n_subjects; i++)
            if (rb_card_matches_type(subjects[i], ct)) { type_match = 1; break; }
        if (!type_match) return 0;
    }

    /* group_names / characters  Eany (or all if all_areas) stage card matches. */
    if (has_group || has_chars) {
        int any_match = 0, all_match = 1;
        for (int i = 0; i < n; i++) {
            int matched = 0;
            if (has_group)
                for (uint32_t gi = 0; gi < gv->arr_n && !matched; gi++)
                    if (gv->arr[gi].tag == RB_TAG_STR && gv->arr[gi].s &&
                        rb_card_matches_group_str(ids[i], gv->arr[gi].s)) matched = 1;
            if (has_chars && !matched)
                for (uint32_t gi = 0; gi < chars->arr_n && !matched; gi++)
                    if (chars->arr[gi].tag == RB_TAG_STR && chars->arr[gi].s &&
                        rb_card_matches_group_str(ids[i], chars->arr[gi].s)) matched = 1;
            if (matched) any_match = 1; else all_match = 0;
        }
        if (all_areas ? !all_match : !any_match) return 0;
        /* Verify an APPEARED card matches the group (appearance trigger should only
           fire when a card that actually appeared this turn matches). */
        if (!baton_trigger && g->n_cards_appeared_this_turn > 0) {
            int appeared_match = 0;
            for (int i = 0; i < n; i++) {
                int cid = ids[i];
                if (!card_appeared_this_turn(g, cid)) continue;
                int matched = 0;
                if (has_group)
                    for (uint32_t gi = 0; gi < gv->arr_n && !matched; gi++)
                        if (gv->arr[gi].tag == RB_TAG_STR && gv->arr[gi].s &&
                            rb_card_matches_group_str(cid, gv->arr[gi].s)) matched = 1;
                if (has_chars && !matched)
                    for (uint32_t gi = 0; gi < chars->arr_n && !matched; gi++)
                        if (chars->arr[gi].tag == RB_TAG_STR && chars->arr[gi].s &&
                            rb_card_matches_group_str(cid, chars->arr[gi].s)) matched = 1;
                if (matched) { appeared_match = 1; break; }
            }
            if (!appeared_match) return 0;
        }
    }

    /* activation_position: the activating card itself must be at the position. */
    const char *actpos = rb_cond_str(c, RB_CF_ACTIVATION_POSITION);
    if (actpos && host_cid >= 0) {
        int passes = 0;
        char buf[64]; strncpy(buf, actpos, sizeof(buf) - 1); buf[sizeof(buf) - 1] = '\0';
        char *t = strtok(buf, ",");
        while (t) {
            int idx = rb_activation_position_index(t);
            if (idx >= 0 && idx < RB_STAGE_SIZE && idx < 3 && P->stage[idx] == host_cid) { passes = 1; break; }
            t = strtok(NULL, ",");
        }
        if (!passes) return 0;
    }

    /* position (without position_compare): the activating card must be there. */
    const char *pos = rb_cond_str(c, RB_CF_POSITION);
    const char *poscmp = rb_cond_str(c, RB_CF_POSITION_COMPARE);
    if (pos && !poscmp && host_cid >= 0) {
        int idx = stage_index_of_position(pos);
        if (idx < 0) return 0;
        if (idx >= RB_STAGE_SIZE || P->stage[idx] != host_cid) return 0;
    }

    /* positions_characters: every 「<name>@<position>」 entry must name the card
       actually standing in that slot. Rust card.rs:2986 calls this right after
       the `position` gate and before the `characters` gate. */
    if (!stage_satisfies_positioned_characters(g, pl, c)) return 0;

    /* appearance_source: 「控え室から登場している場合」. Rust
       appearance.rs:578-612 runs this BEFORE both branches and tests EVERY
       stage card that arrived, not just the activating card: for a watcher
       (自動 -- 中須かすみ 「自分の控え室からメンバーが登場したとき」) the
       activating card never moved, so reading its source always failed and
       the draw never fired. The C kept the old no-characters gate and the
       host-only read; both are corrected here. */
    {
        const char *expected = rb_cond_str(c, RB_CF_APPEARANCE_SOURCE);
        if (expected) {
            int ok = 0;
            for (int i = 0; i < n && !ok; i++)
                ok = rb_appearance_source_matches(g, ids[i], expected);
            if (!ok) return 0;
        }
    }
    /* appearance.rs:631-639 + stage_satisfies_card_property (:379-403): when the
       stage is occupied and no `characters` filter took the other branch, the
       condition's card_property is a gate over the cards moved THIS resolution
       (`self.moved_cards`, the C's resolution_moved accumulator), with the
       condition's negation XORed onto the verdict:
           negated != has_prop  => satisfied.
       The C had no card_property check here at all, so 「これにより登場した
       メンバーがブレードハートを持つ場合」 (近江彼方 PL!N-bp4-006-R ab#0) was true
       even when the deployed member had NO blade heart -- measured: the
       change_state followup waited Kanata for PL!N-bp1-004-R, and Rust
       deployed_member_blade_heart_wait_test.rs:103-121 expects her ACTIVE.
       Rust returns TRUE when nothing moved, so the gate is skipped then. */
    if (!has_chars) {
        const char *prop = rb_cond_str(c, RB_CF_CARD_PROPERTY);
        int n_moved = rb_resolver_moved_count(g);
        const int16_t *moved = rb_resolver_moved_cards(g, NULL);
        if (prop && n_moved > 0) {
            int neg = 0; rb_cond_bool(c, RB_CF_NEGATION, &neg);
            int has_prop = 0;
            for (int i = 0; i < n_moved && !has_prop; i++) {
                Card cc;
                if (!rb_decode_card_by_index((uint32_t)moved[i], &cc)) continue;
                if (!strcmp(prop, "has_blade_heart"))            has_prop = rb_card_has_blade_heart(&cc);
                else if (!strcmp(prop, "no_blade_heart"))        has_prop = !rb_card_has_blade_heart(&cc);
                else if (!strcmp(prop, "has_score_icon"))        has_prop = rb_card_has_score_icon(&cc);
                else if (!strcmp(prop, "has_all_blade"))         has_prop = rb_card_has_all_blade(&cc);
                else if (!strcmp(prop, "has_draw_icon"))         has_prop = rb_card_has_draw_icon(&cc);
                else if (!strcmp(prop, "has_colourless_blade_heart"))
                    has_prop = rb_card_has_colourless_blade_heart(&cc);
                rb_free_card(&cc);
            }
            if (rb_debug_enabled("RB_MOVE_DEBUG"))
                fprintf(stderr, "[APPEAR_PROP] prop=%s neg=%d n_moved=%d has=%d\n",
                        prop, neg, n_moved, has_prop);
            if (neg == has_prop) return 0;
        }
    }
    return 1;
}

/* ── appearance (variant 5) ── */
int eval_appearance(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int ap = 0; rb_cond_bool(c, RB_CF_APPEARANCE, &ap);   /* unwrap_or(false) */
    int baton_trigger = 0; rb_cond_bool(c, RB_CF_BATON_TOUCH_TRIGGER, &baton_trigger);
    int pl = target_player_idx(actor, c);
    const RbPlayer *P = &g->p[pl];

    if (baton_trigger) {
        int bt = baton_touch_count_for(g, pl);
        if (bt == 0) return 0;
        int minc = 0; if (rb_cond_int(c, RB_CF_MIN_BATON_TOUCH_COUNT, &minc) && minc > 0 && bt < minc) return 0;
        /* baton appearances legitimately trigger on the activating card; presence is
           checked by the stage/character filter below when present. */
        if (!ap) return 1;
    }

    if (!baton_trigger && !ap) {
        /* 不在 (absence) condition. */
        const char *loc = rb_cond_str(c, RB_CF_LOCATION);
        int lk = rb_cond_zone_from_str(loc);
        if (!loc || lk == RB_CORE_ZONE_STAGE) {
            for (int i = 0; i < RB_STAGE_SIZE; i++) if (P->stage[i] != RB_EMPTY_SLOT) return 0;
            return 1;
        }
        if (lk == RB_CORE_ZONE_HAND) return P->hand.n == 0;
        if (lk == RB_CORE_ZONE_DISCARD || lk == RB_CORE_ZONE_WAITROOM) return P->discard.n == 0;
        return 1;   /* other zones: absence is accepted */
    }

    /* appearance present condition. */
    const char *loc = rb_cond_str(c, RB_CF_LOCATION);
    int lk = rb_cond_zone_from_str(loc);
    if (!loc || lk == RB_CORE_ZONE_STAGE) return eval_appearance_stage(ctx, c, pl);
    if (lk == RB_CORE_ZONE_HAND) return P->hand.n > 0;
    if (lk == RB_CORE_ZONE_DISCARD || lk == RB_CORE_ZONE_WAITROOM) return P->discard.n > 0;
    return 1;   /* other zones: presence accepted */
}

/* ── temporal (variant 6) ──
   Mirror engine/src/ability/condition/state.rs:evaluate_temporal_condition.
   Supports turn_number (+operator), `temporal` scope strings ("this_turn",
   "live_end", "during_live", "before_live", "first_turn") and the `phase`
   gate. Sub-checks that need unimplemented state (has_card_moved_this_turn,
   debut_count_this_turn, nested conditions) degrade gracefully. */
/* The "live window": the two live-card-set phases, the two performances, and
   the victory determination that closes them.

   This is the C twin of `Phase::is_live_phase()` (engine/src/core/types.rs:187),
   and it is the SINGLE definition of that set, exactly as Rust's is. Rust's
   doc comment on that method is the reason the shape matters:

     "It used to be written out in full in six places in the engine — and,
      worse, hand-NEGATED in a fifth shape at ability/condition/state.rs
      (`before_live`, as five separate `!matches!` clauses). Add a sixth live
      phase and the positive sites get updated while the negation silently
      keeps the old answer, so `before_live` starts returning the wrong thing
      with no compiler error. Nothing enforced agreement between them.
      Use this for both polarities — `p.is_live_phase()` and
      `!p.is_live_phase()` — never by re-listing the variants."

   The C list is written POSITIVELY over the five phases Rust names, which is
   what keeps it a definition rather than an exclusion list, and the `before_live`
   negation below calls THIS function for its negative polarity instead of
   re-listing the variants. All five values are now genuinely STORED by
   phase.c:131/:151/:172/:1158/:1165, so all five are reachable. */
/* Rule 8.2-8.4: the live window spans the live card set phases, both
   performance phases and the victory determination phase. */
int phase_in_live(const struct GameState *g) {
    switch (g->phase) {
        case RB_PHASE_LIVE_SET:
        case RB_PHASE_LIVE_SET_SECOND:
        case RB_PHASE_PERFORMANCE:
        case RB_PHASE_PERFORMANCE_SECOND:
        case RB_PHASE_VICTORY:
            return 1;
        default:
            return 0;
    }
}
