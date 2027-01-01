/* move_sources.c — resolve_cards_from_source and its per-source resolvers.
 * Split out of src/ability/effects/move.c (mega-file split, R3);
 * mirrors move/source.rs.
 */

#include "rabuka_internal.h"
#include "move_internal.h"
#include <string.h>
#include <stdlib.h>
#include <stdio.h>

int rb_move_resolve_from_revealed_cards(GameState *g, int actor, AbilityEffect *e,
                                         int count, int is_all, int is_max,
                                         int *out_ids, int max);

int rb_move_resolve_cards_from_source(GameState *g, int actor, AbilityEffect *e,
                                       int count, int *out_ids, int max) {
    if (!g || !out_ids) return 0;
    /* move/mod.rs:625-650 -- a `same_area` destination CONSUMES the vacated
       area, and the consuming placement can happen after this frame has
       suspended on a selection prompt; clearing it here destroyed the value on
       exactly that path (PL!HS-bp1-002-RM placed in the first free slot -- the
       centre -- when the waitroom held two candidates and the player was
       prompted, but correctly when there was one candidate and no prompt).
       Every other destination keeps the staleness guard. */
    int consumes_vacated_area = e && rb_effect_dest_str(e) && !strcmp(rb_effect_dest_str(e), "same_area");
    if (!consumes_vacated_area) {
        g->baton_last_vacated_area[0] = -1;
        g->baton_last_vacated_area[1] = -1;
    }
    /* move/mod.rs:358-362 — Rust's `resolve_cards_from_source` opens with
     *
     *     let source_str = if source.is_empty() {
     *         // No source specified in the parsed ability (e.g. auto abilities
     *         // that trigger on zone transitions like "when X goes to waitroom").
     *         // The card is now in the discard/waitroom -- search there.
     *         "discard"
     *     } else { source };
     *
     * and `source` itself is `effect.source_any().map(|s| s.to_string())
     * .unwrap_or_default()` (mod.rs:2105-2108) — "" for BOTH a missing wire key
     * and an empty string, which is why the guard tests `[0]` and not just the
     * pointer. An ABSENT source is therefore the WAITROOM; it is never the hand.
     *
     * The old `? : "hand"` invented a HAND source the effect never asked for, and
     * it was the last place on this path that still did: a zone-less
     * `discard_card` searched the hand, found a card and raised a SelectCard
     * prompt, where Rust reads the (empty) waitroom, finds nothing and raises
     * nothing — resolve_from_standard_zone's Skip arm, mod.rs:1436-1441. That is
     * the difference tests/parity_executor_dispatch.c:354 measures.
     *
     * `destination` is deliberately left defaulting to "discard": Rust passes the
     * raw "" to place_taken_cards, and util.rs:2499-2504 turns an empty
     * destination into the waitroom too, so the two spellings agree. */
    const char *source = (rb_effect_source_str(e) && rb_effect_source_str(e)[0]) ? rb_effect_source_str(e) : "discard";
    if (rb_core_zone_is(source, RB_CORE_ZONE_ENERGY_ZONE)) source = "energy";
    const char *destination = rb_effect_dest_str(e) ? rb_effect_dest_str(e) : "discard";

    /* move/selection.rs:269-283 gate_optional_source -- ONE shared
       「〜してもよい」 pay/skip gate for optional deck/energy/energy_deck
       sources. The energy arm used to call a second copy
       (rb_move_ask_optional_move_gate) with drifting checks; route it through
       the one implementation. */
    if (e->is_optional &&
        (rb_core_zone_is(source, RB_CORE_ZONE_ENERGY) || rb_core_zone_is(source, RB_CORE_ZONE_ENERGY_ZONE))) {
        if (rb_move_gate_optional_source(g, actor, e, "energy", count)) return 0;
    }

    if (rb_core_zone_is(source, RB_CORE_ZONE_RECENTLY_MOVED)) {
        const char *ctype = rb_move_cmf_card_type(e);
        const char *gn = rbe_group_names_str(e);
        return rb_move_resolve_from_recently_moved(g, 0, ctype, gn, out_ids, max);
    }
    int pl = actor;
    if (e->target && rb_target_player_is(e->target, RB_TARGET_OPPONENT)) pl ^= 1;
    if (rb_core_zone_is(source, RB_CORE_ZONE_LOOKED_AT))
        return rb_move_resolve_source_looked_at(g, actor, e, pl, count, out_ids, max);
    if (rb_core_zone_is(source, RB_CORE_ZONE_LOOKED_AT_REMAINING)) {
        int n = 0;
        rb_move_resolve_from_looked_at(g, pl, out_ids, max, &n);
        return n;
    }
    if (rb_core_zone_is(source, RB_CORE_ZONE_REVEALED_CARDS)) {
        /* move/source.rs:224-225 dispatches revealed_cards from
           resolve_cards_from_source to resolve_from_revealed_cards (the
           FILTERED resolver), not to resolve_source_revealed_cards. The C had
           the filtered twin ported below but never called it; this inline arm
           was a hand-rolled copy of the other Rust function, with no
           card_type/group/cost/character filter at all. Measured on
           parity_mill_deck bp2_021b: a revealed non-live filler was taken by a
           「ライブカードを1枚まで」 move (the Rust test asserts the deck is
           unchanged). */
        int is_all = (count < 0) || rbe_all_bool(e);
        int is_max = rbe_max_bool(e);
        return rb_move_resolve_from_revealed_cards(g, actor, e, count < 0 ? 0 : count,
                                                   is_all, is_max, out_ids, max);
    }
    if (rb_core_zone_is(source, RB_CORE_ZONE_UNDER_MEMBER)) {
        /* source.rs:746 dispatches EVERY under_member source to
           resolve_from_under_member, which owns the optional Skip prompt
           (「〜してもよい」) and the printed count cap. This inline drain did
           neither: PL!N-bp8-001-P ab#1 moved the energy unconditionally on a
           decline and could take more than the printed 「1枚」. The dedicated
           resolver is the C twin; keep the inline arm for non-energy
           destinations it does not cover. */
        if (rb_core_zone_is(destination, RB_CORE_ZONE_ENERGY_ZONE) || rb_core_zone_is(destination, RB_CORE_ZONE_ENERGY))
            return rb_move_resolve_from_under_member(g, actor, e, pl == 1, out_ids, max);
        int n = 0;
        int wanted = count < 0 ? RB_MAX_ZONE : count;
        const char *ctype = rb_move_cmf_card_type(e);
        const char *group = rbe_group_names_str(e);
        for (int area = 0; area < RB_STAGE_SIZE && n < wanted; area++) {
            RbBag *under = &g->p[pl].under_cards[area];
            for (int i = 0; i < under->n && n < wanted; i++) {
                int cid = under->v[i];
                if (ctype && !rb_card_matches_type(cid, ctype)) continue;
                if (group && !rb_move_card_matches_group_csv(cid, group)) continue;
                out_ids[n++] = cid;
                for (int k = i; k < under->n - 1; k++) under->v[k] = under->v[k + 1];
                under->n--;
                i--;
            }
        }
        return n;
    }
    if (rb_core_zone_is(source, RB_CORE_ZONE_SELECTED_CARDS)) {
        /* source.rs:139-173 -- the normal move path takes EVERY selected card
           (source selected_cards in resolve_cards_from_source); the printed
           `count` does not cap it. resolve_from_zone's count-classified arm
           is unreachable for this source. */
        return rb_move_resolve_from_selected_cards(g, pl, 0, 1, out_ids, max);
    }
    if (rb_core_zone_is(source, RB_CORE_ZONE_THOSE_CARDS)) {
        /* move/source.rs:227-250 / :532-693. "Those cards" means the batch that
           triggered this each_time, FILTERED and COUNT-LIMITED -- when more
           match than `count` the player chooses, and the prompt is restricted
           to their positions. The old arm copied every those_cards entry
           regardless of count, so ren ab#1's 「1枚手札に加える」 recovered all
           three milled cards (measured: got 3 expected 1).
           r < 0: no trigger snapshot was recorded -- Rust falls through to the
           historic discard-pile resolution (source.rs:242-250). */
        /* Q252 (move/source.rs:244): one card per trigger instance -- the
           player picks which matching card. */
        int r = rb_move_resolve_from_those_cards(g, actor, e, count, out_ids, max);
        if (r >= 0) return r;
        source = "discard";
    }
    if (rb_core_zone_is(source, RB_CORE_ZONE_PRECEDING_MOVED)) {
        /* source.rs:188-220 -- the candidates are selection.moved_cards (the
           C fold: recently_moved) FILTERED by THIS effect's own CardFilter
           (matching_ids_filtered). The filter is what separates "the card I
           just sacrificed" from "the card I paid with": PL!HS-bp8-008-P
           discards a hand card as its cost and then returns the 『Edel Note』
           member it sacrificed; the unfiltered copy deployed the COST card
           from the discard and left the sacrificed member to the first free
           slot (measured: stage[0] held the fodder, the partner did not). */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(RbCardFilter, f_heap);
        if (!f_heap) return 0;
#define f (*f_heap)
#else
        RbCardFilter f;
#endif
        rb_effect_filter_subset(e, &f);
        RB_AUTO_HEAP_ARRAY(int, ids, g->recently_moved.n);
        for (int i = 0; i < g->recently_moved.n; i++) ids[i] = g->recently_moved.v[i];
        int n = rb_matching_ids(&f, ids, g->recently_moved.n, out_ids, max);
#ifdef RB_PROFILE_TIGHT
#undef f
#endif
        return n;
    }
    if (rb_core_zone_is(source, RB_CORE_ZONE_DECK) || rb_core_zone_is(source, RB_CORE_ZONE_DECK_TOP) ||
        rb_core_zone_is(source, RB_CORE_ZONE_DECK_BOTTOM) || rb_core_zone_is(source, RB_CORE_ZONE_ENERGY_DECK) ||
        rb_core_zone_is(source, RB_CORE_ZONE_ENERGY) || rb_core_zone_is(source, RB_CORE_ZONE_STAGE) ||
        rb_core_zone_is(source, RB_CORE_ZONE_LIVE_CARD_ZONE)) {
        /* `use_p2` downstream means the ABSOLUTE seat (mc_player_mut is
           `use_p2 ? &p[1] : &p[0]`, move.c:568), so pass the resolved seat.
           It used to pass `pl != actor`, which is relative: for a p2-owned
           ability (actor=1, target self, pl=1) it passed 0 and the deck take
           read P1's deck -- measured on parity_reveal_extra's p2 live
           success: [MCARD] actor=1 pl=1 took p1's template card 557 while
           p2's own deck top stayed put. */
        return rb_move_resolve_from_zone(g, actor, source, e, pl, count, out_ids, max);
    }
    /* standard zone */
    /* Rust keeps 好きな枚数 as its OWN flag and never folds it into `count` or
       `is_all`: move/mod.rs:508-514 reads `count` alone (absent -> 0) and :531
       reads `is_all` from `all` alone (effect.rs:544/574). The C decodes an
       absent count as -1, which conflated `all: true` with any_number, so an
       any-number hand select took every candidate with no prompt (measured P). */
    int any_number = e && rbe_any_number_bool(e);
    int is_max = e && rbe_max_bool(e);
    /* move/mod.rs:531 -- `is_all` is the effect's OWN `all` flag
       (effect.all_any()). The C keeps its absent-count take-all encoding, but it
       must not DROP an explicit all:true, because selection.rs:39-49 then takes
       every matching card when there are at most `count` (PL!SP-bp7-028-L
       「9枚選び」 with 5 in the waitroom took NOTHING: len 5 < count 9 hit the
       not-all Skip arm). Same union as the selected_cards/those_cards arms. */
    int is_all = (count < 0 && !any_number) || rbe_all_bool(e);
    /* source.rs:1203-1210 -- can_skip is zone-dependent: a DISCARD take is
       skippable when 「N枚まで」 (is_max) or optional, a HAND take when optional
       or any_number. The old flat `optional || any_number` made a 「4枚まで」
       waitroom take non-skippable, so with exactly four candidates it took
       them directly and never offered the (up to 4) selection the Rust twin
       asserts (parity_wave1c A1/A6/A7). */
    int can_skip;
    if (rb_core_zone_is(source, RB_CORE_ZONE_DISCARD) || rb_core_zone_is(source, RB_CORE_ZONE_WAITROOM))
        can_skip = is_max || (e && e->is_optional);
    else if (rb_core_zone_is(source, RB_CORE_ZONE_HAND))
        can_skip = (e && e->is_optional) || any_number;
    else if (rb_per_unit_zone_from_str(source) == RB_CORE_ZONE_SUCCESS_LIVE_ZONE)
        can_skip = e && e->is_optional;
    else
        can_skip = 0;
    if (count < 0) count = any_number ? 0 : RB_MAX_ZONE;
    return rb_move_take_cards_from_standard_zone(g, actor, source, e, count, is_all, can_skip, out_ids, max);
}

/* ── resolve_from_zone ── */
int rb_move_resolve_from_zone(GameState *g, int actor, const char *effective_source,
                                AbilityEffect *e, int use_p2, int count,
                                int *out_ids, int max) {
    if (!g || !out_ids) return 0;
    /* `energy_zone` is ZoneId::Energy's wire alias (enums.rs:98). */
    if (effective_source && rb_core_zone_is(effective_source, RB_CORE_ZONE_ENERGY_ZONE))
        effective_source = "energy";
    /* `use_p2` is the ABSOLUTE seat flag (see mc_player_mut, move.c:568): the
       relative `use_p2 ? 1 : actor` read a p2-owned ability's self-target as
       P1's zone when actor was 1. */
    int pl = use_p2 ? 1 : 0;
    RbPlayer *P = &g->p[pl];
    const char *ctype = rb_move_cmf_card_type(e);
    const char *gn = rbe_group_names_str(e);
    const char *dst = rb_effect_dest_str(e) ? rb_effect_dest_str(e) : "";

    if (rb_core_zone_is(effective_source, RB_CORE_ZONE_DECK) || rb_core_zone_is(effective_source, RB_CORE_ZONE_DECK_TOP))
        return rb_move_resolve_from_deck(g, actor, e, use_p2, count, ctype, gn, out_ids, max);
    if (rb_core_zone_is(effective_source, RB_CORE_ZONE_DECK_BOTTOM))
        return rb_move_resolve_from_deck_bottom(g, actor, e, use_p2, count, ctype, gn, out_ids, max);
    if (rb_core_zone_is(effective_source, RB_CORE_ZONE_ENERGY_DECK)) {
        /* source.rs:891-905 resolve_from_energy_deck -- the shared optional
           gate runs for every destination except under_member (that shape owns
           its own conditional_optional machinery). Without it an optional
           energy-deck placement executed immediately: HOT PASSION!! placed the
           energy and drew the opponent a card with no prompt, so decline could
           not stop either (parity_cost_and_effect G1/G2). */
        if (!rb_core_zone_is(dst, RB_CORE_ZONE_UNDER_MEMBER) &&
            rb_move_gate_optional_source(g, actor, e, "energy_deck", count))
            return 0;
        return rb_move_resolve_from_energy_deck(g, pl, count, out_ids, max);
    }
    if (rb_core_zone_is(effective_source, RB_CORE_ZONE_STAGE))
        return rb_move_resolve_from_stage(g, actor, e, use_p2, count, out_ids, max);
    if (rb_core_zone_is(effective_source, RB_CORE_ZONE_ENERGY)) {
        if (rb_core_zone_is(dst, RB_CORE_ZONE_ENERGY_DECK)) {
            int n = 0;
            while (n < count && P->energy.n > 0) {
                int card = rb_energy_pop_back(P);
                if (card < 0) break;
                if (n < max) out_ids[n++] = card;
            }
            return n;
        }
        return rb_move_take_cards_from_standard_zone(g, actor, "energy", e, count, 0, 1, out_ids, max);
    }
    if (rb_core_zone_is(effective_source, RB_CORE_ZONE_HAND) || rb_core_zone_is(effective_source, RB_CORE_ZONE_DISCARD) ||
        rb_core_zone_is(effective_source, RB_CORE_ZONE_LIVE_CARD_ZONE) ||
        rb_per_unit_zone_from_str(effective_source) == RB_CORE_ZONE_SUCCESS_LIVE_ZONE)
        return rb_move_take_cards_from_standard_zone(g, actor, effective_source, e, count, 0, 1, out_ids, max);
    if (rb_core_zone_is(effective_source, RB_CORE_ZONE_LOOKED_AT))
        return rb_move_resolve_source_looked_at(g, actor, e, use_p2, count, out_ids, max);
    if (rb_core_zone_is(effective_source, RB_CORE_ZONE_SELECTED_CARDS)) {
        int n = 0;
        for (int i = 0; i < g->n_selected_cards && n < max; i++)
            out_ids[n++] = g->selected_cards[i];
        return n;
    }
    if (rb_core_zone_is(effective_source, RB_CORE_ZONE_REVEALED_CARDS)) {
        int n = 0;
        for (int i = 0; i < g->revealed.n && n < max; i++) {
            if (ctype && !rb_card_matches_type(g->revealed.v[i].card, ctype)) continue;
            if (gn && !rb_card_matches_group_str(g->revealed.v[i].card, gn)) continue;
            out_ids[n++] = g->revealed.v[i].card;
        }
        /* The take REMOVES the collected ids from the pool: in Rust the
           revealed cards ARE the collection being moved from, so a later
           condition over revealed_cards can no longer see them. The C used to
           leave them in place and clear the pool later (at live end), so a
           live-success score effect that ran after a move still counted a
           card the move had taken (parity_score_per_card2 Q253 case 2:
           Kanan moved the only revealed live, GALAXY still scored +1).
           Removal is one occurrence per collected id, matching the Vec take. */
        for (int i = 0; i < n; i++) rb_revealed_remove(g, out_ids[i]);
        return n;
    }
    if (rb_core_zone_is(effective_source, RB_CORE_ZONE_UNDER_MEMBER))
        return rb_move_resolve_from_under_member(g, actor, e, use_p2, out_ids, max);
    return 0;
}

/* ── resolve_from_revealed_cards ── */
int rb_move_resolve_from_revealed_cards(GameState *g, int actor, AbilityEffect *e,
                                         int count, int is_all, int is_max,
                                         int *out_ids, int max) {
    if (!g || !out_ids) return 0;
    int can_skip = is_max || e->is_optional;
    /* source.rs:352-394 — a revealed-cards move with an explicit target reads
       ONLY that seat's reveals (unrecorded owner fails closed); no target
       reads the whole pool. */
    int wanted_seat = -2;   /* unscoped */
    if (e->target && *e->target) {
        const char *tgt = e->target;
        if (rb_target_player_is(tgt, RB_TARGET_SELF) ||
            rb_target_player_is(tgt, RB_TARGET_OPPONENT)) {
            int resolved = rb_resolve_target_player(g, tgt);
            if (resolved < 0 || resolved > 1) return 0;
            wanted_seat = resolved;
        } else {
            int explicit_seat = rb_resolve_target_player(g, tgt);
            if (explicit_seat >= 0 && explicit_seat <= 1)
                wanted_seat = explicit_seat;
            else
                wanted_seat = -2;
        }
    }
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, elig_idx, RB_MAX_ZONE);
    RB_TIGHT_HEAP_ARRAY(int, elig_ids, RB_MAX_ZONE);
    if (!elig_idx || !elig_ids) return 0;
#else
    int elig_idx[RB_MAX_ZONE];
    int elig_ids[RB_MAX_ZONE];
#endif
    int ne = 0;
    for (int i = 0; i < g->revealed.n && ne < RB_MAX_ZONE; i++) {
        int cid = g->revealed.v[i].card;
        if (cid == RB_EMPTY_SLOT) continue;
        if (wanted_seat >= 0 && wanted_seat <= 1) {
            int owner = rb_revealed_owner_at(g, i);
            if (owner != wanted_seat) continue;
        }
        elig_idx[ne] = i;
        elig_ids[ne] = cid;
        ne++;
    }
    int take_count = is_all ? ne : (count < ne ? count : ne);
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbCardFilter, filter_heap);
    if (!filter_heap) return 0;
#define filter (*filter_heap)
#else
    RbCardFilter filter;
#endif
    memset(&filter, 0, sizeof(filter));
    if (rbe_cost_limit_has(e)) { filter.has_cost_limit = 1; filter.cost_limit = rbe_cost_limit_int(e); }
    const char *clo = rbe_cost_limit_operator_str(e);
    if (!clo) clo = rbe_cost_operator_str(e);
    if (clo) strncpy(filter.cost_op, clo, sizeof(filter.cost_op) - 1);
    if (rbe_cost_total_has(e)) { filter.has_cost_total = 1; filter.cost_total = rbe_cost_total_int(e); }
    const char *cto = rbe_cost_total_operator_str(e);
    if (cto) strncpy(filter.cost_total_op, cto, sizeof(filter.cost_total_op) - 1);
    const char *gn = rbe_group_names_str(e);
    if (gn) { filter.has_group = 1; strncpy(filter.group, gn, sizeof(filter.group) - 1); }
    /* filter_subset() carries these too (util.rs matching terms): without
       them a select over revealed cards offered every card, so an ability
       whose ONLY revealed cards are non-matching still opened a prompt --
       e.g. KIBIRIVER 「中須かすみを…」 with four filler cards revealed
       (parity_per_card e_kibiriver_no_kasumi_in_revealed). Rust filters the
       candidate list first and no-ops when nothing matches. */
    const char *chs = rbe_characters_str(e);
    if (chs) { strncpy(filter.characters, chs, sizeof(filter.characters) - 1); filter.has_characters = 1; }
    const char *echs = rbe_exclude_characters_str(e);
    if (echs) { strncpy(filter.exclude_characters, echs, sizeof(filter.exclude_characters) - 1); filter.has_exclude_characters = 1; }
    const char *egn = rbe_exclude_group_names_str(e);
    if (egn) strncpy(filter.exclude_group_names, egn, sizeof(filter.exclude_group_names) - 1);
    const char *ctp = rb_move_cmf_card_type(e);
    if (ctp) strncpy(filter.card_type, ctp, sizeof(filter.card_type) - 1);
    /* source.rs:437-482 -- Rust applies the move's `card_property` as its OWN
       predicate after the CardFilter (`filter.matches`), with `negation` inverting
       it. This used to be copied into `filter.ability_filter`, a DIFFERENT field
       (an ability NAME filter): the property was never checked, so every
       revealed card passed (Q251: a [Score] live and a member WITH a blade
       heart were both offered for 「ブレードハートを持たない…」). */
    const char *cp = rbe_card_property_str(e);
    if (cp) strncpy(filter.card_property, cp, sizeof(filter.card_property) - 1);
    filter.negation = rbe_negation_int(e) == 1;

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, matched_idx, RB_MAX_ZONE);
    if (!matched_idx) return 0;
#else
    int matched_idx[RB_MAX_ZONE];
#endif
    int nm = rb_matching_indices_filter(&filter, elig_ids, ne,
                                       matched_idx, RB_MAX_ZONE);
    for (int i = 0; i < nm; i++) matched_idx[i] = elig_idx[matched_idx[i]];
    /* source.rs:426-428 -- cost_limit_min / cost_limit_max are the range
       spelling (「コスト4以上9以下」) and RbCardFilter does not carry them.
       Without this a cost-10 member matched a 4..9 filter and was recovered
       (parity_look_per_card i_suisui_c10: the revealed pool was emptied). */
    {
        int has_min = rbe_cost_limit_min_has(e);
        int has_max = rbe_cost_limit_max_has(e);
        if (has_min || has_max) {
            int lo = has_min ? rbe_cost_limit_min_int(e) : -1;
            int hi = has_max ? rbe_cost_limit_max_int(e) : -1;
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, keep, RB_MAX_ZONE);
            if (!keep) return 0;
#else
            int keep[RB_MAX_ZONE];
#endif
            int nk = 0;
            for (int i = 0; i < nm; i++) {
                Card c;
                if (!rb_decode_card_by_index((uint32_t)g->revealed.v[matched_idx[i]].card, &c)) continue;
                int cost = (int)c.cost;
                rb_free_card(&c);
                if (lo >= 0 && cost < lo) continue;
                if (hi >= 0 && cost > hi) continue;
                keep[nk++] = matched_idx[i];
            }
            for (int i = 0; i < nk; i++) matched_idx[i] = keep[i];
            nm = nk;
        }
    }
    if (rb_debug_enabled("RB_MOVE_DEBUG")) {
        RB_DEBUG_LOG( "[REV_FILTER] n=%d nm=%d ct='%s' grp='%s' prop='%s' neg=%d cl=%d ct_total=%d\n",
                g->revealed.n, nm, filter.card_type, filter.group, filter.card_property,
                filter.negation, filter.has_cost_limit, filter.has_cost_total);
        for (int i = 0; i < g->revealed.n; i++) {
            int one_card = g->revealed.v[i].card;
            int one[1], got = rb_matching_indices_filter(&filter, &one_card, 1, one, 1);
            Card c; const char *no = "?";
            if (rb_decode_card_by_index((uint32_t)g->revealed.v[i].card, &c)) {
                no = rb_card_string(c.card_no_idx); rb_free_card(&c);
            }
            RB_DEBUG_LOG( "[REV_CARD] i=%d cid=%d no=%s match=%d\n", i, g->revealed.v[i].card, no, got);
        }
    }
    if (nm > max) nm = max;
    if (nm == 0) return 0;
    if (take_count < nm || can_skip) {
        rb_move_prompt_card_selection(g, actor, "revealed_cards", take_count, can_skip, e);
        /* source.rs:489-497 -- Rust hands the prompt `Some(matching)`, the
           filtered candidate INDICES, so a display pick maps back to a pool
           position. Without it the answer is read as a raw revealed index and
           can land on an ineligible card (or out of range). */
        if (g->queue.pending.filtered_indices.n == 0) {
            rb_i16vec_assign_int(&g->queue.pending.filtered_indices, matched_idx, nm);
        }
        return 0;
    }
    int actual_take = take_count < nm ? take_count : nm;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, taken, RB_MAX_ZONE);
    if (!taken) return 0;
#else
    int taken[RB_MAX_ZONE];
#endif
    int nt = 0;
    /* source.rs:500-508 -- `matching[..actual_take]` in REVERSE index order, so
       each removal keeps the earlier indices valid. It used to take
       revealed_cards[0..actual_take] regardless of what matched. */
    for (int k = actual_take - 1; k >= 0; k--) {
        int pos = matched_idx[k];
        int cid = rb_revealed_remove_at(g, pos);
        if (cid < 0) continue;
        taken[nt++] = cid;
    }
    /* move/mod.rs:614-633 -- the three post-drain steps. All three were missing,
     * and all three are card-duplication bugs without them, because a REVEAL
     * PEEKS: taking a revealed card copies it, and nothing else removes the
     * original.
     *
     *   1. remove_from_source_hands(&taken)   -- E6, modifiers.rs:2139-2158.
     *      Removes the hand slot, but ONLY for ids in revealed_cost_cards (a
     *      paid cost, not a peek). A deck-top peek leaves the card in hand.
     *   2. the deck sweep (:618-623) -- "the reveal only peeked, not drained.
     *      If the card was from a deck-top reveal, it's still in the deck and
     *      must be removed here to avoid duplication." player1 first, else
     *      player2 -- the else-if is Rust's, so an id in BOTH decks loses one
     *      slot, not two.
     *   3. the waitroom sweep (:627-632) -- yell cards went to the waitroom
     *      after check_live_success drained the resolution zone (Rule 8.4.7), so
     *      the same duplication exists there. Same player1-else-player2 shape.
     * RbPlayer's `deck` is main_deck and `discard` is the waitroom
     * (rabuka.h:795-806); Vec::remove(pos) is a shift-down plus a decrement.
     * NOTE: do NOT widen step 1 to remove hand copies of PEEKED (non-cost)
     * revealed cards -- parity_reveal_provenance pins Rust's exact gate here
     * (modifiers.rs:2146-2147): a peeked card's hand copy survives. */
    rb_remove_from_source_hands(g, taken, nt);
    /* move/mod.rs:510-528 (source.rs:513-528), mirrored exactly: ONE removal
     * per taken id, p1 first for EVERY id. */
    for (int i = 0; i < nt; i++) {
        int id = taken[i];
        int pos = -1;
        for (int j = 0; j < g->p[0].deck.n; j++)
            if (g->p[0].deck.v[j] == id) { pos = j; break; }
        if (pos >= 0) {
            for (int j = pos; j + 1 < g->p[0].deck.n; j++)
                g->p[0].deck.v[j] = g->p[0].deck.v[j + 1];
            g->p[0].deck.n--;
            continue;
        }
        for (int j = 0; j < g->p[1].deck.n; j++)
            if (g->p[1].deck.v[j] == id) { pos = j; break; }
        if (pos >= 0) {
            for (int j = pos; j + 1 < g->p[1].deck.n; j++)
                g->p[1].deck.v[j] = g->p[1].deck.v[j + 1];
            g->p[1].deck.n--;
        }
    }
    /* Same shape for the waitroom sweep (source.rs:520-528). */
    for (int i = 0; i < nt; i++) {
        int id = taken[i];
        int pos = -1;
        for (int j = 0; j < g->p[0].discard.n; j++)
            if (g->p[0].discard.v[j] == id) { pos = j; break; }
        if (pos >= 0) {
            for (int j = pos; j + 1 < g->p[0].discard.n; j++)
                g->p[0].discard.v[j] = g->p[0].discard.v[j + 1];
            g->p[0].discard.n--;
            continue;
        }
        for (int j = 0; j < g->p[1].discard.n; j++)
            if (g->p[1].discard.v[j] == id) { pos = j; break; }
        if (pos >= 0) {
            for (int j = pos; j + 1 < g->p[1].discard.n; j++)
                g->p[1].discard.v[j] = g->p[1].discard.v[j + 1];
            g->p[1].discard.n--;
        }
    }
    /* A LookAndSelect `reveal=true` pick (look.c:1128) left its id in
     * revealed_cards while the card itself sits physically elsewhere, so the
     * three sweeps above (cost-reveal hand / deck / waitroom) did not touch
     * that copy. When a later source="revealed_cards" move takes the id, drop
     * the physical copy here or it duplicates into the destination
     * (soak seed 1353449473 decks=1/1 first=0 step=222, card 3088 in p2.hand
     * and p2.discard[8], and first=0 decks=2/1 step=333 card 3108).
     *
     * The copy is not always in HAND: the same seed at step=225 had card 3022
     * in p1.discard and p1.stage[1] -- it was taken by the look, played to the
     * stage, and only THEN swept. rb_remove_card_from_physical_zones is the
     * port of Rust's remove_one_from_physical_zones and covers the stage
     * (recycling under-cards), so use it instead of a hand-only scan.
     * Scoped to look-reveal provenance so parity_reveal_provenance's plain
     * PEEK case (hand copy deliberately survives) is untouched. */
    for (int i = 0; i < nt; i++) {
        int id = taken[i];
        if (!rb_look_consume_reveal_taken(g, id)) continue;
        rb_remove_card_from_physical_zones(g, id, 1);
    }
    for (int i = 0; i < nt && i < max; i++) out_ids[i] = taken[i];
    return nt;
#ifdef RB_PROFILE_TIGHT
#undef filter
#endif
}
