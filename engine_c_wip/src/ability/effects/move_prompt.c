/* move_prompt.c -- card-selection prompt construction and filters
   Split from move.c (R3). Behaviour-preserving extraction. */

#include "rabuka_internal.h"
#include "move_internal.h"
#include <string.h>
#include <stdlib.h>
#include <stdio.h>

/* ── prompt_carry_resume_context ──
 * Port of the tail of Rust AbilityResolver::prompt_card_selection
 * (engine/src/ability/move_cards/selection.rs:31-49).
 *
 * The prompt is not self-contained: the ANSWER carries indices, and the answer
 * handler has to map them back through the SAME zone + filter the prompt was
 * built from, and then move them to the effect's destination. Rust parks all of
 * that on the Choice itself:
 *     .card_type(..) .cost_limit(..) .cost_total(..) .group(..)
 *     .characters(..) .target_player_id(..) .filtered_indices(..)
 *     .destination(effect.destination) .discard_remaining(..)       (:34-46)
 * and then `self.in_flight.execution_context =
 *      ExecutionContext::SingleEffect { effect_index: 0 }`              (:49)
 * so the resuming handler still knows WHICH effect asked.
 *
 * The C prompt carried only card_type / group_names / target, and parked a
 * resume context for `looked_at` ONLY. So a `hand` or `discard` SelectCard
 * answer arrived with:
 *   - no destination. `rb_resolver_handle_discard_selection` (choice.c:2271
 *     and :2315) resolves it as
 *     `resume_move_destination ? : pending.target ? : "hand"`, and
 *     `pending.target` holds the SEAT ("self" / "opponent"), never a zone, so
 *     the picked card was pushed into a zone literally named "self";
 *   - no cost_limit / cost_total / characters, so the answer could not re-apply
 *     the prompt's own filter;
 *   - no resume context, so `queue.resume_eff` stayed NULL and the
 *     `rb_resolver_resume_eff(g)->destination` fallback those two lines already
 *     guard on could never fire, and the producing effect could not be re-read.
 * That is why only the looked_at family ever completed.
 *
 * The pending-choice continuation route deliberately gets NO new value here. The C dispatch in
 * rb_resume_with_choice_indices_internal (choice.c:3205-3336) routes on it, and
 * every existing arm is a DIFFERENT Rust handler (look-resume, position
 * change, deferred body, optional gate, keep-shuffle, looked_at); minting an arm
 * for a zone that Rust answers in the generic SelectCard handler would be a
 * parallel architecture, not a port. `resume_eff` / `resume_actor` are the C
 * spelling of `ExecutionContext::SingleEffect { effect_index: 0 }` — the C
 * resume path already carries and reads them (choice.c:1677, :2273, :2317);
 * they simply have to be set for a hand / discard prompt as well. */
void rb_move_prompt_carry_resume_context(GameState *g, int actor,
                                                const char *zone, AbilityEffect *e) {
    if (!g) return;
    if (e) {
        /* `.destination(effect.destination)` (selection.rs:45). RbChoice has no
           destination field, so the C slot for it is
           `queue.resume_move_destination`, which is what the answer handlers
           read (choice.c:2277, :2321). Rust's `Choice.destination` is an
           Option and is per-choice: absent means None, and
           execute_selected_cards_from_zone then falls back to "discard"
           (move_cards.rs:2573-2583). The C slot is a single sticky queue field
           shared with the live / success-replacement producers (live.c:1025,
           choice.c:2449), so it is written UNCONDITIONALLY here — leaving a
           previous prompt's value in place would give this choice a
           destination its own effect never named. */
        if (rb_effect_dest_str(e) && rb_effect_dest_str(e)[0])
            rb_resolver_set_move_destination(g, rb_effect_dest_str(e));
        else
            rb_resolver_set_move_destination(g, NULL);
        /* 「デッキの上からN番目に置く」: the effect is gone by answer time
           (choice_resume.c clears resume_eff before the answer handler), so
           carry the numeric position on the pending choice now, matching Rust's
           numeric_deck_position / carried.looked_at_deck_position. Written
           unconditionally so a previous prompt's value never leaks. */
        rb_resolver_set_move_deck_pos(g,
            rb_move_numeric_deck_pos(e, rb_effect_dest_str(e)));
        /* The MoveCardsPosition execution context also carries state_change
           (placement.rs:141-147), and the answer path re-reads it after the
           effect tree may be gone: choice_effect_state_change (choice.c) reads
           resume_move_state first. Park it here while `e` is still alive, or a
           wait-state appearance prompt loses the wait. */
        {
            const char *sc = rbe_state_change_str(e);
            if (sc && sc[0])
                rb_resolver_set_move_state(g, sc);
        }
        /* placement_order=any_order (「好きな順番で」) must survive to the
           answer: the step's tree may be freed, and the order prompt is raised
           on the answer path. Rust reads the hint from `owning_effect` =
           `executing` else `gs.entry_effect()` (mod.rs:258 via resolver.rs:806):
           a COST prompt is answered while nothing is executing, so during cost
           payment the entry EFFECT (not the cost) supplies placement_order;
           during normal effect execution, `e` itself is executing. */
        {
            AbilityEffect *act = rb_resolver_activation_act(g);
            int in_cost = rb_in_cost_payment(g) ||
                          (act && act->n_child >= 2 && act->child[0] == e);
            const AbilityEffect *own = in_cost ? rb_entry_effect(g) : e;
            if (!own) own = e;
            const char *po = own ? rbe_placement_order_str(own) : NULL;
            rb_resolver_set_move_order_any(g, (po && !strcmp(po, "any_order")) ? 1 : 0);
            /* The discard-selection answer has no effect tree; stamp Rust's
               DeckOrderHint::of(effect) on the prompt itself (choice.c). The
               `any_number` exclusion matches the is_select_action cost path:
               picks accumulate and are written one at a time, so
               maybe_prompt_deck_order never sees taken.len() > 1. */
            rb_choice_set_discard_order_any(g,
                rb_core_zone_is(zone, RB_CORE_ZONE_DISCARD) && rb_resolver_move_order_any(g) &&
                !rbe_any_number_bool(e));
        }
        /* allow_occupied_stage (「既にメンバーがいるエリアにも登場できる」)
           needs the same carrier: the stage-slot prompt is raised from the
           ANSWER path (rb_move_execute_selected_cards_from_zone), which has no
           handle on the effect tree, so the flag has to be captured while the
           tree is still alive. */
        rb_resolver_set_move_allow_occupied(g,
            rbe_allow_occupied_stage_bool(e) ? 1 : 0);
        /* `.cost_limit(filter.cost_limit, effect.cost_limit_operator_any())` and
           `.cost_total(filter.cost_total, effect.cost_total_operator_any())`
           (selection.rs:35-36). */
        if (rbe_cost_limit_has(e)) {
            g->queue.pending.cost_limit = rbe_cost_limit_int(e);
            const char *clo = rbe_cost_limit_operator_str(e);
            if (!clo) clo = rbe_cost_operator_str(e);
            if (clo)
                rb_choice_set_str(&g->queue.pending.cost_limit_op, clo);
        }
        if (rbe_cost_total_has(e)) {
            g->queue.pending.cost_total = rbe_cost_total_int(e);
            const char *cto = rbe_cost_total_operator_str(e);
            if (cto)
                rb_choice_set_str(&g->queue.pending.cost_total_op, cto);
        }
        /* `.characters(filter.characters)` (selection.rs:38) — same
           comma-splitting idiom as cost.c:660-668. */
        const char *chars = rbe_characters_str(e);
        if (chars && chars[0] && g->queue.pending.characters.n == 0) {
            char cbuf[256];
            strncpy(cbuf, chars, sizeof(cbuf) - 1);
            cbuf[sizeof(cbuf) - 1] = '\0';
            char *tok = strtok(cbuf, ",");
            while (tok) {
                rb_strvec_push_dup(&g->queue.pending.characters, tok);
                tok = strtok(NULL, ",");
            }
        }
    }
    /* `looked_at` keeps mode 6: that arm is rb_move_handle_select_cards_looked_at
       (choice.c:3205 -> move.c), the C twin of Rust's handle_looked_at_selection
       (choice.rs:1082). Every other zone this prompt is built for is answered by
       the generic SelectCard dispatch, which reads exactly the resume_eff /
       resume_actor / destination parked just above. */
    rb_resolver_set_resume_eff(g, e);
    
    if (rb_core_zone_is(zone, RB_CORE_ZONE_LOOKED_AT)) g->queue.pending.resume_route = RB_RESUME_CONTINUE_SIBLINGS;
}

/* ── move_build_standard_zone_filter ───────────────────────────────────────
 * The filter assembly Rust's resolve_from_standard_zone does per SOURCE zone
 * (move_cards/mod.rs:1209-1274), factored out of
 * rb_move_take_cards_from_standard_zone so that the prompt itself can rebuild
 * the identical filter. Rust passes BOTH `filter` and `filtered_indices` into
 * `prompt_card_selection` (selection.rs:6-14), so the two are built from one
 * description of the source; before this helper existed only the caller's copy
 * existed, which is why the prompt could not fill filtered_indices itself. */
void move_build_standard_zone_filter(GameState *g, const char *zone_name,
                                            const AbilityEffect *e, RbCardFilter *f) {
    memset(f, 0, sizeof *f);
    int is_discard = rb_move_zone_is(zone_name, "discard");
    int is_hand    = rb_move_zone_is(zone_name, "hand");
    int is_lcz     = rb_move_zone_is(zone_name, "live_card_zone");
    int is_success = rb_move_zone_is(zone_name, "success_live_zone");
    int is_energy  = rb_move_zone_is(zone_name, "energy");
    /* mod.rs:1209-1274 — which optional filters are meaningful for THIS source.
     * A live-card-zone move is always a live card; an energy-zone move carries
     * no group or cost filter at all; only hand/discard can be narrowed by
     * name fragments or a total cost. */
    const char *ctype_raw = e ? rb_move_cmf_card_type(e) : NULL;
    const char *gn_raw    = e ? rbe_group_names_str(e) : NULL;
    const char *frag_raw  = e ? rbe_name_fragments_str(e) : NULL;
    int ct_has = e && rbe_cost_total_has(e);
    int ct_val = e ? rbe_cost_total_int(e) : 0;
    const char *cto_raw   = e ? rbe_cost_total_operator_str(e) : NULL;
    const char *clo_raw   = e ? rbe_cost_limit_operator_str(e) : NULL;
    if (!clo_raw) clo_raw = e ? rbe_cost_operator_str(e) : NULL;
    const char *exch_raw  = e ? rbe_exclude_characters_str(e) : NULL;
    const char *cp_raw    = e ? rbe_card_property_str(e) : NULL;
    int from_hand_or_discard = is_hand || is_discard;
    int is_live_zone_move = is_lcz || (is_success && ctype_raw != NULL);
    (void)gn_raw;

    if (is_live_zone_move)       strncpy(f->card_type, "live_card", sizeof f->card_type - 1);
    else if (is_success)         f->card_type[0] = '\0';
    else if (ctype_raw && ctype_raw[0]) strncpy(f->card_type, ctype_raw, sizeof f->card_type - 1);
    /* mod.rs:1225-1229 — `group` is None whenever the effect carries its own
     * group_names, so nothing is written here; those names ride the `groups`
     * list instead (mod.rs:1266-1268) and are applied by
     * move_apply_effect_groups. Setting f->group from gn_raw under this guard
     * was dead code and the group filter ended up dropped entirely. */
    /* mod.rs:1266-1268 — effect.group_names_any() ALSO rides the `groups`
     * list when present, so a multi-group name list filters correctly. */
    int limit = rb_move_resolve_cost_limit_reference(g, e);
    if (!is_energy && limit >= 0) {
        f->has_cost_limit = 1; f->cost_limit = limit;
        if (clo_raw) strncpy(f->cost_op, clo_raw, sizeof f->cost_op - 1);
    }
    if (from_hand_or_discard && ct_has) {
        f->has_cost_total = 1; f->cost_total = ct_val;
        if (cto_raw) strncpy(f->cost_total_op, cto_raw, sizeof f->cost_total_op - 1);
    }
    if (from_hand_or_discard && frag_raw && frag_raw[0]) {
        /* CSV split into the fixed name_fragments array. */
#ifdef RB_PROFILE_TIGHT
        char buf[160];
#else
        char buf[256];
#endif
        strncpy(buf, frag_raw, sizeof buf - 1);
        buf[sizeof buf - 1] = '\0';
        char *tok = strtok(buf, ",");
        while (tok && f->n_name_fragments < 8) {
            strncpy(f->name_fragments[f->n_name_fragments], tok,
                    sizeof f->name_fragments[0] - 1);
            f->n_name_fragments++;
            tok = strtok(NULL, ",");
        }
    }
    /* move/mod.rs:223-255 resolve_name_fragments: `name_constraint: contains_all`
       from a REVEALED card means the fragments are the revealed cards' NAME
       PARTS (name_key split on '&'), not a literal string. The static filter
       builder (card.c:1188) stores the literal "contains_all", which matches
       nothing; Q236/Q237 (PL!HS-bp5-001-P ab#1) need the real names. */
    {
        const char *nc  = e ? rbe_name_constraint_str(e) : NULL;
        const char *ncs = e ? rbe_name_constraint_source_str(e) : NULL;
        if (nc && !strcmp(nc, "contains_all") && ncs && !strcmp(ncs, "revealed_card")) {
            int nf = 0;
            for (int pass = 0; pass < 2 && nf < 8; pass++) {
                int ns = pass == 0 ? g->revealed_cost_cards.n : g->revealed.n;
                for (int i = 0; i < ns && nf < 8; i++) {
                    int cid = pass == 0 ? (int)g->revealed_cost_cards.v[i]
                                        : g->revealed.v[i].card;
                    Card cc;
                    if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
#ifdef RB_PROFILE_TIGHT
                    char norm[128];
#else
                    char norm[512];
#endif
                    norm[0] = '\0';
                    if (cc.name) rb_card_normalize_name(cc.name, norm, sizeof norm);
                    rb_free_card(&cc);
                    char *p = norm;
                    while (p && *p && nf < 8) {
                        char *sep = strchr(p, '&');
                        if (sep) *sep = '\0';
                        snprintf(f->name_fragments[nf], sizeof f->name_fragments[nf],
                                 "%s", p);
                        nf++;
                        p = sep ? sep + 1 : NULL;
                    }
                }
            }
            if (nf > 0) f->n_name_fragments = nf;
        }
    }
    { const char *ch = e ? rbe_characters_str(e) : NULL;
      if (ch && ch[0]) { strncpy(f->characters, ch, sizeof f->characters - 1); f->has_characters = 1; } }
    if (exch_raw && exch_raw[0]) {
        strncpy(f->exclude_characters, exch_raw, sizeof f->exclude_characters - 1);
        f->has_exclude_characters = 1;
    }
    /* util.rs:1882 card_property_any() -> CardFilter.card_property. It used to
       be written into ability_filter, a DIFFERENT filter (an ability-trigger
       name), so the property was never checked: n_bp7_008's has_blade_heart
       negation offered all three waitroom members. */
    if (cp_raw && cp_raw[0]) strncpy(f->card_property, cp_raw, sizeof f->card_property - 1);
    f->negation = e && rbe_negation_bool(e);
    if (e && rbe_need_heart_total_has(e)) { f->has_need_heart_total = 1; f->need_heart_total = rbe_need_heart_total_int(e); }
    const char *nho = e ? rbe_need_heart_operator_str(e) : NULL;
    if (nho) strncpy(f->need_heart_operator, nho, sizeof f->need_heart_operator - 1);
    const char *nhc = e ? rbe_need_heart_color_str(e) : NULL;
    if (nhc) strncpy(f->need_heart_color, nhc, sizeof f->need_heart_color - 1);
    /* source.rs:1292-1293 (filter_from_parts_full + heart_colors assignment):
       Rust copies the effect's heart_colors/require_all_heart_colors/
       heart_color_count into the standard-zone filter. The C builder omitted
       them, so 「heart03 を含む member_card」 (bp6-005's two sequential picks)
       offered a member with no heart03 at all (PF 0,2,3,4 vs 0,3,4). */
    {
        const char *hcs = e ? rbe_heart_colors_str(e) : NULL;
        if (e && e->filter_heart_colors.n > 0) {
            for (int i = 0; i < e->filter_heart_colors.n && f->n_heart_colors < 8; i++) {
                const char *hc = rb_get_string(e->filter_heart_colors.idx[i]);
                if (hc && *hc) {
                    strncpy(f->heart_colors[f->n_heart_colors], hc,
                            sizeof f->heart_colors[0] - 1);
                    f->n_heart_colors++;
                }
            }
        } else if (hcs && *hcs) {
            const char *cursor = hcs;
            while (*cursor && f->n_heart_colors < 8) {
                while (*cursor == ',' || *cursor == ' ' || *cursor == '[' ||
                       *cursor == ']' || *cursor == '"') cursor++;
                const char *start = cursor;
                while (*cursor && *cursor != ',' && *cursor != ']' &&
                       *cursor != ' ') cursor++;
                size_t len = (size_t)(cursor - start);
                if (len && len < sizeof f->heart_colors[0]) {
                    memcpy(f->heart_colors[f->n_heart_colors], start, len);
                    f->heart_colors[f->n_heart_colors][len] = 0;
                    f->n_heart_colors++;
                }
            }
        }
        if (e) {
            f->require_all_heart_colors = rbe_require_all_heart_colors_int(e) != 0;
            int hcc = rbe_heart_color_count_u8(e);
            if (hcc >= 0) f->heart_color_count = hcc;
        }
    }
    f->has_filter = f->card_type[0] || f->has_group || f->has_cost_limit || f->has_cost_total ||
                    f->has_characters || f->has_exclude_characters || f->ability_filter[0] ||
                    f->n_name_fragments || f->has_need_heart_total || f->need_heart_color[0] ||
                    f->n_heart_colors || f->heart_color_count > 0;
}

/* ── move_exclude_stage_groups ─────────────────────────────────────────────
 * Rust mod.rs:1290-1333 — `group_reference == "different_group_names"` on a
 * DISCARD source excludes every discard card whose group matches ANY stage
 * member's group (Q89/Q105/Q208). Rust puts that in the FILTER
 * (`filter.exclude_group_names`), so it is part of `matching_indices` and
 * therefore part of the `filtered_indices` Rust hands the prompt
 * (selection.rs:72 / :85). RbCardFilter has no exclude_group_names field, so
 * the C applies it as a post-pass over the candidate list — which means BOTH
 * the classifying caller and the prompt have to run it, or the two disagree
 * about what was offered. Skipped when the CONDITION already carries the same
 * reference (Mia option 1 — the condition does the counting, so excluding again
 * over-filters). Writes the distinct stage group names, returns their count. */
int move_collect_stage_group_exclusions(GameState *g, int pl,
                                                const char *zone_name,
                                                const AbilityEffect *e,
                                                char out[][64], int max) {
    if (!g || !out || max <= 0) return 0;
    if (!e || !rb_move_zone_is(zone_name, "discard")) return 0;
    const char *gref = rbe_group_reference_str(e);
    if (!gref || strcmp(gref, "different_group_names")) return 0;
    /* source.rs:1312-1331 -- when the effect CONDITION already carries the
       same group_reference, the condition does the different-group counting;
       do NOT also exclude stage-member groups (Mia option 2). */
    if (e->condition) {
        for (uint32_t i = 0; i < e->condition->n_fields; i++) {
            const CondField *f = &e->condition->fields[i];
            if (f->key && !strcmp(f->key, "group_reference") &&
                f->v.tag == RB_TAG_STR && f->v.s &&
                !strcmp(f->v.s, "different_group_names"))
                return 0;
        }
    }
    RbPlayer *P = &g->p[pl];
    int nsg = 0;
    for (int i = 0; i < RB_STAGE_SIZE && nsg < max; i++) {
        int cid = P->stage[i];
        if (cid < 0) continue;
        const char *grp = rb_card_group_name(cid);
        if (grp && grp[0]) {
            int dup = 0;
            for (int k = 0; k < nsg; k++)
                if (!strcmp(out[k], grp)) { dup = 1; break; }
            if (!dup) {
                snprintf(out[nsg], sizeof out[0], "%s", grp);
                nsg++;
            }
        } else {
            /* Q208 — a multi-name member contributes EVERY group it can match
             * via its series (source.rs:1352-1363 iterates the whole
             * KNOWN_GROUPS list with no first-match break). The old C took
             * only the first match, so with two multi-name cards on stage
             * (ab1_two_multiname_stage_blocks_more_groups) the second card's
             * constituent groups never blocked their discard members and C
             * kept prompting a selection Rust had already auto-resolved.
             * List = predicates.rs:619 KNOWN_GROUPS, corpus codepoints (the
             * hiragana U+30F1 / U+83B2 spellings match NOTHING — see
             * rb_card_matches_group_str). */
            static const char *known[] = {
                "μ's", "Aqours", "虹ヶ咲", "Liella!", "蓮ノ空", NULL};
            for (int k = 0; known[k] && nsg < max; k++) {
                if (!rb_card_matches_group_str(cid, known[k])) continue;
                int dup = 0;
                for (int j = 0; j < nsg; j++)
                    if (!strcmp(out[j], known[k])) { dup = 1; break; }
                if (!dup) {
                    snprintf(out[nsg], sizeof out[0], "%s", known[k]);
                    nsg++;
                }
            }
        }
    }
    return nsg;
}

/* ── move_apply_effect_groups ──────────────────────────────────────────────
 * Rust mod.rs:1266-1268 — when the EFFECT carries group_names, they do NOT go
 * into `filter.group` (mod.rs:1225-1229 leaves that None when
 * has_effect_groups); they go into `filter.groups`, the LIST, and
 * `check_group` (util.rs:1495-1499) then requires the card to match ANY entry.
 *
 * RbCardFilter has no list field, and the old `has_group` assignment was
 * unreachable anyway: `has_effect_groups` is literally `gn_raw[0]`, so the
 * `!(has_effect_groups || ...) && gn_raw[0]` guard could only be true when
 * gn_raw was empty. The group filter was therefore DROPPED, not relocated —
 * while rb_move_prompt_card_selection still stamped `filter_group` on the
 * choice. The prompt therefore advertised group candidates while its candidate
 * list was unfiltered, and choice_discard_pick_legal (choice.c) then rejected
 * every offered card that did not belong to the group: measured as
 * [DISCARD_PICK_REJECTED] in tests/parity_mill_deck.log.
 *
 * Applied as a post-pass over the candidate list, exactly like Rust applies it
 * inside matching_indices, so the classifying producer and the prompt agree.
 * The CSV split + any-match matcher are the same ones card_matches_filter uses
 * (mod.rs:1267 passes the whole Vec, not just the first entry). */
int move_apply_effect_groups(const int *cards, int *idxs, int n,
                                     const char *group_csv) {
    if (!group_csv || !group_csv[0] || n <= 0) return n;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_2D(char, groups, 16, 64);
    if (!groups) return n;
#else
    char groups[16][64];
#endif
    int ng = rb_move_split_csv(group_csv, groups, 16);
    if (ng <= 0) return n;
    const char *names[16];
    for (int i = 0; i < ng; i++) names[i] = groups[i];
    int w = 0;
    for (int i = 0; i < n; i++) {
        int idx = idxs[i];
        if (idx < 0 || idx >= RB_MAX_ZONE) continue;
        if (!rb_card_matches_any_group(cards[idx], names, ng)) continue;
        idxs[w++] = idx;
    }
    return w;
}

/* util.rs:2827-2832 + move/selection.rs:86-96 — a move carrying
   `distinct: card_name|true|distinct` dedupes its CANDIDATE SET by normalized
   printed name, so a same-name pair is never OFFERED. */
int move_dedupe_distinct_indices(const int *cards, int *idxs, int n,
                                 const AbilityEffect *e) {
    const char *d = e ? rbe_distinct_str(e) : NULL;
    int want = d && (!strcmp(d, "card_name") || !strcmp(d, "true") ||
                     !strcmp(d, "distinct"));
    if (!want || n <= 1) return n;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(uint32_t, seen, RB_MAX_ZONE);
    if (!seen) return n;
#else
    uint32_t seen[RB_MAX_ZONE];
#endif
    int nseen = 0, w = 0;
    for (int i = 0; i < n; i++) {
        int idx = idxs[i];
        int cid = (idx >= 0 && idx < RB_MAX_ZONE) ? cards[idx] : -1;
        int dup = 0;
        Card c;
        if (cid >= 0 && rb_decode_card_by_index((uint32_t)cid, &c)) {
            if (c.name) {
                char nm[256];
                rb_card_normalize_name(c.name, nm, sizeof nm);
                uint32_t h = 2166136261u;
                for (const unsigned char *p = (const unsigned char *)nm; *p; p++)
                    h = (h ^ (uint32_t)*p) * 16777619u;
                for (int s = 0; s < nseen; s++)
                    if (seen[s] == h) { dup = 1; break; }
                if (!dup && nseen < RB_MAX_ZONE) seen[nseen++] = h;
            }
            rb_free_card(&c);
        }
        if (!dup) idxs[w++] = idx;
    }
    return w;
}

/* Drop every candidate whose card belongs to one of the excluded stage groups.
 * Returns the surviving count, preserving the input order. */
int move_exclude_stage_groups(const int *cards, int *idxs, int n,
                                     char groups[][64], int nsg) {
    if (nsg <= 0) return n;
    int w = 0;
    for (int i = 0; i < n; i++) {
        int idx = idxs[i];
        int blocked = 0;
        for (int k = 0; k < nsg && !blocked; k++)
            if (idx >= 0 && rb_card_matches_group_str(cards[idx], groups[k])) blocked = 1;
        if (blocked) continue;
        idxs[w++] = idx;
    }
    return w;
}

/* ── move_build_stage_filter ───────────────────────────────────────────────
 * Rust mod.rs:1044-1071 assembles the filter for a STAGE source. It is a
 * different assembly from move_build_standard_zone_filter (cost_total is not
 * restricted to hand/discard here, and `exclude_self` exists), so it is its own
 * helper rather than a shared one — but both the classifying producer and the
 * prompt must use the SAME copy, exactly as selection.rs:6-14 hands Rust's
 * prompt the one filter the classification ran on. */
void move_build_stage_filter(GameState *g, const AbilityEffect *e, RbCardFilter *f) {
    memset(f, 0, sizeof *f);
    const char *ctype = rb_move_cmf_card_type(e);
    const char *gn = rbe_group_names_str(e);
    if (ctype) strncpy(f->card_type, ctype, sizeof f->card_type - 1);
    if (gn && gn[0]) { strncpy(f->group, gn, sizeof f->group - 1); f->has_group = 1; }
    const char *clo = rbe_cost_limit_operator_str(e);
    if (!clo) clo = rbe_cost_operator_str(e);
    int limit = rb_move_resolve_cost_limit_reference(g, e);
    if (limit >= 0) { f->has_cost_limit = 1; f->cost_limit = limit;
                      if (clo) strncpy(f->cost_op, clo, sizeof f->cost_op - 1); }
    if (rbe_cost_total_has(e)) { f->has_cost_total = 1; f->cost_total = rbe_cost_total_int(e); }
    const char *ctoo = rbe_cost_total_operator_str(e);
    if (ctoo) strncpy(f->cost_total_op, ctoo, sizeof f->cost_total_op - 1);
    const char *chars = rbe_characters_str(e);
    if (chars && chars[0]) { strncpy(f->characters, chars, sizeof f->characters - 1); f->has_characters = 1; }
    const char *exch = rbe_exclude_characters_str(e);
    if (exch && exch[0]) { strncpy(f->exclude_characters, exch, sizeof f->exclude_characters - 1); f->has_exclude_characters = 1; }
    const char *cp = rbe_card_property_str(e);
    if (cp) { strncpy(f->card_property, cp, sizeof f->card_property - 1); }
    f->negation = rbe_negation_bool(e);
    if (e && rbe_exclude_self_bool(e)) {
        f->has_exclude_self = 1; f->exclude_self_id = g->activating_card;
    }
    f->has_filter = f->has_group || f->has_cost_limit || f->has_cost_total ||
                   f->has_characters || f->has_exclude_characters ||
                   f->ability_filter[0] || f->has_exclude_self || (ctype && ctype[0]);
}

/* ── rb_move_prompt_fill_filtered ──────────────────────────────────────────
 * selection.rs:44 `.filtered_indices(filtered_indices)` — the candidate list
 * the prompt ADVERTISES, in OFFER order, so display index i addresses
 * filtered_indices[i]. map_choice_index (choice.c) reads exactly these two
 * fields; with them empty it is the IDENTITY, which means a pick the player
 * made against a filtered candidate list is read as a RAW ZONE position and
 * lands on an INELIGIBLE card.
 *
 * The list is rebuilt here from the same zone + the same filter assembly the
 * classifying producer used, so the prompt and the classification cannot drift.
 * Producers that already know their own candidate array (rb_move_take_cards_
 * standard_zone, rb_move_resolve_from_stage, rb_move_resolve_from_under_member)
 * overwrite this with their list, which is the same list by construction.
 *
 * Zones that are NOT player zones (looked_at, revealed_cards, those_cards,
 * selected_cards, recently_moved) are left untouched: rb_zone_cards returns 0
 * for them and their answers index the pool directly. */
static void rb_move_prompt_fill_filtered(GameState *g, int actor, const char *zone,
                                         const AbilityEffect *e) {
    if (!g || !zone) return;
    /* mod.rs:1046-1048 — a STAGE candidate index is a STAGE POSITION, and
     * rb_zone_cards compacts empty slots away, so the generic zone walk cannot
     * produce them. resolve_from_stage supplies that list itself. */
    if (rb_move_zone_is(zone, "stage")) return;
    int pl = actor;
    if (e && rb_target_player_is(e->target, RB_TARGET_OPPONENT)) pl = actor ^ 1;
    if (pl < 0 || pl > 1) pl = 0;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, cards, RB_MAX_ZONE);
    RB_TIGHT_HEAP_2D(char, groups, 8, 64);
    if (!cards || !groups) return;
#else
    int cards[RB_MAX_ZONE];
    char groups[8][64];
#endif
    int n = rb_zone_cards(g, pl, zone, cards, RB_MAX_ZONE);
    if (n <= 0) return;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbCardFilter, f_heap);
    if (!f_heap) return;
#define f (*f_heap)
#else
    RbCardFilter f;
#endif
    move_build_standard_zone_filter(g, zone, e, &f);
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, idxs, RB_MAX_ZONE);
    if (!idxs) return;
#else
    int idxs[RB_MAX_ZONE];
#endif
    int nf = rb_get_selection_indices_filter(cards, n, &f, rb_move_cmf_is_self_target(e),
                                             g->activating_card, idxs, RB_MAX_ZONE);
    if (nf > RB_MAX_ZONE) nf = RB_MAX_ZONE;
    int nsg = move_collect_stage_group_exclusions(g, pl, zone, e, groups, 8);
    if (nsg > 0) nf = move_exclude_stage_groups(cards, idxs, nf, groups, nsg);
    { const char *gn = rbe_group_names_str(e);
      if (gn && gn[0]) nf = move_apply_effect_groups(cards, idxs, nf, gn); }
    nf = move_dedupe_distinct_indices(cards, idxs, nf, e);
    if (nf <= 0) return;
    rb_i16vec_assign_int(&g->queue.pending.filtered_indices, idxs, nf);
#ifdef RB_PROFILE_TIGHT
#undef f
#endif
}

/* ── prompt_card_selection ── */
void rb_move_prompt_card_selection(GameState *g, int actor, const char *zone,
                                    int count, int can_skip, AbilityEffect *e) {
    /* Rust's ZoneId::from_str maps `energy` and `energy_zone` to the SAME
       Zone::Energy (enums.rs:98), and every answer dispatch in choice.c keys
       on the canonical "energy" spelling. The decoder can hand this prompt
       "energy_zone" (e.g. a cost whose source is the energy zone), and then
       the answer had no matching arm and the selected cards were dropped.
       Normalise at the one funnel that raises the prompt. */
    if (zone && rb_core_zone_is(zone, RB_CORE_ZONE_ENERGY_ZONE)) zone = "energy";
    const char *zlabel = rb_move_zone_label(zone);
    int any_number = rbe_any_number_int(e) == 1;
    char desc[128];
    if (any_number)
        snprintf(desc, sizeof(desc), "Select any number of card(s) from %s", zlabel);
    else
        snprintf(desc, sizeof(desc), "Select %d card(s) from %s", count, zlabel);
    const char *card_type = rb_move_cmf_card_type(e);
    rb_emit_choice(g, actor, RB_CHOICE_SELECT_CARD, zone, card_type, count, can_skip, NULL);
    rb_queue_pause_for_choice(g, &g->queue.pending);
    rb_choice_set_description(&g->queue.pending, desc);
    const char *group = rbe_group_names_str(e);
    if (group && *group) {
        /* filter.rs:650-653 -- CardFilter.group is `group_names.first()`,
           never the whole CSV. Storing the CSV made the answer-path matcher
           (choice_discard_pick_legal -> rb_card_matches_group_str, which
           splits on '&' only) reject every card of a multi-group clause:
           int_gaps a1's PL!S-bp5-023-L lists ['Aqours','Saint Snow'], the
           take matched the Aqours live, and the answered pick was thrown
           away as "fails the prompt's filter". */
        const char *comma = strchr(group, ',');
        char gbuf[64];
        size_t glen = comma ? (size_t)(comma - group) : strlen(group);
        if (glen >= sizeof gbuf) glen = sizeof gbuf - 1;
        memcpy(gbuf, group, glen);
        gbuf[glen] = '\0';
        rb_choice_set_str(&g->queue.pending.filter_group, gbuf);
    }
    /* The `e &&` here is the same NULL contract as cmf_extra's, and this is the
     * SECOND way a NULL effect faulted on this path. `rb_move_take_cards_from_
     * standard_zone` is written to tolerate a NULL effect throughout, and when
     * the source zone holds more cards than were asked for it ends up here
     * (outcome "Prompt"); this bare `e->target` then dereferenced NULL for the
     * hand / energy / live_card_zone cases, where line 1380's discard branch is
     * not taken. cmf_extra above is now guarded, so this line was the only
     * remaining fault. The two prompt helpers called below
     * (rb_move_prompt_carry_resume_context, rb_move_prompt_fill_filtered)
     * already guard, which is why the defect sits here and not there. */
    if (e && e->target) {
        rb_choice_set_str(&g->queue.pending.target, e->target);
        rb_choice_set_str(&g->queue.pending.target_player_id, e->target);
        /* rb_emit_choice paused (and stamped the seat) BEFORE the target was
           copied onto the choice, so the pause saw no target and defaulted the
           seat to the ability's master. Rust builds the whole choice first --
           queue.rs:329's `choice_player_id.is_some()` guard then sees the
           execute_choice stamp. Re-stamp from the enriched choice: the
           opponent-arm discard of a target="both" move must be answered by the
           opponent (real_card_phase_walkthrough_and_ability_suite_test.rs:
           150-178 asserts p1 then p2). */
                rb_queue_restamp_choice_seat(g);
    }
    rb_move_prompt_carry_resume_context(g, actor, zone, e);
    rb_choice_set_route(&g->queue.pending, RB_ROUTE_SELECT_CARDS);
    rb_move_prompt_fill_filtered(g, actor, zone, e);
}
