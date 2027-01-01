#include "rabuka_internal.h"
#include "../condition_internal.h"
#include <string.h>
#include <stdlib.h>
#include <stdio.h>

/* R7b: engine/src/ability/condition/card.rs `evaluate_location_condition`
 * (location.rs family) — moved verbatim out of condition.c. */
int eval_location(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int host_cid = ctx->host_cid;
    /* Rust evaluates check_self FIRST and short-circuits on it. */
    int cs = eval_check_self(ctx, c);
    if (cs >= 0) return cs;
    const char *movement_source = rb_cond_str(c, RB_CF_SOURCE);
    const char *movement_destination = rb_cond_str(c, RB_CF_DESTINATION);
    int old_movement = rb_cond_zone_from_str(movement_source) == RB_CORE_ZONE_PRECEDING_MOVED;
    int new_movement = movement_destination && !old_movement;
    if (old_movement || new_movement) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, moved_ids, RB_MAX_ZONE);
        if (!moved_ids) return 0;
#else
        int moved_ids[RB_MAX_ZONE];
#endif
        int moved_n = 0;
        resolve_moved_cards_source(ctx, c, moved_ids, RB_MAX_ZONE, &moved_n);
        /* card_count.rs:1568-1590 (get_count_for_condition moved arm):
           count MATCHING moved cards -- card_type (and heart_colors)
           filter, not the raw moved total. The unfiltered count made
           kosuzu's "all 3 milled are members" gate pass with a live card
           among the three (3 moved == count 3). */
        const char *mct = rb_cond_str(c, RB_CF_CARD_TYPE);
        /* movement.rs:227-229 / :552-553 — moved_card_passes filters the moved
           pool by group_names[0] (group_names.first()). Fanfare PL!HS-bp6-031-L
           asks 「これにより『みらくらぱーく！』のカードを15枚以上デッキの下に
           置いた場合」: without this filter C counted all 19 waitroom cards
           (14 みらくら + 5 fillers) and granted 3 blades on the 14<15 gate. */
        const char *mgroup = NULL;
        const CondValue *mgv = rb_cond_val(c, RB_CF_GROUP_NAMES);
        if (mgv && mgv->tag == RB_TAG_ARRAY && mgv->arr_n > 0 &&
            mgv->arr[0].tag == RB_TAG_STR) mgroup = mgv->arr[0].s;
        if (!mgroup) mgroup = rb_cond_str(c, RB_CF_GROUP);
        int mhc[RB_MAX_HEARTS]; int nmhc = cond_heart_colors(c, mhc, RB_MAX_HEARTS);
        const CondValue *mchv = rb_cond_val(c, RB_CF_CHARACTERS);
        const char *mnames[16]; int n_mnames = 0;
        if (mchv && mchv->tag == RB_TAG_ARRAY)
            for (uint32_t k = 0; k < mchv->arr_n && n_mnames < 16; k++)
                if (mchv->arr[k].tag == RB_TAG_STR && mchv->arr[k].s)
                    mnames[n_mnames++] = mchv->arr[k].s;
        /* movement.rs:195-202, 559-581 — `moved_card_passes` applies
           card_property (HasBladeHeart / NoBladeHeart) and printed cost_limit
           (default ">=") per candidate. Without these, STAY ab#1's
           「それらの中にコスト9以上のブレードハートを持たない『虹ヶ咲』の
           メンバーカードがある場合」 matched ANY moved 虹ヶ咲 member. */
        const char *mprop = rb_cond_str(c, RB_CF_CARD_PROPERTY);
        int mneg = 0; rb_cond_bool(c, RB_CF_NEGATION, &mneg);
        int wants_no_bh = mprop && !strcmp(mprop, "no_blade_heart");
        int mcl = 0, has_mcl = rb_cond_int(c, RB_CF_COST_LIMIT, &mcl);
        const char *mclop = rb_cond_str(c, RB_CF_COST_LIMIT_OPERATOR);
        if (!mclop) mclop = ">=";
        int matched = 0;
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, matched_ids, RB_MAX_ZONE);
        if (!matched_ids) return 0;
#else
        int matched_ids[RB_MAX_ZONE];
#endif
        int matched_n = 0;
        for (int i = 0; i < moved_n; i++) {
            int cid = moved_ids[i];
            /* The anonymous energy pseudo-card already passed the moved-source
               filter (movement.rs:549-551); it carries no card to type/heart
               check, so it counts as one matching moved card. */
            if (cid < 0) { matched++; continue; }
            if (mct && *mct && !card_matches_card_type_filter(cid, mct)) continue;
            if (mgroup && *mgroup && !rb_card_matches_group_str(cid, mgroup)) continue;
            if ((mprop && *mprop) || has_mcl) {
                Card cc;
                const Card *pc = rb_decode_card_by_index((uint32_t)cid, &cc) ? &cc : NULL;
                int ok = 1;
                if (mprop && *mprop)
                    ok = rb_check_card_property(mprop, wants_no_bh ? 0 : mneg, pc);
                if (ok && has_mcl) {
                    /* movement.rs:570-578 — printed DB cost, NOT modified cost. */
                    int printed = pc ? pc->cost : 0;
                    ok = rb_compare_counts(mclop, printed, mcl);
                }
                if (pc) rb_free_card(&cc);
                if (!ok) continue;
            }
            if (nmhc > 0) {
                /* heart filter via per-colour membership on the printed set */
                Card cc;
                if (rb_decode_card_by_index((uint32_t)cid, &cc)) {
                    int hit = 0;
                    for (int h = 0; h < cc.n_hearts && !hit; h++)
                        for (int q = 0; q < nmhc; q++)
                            if ((int)cc.heart_color[h] == mhc[q] && cc.heart_count[h] > 0) { hit = 1; break; }
                    rb_free_card(&cc);
                    if (!hit) continue;
                }
            }
            if (n_mnames > 0 && !rb_card_matches_characters(cid, mnames, n_mnames)) continue;
            matched++;
            if (matched_n < RB_MAX_ZONE) matched_ids[matched_n++] = cid;
        }
        /* movement.rs:250-267 -- unit:"types" counts DISTINCT blade-heart
           COLOURS among the moved member cards (「…の中に2種類以上のブレード
           ハートの色がある場合」), never the card count. The card count made
           three copies of one colour read as 3 types, and a card with no blade
           heart still contribute one. */
        const char *munit = rb_cond_str(c, RB_CF_UNIT);
        if (munit && !strcmp(munit, "types")) {
            int seen[RB_MAX_HEARTS] = {0};
            int distinct = 0;
            for (int i = 0; i < matched_n; i++) {
                Card cc;
                if (!rb_decode_card_by_index((uint32_t)matched_ids[i], &cc)) continue;
                for (int h = cc.num_base; h < cc.num_base + cc.num_blade && h < cc.n_hearts; h++) {
                    int col = (int)cc.heart_color[h];
                    if (col < 0 || col >= RB_MAX_HEARTS) continue;
                    if (!seen[col]) { seen[col] = 1; distinct++; }
                }
                rb_free_card(&cc);
            }
            matched = distinct;
        }
        int threshold = 1;
        rb_cond_int(c, RB_CF_COUNT, &threshold);
        if (rb_debug_enabled("RB_COND_DEBUG"))
            fprintf(stderr, "[MOVED_COUNT] moved_n=%d matched=%d ct=%s op=%s thr=%d ids=[%d %d %d %d %d]\n",
                    moved_n, matched, mct ? mct : "(null)",
                    rb_cond_str(c, RB_CF_OPERATOR) ? rb_cond_str(c, RB_CF_OPERATOR) : "(null)", threshold,
                    moved_n > 0 ? moved_ids[0] : -1, moved_n > 1 ? moved_ids[1] : -1,
                    moved_n > 2 ? moved_ids[2] : -1, moved_n > 3 ? moved_ids[3] : -1,
                    moved_n > 4 ? moved_ids[4] : -1);
        return eval_operator(matched, rb_cond_str(c, RB_CF_OPERATOR), threshold);
    }
    int has_count = 0; int cnt_thr = 1;
    int tmp;
    has_count = rb_cond_int(c, RB_CF_COUNT, &tmp); if (has_count) cnt_thr = tmp;
    /* distinct flag  Eif true, count distinct card names not total cards */
    int distinct=0; rb_cond_bool(c, RB_CF_DISTINCT, &distinct);
    if(!distinct){
        const CondValue *dv=rb_cond_val(c, RB_CF_DISTINCT);
        if(dv && dv->tag==RB_TAG_OBJVAR && dv->cond){
            for(uint32_t i=0;i<dv->cond->n_fields;i++) if(!strcmp(dv->cond->fields[i].key,"distinct") && dv->cond->fields[i].v.tag==RB_TAG_TRUE) distinct=1;
        }
    }
    /* location field may be in 'location' or 'locations' arr */
    const char *loc = rb_cond_str(c, RB_CF_LOCATION);
    if (!loc) {
        const CondValue *lv = rb_cond_val(c, RB_CF_LOCATIONS);
        if (lv && lv->tag == RB_TAG_ARRAY && lv->arr_n>0 && lv->arr[0].tag==RB_TAG_STR) loc = lv->arr[0].s;
    }
    if (!loc) loc = "stage";
    int loc_kind = rb_cond_zone_from_str(loc);
    int cmp_type_kind = rb_cond_cmp_type(rb_cond_str(c, RB_CF_COMPARISON_TYPE));
    /* engine/src/ability/condition/location.rs:952-976 -- comparison_type
       "equality" with BOTH position and position_compare is the CROSS-POSITION
       comparison: the two named areas' printed costs are compared with the
       operator, and require_position_cards makes an EMPTY named area fail
       (:960-966 「右サイドエリアと左サイドエリアにいるメンバーのコストが同じ場合」).
       The C had no such arm, so the condition fell through to the generic zone
       count and answered ">= 1 member on stage": PL!S-bp5-002-R＋ triggered for
       left-empty / right-empty / both-empty / different costs alike. */
    {
        const char *pos_a = rb_cond_str(c, RB_CF_POSITION);
        const char *pos_b = rb_cond_str(c, RB_CF_POSITION_COMPARE);
        if (cmp_type_kind == RB_CCT_EQUALITY && pos_a && pos_b) {
            int pl = resolve_target_player(actor, c);
            int cid_a = rb_card_at_position(g, pl, pos_a);
            int cid_b = rb_card_at_position(g, pl, pos_b);
            if (cond_truthy_field(c, "require_position_cards") &&
                (cid_a < 0 || cid_b < 0))
                return 0;
            int cost_a = cid_a >= 0 ? cond_card_printed_cost(g, cid_a) : 0;
            int cost_b = cid_b >= 0 ? cond_card_printed_cost(g, cid_b) : 0;
            const char *eq_op = rb_cond_str(c, RB_CF_OPERATOR);
            return compare_counts_op(eq_op ? eq_op : "=", cost_a, cost_b);
        }
    }
    /* ── card.rs:2482-2508 — `activated_this_turn` (per-turn ACTIVATION
     * history, not current state).
     *
     * Rust, inside evaluate_card_count_condition, AFTER the check_self
     * early return (:2465-2467) and BEFORE `location` is read at all:
     *
     *     if condition.get_activated_this_turn() == Some(true) {
     *         let n = gs.cards_activated_this_turn.iter().filter(|cid| {
     *             card_db.get_card(*cid).is_some_and(|card| {
     *                 if card_type == "member_card" && !card.is_member() {
     *                     return false;
     *                 }
     *                 group_names.is_none_or(|gs| gs.is_empty()
     *                     || gs.iter().any(|g| card_matches_group_str(card_db, *cid, Some(g))))
     *             })
     *         }).count();
     *         return n >= count as usize;
     *     }
     *
     * Three facts make this arm, not a fall-through, the correct wiring:
     *
     *  1. The subject is `GameState::cards_activated_this_turn`
     *     (core/game_state/mod.rs:165), a per-CARD `SmallVec<[i16;8]>` of the
     *     members switched OUT of wait this turn. It is NOT the stage and NOT
     *     `deployed_this_turn`. Without the arm the condition fell through to the
     *     `loc` scan below, so 「このターンにウェイトから/glay activated」 —
     *     PL!-pb2-040-L — degenerated into "some member is in wait now", a
     *     DIFFERENT set: a member activated this turn is no longer in wait,
     *     so the fall-through answered false for every card that had actually
     *     activated and true for cards that had not.
     *
     *  2. `card_type` is compared to the literal "member_card" and gates on
     *     `card.is_member()`. Any OTHER card_type value does NOT filter — the
     *     Rust `if` is not a match — so `card_type == "live_card"` counts every
     *     activated card. Reproduced literally rather than "improved".
     *
     *  3. `group_names` is `Option<&[String]>`, and `is_none_or` treats BOTH
     *     absent and EMPTY as "no group constraint". The C reads the ARRAY, so
     *     absent => NULL (pass) and empty => n_groups 0 (pass); the
     *     `gv->arr_n == 0` test below is what makes the empty case match.
     *
     * Placement is Rust's: after the `loc` DEFAULT is computed (so the rest of
     * this function still sees a usable `loc`) but BEFORE every arm that could
     * return — check_heart_type_all (:532), check_heart_colors (:533),
     * check_card_property (:534) and check_aggregate_total (:535). Rust reads
     * no location and runs none of those predicates on this path, and it
     * RETURNS, so the negation fold in eval_condition_inner_host applies to
     * the `n >= count` verdict exactly as it does to any other early return
     * here. */
    {
        int att = 0;
        if (cond_truthy_field(c, "activated_this_turn")) att = 1;
        if (att) {
            const char *act_ct = rb_cond_str(c, RB_CF_CARD_TYPE);
            const CondValue *agn = rb_cond_val(c, RB_CF_GROUP_NAMES);
            int filter_by_member = rb_effect_card_type_is(act_ct, RB_ECT_MEMBER_CARD);
            int n = 0;
            for (int i = 0; i < g->cards_activated_this_turn.n; i++) {
                int cid = g->cards_activated_this_turn.v[i];
                Card ac;
                if (cid < 0 || !rb_decode_card_by_index((uint32_t)cid, &ac)) continue;
                int is_member = !rb_card_is_live(cid) && !rb_card_is_energy(cid);
                rb_free_card(&ac);
                if (filter_by_member && !is_member) continue;
                if (agn && agn->tag == RB_TAG_ARRAY && agn->arr_n > 0) {
                    int any = 0;
                    for (uint32_t k = 0; k < agn->arr_n && !any; k++) {
                        const char *grp = (agn->arr[k].tag == RB_TAG_STR) ? agn->arr[k].s : NULL;
                        if (grp && *grp && rb_card_matches_group_str(cid, grp)) any = 1;
                    }
                    if (!any) continue;
                }
                n++;
            }
            int thr = 1;
            rb_cond_int(c, RB_CF_COUNT, &thr);
            if (rb_debug_enabled("RB_MOVE_DEBUG"))
                fprintf(stderr, "[COND_ACT_THIS_TURN] hist=%d member_only=%d n=%d thr=%d res=%d\n",
                        g->cards_activated_this_turn.n, filter_by_member, n, thr, n >= thr);
            return n >= thr;
        }
    }
    /* location.rs:769-782 -- the 「〜がすべて『X』」 marker is also emitted on a
       LOCATION branch (PL!-pb2-037-L's Printemps leg), and Rust honours it here
       as well as in the Group evaluator. Without this the marker was silently
       dropped on that variant and 「すべて」 degraded to "at least one", so a
       reveal of one Printemps plus one BiBi member wrongly qualified.
       Only the FIELD is honoured (Rust get_all_members), not the 「のみ」 text
       heuristic the Group caller adds, and only over Rust's four zones. */
    if (rb_cond_str(c, RB_CF_LOCATION)) {
        int am = eval_all_members(ctx, c, loc, 0, 0, 1);
        if (am >= 0) return am;
    }
    int yell_trigger = 0;
    rb_cond_bool(c, RB_CF_YELL_TRIGGER, &yell_trigger);
    int yell_negation = 0;
    rb_cond_bool(c, RB_CF_NEGATION, &yell_negation);
    if (yell_trigger && rb_debug_enabled("RB_MOVE_DEBUG"))
        fprintf(stderr, "[YELL_COND] host=%d loc=%s occurred=%d revealed=%d property=%s negation=%d\n",
                host_cid, loc, g->yell_occurred, g->revealed.n,
                rb_cond_str(c, RB_CF_CARD_PROPERTY) ? rb_cond_str(c, RB_CF_CARD_PROPERTY) : "-",
                yell_negation);
    /* Rust has this gate only in evaluate_location_condition (plain presence /
       property scans). A counted `card_count_condition` routes to
       evaluate_card_count_condition, which ignores yell_trigger entirely (the
       media-verification cards carry yell_trigger AND count on the same
       condition and are meant to evaluate the revealed set in a direct
       context too). Gate only the plain-location arms. */
    if (yell_trigger && !g->yell_occurred && !has_count && !old_movement && !new_movement) return 0;
    /* Rust card.rs:evaluate_location_condition runs its predicate chain in a
       fixed order (card.rs:758-789) and RETURNS FALSE at the first failure:
         check_heart_type_all -> check_heart_colors -> check_card_property
         -> check_baton_touch -> check_aggregate_total -> check_ability_filter
         -> check_distinct_names -> check_no_excess_heart
       Two of those are wired here. check_heart_colors used to be defined but
       never called, which is what let PL!N-bp5-026-L's six-colour gate
       degenerate into "is any member on stage". Both are given the RAW
       `location` string (not the "stage" default above) because that is what
       Rust passes: `get_location().unwrap_or("")` at card.rs:747, and both
       predicates short-circuit to true on a zone that is not the stage.

       check_aggregate_total is the third, and the one this file's
       eval_condition_inner_host short-circuit at card.rs:510-521 deliberately
       SKIPS for a stage condition: that guard only fires for a zone that is
       not the stage, so the stage arm of check_aggregate_total (card.rs:538-593
       — the 「ハートの総数がN以上」 sum and the BLADE total) was unreachable and a
       stage aggregate-total condition fell through to a plain card COUNT.
       parity_blades2 F (q148, PL!-bp3-023-L:
       location stage / card_type member_card / aggregate total / count 10 / >=)
       measured that as "0 proves the aggregate never reaches blade at all".
       Rust returns `Some(res)` and therefore DECIDES the condition, so the
       verdict is returned here too — after card_property, before the counting
       arms below, matching card.rs:804-807. loc_raw, not the "stage" default,
       because `get_location().unwrap_or("")` is what card.rs:735-747 passes. */
    /* card.rs:788 — check_heart_type_all is the FIRST predicate of the chain,
       ahead of check_heart_colors. It carries its own `negation` handling
       (predicates.rs:41-60) and condition.rs:648 exempts exactly this shape
       from the outer fold, so the two cancel. It was defined, exported and
       never called, which is why the negated 「そのメンバーがハートを持たない
       場合」 (card 1239) never ran at all. */
    { int ht_neg = 0; rb_cond_bool(c, RB_CF_NEGATION, &ht_neg);
      if (!rb_check_heart_type_all(g, actor, c, ht_neg)) return 0; }
    if (!rb_check_heart_colors(g, actor, c)) return 0;
    if (rb_cond_str(c, RB_CF_CARD_PROPERTY)) {
        /* Rust treats card_property as ONE term of CardFilter::matches inside
           the count (location.rs:1525-1559 filter chain), never as the whole
           verdict. Returning the predicate here made any count look satisfied
           whenever ANY card in the zone carried the property: ONE scoring μ's
           card satisfied 「2枚以上」 (parity_zone_source A; the alternative
           branch then overwrote the +1 with +2). */
        const char *prop = rb_cond_str(c, RB_CF_CARD_PROPERTY);
        int pneg = 0; rb_cond_bool(c, RB_CF_NEGATION, &pneg);
        const char *pct = rb_cond_str(c, RB_CF_CARD_TYPE);
        const char *pgrp = rb_cond_str(c, RB_CF_GROUP);
        const CondValue *pgv = rb_cond_val(c, RB_CF_GROUP_NAMES);
        if (pgv && pgv->tag == RB_TAG_ARRAY && pgv->arr_n > 0 && pgv->arr[0].tag == RB_TAG_STR)
            pgrp = pgv->arr[0].s;
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, pids, RB_MAX_ZONE);
        if (!pids) return 0;
#else
        int pids[RB_MAX_ZONE];
#endif
        int pn = zone_ids_cond(g, target_player_idx(actor, c), c, loc, pids, RB_MAX_ZONE);
        int plcl = 0, has_plcl = rb_cond_int(c, RB_CF_COST_LIMIT, &plcl);
        const char *plcop = rb_cond_str(c, RB_CF_COST_LIMIT_OPERATOR);
        const char *pchars = rb_cond_str(c, RB_CF_CHARACTERS);
        int pmatch = 0;
        /* location.rs:69-76 -- for the revealed pool the stage-wide blade
           colour override is the fallback for a card without its own. Rust
           cheer.rs:33-44: first non-empty stage slot that carries one. */
        int stage_override = -1;
        if (loc_kind == RB_CORE_ZONE_REVEALED_CARDS) {
            const RbPlayer *SP = &g->p[target_player_idx(actor, c)];
            for (int q = 0; q < RB_STAGE_SIZE; q++) {
                int scid = SP->stage[q];
                if (scid == RB_EMPTY_SLOT) continue;
                int ov = rb_mods_get_blade_type((RbMods *)&g->mods, scid);
                if (ov >= 0) { stage_override = ov; break; }
            }
        }
        if (rb_debug_enabled("RB_MOVE_DEBUG"))
            fprintf(stderr, "[CARD_PROP] loc=%s n=%d ct=%s grp=%s prop=%s neg=%d\n",
                    loc ? loc : "-", pn, pct ? pct : "-", pgrp ? pgrp : "-",
                    prop ? prop : "-", pneg);
        for (int pi = 0; pi < pn; pi++) {
            int pcid = pids[pi];
            if (pct && !card_matches_card_type_filter(pcid, pct)) continue;
            if (pgrp && !rb_card_matches_group_str(pcid, pgrp)) continue;
            if (has_plcl) {
                /* Condition context reads the EFFECTIVE cost (Q304): the old
                   printed + total-modifier sum double-counted a set override
                   (SET 15->10 read 15+10=25 and passed 「コスト15以上」). */
                int peff = rb_mods_effective_cost(g, pcid,
                                                  cond_card_printed_cost(g, pcid));
                if (!compare_counts_op(plcop, peff, plcl)) continue;
            }
            if (pchars && *pchars) {
                const char *pnm[1] = { pchars };
                if (!rb_card_matches_characters(pcid, pnm, 1)) continue;
            }
            /* The same per-candidate conjunction check_card_property applies
               (card.rs:234-237): original_value/blade_limit, original heart
               total and heart_type all reject the candidate. */
            if (!cond_check_original_blade_filter(g, c, pcid) ||
                !cond_check_original_heart_filter(g, c, pcid) ||
                !cond_heart_type_all_per_card(g, c, pcid)) continue;
            Card pcc;
            const Card *pcard = rb_decode_card_by_index((uint32_t)pcid, &pcc) ? &pcc : NULL;
            int pok = rb_check_card_property(prop, pneg, pcard);
            /* location.rs:127-147 -- has_all_blade ALSO requires the effective
               blade colour not to be a concrete recolour (Q192: ALL heart is
               not ALL blade). Per-card override first, then the stage-wide one. */
            if (pok && prop && !strcmp(prop, "has_all_blade") &&
                loc_kind == RB_CORE_ZONE_REVEALED_CARDS) {
                int ov = rb_mods_get_blade_type((RbMods *)&g->mods, pcid);
                if (ov < 0) ov = stage_override;
                if (ov >= RB_HEART_RED && ov <= RB_HEART_ORANGE) pok = 0;
            }
            if (pcard) rb_free_card(&pcc);
            if (pok) pmatch++;
        }
        if (has_count) {
            /* The counted form: card_property is ONE filter term, so the count
               is the number of candidates that pass it (parity_zone_source A).
               NEGATION is a per-candidate term too (card.rs / location.rs:1525-
               1559 filter chain: HasBladeHeart + negation accepts a card
               WITHOUT a blade heart), so it must not fall back to the
               whole-zone predicate: that answered "no card carries it" and
               turned ONE no-blade member into a satisfied 「2枚以上」. */
            const char *pop = rb_cond_str(c, RB_CF_OPERATOR);
            int passed = eval_operator(pmatch, pop, cnt_thr);
            RbAbDebug pdbg;
            rb_abdebug_init(&pdbg);
            rb_abdebug_condition(&pdbg, c, pmatch, cnt_thr, passed);
            return passed;
        }
        /* Existence form (and every negated form) is Rust's whole-zone
           predicate, check_card_property: SOME card matches a positive clause,
           NO card matches a negated one, and an empty check set answers true. */
        return check_card_property(ctx, c, loc);
    }
    /* The ctx-carrying twin: the deck arm of check_aggregate_total sums
       ctx.moved_cards (「これによりデッキの下に置いた…」), and the wrapper
       rb_check_aggregate_total rebuilds an EMPTY ctx, so it lost the moved
       batch and fell through to a plain zone count (PR037 8 hearts passed
       「12以上」). */
    { int agg_res = check_aggregate_total_at(ctx, c, NULL);
      if (agg_res >= 0) return agg_res; }
    /* location.rs:784-810 routes EVERY two-zone `locations` condition through
       evaluate_multi_location_condition (after the target both/either special
       cases), not only the distinct ones. The C had the distinct arm only (in
       the comparison evaluator), so a plain 「ライブカード置き場か成功ライブ
       カード置き場にあり」 (any_location + self_target) was evaluated against
       locations[0] alone. */
    {
        int any_location_field = 0;
        rb_cond_bool(c, RB_CF_ANY_LOCATION, &any_location_field);
        const CondValue *locs = rb_cond_val(c, RB_CF_LOCATIONS);
        /* location.rs:784-810 routes EVERY condition naming two or more
           locations to evaluate_multi_location_condition (after the
           both/either special cases); the C required `any_location`, so a
           plain multi-zone distinct-name clause was evaluated against
           locations[0] alone. */
        if (locs && locs->tag == RB_TAG_ARRAY && locs->arr_n >= 2)
            return eval_multi_location(ctx, c);
        if (any_location_field && locs && locs->tag == RB_TAG_ARRAY && locs->arr_n > 0)
            return eval_multi_location(ctx, c);
    }
    int pl = target_player_idx(actor, c);
    /* card_count.rs:520-543 -- the CROSS-POSITION pair requirement. When
       `position` AND `position_compare` are both set each named area must hold
       a member matching the per-card filters (blade_limit, by EQUALITY:
       `c.blade == lim`, the operator is not read here). Before this arm the C
       ignored both fields in the count path (they only reached check_self),
       so 「右サイドエリアと左サイドエリアに、元々持つブレードの数が2つの
       メンバーがいるかぎり」 counted any 2 stage members: PL!-bp6-009-R's
       +1 fired with a 3-blade member beside Niko and vanished when the board
       was exactly right. */
    {
        const char *pos_pair = rb_cond_str(c, RB_CF_POSITION);
        const char *pos_cmp = rb_cond_str(c, RB_CF_POSITION_COMPARE);
        if (pos_pair && pos_cmp) {
            int i1 = stage_index_of_position(pos_pair);
            int i2 = stage_index_of_position(pos_cmp);
            if (i1 < 0 || i2 < 0) return 0;
            for (int slot = 0; slot < 2; slot++) {
                int cid = g->p[pl].stage[slot ? i2 : i1];
                if (cid == RB_EMPTY_SLOT) return 0;
                Card cc;
                if (!rb_decode_card_by_index((uint32_t)cid, &cc)) return 0;
                int is_member = cond_card_is_member(&cc);
                int blade = cc.blade;
                rb_free_card(&cc);
                if (!is_member) return 0;
                int lim = 0;
                if (rb_cond_int(c, RB_CF_BLADE_LIMIT, &lim) && blade != lim) return 0;
            }
            return 1;
        }
    }
    const char *ctype = rb_cond_str(c, RB_CF_CARD_TYPE);
    const char *state = rb_cond_str(c, RB_CF_STATE);
    const char *temporal = rb_cond_str(c, RB_CF_TEMPORAL);
    /* Rule 10.2.2.1: a refresh happens when the main deck is empty and the
       waitroom holds cards; deck_refreshed_this_turn records it for the turn. */
    if (temporal && !strcmp(temporal, "this_turn") &&
        (loc_kind == RB_CORE_ZONE_DECK))
        return g->p[pl].deck_refreshed_this_turn;
    /* group_names / group filter (mirrors Rust CardFilter.group_names substring match) */
    const char *group = rb_cond_str(c, RB_CF_GROUP);
    const CondValue *gv = rb_cond_val(c, RB_CF_GROUP_NAMES);
    if (gv && gv->tag == RB_TAG_ARRAY && gv->arr_n>0 && gv->arr[0].tag==RB_TAG_STR) group = gv->arr[0].s;
    /* group_reference=="same_group_name" overrides the filter group with the
       ACTIVATING card's own group (card.rs: `group_override`).
       card.rs:872-880 takes `c.group` — the SERIES-DERIVED group, not the
       unit. The C used to read the RAW `group` record index here, which is the
       empty string for all 2,639 cards, so the guard below never fired and
       every 「同じグループ名のメンバー」 filter degraded into "no filter at
       all": PL!S-PR-040-PR (国木田花丸, series ラブライブ！サンシャイン!!
       → group "Aqours") granted heart01/heart04 off three revealed μ's
       members. rb_card_group_name() is the same derivation card_binary.rs
       :153-174 performs. */
    const char *gref = rb_cond_str(c, RB_CF_GROUP_REFERENCE);
    int have_hostc = 0;
    if (gref && !strcmp(gref, "same_group_name") && host_cid >= 0) {
        const char *hg = rb_card_group_name(host_cid);
        if (hg && *hg) group = hg;
        have_hostc = 1;
    }
    /* exclude_self: drop the activating card from the match set.
     *
     * Rust `filter.exclude_self = self.activating_card_id`
     * (ability/condition/card.rs:988), and `activating_card_id` is built as
     * `game_state.activating_card` (ability/condition.rs:94) — it is NEVER the
     * host card. The C read `host_cid`, which is the CALLER's card: for
     * an ability's condition check uses whatever card the ability is attached
     * to, and `rb_eval_condition` passes -1.
     * Those three differ whenever the condition is evaluated for a card other
     * than the activating one (every constant scan re-points `activating_card`
     * at the constant's own host before evaluating, so the two usually agree
     * there) — but a live-card condition read off a stage member's ability
     * while a DIFFERENT card is activating excluded the wrong card, so
     * 「自分以外のメンバー」 counted the activating card in and excluded the
     * card the ability actually belongs to.
     *
     * `host_cid` is retained as the FALLBACK for the shapes where Rust has no
     * activating card at all (g->activating_card < 0): excluding nothing is the
     * faithful answer there, and the old host-based behaviour was the only
     * thing keeping `exclude_self` from degenerating into a no-op on the
     * constant-scan path where neither is set. */
    int excl = 0; rb_cond_bool(c, RB_CF_EXCLUDE_SELF, &excl);
    int exclude_cid = -1;
    if (excl) {
        if (g->activating_card >= 0)      exclude_cid = g->activating_card;
        else if (host_cid >= 0)           exclude_cid = host_cid;
    }
    /* `unit: "types"` counts DISTINCT heart colours, not cards. Rust gates this
       on the stage specifically (card.rs:2440-2441), and only when NO card_type
       or group filter is present — the filter arms above take precedence there
       too, because Rust resolves those through resolve_zone_card_count. */
    const char *unit = rb_cond_str(c, RB_CF_UNIT);
    /* card_count.rs:100-176 handles `unit: types` for the revealed pool as
       well as the stage; the C only did the stage, so Q271's
       card_count{unit:"types", location:"revealed_cards"} fell through to the
       plain card count and three blade-only lives read as "3 types". */
    int unit_is_types = (unit && !strcmp(unit, "types")) &&
                        (loc_kind == RB_CORE_ZONE_STAGE || loc_kind == RB_CORE_ZONE_REVEALED_CARDS);
    /* card_count.rs:139: a named heart colour + heart_source "blade" in the
       revealed pool counts blade-heart HOLDERS (see the helper). */
    const char *heart_source = rb_cond_str(c, RB_CF_HEART_SOURCE);
    int heart_source_blade = (heart_source && !strcmp(heart_source, "blade"));
    int hc_probe[RB_MAX_HEARTS];
    int n_hc_probe = cond_heart_colors(c, hc_probe, RB_MAX_HEARTS);
    int actual = 0;
    /* cost_limit / cost_limit_operator filter every counted card
       (card_count.rs:58-71 -> matching_card_ids -> util.rs:1095-1116). */
    int cost_limit = 0;
    int has_cost_limit = rb_cond_int(c, RB_CF_COST_LIMIT, &cost_limit);
    const char *cost_op = has_cost_limit ? rb_cond_str(c, RB_CF_COST_LIMIT_OPERATOR) : NULL;
    /* card_count.rs:590-622 member_has_resource_under: count occupied stage
       slots whose under-cards include the wanted card type. The C had NO
       handling at all, so the clause fell through to the plain stage count --
       PL!N-bp5-013-N's 0-energy control arm still granted heart01 because any
       stage member satisfied "count >= 1". resource_type defaults to
       energy_card; live_card is the only other arm Rust maps. */
    int member_has_under = 0; rb_cond_bool(c, RB_CF_MEMBER_HAS_RESOURCE_UNDER, &member_has_under);
    int baton_filter = 0; rb_cond_bool(c, RB_CF_BATON_TOUCH_TRIGGER, &baton_filter);
    if (member_has_under) {
        const char *rt = rb_cond_str(c, RB_CF_RESOURCE_TYPE);
        const char *want = rb_effect_card_type_is(rt, RB_ECT_LIVE_CARD)
            ? rb_effect_card_type_as_str(RB_ECT_LIVE_CARD)
            : rb_effect_card_type_as_str(RB_ECT_ENERGY_CARD);
        int n = 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++) {
            if (g->p[pl].stage[i] == RB_EMPTY_SLOT) continue;
            for (int k = 0; k < g->p[pl].under_cards[i].n; k++)
                if (card_matches_card_type_filter(g->p[pl].under_cards[i].v[k], want)) {
                    n++;
                    break;
                }
        }
        actual = n;
    } else if (baton_filter && loc_kind == RB_CORE_ZONE_STAGE) {
        int min_baton = 0;
        rb_cond_int(c, RB_CF_MIN_BATON_TOUCH_COUNT, &min_baton);
        int baton_count = pl ? g->baton_touch_count_p2 : g->baton_touch_count_p1;
        if (baton_count < min_baton) {
            actual = 0;
        } else {
            for (int i = 0; i < RB_STAGE_SIZE; i++) {
                int cid = g->p[pl].stage[i];
                if (cid == RB_EMPTY_SLOT || cid == exclude_cid) continue;
                int arrived = 0;
                for (int j = 0; j < g->n_baton_touch_arriving_card_ids; j++) {
                    if (g->baton_touch_arriving_card_ids[j] == cid) {
                        arrived = 1;
                        break;
                    }
                }
                if (!arrived) continue;
                if (ctype && !card_matches_card_type_filter(cid, ctype)) continue;
                if (group && !rb_card_matches_group_str(cid, group)) continue;
                actual++;
            }
        }
    }
    else if (resource_both_hand_or_energy(g, c))
        actual = !strcmp(rb_cond_str(c, RB_CF_RESOURCE_TYPE), "hand_count")
                     ? g->p[0].hand.n + g->p[1].hand.n
                     : g->p[0].energy.n + g->p[1].energy.n;
    else if (unit_is_types) actual = count_distinct_heart_types_req(g, pl, loc, c);
    else if (loc_kind == RB_CORE_ZONE_REVEALED_CARDS && heart_source_blade && n_hc_probe > 0)
        actual = count_revealed_blade_holders(g, pl, c);
    else if (ctype || group) actual = zone_count_filtered_ex(g, pl, loc, ctype, group, exclude_cid, has_cost_limit, cost_limit, cost_op, state, c);
    else if (distinct) actual = count_distinct_in_zone(g, pl, loc);
    else if (exclude_cid >= 0) actual = zone_count_filtered_ex(g, pl, loc, NULL, NULL, exclude_cid, has_cost_limit, cost_limit, cost_op, state, c);
    else if (loc_kind == RB_CORE_ZONE_EMPTY_AREA) actual = count_in_zone(g, pl, loc);
    else if (has_cost_limit) actual = zone_count_filtered_ex(g, pl, loc, NULL, NULL, -1, has_cost_limit, cost_limit, cost_op, state, c);
    else {
        /* A characters list or card_names is a per-card filter even with no
           other term (location.rs:1128-1135, filter.rs:518-520), so it must
           not fall into the raw count. */
        const CondValue *chv = rb_cond_val(c, RB_CF_CHARACTERS);
        const CondValue *cnm = rb_cond_val(c, RB_CF_CARD_NAMES);
        if ((chv && chv->tag == RB_TAG_ARRAY && chv->arr_n > 0) ||
            (cnm && cnm->tag == RB_TAG_ARRAY && cnm->arr_n > 0)) {
            actual = zone_count_filtered_ex(g, pl, loc, NULL, NULL, -1, 0, 0, NULL, NULL, c);
        } else {
        /* Unfiltered count still honours count_as_multiple weights
           (card_count.rs:41-52 routes every path through count_zone_filtered). */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, wids, RB_MAX_ZONE);
        if (!wids) return 0;
#else
        int wids[RB_MAX_ZONE];
#endif
        int wn = zone_ids_cond(g, pl, c, loc, wids, RB_MAX_ZONE);
        if (wn > 0) {
            actual = 0;
            for (int wi = 0; wi < wn; wi++)
                actual += (int)rb_mods_count_as_multiple_weight(g, wids[wi], -1);
        } else actual = count_in_zone(g, pl, loc);
        }
    }
    (void)have_hostc;
    /* 「自分か相手のステージ」: target="either"/"both" must scan BOTH seats.
       target_player_idx collapses either to the actor ("both handled by
       caller"), and no caller handled it, so a cost-13+ member on the
       OPPONENT stage never satisfied PL!S-PR-029-PR's constant.
       Rust: either compares the two sides per side (location.rs:1142-1160);
       both CONCATENATES both seats' zone cards and counts them ONCE
       (location.rs:1048-1055), which for a per-card filter is the SUM -- the
       old `min` required EACH side to reach the threshold and made
       「6 members across both stages」 fail at 3+3. */
    {
        int tgt_kind = rb_target_player_from_str(rb_cond_str(c, RB_CF_TARGET));
        if ((tgt_kind == RB_TARGET_EITHER || tgt_kind == RB_TARGET_BOTH) &&
            !resource_both_hand_or_energy(g, c)) {
            /* location.rs:977-981 -- target both + comparison_type equality
               compares the two seats' counts with the given operator, instead
               of counting them as one pool. PL!N-bp5-007: "both success counts
               are 0" is EQUAL and must pass. */
            if (tgt_kind == RB_TARGET_BOTH && cmp_type_kind == RB_CCT_EQUALITY)
                return eval_operator(get_count_for_target(ctx, c, "self"),
                                     rb_cond_str(c, RB_CF_OPERATOR),
                                     get_count_for_target(ctx, c, "opponent"));
            int a0 = zone_count_filtered_ex(g, 0, loc, ctype, group, exclude_cid,
                                            has_cost_limit, cost_limit, cost_op, state, c);
            int a1 = zone_count_filtered_ex(g, 1, loc, ctype, group, exclude_cid,
                                            has_cost_limit, cost_limit, cost_op, state, c);
            if (tgt_kind == RB_TARGET_EITHER) actual = (a0 > a1) ? a0 : a1;
            else                              actual = a0 + a1;
        }
    }

    /* location.rs:983-1015 -- reference_card equality. The zone count is
       matched by CARD NAME against the previously selected card, then compared
       with the condition's count (default 1). The C carried `reference_card`
       in the decoded tree but had no arm reading it, so
       「それと同じカード名のカードが自分の成功ライブカード置き場にある場合」
       degenerated into a plain existence count and passed for ANY live card
       (parity_characterization_extra §E mifune_different_name: heart04 was
       granted with a different-name card in the success zone). Rust's
       `chosen` constituent-name path (Q359) has no C record, so this is the
       full-name_key fallback arm (location.rs:1002-1006). */
    {
        const char *ref  = rb_cond_str(c, RB_CF_REFERENCE_CARD);
        if (ref && !strcmp(ref, "previous_selected") &&
            cmp_type_kind == RB_CCT_EQUALITY) {
            if (g->n_selected_cards <= 0) return 0;
            int sel = g->selected_cards[g->n_selected_cards - 1];
            uint16_t want_name;
            Card sc;
            memset(&sc, 0, sizeof sc);
            if (!rb_decode_card_by_index((uint32_t)sel, &sc)) return 0;
            want_name = sc.name_idx;
            rb_free_card(&sc);
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
            if (!ids) return 0;
#else
            int ids[RB_MAX_ZONE];
#endif
            int n_ids = zone_ids_cond(g, pl, c, loc, ids, RB_MAX_ZONE);
            int matching = 0;
            for (int i = 0; i < n_ids; i++) {
                Card cc;
                memset(&cc, 0, sizeof cc);
                if (!rb_decode_card_by_index((uint32_t)ids[i], &cc)) continue;
                if (cc.name_idx == want_name) matching++;
                rb_free_card(&cc);
            }
            int required = 1;
            rb_cond_int(c, RB_CF_COUNT, &required);
            return matching >= required;
        }
    }

    /* Rust card.rs:782-785 — check_distinct_names runs AFTER the zone filters
       and BEFORE the count comparison, and a failure returns false outright.
       Same raw-location argument as above. */
    if (!check_distinct_names(ctx, c, rb_cond_str(c, RB_CF_LOCATION))) return 0;

    /* location.rs:934-941 -- all=true with NO operator and NO count on the
       stage is the heart superlative (「ほかのすべてのメンバーより多くの
       ハートを持つ」), not a plain existence count. The generic tail answered
       "some other member exists", which made the PL!N-bp5-002-R constant fire
       iff anyone else was staged (and never when alone). */
    {
        int raw_loc_kind = rb_cond_zone_from_str(rb_cond_str(c, RB_CF_LOCATION));
        if (cond_truthy_field(c, "all") && !rb_cond_str(c, RB_CF_OPERATOR) && !has_count &&
            raw_loc_kind == RB_CORE_ZONE_STAGE) {
            int ttk = rb_cond_target_kind(rb_cond_str(c, RB_CF_TARGET));
            int sck = rb_target_player_from_str(rb_cond_str(c, RB_CF_SCOPE));
            int is_both = ttk == RB_TARGET_BOTH ||
                          (ttk == RB_TARGET_SELF && sck == RB_TARGET_BOTH);
            return eval_heart_greater_than_all(ctx, c, is_both);
        }
    }

    /* location.rs:1164-1200 -- for the revealed pool, the named heart colours
       must be COLLECTIVELY present across the cards that pass the filter
       (card_type + group_names + characters), not merely "some revealed card
       exists". The C had only the stage form of this predicate
       (rb_check_heart_colors, which returns true for any non-stage location),
       so VIVID WORLD's 「エールにより公開された自分の『虹ヶ咲』のメンバー
       カードが持つハートの中に heart01..heart06 がある場合」 scored off a
       subset missing heart06, and off a non-虹ヶ咲 card supplying it. */
    if (loc_kind == RB_CORE_ZONE_REVEALED_CARDS && !has_count &&
        !(unit && !strcmp(unit, "types")) &&
        !(rb_cond_str(c, RB_CF_HEART_SOURCE) && !strcmp(rb_cond_str(c, RB_CF_HEART_SOURCE), "blade"))) {
        int hc[RB_MAX_HEARTS];
        int nhc = cond_heart_colors(c, hc, RB_MAX_HEARTS);
        int has00 = 0;
        for (int k = 0; k < nhc; k++) if (hc[k] == RB_HEART_PINK) has00 = 1;
        if (nhc > 0 && !has00) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, rids, RB_MAX_ZONE);
            if (!rids) return 0;
#else
            int rids[RB_MAX_ZONE];
#endif
            int rn = zone_ids_cond(g, pl, c, loc, rids, RB_MAX_ZONE);
            const CondValue *rchv = rb_cond_val(c, RB_CF_CHARACTERS);
            const char *rnames[16]; int rn_names = 0;
            if (rchv && rchv->tag == RB_TAG_ARRAY)
                for (uint32_t k = 0; k < rchv->arr_n && rn_names < 16; k++)
                    if (rchv->arr[k].tag == RB_TAG_STR && rchv->arr[k].s)
                        rnames[rn_names++] = rchv->arr[k].s;
            for (int k = 0; k < nhc; k++) {
                int found = 0;
                for (int i = 0; i < rn && !found; i++) {
                    int cid = rids[i];
                    if (cid < 0) continue;
                    if (ctype && !card_matches_card_type_filter(cid, ctype)) continue;
                    if (group && !rb_card_matches_group_str(cid, group)) continue;
                    if (rn_names > 0 && !rb_card_matches_characters(cid, rnames, rn_names)) continue;
                    Card cc;
                    if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
                    if (card_base_has_colour(&cc, hc[k])) found = 1;
                    rb_free_card(&cc);
                }
                if (!found) return 0;
            }
        }
    }

    /* location.rs:880-908 -- two-sided count differential: 「エールにより公開された
       自分のカードの枚数が、相手がエールによって公開したカードの枚数より少ない場合」
       (渡辺曜 PL!S-bp3-005-R, ruling Q153). Both operands are the two seats'
       yell-reveal buffers, NOT the shared revealed_cards pool; comparison_target
       =opponent with no count is the signal. Rust resolves "self" from the ctx
       self player (C: actor) and "opponent" as the other seat, independent of
       the condition's `target` field. */
    if (!has_count &&
        rb_target_player_from_str(rb_cond_str(c, RB_CF_COMPARISON_TARGET)) == RB_TARGET_OPPONENT) {
        int self_count = (actor == 1) ? g->n_player2_cheer_revealed_cards
                                      : g->n_player1_cheer_revealed_cards;
        int opp_count  = (actor == 1) ? g->n_player1_cheer_revealed_cards
                                      : g->n_player2_cheer_revealed_cards;
        if (rb_debug_enabled("RB_MOVE_DEBUG"))
            fprintf(stderr, "[LOC_COND] two-sided differential self=%d opponent=%d op='%s' loc='%s'\n",
                    self_count, opp_count,
                    rb_cond_str(c, RB_CF_OPERATOR) ? rb_cond_str(c, RB_CF_OPERATOR) : "(null)",
                    loc ? loc : "-");
        return eval_operator(self_count, rb_cond_str(c, RB_CF_OPERATOR), opp_count);
    }

    /* 'all' flag means require all slots filled etc. For now treat as count check */
    if (has_count) {
        /* location.rs:1098-1106 / predicates.rs:167-174 member_count_operator:
           when original_value=true WITHOUT a blade_limit, the condition
           operator belongs to the PER-CARD heart comparison applied by
           cond_check_original_heart_filter; the outer member-count clause is a
           plain existence/count threshold -> ">=". Reusing ">" for the outer
           count demanded N+1 boosted members instead of N. */
        const char *op = rb_cond_str(c, RB_CF_OPERATOR);
        if (cond_truthy_field(c, "original_value") && !rb_cond_val(c, RB_CF_BLADE_LIMIT))
            op = ">=";
        else if (!op)
            op = (cnt_thr == 0) ? "==" : ">=";
        if (rb_debug_enabled("RB_MOVE_DEBUG") && resource_both_hand_or_energy(g, c))
            fprintf(stderr, "[RES_BOTH] actual=%d op='%s' thr=%d\n",
                    actual, op ? op : "(null)", cnt_thr);
        /* card_count.rs:751-777 evaluate_card_count_comparison_target: when
           `comparison_target` names the other seat the threshold is THAT seat's
           count PLUS `count` -- 「自分のエネルギーが相手より2枚以上多い」 is
           self >= opp + 2, not self >= 2. The offset applies only when the two
           seats actually differ (ct=opponent, or ct=self with target=opponent);
           a same-seat pair like PL!S-PR-040-PR's target=self /
           comparison_target=self is the plain threshold (:793-798). */
        int cmp_tgt_kind = rb_target_player_from_str(rb_cond_str(c, RB_CF_COMPARISON_TARGET));
        int cnt_tgt_kind = rb_cond_target_kind(rb_cond_str(c, RB_CF_TARGET));
        int seats_differ = cmp_tgt_kind == RB_TARGET_OPPONENT ||
            (cmp_tgt_kind == RB_TARGET_SELF && cnt_tgt_kind == RB_TARGET_OPPONENT);
        int rhs = cnt_thr;
        if (seats_differ)
            /* card_count.rs:763-790: count the comparison target's cards in the
               same location + offset, not comparison_target_count (which falls
               back to RB_CF_COUNT when comparison_target=="self" with no
               resource_type). */
            rhs = get_count_for_target(ctx, c, rb_cond_str(c, RB_CF_COMPARISON_TARGET)) + cnt_thr;
        int passed = eval_operator(actual, op, rhs);
        /* card_count.rs:663-712 -- `same_name: true` requires, ON TOP of the
           count threshold, that at least two counted cards share a constituent
           name. The C had no same_name arm at all, so エターナライズ's 虹ヶ咲
           pair with two DIFFERENT names still got the heart00 -3 reduction
           (int_extra B_t4/B_t7). */
        if (passed && cond_truthy_field(c, "same_name")) {
            int base_pl = target_player_idx(actor, c);
            int scan_both = rb_target_player_from_str(rb_cond_str(c, RB_CF_TARGET)) == RB_TARGET_BOTH;
            const char *st = rb_cond_str(c, RB_CF_STATE);
            uint32_t seen[18]; int nseen = 0; int dup = 0;
            for (int s = 0; s < RB_STAGE_SIZE * 2 && !dup; s++) {
                int sl = s % RB_STAGE_SIZE;
                int sp = (s < RB_STAGE_SIZE) ? base_pl : (1 - base_pl);
                if (s >= RB_STAGE_SIZE && !scan_both) break;
                int cid = g->p[sp].stage[sl];
                if (cid == RB_EMPTY_SLOT) continue;
                if (st && *st && !rb_orientation_matches_state(
                        rb_mods_get_orientation((RbMods *)&g->mods, cid), st))
                    continue;
                char names[192];
                int ncnt = rb_card_get_card_names(cid, names, sizeof names);
                const char *nm = names;
                for (int k = 0; k < ncnt; k++) {
                    uint32_t h = 2166136261u;
                    for (const unsigned char *p = (const unsigned char *)nm; *p; p++)
                        h = (h ^ (uint32_t)*p) * 16777619u;
                    for (int q = 0; q < nseen; q++)
                        if (seen[q] == h) { dup = 1; break; }
                    if (dup) break;
                    if (nseen < 18) seen[nseen++] = h;
                    nm += strlen(nm) + 1;
                }
            }
            if (!dup) passed = 0;
        }
        if (cond_truthy_field(c, "original_value") && rb_debug_enabled("RB_MOVE_DEBUG"))
            fprintf(stderr, "[ORIG_LOC] host=%d actual=%d op='%s' thr=%d passed=%d ct='%s' loc='%s' stage=[%d %d %d]\n",
                    host_cid, actual, op ? op : ">=", cnt_thr, passed,
                    ctype ? ctype : "-", loc ? loc : "-",
                    g->p[target_player_idx(actor, c)].stage[0],
                    g->p[target_player_idx(actor, c)].stage[1],
                    g->p[target_player_idx(actor, c)].stage[2]);
        /* condition/card.rs:2594-2595 — `dbg.condition(condition, actual, count,
           passed)`, at the single convergence point of Rust's
           evaluate_card_count_condition. This function IS that twin (it also
           carries Rust's check_self early return at :2400-2402 and the
           `count = get_count().unwrap_or(1)` default at :2409), so the call
           lands on the same verdict Rust reports. */
        RbAbDebug dbg;
        rb_abdebug_init(&dbg);
        rb_abdebug_condition(&dbg, c, actual, cnt_thr, passed);
        return passed;
    }
    /* no count: just existence */
    return actual > 0;
}
