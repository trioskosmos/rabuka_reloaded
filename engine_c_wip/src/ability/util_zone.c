/* util_zone.c — zone card access and zone move/place helpers. Split out of
 * src/ability/util.c (mega-file split, R3); mirrors util.rs zone_cards /
 * place_card / move_card / resolve_indices_to_ids.
 */

#include "rabuka_internal.h"
#include <string.h>
#include <stdlib.h>
#include <stdio.h>

/* Forward declarations for mutually-recursive helpers. */
/* NAMED zone_cards_bag, NOT zone_bag, ON PURPOSE.
 *
 * src/test_game.c:723 defines a second static `zone_bag` with a DIFFERENT
 * zone->bag table (it maps energy_deck -> &P->energy_deck and has no deck_top /
 * deck_bottom). This one is the port of Rust `zone_cards` (util.rs:2211-2234),
 * whose table deliberately OMITS energy_deck, so energy_deck resolves to NULL
 * here. See the full note at the definition. The two are NOT duplicates and
 * must never be merged -- see that note for why each answer is correct for its
 * own question -- but while they shared the name `zone_bag`, a grep found two
 * tables and could not tell which applied, which is exactly how a divergence
 * stays silent. The rename is what removes the hazard; the table is unchanged. */
static RbBag *zone_cards_bag(RbPlayer *P, const char *zone);
/* External linkage on purpose: the definition at ~line 1801 is non-static and
   move.c calls this across translation units. Declaring it `static` here fixed
   the linkage to internal, so the whole tree failed to link with "undefined
   reference" from move.c. Do not re-add `static`. */
int rb_get_selection_indices_filter(const int *cards, int n, const RbCardFilter *filter,
                                    int self_target_only, int activating_card,
                                    int *out_idx, int max);

/* ── Zone card access ──────────────────────────────────────────────────── */

/* Mirror util.rs::zone_cards — fill out_ids (capacity max) with card_no indices
   for the named zone of player pl; returns the count written. */
int rb_zone_cards(const struct GameState *g, int pl, const char *zone, int *out_ids, int max) {
    const RbPlayer *P = &g->p[pl];
    int n = 0;
    #define PUSH(cid) do { if (n < max) out_ids[n++] = (cid); } while(0)
    if (!zone) return 0;
    if (rb_core_zone_is(zone, RB_CORE_ZONE_STAGE)) {
        for (int i = 0; i < RB_STAGE_SIZE; i++) if (P->stage[i] != RB_EMPTY_SLOT) PUSH(P->stage[i]);
    } else if (rb_core_zone_is(zone, RB_CORE_ZONE_HAND)) {
        for (int i = 0; i < P->hand.n; i++) PUSH(P->hand.cards[i]);
    } else if (rb_core_zone_is(zone, RB_CORE_ZONE_DECK) || rb_core_zone_is(zone, RB_CORE_ZONE_DECK_TOP) || rb_core_zone_is(zone, RB_CORE_ZONE_DECK_BOTTOM)) {
        for (int i = 0; i < P->deck.n; i++) PUSH(P->deck.cards[i]);
    } else if (rb_core_zone_is(zone, RB_CORE_ZONE_DISCARD) || rb_core_zone_is(zone, RB_CORE_ZONE_WAITROOM)) {
        for (int i = 0; i < P->discard.n; i++) PUSH(P->discard.cards[i]);
    } else if (rb_core_zone_is(zone, RB_CORE_ZONE_ENERGY) || rb_core_zone_is(zone, RB_CORE_ZONE_ENERGY_ZONE)) {
        for (int i = 0; i < P->energy.n; i++) PUSH(P->energy.cards[i]);
    } else if (!strcmp(zone, "live") || rb_core_zone_is(zone, RB_CORE_ZONE_LIVE_CARD_ZONE)) {
        for (int i = 0; i < P->live.n; i++) PUSH(P->live.cards[i]);
    } else if (!strcmp(zone, "success") || !strcmp(zone, "success_live_zone") ||
               !strcmp(zone, "success_live_card_zone")) {
        for (int i = 0; i < P->success.n; i++) PUSH(P->success.cards[i]);
    } else if (rb_core_zone_is(zone, RB_CORE_ZONE_SELECTED_CARDS)) {
        /* Not a player zone: the relay lives on the GameState (Rust maps
           Zone::SelectedCards to gs.selected_cards()). Without this arm a
           prompt over selected_cards resolved zn=0 and the answer recorded
           nothing. */
        for (int i = 0; i < g->n_selected_cards; i++) PUSH(g->selected_cards[i]);
    } else if (rb_core_zone_is(zone, RB_CORE_ZONE_REVEALED_CARDS)) {
        /* Not a player zone: the yell/reveal pool is global (Rust
           zone_card_ids reads gs.revealed_cards). `pl` is irrelevant here. */
        for (int i = 0; i < g->n_revealed; i++) PUSH(g->revealed_cards[i]);
    }
    #undef PUSH
    return n;
}

/* Port of TurnEngine::mandatory_multi_select_shortfall
   (engine/src/turn/actions/mod.rs:51-99). A mandatory multi-card select
   (count > 1, neither max nor optional) whose matching pool cannot supply
   `count` cards refuses the activation/offer instead of clamping to a partial
   selection. Returns 1 on shortfall (or an unresolvable target). */
int rb_mandatory_multi_select_shortfall(const GameState *g,
                                        const AbilityEffect *effect,
                                        int activating_card) {
    if (!g || !effect) return 0;
    if (rb_effect_action_type(effect) == RB_ACTION_SELECT &&
        !rbe_max_bool(effect) &&
        !effect->is_optional &&
        rb_effect_count_or(effect, 1) > 1) {
        const char *src = rb_effect_source_or(effect, "hand");
        int count = rb_effect_count_or(effect, 1);
        const char *target = rb_effect_target_name(effect);
        int seat = (activating_card >= 0) ? rb_owner_of_card(g, activating_card) : -1;
        int pl = -1;
        if (seat >= 0 && target &&
            (rb_target_player_is(target, RB_TARGET_SELF) || rb_target_player_is(target, RB_TARGET_OPPONENT))) {
            pl = rb_target_player_is(target, RB_TARGET_SELF) ? seat : (1 - seat);
        } else {
            pl = rb_resolve_target_player(g, target ? target : "self");
        }
        if (pl < 0) {
            RB_DEBUG_LOG("[MANDATORY_SELECT] unresolvable target '%s'\n",
                         target ? target : "self");
            return 1;
        }
        int ids[RB_MAX_ZONE];
        int n = rb_zone_cards(g, pl, src, ids, RB_MAX_ZONE);
        RbCardFilter f;
        rb_effect_filter_from_effect(effect, &f);
        int matching = 0;
        for (int i = 0; i < n; i++) {
            if (ids[i] != -1 && rb_card_matches_filter(ids[i], &f)) matching++;
        }
        if (matching < count) {
            RB_DEBUG_LOG("[MANDATORY_SELECT] shortfall target=%s src=%s need=%d have=%d\n",
                         target ? target : "self", src ? src : "-", count, matching);
            return 1;
        }
    }
    for (int i = 0; i < effect->n_child; i++) {
        if (effect->child[i] &&
            rb_mandatory_multi_select_shortfall(g, effect->child[i], activating_card))
            return 1;
    }
    return 0;
}

static int util_bag_contains(const RbBag *b, int cid) {
    for (int i = 0; i < b->n; i++) if (b->cards[i] == cid) return 1;
    return 0;
}

static int util_bag_remove(RbBag *b, int cid) {
    for (int i = 0; i < b->n; i++) if (b->cards[i] == cid) {
        for (int k = i; k < b->n - 1; k++) b->cards[k] = b->cards[k + 1];
        b->n--;
        return 1;
    }
    return 0;
}

/* Rust locate_card (core/game_state/abilities/mod.rs:708): does `card_id`
   physically exist in any zone of either seat? Shared by the conservation
   guards (atomic_take_for_transfer twin) and the test helpers. */
int rb_card_in_any_physical_zone(const struct GameState *g, int card_id) {
    if (!g || card_id < 0) return 0;
    for (int s = 0; s < 2; s++) {
        const RbPlayer *P = &g->p[s];
        if (util_bag_contains(&P->hand, card_id) ||
            util_bag_contains(&P->discard, card_id) ||
            util_bag_contains(&P->deck, card_id) ||
            util_bag_contains(&P->energy, card_id) ||
            util_bag_contains(&P->energy_deck, card_id) ||
            util_bag_contains(&P->live, card_id) ||
            util_bag_contains(&P->success, card_id)) return 1;
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (P->stage[i] == card_id) return 1;
        for (int a = 0; a < RB_STAGE_SIZE; a++)
            if (util_bag_contains(&P->under_cards[a], card_id)) return 1;
    }
    return 0;
}

/* Rust transport.rs:186-265 remove_one_from_physical_zones: remove `card_id`
   from whichever physical zone holds it (first match wins, p1 before p2):
   waitroom first, then — for a non-yell reveal, i.e. include_deck_and_hand —
   main_deck, hand, stage, energy, live, success. The old ad-hoc copies in
   choice/effects modules previously scanned different subsets, which is how a deck-top
   PEEK reveal got copied into hand while its deck copy stayed behind.
   Returns 1 when a copy was removed. */
int rb_remove_card_from_physical_zones(GameState *g, int card_id,
                                       int include_deck_and_hand) {
    if (!g || card_id < 0) return 0;
    for (int s = 0; s < 2; s++)
        if (util_bag_remove(&g->p[s].discard, card_id)) return 1;
    if (!include_deck_and_hand) return 0;
    for (int s = 0; s < 2; s++)
        if (util_bag_remove(&g->p[s].deck, card_id)) return 1;
    for (int s = 0; s < 2; s++)
        if (util_bag_remove(&g->p[s].hand, card_id)) return 1;
    for (int s = 0; s < 2; s++) {
        RbPlayer *P = &g->p[s];
        for (int i = 0; i < RB_STAGE_SIZE; i++) {
            if (P->stage[i] != card_id) continue;
            /* Rust remove_stage_top_card (transport.rs:269-290): recycle
               under-cards by Rule 10.5.3-10.5.4 (members -> waitroom,
               energy -> energy deck) instead of stranding them. */
            P->stage[i] = RB_EMPTY_SLOT;
            P->stage_wait[i] = 0;
            int wait_ids[RB_MAX_ZONE], energy_ids[RB_MAX_ZONE];
            int n_wait = 0, n_energy = 0;
            rb_stage_recycle_under_cards(g, s, i, wait_ids, &n_wait,
                                         energy_ids, &n_energy, RB_MAX_ZONE);
            for (int k = 0; k < n_wait; k++) rb_waitroom_add(P, wait_ids[k]);
            for (int k = 0; k < n_energy; k++)
                if (P->energy_deck.n < RB_MAX_ZONE)
                    P->energy_deck.cards[P->energy_deck.n++] = energy_ids[k];
            return 1;
        }
    }
    for (int s = 0; s < 2; s++)
        if (util_bag_remove(&g->p[s].energy, card_id)) return 1;
    for (int s = 0; s < 2; s++)
        if (util_bag_remove(&g->p[s].live, card_id)) return 1;
    for (int s = 0; s < 2; s++)
        if (util_bag_remove(&g->p[s].success, card_id)) return 1;
    return 0;
}

/* Mirror util.rs::zone_card_ids. */
int rb_zone_card_ids(const GameState *g, int pl, const char *zone, int *out_ids, int max) {
    return rb_zone_cards(g, pl, zone, out_ids, max);
}

/* Mirror util.rs::get_zone_card_count. */
int rb_get_zone_card_count(const GameState *g, int pl, const char *zone) {
    if (!zone) return 0;
    const RbPlayer *P = &g->p[pl];
    if (rb_core_zone_is(zone, RB_CORE_ZONE_STAGE)) {
        int n = 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++) if (P->stage[i] != RB_EMPTY_SLOT) n++;
        return n;
    }
    if (rb_core_zone_is(zone, RB_CORE_ZONE_UNDER_MEMBER)) {
        int n = 0;
        for (int s = 0; s < RB_STAGE_SIZE; s++) n += P->under_cards[s].n;
        return n;
    }
    return rb_count_in_zone(g, pl, zone);
}

/* Mirror util.rs::count_in_zone (with optional card_type/group filter). */
int rb_count_in_zone(const GameState *g, int pl, const char *zone) {
    RbPlayer *P = (RbPlayer *)&g->p[pl];
    if (rb_core_zone_is(zone, RB_CORE_ZONE_STAGE)) {
        int n = 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++) if (P->stage[i] != RB_EMPTY_SLOT) n++;
        return n;
    }
    if (rb_core_zone_is(zone, RB_CORE_ZONE_UNDER_MEMBER)) {
        int n = 0;
        for (int s = 0; s < RB_STAGE_SIZE; s++) n += P->under_cards[s].n;
        return n;
    }
    RbBag *b = zone_cards_bag(P, zone);
    return b ? b->n : 0;
}
/* ── Zone move / place helpers ─────────────────────────────────────────── */

/* Resolve a zone STRING to the bag that physically holds it.
 *
 * Mirror engine/src/ability/util.rs:2066-2088 `zone_cards`, which maps
 * `Deck | DeckTop | DeckBottom` onto the SAME `main_deck` slice and falls into
 * the `_ => &[]` arm for `Zone::EnergyDeck` -- so energy_deck counts as EMPTY
 * there and must keep resolving to NULL below (rb_count_in_zone shares this
 * helper). The deck_top/deck_bottom arms were simply absent, which made
 * rb_place_card_in_zone() report "not placed" for them AFTER the caller had
 * already lifted the card out of its source: the card was DELETED from the
 * game. Proof: test_parity_bp7 kanon_selects_each_group_to_deck_bottom_and_draws
 * measured CENSUS 44->41, three cards gone while the deck length looked merely
 * unchanged. A zone count cannot tell "never moved" from "destroyed"; only a
 * whole-board census can.
 *
 * placement (util.rs:2330-2348) is the only operation Rust performs on
 * energy_deck, and it is handled by its own arm in rb_place_card_in_zone.
 *
 * ── ADJUDICATED AGAINST src/test_game.c's `zone_bag` (the "divergent alias
 *    tables" finding). DO NOT MERGE THE TWO.
 *
 * A global census flagged two static functions named `zone_bag` with different
 * zone->bag tables and asked for one to be unified or renamed. Checked against
 * Rust rather than against token similarity, and they are NOT duplicates --
 * they answer two different questions, each correctly:
 *
 *   THIS function ports Rust `zone_cards` (util.rs:2211-2234), whose match arms
 *   are Hand / Deck+DeckTop+DeckBottom / Discard+Waitroom / EnergyZone+Energy /
 *   LiveCardZone / SuccessLiveZone. `Zone::EnergyDeck` is NOT among them, so it
 *   reaches the `_ => &[]` arm and yields an EMPTY slice. Every consumer here
 *   (rb_count_in_zone, rb_remove_card_from_zone, rb_place_card_in_zone) is
 *   therefore right to report energy_deck as empty, and this table is correct
 *   AS IT STANDS. Changing it to include energy_deck would make
 *   rb_count_in_zone disagree with Rust `count_in_zone` (util.rs:2264-2281),
 *   which is built on `zone_cards`.
 *
 *   test_game.c:723 `zone_bag` is NOT a port of `zone_cards`. It is a test
 *   INSPECTION helper behind test_zone_len / test_zone_ids /
 *   test_zone_count_of_id / test_zone_has_id, whose job is "what is physically
 *   in this collection" -- and `energy_deck` IS a real collection there
 *   (Rust tests read `player.energy_deck.cards` directly).
 *
 * Unifying them would have deleted a correct function, which is the same trap
 * the census itself recorded for `card_total_hearts`. So the TABLE IS UNCHANGED
 * and only the NAME moved: `zone_bag` -> `zone_cards_bag`, naming the Rust item
 * this one ports. That is enough -- the hazard was never the two tables, it was
 * that one grep returned two tables and no way to tell which applied.
 *
 * HAZARD REPORTED, NOT FIXED (test_game.c is not this file's): a C test that
 * asserts PARITY against a Rust `zone_cards(...)` call using "energy_deck",
 * "deck_top" or "deck_bottom" gets a different answer from
 * test_zone_len/test_zone_ids than the Rust reference would give. That is a
 * measurement hazard in the test harness, not an engine bug. */
static RbBag *zone_cards_bag(RbPlayer *P, const char *zone) {
    if (rb_core_zone_is(zone, RB_CORE_ZONE_HAND)) return &P->hand;
    if (rb_core_zone_is(zone, RB_CORE_ZONE_DECK) || !strcmp(zone, "main_deck") ||
        rb_core_zone_is(zone, RB_CORE_ZONE_DECK_TOP) || rb_core_zone_is(zone, RB_CORE_ZONE_DECK_BOTTOM)) return &P->deck;
    if (rb_core_zone_is(zone, RB_CORE_ZONE_WAITROOM) || rb_core_zone_is(zone, RB_CORE_ZONE_DISCARD)) return &P->discard;
    if (rb_core_zone_is(zone, RB_CORE_ZONE_ENERGY) || rb_core_zone_is(zone, RB_CORE_ZONE_ENERGY_ZONE)) return &P->energy;
    if (!strcmp(zone, "live") || rb_core_zone_is(zone, RB_CORE_ZONE_LIVE_CARD_ZONE)) return &P->live;
    if (!strcmp(zone, "success") || !strcmp(zone, "success_live_zone") ||
        !strcmp(zone, "success_live_card_zone")) return &P->success;
    return NULL;
}

int rb_remove_card_from_zone(GameState *g, int pl, int card_id, const char *zone) {
    RbPlayer *P = &g->p[pl];
    if (rb_core_zone_is(zone, RB_CORE_ZONE_STAGE)) {
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (P->stage[i] == card_id) { P->stage[i] = RB_EMPTY_SLOT; P->stage_wait[i] = 0; return 1; }
        return 0;
    }
    if (rb_core_zone_is(zone, RB_CORE_ZONE_UNDER_MEMBER)) {
        for (int s = 0; s < RB_STAGE_SIZE; s++) {
            RbBag *u = &P->under_cards[s];
            for (int i = 0; i < u->n; i++)
                if (u->cards[i] == card_id) {
                    for (int k = i; k < u->n - 1; k++) u->cards[k] = u->cards[k + 1];
                    u->n--; return 1;
                }
        }
        return 0;
    }
    /* Rust's remove_card_from_zone (util.rs:2181-2241) matches Zone::Deck and
     * nothing else among the deck spellings: `deck_top`, `deck_bottom` and
     * `energy_deck` fall to the `_ => {}` arm and remove NOTHING. zone_cards_bag()
     * above deliberately maps deck_top/deck_bottom onto main_deck, because that
     * is what zone_cards does (util.rs:2073) and place_card_in_zone needs it;
     * this guard is what keeps the two Rust functions' differing scopes from
     * being merged into one. Without it a src of "deck_bottom" would start
     * removing cards the Rust engine leaves in the deck. */
    if (rb_core_zone_is(zone, RB_CORE_ZONE_DECK_TOP) || rb_core_zone_is(zone, RB_CORE_ZONE_DECK_BOTTOM) ||
        rb_core_zone_is(zone, RB_CORE_ZONE_ENERGY_DECK))
        return 0;
    if (rb_core_zone_is(zone, RB_CORE_ZONE_ENERGY) || rb_core_zone_is(zone, RB_CORE_ZONE_ENERGY_ZONE)) {
        for (int i = 0; i < P->energy.n; i++)
            if (P->energy.cards[i] == card_id) { rb_energy_remove_at(P, i); return 1; }
        return 0;
    }
    RbBag *b = zone_cards_bag(P, zone);
    if (!b) return 0;
    for (int i = 0; i < b->n; i++)
        if (b->cards[i] == card_id) {
            for (int k = i; k < b->n - 1; k++) b->cards[k] = b->cards[k + 1];
            b->n--; return 1;
        }
    return 0;
}

/* Park a card whose intended bag is at RB_MAX_ZONE. Rust has no ceiling at
 * all -- every destination bag is a SmallVec whose add_card cannot fail
 * (util.rs:2347, :2351, :2381, :2389, :2393) -- so overflow is a C-port
 * artefact, and the only question is where the card goes instead of nowhere.
 * The WAITROOM is the established overflow sink (util.rs:2363-2367 parks a
 * full-stage card there); the HAND is the catch-all's sink (util.rs:2446), and
 * it is also the one bag whose limit (RB_MAX_HAND) is not the one just hit.
 * Returns 1 either way: a full bag is never a "not placed" verdict, because
 * every caller has already lifted the card out of its source zone. */
static int rb_park_overflow(RbPlayer *P, int card_id) {
    if (P->discard.n < RB_MAX_ZONE) {
        P->discard.cards[P->discard.n++] = card_id;
        return 1;
    }
    if (P->hand.n < RB_MAX_HAND) {
        P->hand.cards[P->hand.n++] = card_id;
        return 1;
    }
    return 1;
}

int rb_place_card_in_zone(GameState *g, int pl, int card_id, const char *zone,
                          int vacated_area) {
    /* Rust util/utility.rs::place_card_in_zone_checked — the shared choke
       point: a card barred from the success live card zone (printed 常時
       cannot_place restriction or a runtime prohibition, Rule 8.4.7/Q125) is
       never written there by ANY ability route; it goes to the waitroom. */
    if (zone && (!strcmp(zone, "success") || !strcmp(zone, "success_live_zone") ||
                 !strcmp(zone, "success_live_card_zone")) &&
        !rb_can_place_card_in_zone(g, card_id, "success_live_zone")) {
        RbPlayer *PP = &g->p[pl];
        if (PP->discard.n < RB_MAX_ZONE) PP->discard.cards[PP->discard.n++] = card_id;
        RB_DEBUG_LOG("[PLACE_BLOCKED] card=%d dest=%s pl=%d cannot_place -> waitroom\n",
                     card_id, zone, pl);
        return 0;
    }
    /* Rule 7.2 (util/utility.rs:353-398): only energy cards may enter the
       Energy Zone. Non-energy cards routed to energy/energy_zone go to the
       waitroom and return 0. */
    if (zone && (rb_core_zone_is(zone, RB_CORE_ZONE_ENERGY) || rb_core_zone_is(zone, RB_CORE_ZONE_ENERGY_ZONE)) &&
        !rb_card_is_energy(card_id)) {
        RbPlayer *PP = &g->p[pl];
        if (PP->discard.n < RB_MAX_ZONE) PP->discard.cards[PP->discard.n++] = card_id;
        RB_DEBUG_LOG("[PLACE] card=%d dest=%s pl=%d non-energy refused -> waitroom\n",
                     card_id, zone, pl);
        return 0;
    }
    if (rb_trace_card_id() == card_id)
        fprintf(stderr, "[TRACE_CARD] place_in_zone cid=%d pl=%d zone='%s'\n",
                card_id, pl, zone ? zone : "-");
    RbPlayer *P = &g->p[pl];
    if (rb_core_zone_is(zone, RB_CORE_ZONE_STAGE) || rb_core_zone_is(zone, RB_CORE_ZONE_EMPTY_AREA)) {
        int area = vacated_area >= 0 ? vacated_area : rb_stage_first_empty(P->stage);
        if (area < 0 || area >= RB_STAGE_SIZE) {
            /* util.rs:2354-2368 — a FULL stage is NOT a failure. Rust's
             * `Some(Zone::Stage) | Some(Zone::EmptyArea)` arm parks the card in
             * the WAITROOM ("Stage full — return card to discard instead of
             * hand") and still returns `true`.
             *
             * Returning 0 here is the second card-destroying defect of the day
             * (the first was zone_cards_bag() below missing deck_top/deck_bottom):
             * EVERY caller of this function has already lifted the card out of
             * its source zone — rb_move_card removes first, and
             * the choice producers all call rb_waitroom_remove_card
             * first — so a "not placed" verdict leaves the card in no zone at
             * all. Measured on the nico family: board census 12 -> 11 and
             * 14 -> 13 with an `empty_area` destination onto a full stage.
             * Only a whole-board census distinguishes "moved" from "destroyed";
             * a zone count reads the same either way. */
            if (P->discard.n < RB_MAX_ZONE) P->discard.cards[P->discard.n++] = card_id;
            return 1;
        }
        P->stage[area] = card_id; P->stage_wait[area] = 0;
        return 1;
    }
    /* util.rs:2330-2336 `Zone::Deck | Zone::DeckTop` -- INSERT at
     * vacated_stage_area (defaulting to 0, i.e. the top of the bag, which is
     * index 0 because the C deck bag is top-first), clamped to the deck
     * length. util.rs:2337-2340 `Zone::DeckBottom` -- push, i.e. the end of
     * the bag. util.rs:2345-2348 `Zone::EnergyDeck` -- push onto the energy
     * deck bag.
     *
     * These three were the card-destroying gap: zone_cards_bag() could not name
     * deck_bottom, so every caller that had ALREADY removed the card from its
     * source zone got a 0 back and the card ended up in no zone at all. The
     * CHOICE-driven path is the one that measured it (CENSUS 44->41 in
     * test_parity_bp7); move.c's plain path already appended for deck_bottom. */
    if (rb_core_zone_is(zone, RB_CORE_ZONE_DECK) || rb_core_zone_is(zone, RB_CORE_ZONE_DECK_TOP)) {
        int idx = vacated_area >= 0 ? vacated_area : 0;
        if (idx > P->deck.n) idx = P->deck.n;
        if (P->deck.n < RB_MAX_ZONE) {
            for (int k = P->deck.n; k > idx; k--) P->deck.cards[k] = P->deck.cards[k - 1];
            P->deck.cards[idx] = card_id;
            P->deck.n++;
        } else {
            return rb_park_overflow(P, card_id);
        }
        return 1;
    }
    if (rb_core_zone_is(zone, RB_CORE_ZONE_DECK_BOTTOM)) {
        if (P->deck.n < RB_MAX_ZONE) P->deck.cards[P->deck.n++] = card_id;
        else return rb_park_overflow(P, card_id);
        return 1;
    }
    if (rb_core_zone_is(zone, RB_CORE_ZONE_ENERGY_DECK)) {
        if (P->energy_deck.n < RB_MAX_ZONE)
            P->energy_deck.cards[P->energy_deck.n++] = card_id;
        else return rb_park_overflow(P, card_id);
        return 1;
    }
    /* util.rs:2396-2422 `Some(Zone::SameArea)`. A DEDICATED arm, not a zone_bag
     * lookup: the destination names an AREA RELATIONSHIP, not a bag, so it can
     * resolve to stage, to hand, or -- via first_empty -- to any of the three
     * slots. Corpus: effect.destination=same_area on 9 abilities, e.g.
     * PL!S-bp3-006-P. Before this arm the generic tail returned 0 AFTER the
     * caller had already lifted the card out of its source, so all 9 deleted.
     *
     * Rust's order is vacated_area if that slot is empty, else first empty,
     * else the HAND. It never returns false, so the hand is the floor. */
    if (rb_core_zone_is(zone, RB_CORE_ZONE_SAME_AREA)) {
        if (vacated_area >= 0 && vacated_area < RB_STAGE_SIZE &&
            P->stage[vacated_area] == RB_EMPTY_SLOT) {
            P->stage[vacated_area] = card_id;
            P->stage_wait[vacated_area] = 0;
            rb_zone_track_deployment(g, pl, card_id);
            return 1;
        }
        int ep = rb_stage_first_empty(P->stage);
        if (ep >= 0) {
            P->stage[ep] = card_id;
            P->stage_wait[ep] = 0;
            rb_zone_track_deployment(g, pl, card_id);
        } else {
            rb_hand_add(P, card_id);
        }
        return 1;
    }
    /* util.rs:2423-2441 `Some(Zone::UnderMember)`, Rule 4.5.5. "under" is the
     * same variant (enums.rs:108 aliases it). Corpus: destination=under_member
     * on 21 effect + 5 cost records. Stage-choice and choice routes intercept
     * this name, but the plain move routes all arrive here, so the arm has to exist.
     *
     * Rust's fallback prefers an OCCUPIED slot, center then left then right, and
     * sends the card to the WAITROOM when the stage is entirely empty --
     * it returns true in every one of those cases. */
    if (rb_core_zone_is(zone, RB_CORE_ZONE_UNDER_MEMBER)) {
        /* util.rs:2426-2437: `vacated_stage_area` is Option<usize>, so Rust
         * only consults it when it is Some. vacated_area < 0 is the C's None. */
        int target_idx = -1;
        if (vacated_area >= 0) {
            /* util.rs:2438 pos_to_area(target_idx) -> MemberArea::from_index,
             * whose `_` arm is RightSide (zones.rs:102-109, util.rs:2468-2470).
             * An out-of-range index therefore lands on slot 2, NOT nowhere. */
            target_idx = (vacated_area < RB_STAGE_SIZE) ? vacated_area
                                                       : RB_STAGE_SIZE - 1;
        } else if (P->stage[1] != RB_EMPTY_SLOT) {
            target_idx = 1;
        } else if (P->stage[0] != RB_EMPTY_SLOT) {
            target_idx = 0;
        } else if (P->stage[2] != RB_EMPTY_SLOT) {
            target_idx = 2;
        }
        if (target_idx < 0) {
            /* util.rs:2435-2436: the stage is entirely empty, so Rust parks
             * the card in the WAITROOM and returns true. */
            if (P->discard.n < RB_MAX_ZONE) {
                P->discard.cards[P->discard.n++] = card_id;
                return 1;
            }
            return rb_park_overflow(P, card_id);
        }
        rb_stage_place_under_card(P, target_idx, card_id);
        return 1;
    }
    RbBag *b = zone_cards_bag(P, zone);
    if (!b) {
        /* util.rs:2442-2449 `_ =>` arm. An unrecognised destination is NOT a
         * failure: Rust parks the card in the HAND, or in the WAITROOM for the
         * empty string, and returns `true`.
         *
         * Returning 0 here is a DELETION, and this is the narrowest place that
         * fact is visible. Every caller has already lifted the card out of its
         * source -- rb_move_card below removes first, and the choice/effect call
         * sites drain the source bag before calling -- so a "not placed" verdict
         * leaves the card in NO zone at all. Measured on this file's own probe: whole-board
         * census 1 -> 0 for each of same_area, deck_top_or_bottom, front,
         * under_member and "". A per-zone count cannot tell "moved nowhere"
         * from "destroyed"; only the census can.
         *
         * Corpus destinations that reach this arm, because Zone::from_str
         * (enums.rs:89-122) maps them to a real variant that
         * place_card_in_zone has no dedicated arm for: deck_top_or_bottom x3
         * (e.g. PL!S-bp6-002-P) and front x1 (PL!HS-pb1-014-P+). This is
         * FAITHFUL, not a gap: Rust's own match ends in the same catch-all
         * (engine/src/ability/util.rs:2548-2555) and sends BOTH to
         * `player.hand.add_card(card_id)` — `_ =>` fires because neither
         * DeckTopOrBottom nor Front appears in the arms above it. So the C's
         * hand destination is what Rust does, and porting a dedicated
         * deck_top/front arm here would DIVERGE.
         *
         * An earlier version of this comment also listed `""` as a corpus
         * destination reaching this arm. That was wrong: `destination: ""`
         * measures 0 unique abilities and 0 cards, so no corpus node carries
         * it. The `zone && !zone[0]` branch below is still correct and still
         * needed — it is Rust's `if destination.is_empty()` at util.rs:2549,
         * reachable only from a non-corpus caller — but it is not, and never
         * was, a corpus destination. Rust has no failure arm anywhere in
         * place_card_in_zone, so no destination string can delete a card. */
        if (zone && !zone[0]) {
            if (P->discard.n < RB_MAX_ZONE)
                P->discard.cards[P->discard.n++] = card_id;
            else return rb_park_overflow(P, card_id);
        } else {
            rb_hand_add(P, card_id);
        }
        return 1;
    }
    if (b->n < RB_MAX_ZONE) { b->cards[b->n++] = card_id; return 1; }
    /* A FULL bag is not a "not placed" verdict either. Every Rust zone here is
     * a SmallVec whose add_card cannot fail (util.rs:2347, :2351, :2381,
     * :2389, :2393), so the only difference from Rust is the fixed ceiling.
     * Returning 0 made a full bag a deletion -- probe: census 513 -> 512 with
     * the waitroom at RB_MAX_ZONE. Park it in the WAITROOM, which is what the
     * Stage arm above already does for a full stage (util.rs:2363-2367). */
    return rb_park_overflow(P, card_id);
}

int rb_move_card(GameState *g, int pl, int card_id, const char *src,
                 const char *dst, int vacated_area) {
    if (rb_remove_card_from_zone(g, pl, card_id, src)) {
        /* Rust push_movement_event (modifiers.rs:1833-1907) sets
         * recently_moved_from_zone = Some(source_zone) on EVERY recorded
         * movement (:1875-1877), before it looks at the destination. That
         * field is what populates TriggerEvent.moved_from_zone
         * (abilities.rs:448, :2269), which is what a move-phase (idoutsuuji)
         * condition gated on the SOURCE zone matches against
         * (actions/mod.rs:1509).
         *
         * The C recorded the destination only -- or nothing at all -- so every
         * source-gated move condition was unreachable: the field declared at
         * rabuka.h:1555 had NO WRITER anywhere in src/ (grep for
         * recently_moved_from_zone over engine_c_wip/src returns only the
         * declaration). Recording the SOURCE is what the field is named for and
         * what Rust stores; the destination was never the value. */
        if (src && *src)
            snprintf(g->recently_moved_from_zone,
                     sizeof g->recently_moved_from_zone, "%s", src);
        return rb_place_card_in_zone(g, pl, card_id, dst, vacated_area);
    }
    return 0;
}

int rb_resolve_indices_to_ids(const GameState *g, int pl, const char *zone,
                               const int *indices, int n_idx, int *out) {
    int ids[RB_MAX_ZONE];
    int n = rb_zone_cards(g, pl, zone, ids, RB_MAX_ZONE);
    int m = 0;
    for (int i = 0; i < n_idx; i++) {
        int idx = indices[i];
        if (idx >= 0 && idx < n) out[m++] = ids[idx];
    }
    return m;
}
