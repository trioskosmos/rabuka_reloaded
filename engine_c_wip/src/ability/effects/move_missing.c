/* Missing functions ported from move_cards.rs */
#include "rabuka.h"
#include <string.h>
#include <stdlib.h>
#include <stdio.h>

/* Forward declarations (defined in move.c) */
void rb_move_prompt_card_selection(GameState *g, int actor, const char *zone,
                                    int count, int can_skip, AbilityEffect *e);
int rb_move_take_cards_from_standard_zone(GameState *g, int actor,
                                           const char *zone_name,
                                           AbilityEffect *e,
                                           int count, int is_all,
                                           int can_skip, int *out_ids, int max);
int rb_move_resolve_from_zone(GameState *g, int actor, const char *effective_source,
                               AbilityEffect *e, int use_p2, int count,
                               int *out_ids, int max);
int rb_move_resolve_from_recently_moved(GameState *g, int use_p2,
                                        const char *card_type_filter,
                                        const char *group_name,
                                        int *out_ids, int max);
int rb_move_resolve_source_looked_at(GameState *g, int actor, AbilityEffect *e, int use_p2,
                                      int count, int *out_ids, int max);
int rb_move_place_card_with_stage_choice(GameState *g, int actor, int host_cid,
                                           const char *player_target, int card_id,
                                           const char *destination, int vacated_area,
                                           int is_max, int count, const char *state_change,
                                           int deck_position, const char *source_zone,
                                           int allow_occupied_stage, int under_self);
void rb_move_fire_debut_side_effects(GameState *g, int actor, int card_id,
                                     const char *target, const char *source);
void rb_move_prompt_deck_top_or_bottom(GameState *g, int actor, int card_id,
                                         const char *target, const char *source_zone,
                                         int allow_skip);
int rb_move_maybe_prompt_success_replacement(GameState *g, int actor, int card_id,
                                               const char *dest, const char *target);
void rb_move_finalize_card_movement(GameState *g, int actor,
                                     const int *moved_cards, int n_moved,
                                     const char *destination, const char *source,
                                     const char *state_change, const char *target);

int rb_move_optional_gate_source(const char *zone_str);
int rb_move_resolve_cards_from_source(GameState *g, int actor, AbilityEffect *e,
                                        int count, int *out_ids, int max);
static const char *cmf_extra(const AbilityEffect *e, const char *k);
static int extra_true(const AbilityEffect *e, const char *k);
void rb_move_execute_move_cards_both(GameState *g, int actor, AbilityEffect *e);

/* rb_order_prompt_begin lives in src/ability/choice.c (it is the shared body of
 * BOTH Rust producers) and include/rabuka.h is owned elsewhere, so the prototype
 * is declared here verbatim from its definition. `rb_move_handle_order_selection`
 * is reached from choice.c's own SelectTarget dispatcher and needs no decl here. */
extern int rb_order_prompt_begin(GameState *g, int actor, const int *cards, int n,
                                  int reverse_pool);
/* core/game_state/abilities/mod.rs:763 purge_revealed_snapshot, defined in
 * src/core/modifiers.c. */
extern void rb_purge_revealed_snapshot(GameState *g, int card_id);

static int move_port_remove_any(GameState *g, int pl, int cid) {
    RbPlayer *P = &g->p[pl];
    for (int i = 0; i < P->hand.n; i++) if (P->hand.cards[i] == cid) {
        for (int k = i; k < P->hand.n - 1; k++) P->hand.cards[k] = P->hand.cards[k + 1];
        P->hand.n--; return 1;
    }
    for (int i = 0; i < P->discard.n; i++) if (P->discard.cards[i] == cid) {
        for (int k = i; k < P->discard.n - 1; k++) P->discard.cards[k] = P->discard.cards[k + 1];
        P->discard.n--; return 1;
    }
    for (int i = 0; i < P->deck.n; i++) if (P->deck.cards[i] == cid) {
        for (int k = i; k < P->deck.n - 1; k++) P->deck.cards[k] = P->deck.cards[k + 1];
        P->deck.n--; return 1;
    }
    for (int i = 0; i < P->energy.n; i++) if (P->energy.cards[i] == cid) {
        for (int k = i; k < P->energy.n - 1; k++) P->energy.cards[k] = P->energy.cards[k + 1];
        P->energy.n--; return 1;
    }
    for (int i = 0; i < P->live.n; i++) if (P->live.cards[i] == cid) {
        for (int k = i; k < P->live.n - 1; k++) P->live.cards[k] = P->live.cards[k + 1];
        P->live.n--; return 1;
    }
    for (int i = 0; i < P->success.n; i++) if (P->success.cards[i] == cid) {
        for (int k = i; k < P->success.n - 1; k++) P->success.cards[k] = P->success.cards[k + 1];
        P->success.n--; return 1;
    }
    for (int i = 0; i < RB_STAGE_SIZE; i++) if (P->stage[i] == cid) {
        P->stage[i] = RB_EMPTY_SLOT;
        P->stage_wait[i] = 0;
        return 1;
    }
    return 0;
}

static int move_port_same_area(GameState *g, int pl, int cid, int area) {
    RbPlayer *P = &g->p[pl];
    int slot = -1;
    if (area >= 0 && area < RB_STAGE_SIZE && P->stage[area] == RB_EMPTY_SLOT) slot = area;
    if (slot < 0)
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (P->stage[i] == RB_EMPTY_SLOT) { slot = i; break; }
    if (slot < 0) {
        /* Rust util.rs:2183-2190 — with no empty slot the card falls back to hand. */
        if (P->hand.n < RB_MAX_ZONE) { P->hand.cards[P->hand.n++] = cid; return 1; }
        rb_waitroom_add(P, cid);
        return 1;
    }
    P->stage[slot] = cid;
    P->stage_wait[slot] = 0;
    g->stage_arrived[pl][slot] = 1;
    return 1;
}

/* Rust move_cards.rs:1567-1578 parse_effect_deck_pos — the wire `position` is a
   1-based deck slot; it maps to a 0-based index, and an unparsable/absent value
   means "no position". */
/* Rule 4.8.2: the main deck's order is managed, so a position is an index into
   that order. */
static int cmf_effect_deck_pos(const AbilityEffect *e) {
    const char *v = cmf_extra(e, "position");
    if (!v || !*v) return -1;
    for (const char *p = v; *p; p++)
        if (*p < '0' || *p > '9') return -1;
    long n = strtol(v, NULL, 10);
    if (n <= 0) return 0;
    if (n - 1 > RB_MAX_ZONE) n = (long)RB_MAX_ZONE + 1;
    return (int)(n - 1);
}

/* Rust move_cards.rs:2030-2031 — effect.distinct_any() is a dedupe variant. */
static int cmf_distinct_dedupe(const AbilityEffect *e) {
    const char *v = cmf_extra(e, "distinct");
    if (!v) return 0;
    return !strcmp(v, "card_name") || !strcmp(v, "true") || !strcmp(v, "distinct");
}

int rb_dedupe_by_normalized_name(const int *items, int n, int *out, int max);

/* ── maybe_prompt_deck_order ────────────────────────────────────────────────
 * Rust twin: engine/src/ability/effects/move/mod.rs, `maybe_prompt_deck_order`
 * (doc comment read in the live tree 2026-10-03: "Deck-order prompt for
 * multi-card moves to the deck with AnyOrder. Returns true when the prompt was
 * issued (caller must return early)."), called from `execute_move_cards` at the
 * position after the two `taken.is_empty()` early-outs and BEFORE the distinct
 * dedupe. Rust reference, cited by content because that file is being edited:
 *
 *   let is_deck_dest = Zone::from_str(destination) == Some(Zone::Deck)
 *       || Zone::from_str(destination) == Some(Zone::DeckTop)
 *       || Zone::from_str(destination) == Some(Zone::DeckBottom);
 *   let is_eligible_source = Zone::from_str(source) == Some(Zone::Discard)
 *       || Zone::from_str(source) == Some(Zone::SelectedCards)
 *       || Zone::from_str(source) == Some(Zone::Hand)
 *       || (Zone::from_str(source) == Some(Zone::LookedAt)
 *           && hint.all_any.unwrap_or(false));
 *   if !(is_eligible_source && is_deck_dest
 *        && hint.placement_order == Some(PlacementOrder::AnyOrder)
 *        && taken.len() > 1) { return false; }
 *   moved_cards.extend(taken.iter().copied());
 *   let mut order_pool = taken.to_vec();
 *   if Zone::from_str(source) == Some(Zone::Hand) { order_pool.reverse(); }
 *   gs.looked_at_cards = order_pool.into();
 *   self.awaiting.choice = Some(Choice::SelectTarget { target: "order", ... });
 *   self.in_flight.execution_context = LookAndSelect { Finalize { deck } };
 *   true
 *
 * `DeckOrderHint::of(effect)` is exactly `{ all_any: effect.all_any(),
 * placement_order: effect.placement_order_any() }`, and only AnyOrder reaches the
 * prompt; vm.c's effect_decode_placement_order only ever writes the literal
 * "any_order" into the extras table, so the string comparison below IS the
 * `== Some(PlacementOrder::AnyOrder)` test.
 *
 * The three statements that actually do something are the shared body of BOTH
 * Rust producers and already exist in choice.c as rb_order_prompt_begin, which
 * also owns the prompt's answer state (the file-static ordered list and the
 * looked_at pool owner). So this function is the PRODUCER's predicate and
 * nothing else: it decides whether the prompt is due and forwards the cards.
 *
 * `moved_cards.extend(taken)` is deliberately NOT mirrored: `moved_cards` in
 * Rust is a LOCAL `Vec::new()` in `execute_move_cards` and the caller returns
 * `Ok(())` immediately after a true, so the accumulator is dropped unread. It is
 * dropped in the C too.
 *
 * Returns 1 when the prompt was issued (the caller must return early), 0
 * otherwise. `actor` must be the SEAT whose zones the cards were taken from —
 * in Rust that is implicit (one global `gs.looked_at_cards`), in C it selects
 * which g_look[] pool rb_order_prompt_begin fills and which deck the answer
 * handler inserts into. */
/* Rule 4.1.3 / 4.8.2: the main deck's order is managed; 4.1.5: when several
 * cards are placed in one zone at once, the player the zone belongs to decides
 * their order -- this prompt is that decision. */
static int cmf_zone_is_deck_dest(const char *destination) {
    if (!destination) return 0;
    return !strcmp(destination, "deck") ||
           !strcmp(destination, "deck_top") ||
           !strcmp(destination, "deck_bottom");
}

static int cmf_zone_is_order_eligible_source(const char *source,
                                             const AbilityEffect *e) {
    if (!source || !*source) return 0;
    if (!strcmp(source, "discard") ||
        !strcmp(source, "selected_cards") ||
        !strcmp(source, "hand") ||
        /* mod.rs:277-279 — PL!S-pb2-001-PP ab#1: under-member live cards
         * placed on the deck in any order (「好きな順番でデッキの上に置く」).
         * rb_move_resolve_cards_from_source already removed them from the
         * under_cards bag, so the relay removal below must NOT run for this
         * source (it is not in the relay set). */
        !strcmp(source, "under_member")) return 1;
    /* LookedAt is eligible ONLY with an explicit 「〜すべて〜」; `all_any` is
     * `effect.all_any()`, which vm.c stores in the extras table. */
    if (!strcmp(source, "looked_at")) return extra_true(e, "all");
    return 0;
}

int rb_move_maybe_prompt_deck_order(GameState *g, int actor, const AbilityEffect *e,
                                   const int *taken, int n_taken) {
    if (getenv("RB_MOVE_DEBUG") && e)
        fprintf(stderr, "[ORDER_PROMPT] n_taken=%d dest=%s src=%s po=%s\n", n_taken,
                e->destination ? e->destination : "-", e->source ? e->source : "-",
                cmf_extra(e, "placement_order") ? cmf_extra(e, "placement_order") : "-");
    if (!g || !e || !taken) return 0;
    if (n_taken <= 1) return 0;              /* `taken.len() > 1` */
    if (!cmf_zone_is_deck_dest(e->destination)) return 0;
    const char *source = (e->source && e->source[0]) ? e->source : "";
    if (!cmf_zone_is_order_eligible_source(source, e)) return 0;
    const char *po = cmf_extra(e, "placement_order");
    if (!po || strcmp(po, "any_order") != 0) return 0;
    /* `order_pool.reverse()` for a Hand source (Rust mod.rs:1906-1908). */
    extern void rb_order_prompt_set_to_bottom(int v);
    rb_order_prompt_set_to_bottom(!strcmp(e->destination, "deck_bottom"));
    if (rb_order_prompt_begin(g, actor, taken, n_taken,
                             !strcmp(source, "hand") ? 1 : 0)) {
        /* Rust removes the taken cards from the source BEFORE this prompt:
           execute_move_cards takes them, then maybe_prompt_deck_order returns
           Ok(()) and the placement loop never runs (mod.rs:2272 vs :2284).
           The C raised the prompt before its removal loop, so the ordered
           cards were put on the deck but stayed in the waitroom (measured
           gin_ko / bp4_004). RELAY sources only: they are a selection, not a
           take, so nothing has removed them yet. A hand/discard take is
           already consumed by its own path -- removing those too emptied the
           hand in parity_realcard_walkthrough D2 (2 -> 0). */
        int relay = !strcmp(source, "selected_cards") ||
                    !strcmp(source, "those_cards") ||
                    !strcmp(source, "recently_moved") ||
                    !strcmp(source, "preceding_moved");
        if (relay)
            for (int i = 0; i < n_taken; i++) move_port_remove_any(g, actor, taken[i]);
        return 1;
    }
    return 0;
}

void rb_move_execute_move_cards_ported(GameState *g, int actor, AbilityEffect *e) {
    if (!g || !e) return;
    /* move/mod.rs:2105-2112 — `source` and `destination` are the effect's own
     * wire fields, `unwrap_or_default()`, i.e. "" both when the key is absent and
     * when it decodes to an empty string. Rust applies NO defaulting here and
     * then hands those SAME two strings to place_taken_cards (:2292-2308) and to
     * finalize_card_movement (:2315-2322), so this local must stay raw:
     *   - place_card_with_stage_choice's `Err(_)` arm (mod.rs:2031-2043) puts the
     *     card back into `source`, and util.rs:2499-2504 sends an EMPTY source to
     *     the waitroom — the old "hand" put it back in the hand;
     *   - the under_member self-displacement test (placement.rs:175-176) is
     *     `Zone::from_str(source_zone) == Some(Stage) || source_zone.is_empty()`,
     *     so "" is the self-displacement case, "hand" is not.
     * The waitroom DEFAULT lives where Rust puts it, inside the resolver:
     * rb_move_resolve_cards_from_source (move.c) is the twin of
     * mod.rs:358-362. */
    const char *source = (e->source && e->source[0]) ? e->source : "";
    /* util.rs:2499-2504 — an empty destination is the WAITROOM, so spelling it
     * "discard" here is the same placement and keeps the destination checks at
     * :150 and :203 (empty_area / stage-full) reading the same names Rust's
     * Zone::from_str sees. */
    const char *destination = e->destination ? e->destination : "discard";
    /* Rust move_cards.rs:1866-1872 — `count` is the effect's own count (0 when
       absent); `is_all` is a separate flag. move.c instead encodes "all" as a
       negative count, so the raw value has to reach the resolver unchanged —
       saturating it to RB_MAX_ZONE here silently turned every `all: true` take
       into an unsatisfiable "take everything" request. */
    int raw_count = e->count;
    /* A SELF-COST move moves the activating card itself -- exactly one card.
       An absent count decodes as -1, which the resolver reads as "all", so
       PL!-bp8-005-P's optional self→deck-bottom move took the whole waitroom
       (itself AND the live it was about to recover). Rust reads count 0 and a
       separate is_all flag (move/mod.rs:508-514, :528-531), and self_cost is
       passed as its own bit (:688), never as "all". */
    if (raw_count < 0 && extra_true(e, "self_cost") &&
        !extra_true(e, "all") && !extra_true(e, "multiple_targets"))
        raw_count = 1;
    /* move/mod.rs:508-514 -- Rust's count is `effect.count` if present, ELSE
       `resolve_dynamic_count`, else 0. The C decodes an absent count as -1
       (which elsewhere encodes `all`), so the dynamic resolver may only replace
       it when the effect really carries a DynamicCount: a plain all-move must
       keep its negative count. MEASURED without this: 優木せつ菜 PL!N-PR-032-PR
       「控え室が8枚未満なら その差の枚数を…」 milled nothing (parity_sequential
       A1: got 5 expected 8). */
    if (raw_count < 0 && rb_effect_has_dynamic_count(e))
        raw_count = rb_effect_count(g, actor, g->activating_card, e, g->last_draw_count);
    int place_count = raw_count < 0 ? RB_MAX_ZONE : raw_count;

    /* Rust move_cards.rs:769-781 -- Both-players moves ("both", or legacy
       multiple-target "deck") go through the dedicated both path (opponent
       first, then self). The C only carried the LEGACY term, so a
       target:"both" move to any other destination silently ran for the actor
       seat alone (parity_per_card2 a3: P2 drew but never discarded). */
    if ((e->target && !strcmp(e->target, "both")) ||
        (e->target && !strcmp(e->target, "deck") && extra_true(e, "multiple_targets"))) {
        rb_move_execute_move_cards_both(g, actor, e);
        return;
    }

    int pl = actor;
    if (e->target && !strcmp(e->target, "opponent")) pl = actor ^ 1;
    if (pl < 0 || pl > 1) pl = actor;
    /* move/mod.rs:534 `let mut vacated_stage_area = gs.last_vacated_stage_area;`
       -- Rust CAPTURES the value at the top of execute_move_cards and keeps it
       in a LOCAL for the whole move, then clears the global at :649. The C
       reset lives in rb_move_resolve_cards_from_source (called below), so the
       pre-reset value has to be saved here or a baton-touch vacated area is
       lost before the placement reads it (full_round B1/B7: the deploy from
       the waitroom prompted for a position although Rust places it straight
       back into the other baton-passed area). */
/* Rule 9.6.2.3.3.1: baton touch is the event that vacated that area. */
    int vacated_at_entry = g->baton_last_vacated_area[pl];

    /* Rust move_cards.rs:1976-1982 — 「メンバーのいないエリアに」 is a no-op when the
       target already has no empty slot; the move must not even take a card. */
    if (!strcmp(destination, "empty_area")) {
        int tp = rb_resolve_target_player(g, e->target ? e->target : "self");
        if (tp < 0 || tp > 1) tp = actor;
        int any_empty = 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (g->p[tp].stage[i] == RB_EMPTY_SLOT) { any_empty = 1; break; }
        if (!any_empty) return;
    }

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
    if (!ids) return;
#else
    int ids[RB_MAX_ZONE];
#endif
    int n = rb_move_resolve_cards_from_source(g, actor, e, raw_count, ids, RB_MAX_ZONE);
    fprintf(stderr, "[MCARD] actor=%d pl=%d source='%s' dest='%s' raw=%d n=%d first=%d target='%s' pending=%d\n",
            actor, pl, source, destination, raw_count, n, n > 0 ? ids[0] : -1,
            e->target ? e->target : "-", rb_has_pending_choice(g));
    if (n > 1) {
        fprintf(stderr, "[MCARD_IDS]");
        for (int mi = 0; mi < n; mi++) fprintf(stderr, " %d", ids[mi]);
        fprintf(stderr, "\n");
    }
    if (rb_has_pending_choice(g)) return;

    /* Rust move_cards.rs:2005-2009 and 2015-2024 — an optional move that found
       nothing reports "the cost was not paid"; inside an all-or-nothing optional
       placement it also marks the move incomplete so the trailing
       「そうしたとき」 consequence is skipped. */
/* Rule 9.7.3.1.1: an optional cost may be declined, and then the auto
   ability is not played. */
    /* Q118 (move/mod.rs:719-733): an armed all-or-nothing placement that found
       nothing and offered no choice is incomplete -- 「そうしたとき」 must not fire. */
    if (n <= 0) {
        /* Inline-path fallback latch: a following conditional_on_optional
           branches on whether this optional step happened (0 = no, 1 = yes on
           the entry). With no entry, store it on the queue (2 = declined). */
        if (e->is_optional) g->queue.last_optional_cost_result = 2;
        if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
            if (e->is_optional) g->queue.entries[g->queue.cur].optional_cost_result = 0;
            /* Armed-and-incomplete = 2 (Some(false)); an unarmed entry stays
               0 (None). See draw.c's encoding note. */
            if (g->queue.entries[g->queue.cur].optional_moves_all_moved >= 1)
                g->queue.entries[g->queue.cur].optional_moves_all_moved = 2;
        }
        return;
    }
    /* The optional step did happen. Same fallback, paid side. */
    if (e->is_optional) g->queue.last_optional_cost_result = 1;

    /* Rust `execute_move_cards` calls maybe_prompt_deck_order HERE — after the
     * optional / all-or-nothing `taken.is_empty()` guards above and BEFORE the
     * distinct dedupe below (mod.rs:2272 against :2284, read in the live tree
     * 2026-10-03). A true return is Rust's `return Ok(())`: the take is never
     * placed, because the cards are still in the pool waiting for the order, and
     * rb_move_handle_order_selection is what puts them on the deck. `pl` is the
     * seat rb_move_resolve_cards_from_source searched — in Rust that choice is
     * implicit (one global gs.looked_at_cards) and made from ability_master_id;
     * here it is the same seat this function already computed at the top. */
    if (rb_move_maybe_prompt_deck_order(g, pl, e, ids, n)) return;

    /* Rust move_cards.rs:2030-2037 — distinct card-name filter; if the deduped
       take is short of `count` the whole move is dropped. */
    if (cmf_distinct_dedupe(e)) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, deduped, RB_MAX_ZONE);
        if (!deduped) return;
#else
        int deduped[RB_MAX_ZONE];
#endif
        int dn = rb_dedupe_by_normalized_name(ids, n, deduped, RB_MAX_ZONE);
        if (dn < place_count && raw_count > 0) return;
        for (int i = 0; i < dn; i++) ids[i] = deduped[i];
        n = dn;
    }

    int source_is_relay = !strcmp(source, "selected_cards") ||
                          !strcmp(source, "those_cards") ||
                          !strcmp(source, "recently_moved") ||
                          !strcmp(source, "preceding_moved") ||
                          !strcmp(source, "revealed_cards");
    const char *state = cmf_extra(e, "state_change");
    int is_max = extra_true(e, "max");
    int allow_occupied = extra_true(e, "allow_occupied_stage");
    int under_self = extra_true(e, "under_self");
    int deck_pos = cmf_effect_deck_pos(e);
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[DECK_POS] pos=%d dest='%s' src='%s'\n",
                deck_pos, destination ? destination : "-", source ? source : "-");
    /* Rust move_cards.rs:1892/1960 — the vacated area is read once, before the
       per-card placement loop, and is the same value for every card. */
    int vacated = g->baton_last_vacated_area[pl];
    if (vacated < 0) vacated = vacated_at_entry;   /* move/mod.rs:534 local */
    /* move/mod.rs:581-603 -- baton_arrival_area. A baton-DISPLACED member that
       moves from the waitroom to under_member with self_target lands under the
       member that arrived by that baton touch, so the arriving card's stage
       area is the vacated/destination area. Without it the under-member host
       prompt opened over the whole stage and the answer placed the displaced
       member under whichever member sat at the picked index
       (parity_jidou test_baton_displaced_self_placed_under_specific_arriver_slot:
       kanon went under the LEFT member instead of the centre arriver). */
    int baton_self_tgt = extra_true(e, "self_target") ||
                         (e->self_target_field[0] &&
                          !strcmp(e->self_target_field, "true"));
    if (vacated < 0 && !strcmp(destination, "under_member") &&
        !strcmp(source, "discard") && baton_self_tgt && e->condition) {
        int baton_cond = 0;
        for (uint32_t ci = 0; ci < e->condition->n_fields; ci++)
            if (!strcmp(e->condition->fields[ci].key, "baton_touch_trigger") &&
                e->condition->fields[ci].v.tag == RB_TAG_TRUE) baton_cond = 1;
        if (baton_cond) {
            int arriving = g->baton_touch_arriving_card_id;
            for (int s = 0; arriving >= 0 && s < RB_STAGE_SIZE; s++)
                if (g->p[pl].stage[s] == arriving) { vacated = s; break; }
            if (getenv("RB_MOVE_DEBUG"))
                fprintf(stderr, "[BATON_UNDER] arriving=%d vacated=%d\n", arriving, vacated);
        }
    }

    /* Rust move_cards.rs:1762-1784 — a `stage` destination with no free slot and
       no allow_occupied_stage sends the whole take to the waitroom (still counted
       as moved, so finalize runs and the movement event is recorded). */
    if (!strcmp(destination, "stage") && !allow_occupied) {
        int any_empty = 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (g->p[pl].stage[i] == RB_EMPTY_SLOT) { any_empty = 1; break; }
        if (!any_empty) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, staged, RB_MAX_ZONE);
            if (!staged) return;
#else
            int staged[RB_MAX_ZONE];
#endif
            for (int i = 0; i < n; i++) { rb_waitroom_add(&g->p[pl], ids[i]); staged[i] = ids[i]; }
            rb_move_finalize_card_movement(g, actor, staged, n, destination, source,
                                           state, e->target);
            return;
        }
    }

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, moved, RB_MAX_ZONE);
    if (!moved) return;
#else
    int moved[RB_MAX_ZONE];
#endif
    int nm = 0;
    for (int i = 0; i < n; i++) {
        int cid = ids[i];
        /* revealed_cards is DRAINED by its resolver (rb_move_resolve_from_
           revealed_cards removes every taken id before returning them), and
           move_port_remove_any does not even scan that zone. Calling it here
           therefore removes a copy from the DESTINATION we just wrote: with
           four copies of one filler id in the revealed pool, each iteration
           removed the previous discard entry and re-placed it, so four moved
           cards netted ONE in the waitroom (parity_per_card
           e_kibiriver_no_kasumi_in_revealed: [MCARD] n=4, discard.n=1). */
        if (source_is_relay && strcmp(source, "revealed_cards") != 0)
            move_port_remove_any(g, pl, cid);
        /* Rule 9.10: the success-zone placement may be replaced by a
           registered replacement effect. */
        if (rb_move_maybe_prompt_success_replacement(g, pl, cid, destination, e->target)) return;
        int placed = 0;
        if (!strcmp(destination, "same_area")) {
            placed = move_port_same_area(g, pl, cid, vacated);
        } else if (cmf_zone_is_deck_dest(destination) && deck_pos >= 0 && !is_max) {
            /* Rust move/mod.rs:418-428 tests `ZoneId::from_str(destination) ==
               Some(ZoneId::Deck)`, and from_str maps deck_top/deck_bottom to
               Deck as well. The C compared the raw string to "deck", so
               PL!S-bp7-010-N's 「上から4番目」 (destination deck_top, position
               4) skipped this arm and prepended the card to the TOP instead of
               inserting at index 3. */
            /* Rust move_cards.rs:1795-1805 — an explicit `position` inserts the
               card at that deck index instead of going through the stage-choice
               placement path. */
            RbBag *deck = &g->p[pl].deck;
            if (deck->n < RB_MAX_ZONE) {
                int idx = deck_pos < deck->n ? deck_pos : deck->n;
                for (int k = deck->n; k > idx; k--) deck->cards[k] = deck->cards[k - 1];
                deck->cards[idx] = cid;
                deck->n++;
                placed = 1;
            }
        } else if (!strcmp(destination, "deck_top_or_bottom")) {
            fprintf(stderr, "[MOVE_TB] i=%d n=%d cid=%d source='%s' dest='%s' optional=%d target='%s' raw_count=%d\n",
                    i, n, cid, source ? source : "-", destination,
                    e->is_optional ? 1 : 0, e->target ? e->target : "-", raw_count);
            rb_move_prompt_deck_top_or_bottom(g, actor, cid, e->target, source, e->is_optional);
            g->queue.resume_eff = e;
            g->queue.resume_actor = actor;
            return;
        } else if (!strcmp(destination, "energy_zone") &&
                   !strcmp(source, "under_member")) {
            /* The under_member resolver ALREADY moved these energy cards into
               the energy zone (in WAIT state) and returned them:
               drain_under_cards_to_energy_zone_limit appends to the energy bag,
               transport.rs:12-66, and the resumed branch returns them,
               source.rs:1837-1852. Placing them again here would append a
               SECOND copy of each physical card. Rust's Burn!! expects ONE per
               moved card: 8 + 2 == 10 and active_count still 8
               (live_success_under_member_count_score_test.rs:150-170). Skip the
               re-append and keep the drain's wait orientation
               (rb_mods_clear_card below would drop it). */
/* Rule 4.5.5: under-cards belong to the member area -- one physical card,
   already moved by the drain, so no second append. */
            moved[nm++] = cid;
            continue;
        } else {
            int r = rb_move_place_card_with_stage_choice(g, actor, -1, e->target,
                cid, destination, vacated, is_max, place_count, state, deck_pos, source,
                allow_occupied, under_self);
            if (r == 1) return;  /* a sub-choice was issued; the queue resumes it */
            placed = (r == 0);
        }
        if (!placed) {
            rb_place_card_in_zone(g, pl, cid,
                                  !strcmp(source, "those_cards") ? "discard" : source, -1);
            continue;
        }
        /* Rule 4.1.4: on a zone change the card is new in the destination and
           effects from the old zone do not carry over (member area -> member
           area is the exception). */
        rb_mods_clear_card(&g->mods, cid);
        /* Rust's move_cards (utility.rs:244) calls purge_revealed_snapshot
         * after every physical transfer: once this card has been re-homed,
         * any revealed_cards visibility entry for it is stale and a later
         * source="revealed_cards" effect would copy it a second time. The
         * source="revealed_cards" move is itself draining that pool, so no
         * purge is needed there (and purging mid-batch would drop later
         * aliased ids). Measured: seed 1353449473 decks=1/1 first=0 step=577,
         * card 3086 in p2.hand and p2.discard[3]. */
        if (strcmp(source, "revealed_cards") != 0)
            rb_purge_revealed_snapshot(g, cid);
        moved[nm++] = cid;
    }
    if (nm > 0)
        rb_move_finalize_card_movement(g, actor, moved, nm, destination, source,
                                       state, e->target);
    if (nm > 0)
        /* Movement-triggered 自動 watchers over this batch (ren ab#1).
           finalize recorded recently_moved above; arm the scan now. The
           scan existed with zero engine callers before this hook. */
/* Rule 9.7.4: a zone move is an 領域移動誘発 trigger event. */
        rb_trigger_auto_abilities_for_movement(g, actor);
    /* Rust move_cards.rs:2316-2321 — the debut side effects are fired by
       finalize_card_movement itself, and only for Zone::Stage. Firing them here
       as well double-counted every 「登場」 for a `stage` destination. */
/* Rule 11.5.2: 登場 is the auto ability triggered by a member being placed
   into the member area. */
}

int rb_move_looked_at_matches(GameState *g, int cid, AbilityEffect *e);
int rb_move_resolve_cost_limit_reference(const GameState *g, const AbilityEffect *e);

/* Rule 5.7: 見る only informs -- looking does not move the cards; the take is
   the separate instruction. Rule 9.6.3.1.1: the optional prompt below is an
   up-to-N take. */
int rb_move_resolve_source_looked_at(GameState *g, int actor, AbilityEffect *e, int use_p2,
                                      int count, int *out_ids, int max) {
    if (!g || !e || !out_ids || max <= 0 || actor < 0 || actor > 1) return 0;
    int pl = use_p2 ? 1 : 0;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, cards, RB_MAX_ZONE);
    RB_TIGHT_HEAP_ARRAY(int, matching, RB_MAX_ZONE);
    if (!cards || !matching) return 0;
#else
    int cards[RB_MAX_ZONE], matching[RB_MAX_ZONE];
#endif
    int nm = 0;
    int n = rb_looked_at_pool(pl, cards, RB_MAX_ZONE);
    int is_all = e->count < 0;
    for (int i = 0; i < e->n_extra; i++)
        if (e->extra_k[i] && !strcmp(e->extra_k[i], "all") && e->extra_v[i])
            is_all |= !strcmp(e->extra_v[i], "true") || !strcmp(e->extra_v[i], "1");
    for (int i = 0; i < n; i++)
        if (rb_move_looked_at_matches(g, cards[i], e)) matching[nm++] = cards[i];
    fprintf(stderr, "[LOOKED_MOVE] pool=%d match=%d count=%d all=%d dest='%s' ct='%s' first=%d\n",
            n, nm, count, is_all, e->destination ? e->destination : "-",
            e->card_type_field[0] ? e->card_type_field : "-",
            n > 0 ? cards[0] : -1);
    int take = is_all ? nm : (count < nm ? count : nm);
    if (take > max) take = max;
    if (take <= 0) return 0;
    if (e->is_optional) {
        /* Rust's execute_effect always runs attached to a queue entry
           (queue.rs:311-409), so the prompt has one to host it and to carry
           choice_player_id. The C can reach this park with n_entries == 0
           (measured parity_queue_resume test_skip_chain_does_not_grow_the_queue:
           the drained entry reads back NULL). */
        extern int rb_queue_ensure_current_entry(GameState *g, const char *player_id);
        rb_queue_ensure_current_entry(g, actor == 0 ? "p1" : "p2");
        rb_move_prompt_card_selection(g, actor, "looked_at", take, 1, e);
        const char *dest = e->destination ? e->destination : "discard";
        char desc[128];
        snprintf(desc, sizeof(desc), "Move up to %d looked-at card(s) to %s?", take, dest);
        rb_choice_set_description(&g->queue.pending, desc);
        if (e->card_type_field[0])
            snprintf(g->queue.pending.card_type, sizeof(g->queue.pending.card_type), "%s", e->card_type_field);
        g->queue.pending.cost_limit = rb_move_resolve_cost_limit_reference(g, e);
        snprintf(g->queue.pending.cost_limit_op, sizeof(g->queue.pending.cost_limit_op), "<=");
        for (int i = 0; i < e->n_extra; i++)
            if (e->extra_k[i] && e->extra_v[i] &&
                (!strcmp(e->extra_k[i], "cost_limit_operator") || !strcmp(e->extra_k[i], "cost_operator")))
                snprintf(g->queue.pending.cost_limit_op, sizeof(g->queue.pending.cost_limit_op), "%s", e->extra_v[i]);
        snprintf(g->queue.pending.target_player_id, sizeof(g->queue.pending.target_player_id), "%s", pl ? "p2" : "p1");
        g->n_recently_moved = 0;
        g->n_those_cards = 0;
        g->queue.resume_mode = 6;
        g->queue.resume_eff = e;
        g->queue.resume_actor = actor;
        g->queue.resume_draw_target = pl;
        g->queue.resume_draw_count = take;
        g->queue.resume_draw_self_id = 0;
        return 0;
    }
    int taken = 0;
    for (int i = 0; i < take; i++)
        if (rb_look_remove(pl, matching[i])) out_ids[taken++] = matching[i];
    return taken;
}

static const char *cmf_extra(const AbilityEffect *e, const char *k) {
    if (!e || !k) return NULL;
    for (int i = 0; i < e->n_extra; i++)
        if (e->extra_k[i] && !strcmp(e->extra_k[i], k)) return e->extra_v[i];
    return NULL;
}

static int extra_true(const AbilityEffect *e, const char *k) {
    const char *v = cmf_extra(e, k);
    return v && (!strcmp(v, "true") || !strcmp(v, "1"));
}

/* TOMBSTONE (2026-10-03). A private duplicate of `remove_card_from_any_zone`
 * used to sit here with ZERO call sites in this file (gcc -Wunused-function).
 * DELETED, after measuring deadness three ways rather than trusting the flag:
 *   (1) whole-tree grep over every .c and .h: this file's copy had 1 hit, its own
 *       definition; move.c:476 holds the other copy and THAT one has two real
 *       call sites (move.c:1212 / :1772);
 *   (2) it is `static`, so it cannot be reached from any other translation unit
 *       — zero C callers therefore does not leave a hidden user here, and the
 *       name is file-local so there is no other symbol to collide with;
 *   (3) Rust has exactly ONE `util::remove_card_from_any_zone` and one
 *       `move_port_remove_any` shape in this file is a separate, LIVE twin
 *       (called from rb_move_execute_move_cards_ported), so nothing that the
 *       deleted copy could have served is now unserved.
 * ⚠ The live twin in THIS file is `move_port_remove_any`, and it is NOT
 * byte-equivalent to move.c's copy or to Rust's: it omits the `last_vacated`
 * out-parameter write and it additionally scans the deck and success-live bags.
 * That divergence is pre-existing and belongs to whoever owns the relay-source
 * arm, not to a deletion. */

/*
static void remove_card_from_any_zone(RbPlayer *P, int *last_vacated, int cid) {
    int i;
    for (i = 0; i < P->hand.n; i++) if (P->hand.cards[i] == cid) {
        for (int k = i; k < P->hand.n - 1; k++) P->hand.cards[k] = P->hand.cards[k + 1];
        P->hand.n--; return;
    }
    for (i = 0; i < P->discard.n; i++) if (P->discard.cards[i] == cid) {
        for (int k = i; k < P->discard.n - 1; k++) P->discard.cards[k] = P->discard.cards[k + 1];
        P->discard.n--; return;
    }
    for (i = 0; i < RB_STAGE_SIZE; i++) if (P->stage[i] == cid) {
        P->stage[i] = -1; P->stage_wait[i] = 0;
        if (last_vacated) *last_vacated = i;
        return;
    }
    for (i = 0; i < P->energy.n; i++) if (P->energy.cards[i] == cid) {
        for (int k = i; k < P->energy.n - 1; k++) P->energy.cards[k] = P->energy.cards[k + 1];
        P->energy.n--; return;
    }
    for (i = 0; i < P->live.n; i++) if (P->live.cards[i] == cid) {
        for (int k = i; k < P->live.n - 1; k++) P->live.cards[k] = P->live.cards[k + 1];
        P->live.n--; return;
    }
}
*/

/* Rule 9.7.3.1.1: an auto ability's optional cost may be declined, and then
   the ability is not played. */
int rb_move_ask_optional_move_gate(GameState *g, int actor, AbilityEffect *e,
                                    const char *source_zone_str,
                                    const char *desc_en, const char *desc_ja) {
    if (!g || !e || !source_zone_str) return 0;
    if (!e->is_optional) return 0;
    if (!rb_move_optional_gate_source(source_zone_str)) return 0;
    if (g->queue.cur >= 0 && g->queue.cur < RB_QUEUE_DEPTH) {
        if (g->queue.resume_mode == 5) return 0;
    }
    int pl = actor;
    if (e->target && !strcmp(e->target, "opponent")) pl = actor ^ 1;
    RbPlayer *P = &g->p[pl];
    int available = 0;
    if (!strcmp(source_zone_str, "energy_deck")) available = P->energy_deck.n;
    else if (!strcmp(source_zone_str, "deck") || !strcmp(source_zone_str, "deck_top") || !strcmp(source_zone_str, "deck_bottom")) available = P->deck.n;
    else if (!strcmp(source_zone_str, "energy")) available = P->energy.n;
    else available = 1;
    if (available == 0) return 0;
    (void)desc_ja;
    rb_emit_choice(g, actor, RB_CHOICE_SELECT_TARGET, NULL, NULL, 1, 1, "pay_optional_cost");
    rb_queue_pause_for_choice(g, &g->queue.pending);
    rb_choice_set_description(&g->queue.pending, desc_en);
    rb_choice_set_route(&g->queue.pending, RB_ROUTE_OPTIONAL_COST);
    g->queue.resume_mode = 5;
    g->queue.resume_actor = actor;
    return 1;
}


