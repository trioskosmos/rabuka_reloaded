#include "rabuka.h"
#include <string.h>
#include <stdio.h>
#include <stdlib.h>
#include <ctype.h>

/* Faithful C translation of engine/src/ability/effects/draw.rs
   Functions translated (in order of appearance in Rust source):
     draw_cards_for_player        -> rb_draw_cards_for_player
     resolve_dynamic_count        -> rb_draw_resolve_dynamic_count
     execute_draw_wrapper         -> rb_effect_draw_card  (+ rb_execute_draw_wrapper trampoline)
     execute_select_effect        -> rb_effect_select_effect
     execute_both_hand_keep_shuffle_under -> rb_effect_both_hand_keep_shuffle_under
     execute_draw                 -> inlined into rb_effect_draw_card
     execute_draw_until_count     -> rb_effect_draw_until_count
     execute_select_heart_color   -> rb_effect_select_heart_color
     execute_select_number        -> rb_effect_select_number
     execute_area_select          -> rb_effect_area_select
     resolve_gain_heart_color     -> rb_resolve_gain_heart_color
     make_card_effect_data        -> rb_make_card_effect_data
   Helper functions added: draw_target_player, draw_extra, draw_heart_colors,
     draw_place_in_zone, draw_count_zone_cards, draw_is_deck_source.
*/

/* Defined in src/core/game_state_abilities.c; mirrors Rust's
   GameState::resolve_target_player_mut (master-player semantics). */
RbPlayer *rb_resolve_target_player_mut(GameState *g, const char *target);

/* ── Internal helpers ─────────────────────────────────────────────────────── */

/* Rule 4.8.4: text that simply says 'deck' refers to the main deck -- all the
   aliases below name that one zone (deck_top/deck_bottom are its two ends). */
static int draw_is_deck_source(const char *source) {
    return source &&
        (!strcmp(source, "deck") || !strcmp(source, "deck_top") ||
         !strcmp(source, "deck_bottom") || !strcmp(source, "main_deck"));
}

static int draw_count_zone_cards(const RbPlayer *player, const char *source) {
    if (!source) return player->deck.n;
    if (!strcmp(source, "deck") || !strcmp(source, "deck_top") ||
        !strcmp(source, "main_deck") || !strcmp(source, "deck_bottom"))
        return player->deck.n;
    if (!strcmp(source, "discard") || !strcmp(source, "waitroom"))
        return player->discard.n;
    if (!strcmp(source, "hand"))
        return player->hand.n;
    if (!strcmp(source, "energy") || !strcmp(source, "energy_zone"))
        return player->energy.n;
    if (!strcmp(source, "success") || !strcmp(source, "success_zone") ||
        !strcmp(source, "success_live_zone") || !strcmp(source, "success_live_card_zone"))
        return player->success.n;
    if (!strcmp(source, "stage") || !strcmp(source, "staged")) {
        int n = 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (player->stage[i] != RB_EMPTY_SLOT) n++;
        return n;
    }
    return 0;
}

/* Mirrors util::place_card_in_zone(player, card, destination, ...).
   Returns 1 if the card was placed, 0 if it fell back to hand (zone full / unknown).
   g_of_player is the owning GameState (needed only for stage deployment
   tracking); callers without one pass NULL.

   deck_bottom and energy_deck are resolved from the DESTINATION STRING, before
   rb_zone_of_str, because rb_zone_of_str (engine.c:60) collapses "deck_bottom"
   onto RB_ZONE_DECK and has no energy_deck arm at all. Rust keeps them distinct:
     util.rs:2426-2431  Zone::Deck | Zone::DeckTop -> main_deck.cards.insert(idx, card)
     util.rs:2433-2436  Zone::DeckBottom             -> main_deck.cards.push(card)
     util.rs:2437-2440  Zone::Energy                 -> energy_zone.cards.push(card)
     util.rs:2441-2444  Zone::EnergyDeck             -> energy_deck.cards.push(card)
   Taking the bottom-insert path for "deck_bottom" put the card on the TOP of the
   deck (index 0 is the top, because the C deck bag is top-index-0 like Rust's
   main_deck.cards), and "energy_deck" fell through to the hand catch-all.

   Rule 5.4.1: a 'place in zone' instruction moves the card to the named zone;
   every destination arm below is that zone move. */
static int draw_place_in_zone_g(GameState *g_of_player, RbPlayer *player, int card,
                                const char *destination) {
    if (destination && !strcmp(destination, "deck_bottom")) {
        /* util.rs:2433-2436 `Some(Zone::DeckBottom)` — push, i.e. the END of the
           bag, which is the BOTTOM of the deck. */
        if (player->deck.n < RB_MAX_ZONE)
            player->deck.cards[player->deck.n++] = card;
        return 1;
    }
    if (destination && !strcmp(destination, "energy_deck")) {
        /* util.rs:2441-2444 `Some(Zone::EnergyDeck)` — push onto the energy deck. */
        if (player->energy_deck.n < RB_MAX_ZONE)
            player->energy_deck.cards[player->energy_deck.n++] = card;
        return 1;
    }
    RbZone z;
    if (rb_zone_of_str(destination, &z) == 0) {
        if (player->hand.n < RB_MAX_ZONE)
            player->hand.cards[player->hand.n++] = card;
        return 1;
    }
    switch (z) {
        case RB_ZONE_HAND:
            if (player->hand.n < RB_MAX_ZONE)
                player->hand.cards[player->hand.n++] = card;
            break;
        case RB_ZONE_DECK:
            /* Rust (util.rs:2087-2093): deck/deck_top insert at index 0 (top). */
            if (player->deck.n < RB_MAX_ZONE) {
                for (int i = player->deck.n; i > 0; i--)
                    player->deck.cards[i] = player->deck.cards[i - 1];
                player->deck.cards[0] = card;
                player->deck.n++;
            }
            break;
        case RB_ZONE_DISCARD:
            if (player->discard.n < RB_MAX_ZONE)
                player->discard.cards[player->discard.n++] = card;
            break;
        case RB_ZONE_ENERGY:
            if (player->energy.n < RB_MAX_ZONE)
                player->energy.cards[player->energy.n++] = card;
            break;
        case RB_ZONE_LIVE:
            if (player->live.n < RB_MAX_ZONE)
                player->live.cards[player->live.n++] = card;
            break;
        case RB_ZONE_SUCCESS:
            if (player->success.n < RB_MAX_ZONE)
                player->success.cards[player->success.n++] = card;
            break;
        case RB_ZONE_STAGE:
            /* Rust (util.rs:2072-2086): deploy to first empty slot; stage
               full falls back to discard, not hand. */
            {
                int placed = 0;
                for (int s = 0; s < RB_STAGE_SIZE && !placed; s++)
                    if (player->stage[s] == RB_EMPTY_SLOT) {
                        player->stage[s] = card;
                        placed = 1;
                    }
                if (placed && g_of_player)
                    rb_zone_track_deployment(g_of_player, player - g_of_player->p, card);
                else if (!placed && player->discard.n < RB_MAX_ZONE)
                    player->discard.cards[player->discard.n++] = card;
            }
            break;
        case RB_ZONE_RESOLUTION:
        default:
            if (player->hand.n < RB_MAX_ZONE)
                player->hand.cards[player->hand.n++] = card;
            break;
    }
    return 1;
}
static int draw_place_in_zone(RbPlayer *player, int card, const char *destination) {
    return draw_place_in_zone_g(NULL, player, card, destination);
}
static int draw_target_player(const AbilityEffect *e, int actor) {
    if (e && e->target) {
        if (!strcmp(e->target, "opponent")) return actor ^ 1;
        if (!strcmp(e->target, "both") || !strcmp(e->target, "either")) return actor;
    }
    return actor;
}

/* Look up a typed extra field by key via the canonical seam. */

/* Collect every heart colour named by the `heart_colors` extra.
 * The vm decoder stores an ARRAY extra as ONE comma-joined row
 * (vm.c decode_extra_value, RB_TAG_ARRAY arm), so a row's value is
 * "heart03,heart04,heart05", not one row per colour. The old body
 * counted ROWS, which read that single row as a single colour: the
 * dedupe in rb_effect_select_heart_color then took its one-colour
 * shortcut, parsed the CSV string to heart00, and emitted no prompt
 * at all (measured on PL!N-pb1-034-N ability 959: set_heart_type
 * applied heart00 with no preceding choice). Split each row on
 * commas, mirroring rules.c's r_heart_colors/r_split. */
static int draw_heart_colors(const AbilityEffect *e, char out[][24], int max) {
    int n = 0;
    if (!e) return 0;
    for (int i = 0; i < rb_effect_extra_count(e) && n < max; i++) {
        const char *key = rb_effect_extra_key_at(e, i);
        const char *val = rb_effect_extra_value_at(e, i);
        if (!key || strcmp(key, "heart_colors") || !val)
            continue;
        const char *p = val;
        while (*p && n < max) {
            const char *comma = strchr(p, ',');
            size_t len = comma ? (size_t)(comma - p) : strlen(p);
            if (len >= 24) len = 23;
            memcpy(out[n], p, len);
            out[n][len] = 0;
            n++;
            if (!comma) break;
            p = comma + 1;
        }
    }
    return n;
}

/* Mirrors util::card_matches_type (engine/src/ability/util.rs:506-527):
   only "live_card" / "member_card" / "energy_card" filter; every other value
   (and None) accepts the card. `member_card` is CardType::Member, NOT
   "neither live nor energy" — those predicates differ for any other card type.
   Rule 2.2.2: a card type is exactly one of live / member / energy -- the three
   values this filter accepts. */
static int draw_card_matches_type(int card, const char *card_type) {
    if (!card_type) return 1;
    if (!strcmp(card_type, "live_card"))   return rb_card_is_live(card);
    if (!strcmp(card_type, "member_card")) return rb_card_is_member(card);
    if (!strcmp(card_type, "energy_card")) return rb_card_is_energy(card);
    return 1;
}

/* Mirrors util::CardFilter::check_exclude_self (util.rs:1198-1206). Applied
   independently of card_type: Rust builds
   `CardFilter::new().card_type_opt(ct).exclude_self_opt(self)` and the two
   checks are separate arms of `matches`. */
static int draw_exclude_self_passes(int card, int self_target_id) {
    return !(self_target_id >= 0 && card == self_target_id);
}

/* "P1"/"P2" for the activating card's owner, else the active player. Mirrors
   util::player_prefix (util.rs:490-502), which misc.c / state.c each carry a
   private copy of; draw.c needs its own. */
static const char *draw_player_prefix(const GameState *g, int card_id) {
    if (card_id >= 0) {
        for (int pl = 0; pl < 2; pl++) {
            const RbPlayer *P = &g->p[pl];
            for (int q = 0; q < RB_STAGE_SIZE; q++) if (P->stage[q] == card_id) return pl == 0 ? "P1" : "P2";
            for (int i = 0; i < P->live.n; i++)      if (P->live.cards[i] == card_id) return pl == 0 ? "P1" : "P2";
            for (int i = 0; i < P->hand.n; i++)      if (P->hand.cards[i] == card_id) return pl == 0 ? "P1" : "P2";
        }
    }
    return g->active == 0 ? "P1" : "P2";
}

/* draw.rs:597-600 — "<pp> <act_name>: [[log_draw:n=..,from=zone_..,to=zone_..]]" */
static void draw_push_rule_log(const GameState *g, const char *source,
                               const char *dst, int n) {
    char act_name[64]; act_name[0] = '\0';
    if (g->activating_card >= 0) {
        Card c;
        if (rb_decode_card_by_index((uint32_t)g->activating_card, &c)) {
            if (c.name) strncpy(act_name, c.name, sizeof(act_name) - 1);
            act_name[sizeof(act_name) - 1] = '\0';
            rb_free_card(&c);
        }
    }
    char line[224];
    snprintf(line, sizeof(line), "%s %s: [[log_draw:n=%d,from=zone_%s,to=zone_%s]]",
             draw_player_prefix(g, g->activating_card), act_name, n,
             source ? source : "", dst ? dst : "");
    rb_log_push_verdict(line, "rule_log", 1);
}

/* Mirrors util::calculate_per_unit_multiplier's stage_count closure
   (util.rs:2284-2297): occupied stage slots, filtered by orientation. A card
   with NO orientation modifier only matches state == "active"
   (`orientation.map_or(state == "active", |o| o == state)`).
   Rule 4.3.2: a card's orientation state is exactly one of active / wait. */
static int draw_stage_count_with_state(const GameState *g, const RbPlayer *P,
                                       const char *state) {
    int c = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++) {
        int cid = P->stage[i];
        if (cid == RB_EMPTY_SLOT) continue;
        if (state) {
            const char *o = rb_mods_get_orientation((RbMods *)&g->mods, cid);
            if (o) { if (strcmp(o, state) != 0) continue; }
            else if (strcmp(state, "active") != 0) continue;
        }
        c++;
    }
    return c;
}

/* Mirrors util/per_unit.rs::CountSource::MemberWithEnergyUnder:
   stage members (non-empty slots) whose group matches ANY name in the
   comma-joined group_names extra, with at least one ENERGY card under.
   `state_filter` is ignored by this arm (per_unit.rs:104). */
static int draw_member_with_energy_under(const RbPlayer *P, const char *group_csv) {
    char gbuf[64];
    const char *names[4];
    int nnames = 0;
    if (group_csv && *group_csv) {
        strncpy(gbuf, group_csv, sizeof(gbuf) - 1);
        gbuf[sizeof(gbuf) - 1] = '\0';
        char *p = gbuf;
        while (*p && nnames < 4) {
            names[nnames++] = p;
            char *comma = strchr(p, ',');
            if (!comma) break;
            *comma = '\0';
            p = comma + 1;
        }
    }
    int n = 0;
    for (int s = 0; s < RB_STAGE_SIZE; s++) {
        int cid = P->stage[s];
        if (cid == RB_EMPTY_SLOT) continue;
        if (!rb_card_matches_any_group(cid, names, nnames)) continue;
        int has_energy = 0;
        for (int j = 0; j < P->under_cards[s].n; j++) {
            if (rb_card_is_energy(P->under_cards[s].cards[j])) { has_energy = 1; break; }
        }
        if (has_energy) n++;
    }
    return n;
}

/* Mirrors util::calculate_per_unit_multiplier (util.rs:2274-2313). */
static int draw_per_unit_multiplier(const GameState *g, const RbPlayer *P,
                                    const char *per_unit_type, const char *state,
                                    const char *group_csv) {
    if (!per_unit_type) return 1;
    if (!strcmp(per_unit_type, "member") || !strcmp(per_unit_type, "人") ||
        !strcmp(per_unit_type, "members"))
        return draw_stage_count_with_state(g, P, state);
    if (!strcmp(per_unit_type, "member_with_energy_under") ||
        !strcmp(per_unit_type, "energy_under_member"))
        return draw_member_with_energy_under(P, group_csv);
    if (!strcmp(per_unit_type, "hand") || !strcmp(per_unit_type, "card") ||
        !strcmp(per_unit_type, "枚"))
        return P->hand.n;
    if (!strcmp(per_unit_type, "energy")) return P->energy.n;
    if (!strcmp(per_unit_type, "live_card_zone")) return P->live.n;
    if (!strcmp(per_unit_type, "discard")) return P->discard.n;
    if (!strcmp(per_unit_type, "under_member") || !strcmp(per_unit_type, "下")) {
        int n = 0;
        for (int s = 0; s < RB_STAGE_SIZE; s++) n += P->under_cards[s].n;
        return n;
    }
    return 1;
}

/* ── Core draw (mirrors draw.rs::draw_cards_for_player) ──────────────────── */

/* Rule 5.6.1: a 'draw 1' instruction moves the top card of the main deck to the
   specified player's hand; Rule 5.6.2: 'draw N' repeats that action N times --
   the loop below. Rule 4.8.2: the main deck is a non-public zone and its card
   order is managed, so the top card is index 0 of the bag. Rule 4.8.3: when
   several cards leave the main deck, they are moved one at a time (one loop
   iteration each). */

int rb_draw_cards_for_player(GameState *g, RbPlayer *player, int seat, uint8_t count, const char *source,
                             const char *destination, const char *card_type_filter,
                             int is_any_number, void *distinct, void *card_db,
                             int self_target_id) {
    (void)distinct; (void)card_db;
    if (is_any_number) return 0;

    int deck_bottom = draw_is_deck_source(source) && source && !strcmp(source, "deck_bottom");
    int from_deck   = draw_is_deck_source(source);
    int from_discard = source && (!strcmp(source, "discard") || !strcmp(source, "waitroom"));
    int from_hand    = source && !strcmp(source, "hand");
    int from_energy  = source && !strcmp(source, "energy");
    int from_success = source && (!strcmp(source, "success") || !strcmp(source, "success_zone") ||
                                  !strcmp(source, "success_live_zone") ||
                                  !strcmp(source, "success_live_card_zone"));
    int from_stage   = source && (!strcmp(source, "staged") || !strcmp(source, "stage"));

    int drawn = 0;
    /* Unbounded-loop guard (mirrors draw.rs:60-68): counting consecutive
        rejects bounds the scan to one full deck revolution (rejects rotate
        to the bottom, so a full cycle with no accept means no match). */
    int rejected = 0;
    while (drawn < count) {
        int card = -1;

        if (from_deck) {
            if (player->deck.n > 0) {
                if (!deck_bottom) {
                    card = player->deck.cards[0];
                    for (int i = 1; i < player->deck.n; i++)
                        player->deck.cards[i - 1] = player->deck.cards[i];
                    player->deck.n--;
                } else {
                    card = player->deck.cards[--player->deck.n];
                }
            } else {
                /* Q104 / Rule 10.2.1: deck empty mid-draw -> player.refresh()
                   (player.rs:634-648): shuffle the waitroom, append it UNDER the
                   deck. draw.rs:73-77 then clears the consecutive-reject counter
                   and continues, so a refresh restarts the revolution bound.
                   Rule 10.2.2.1: the trigger is an empty main deck with a
                   non-empty waitroom; Rule 10.2.3: the waitroom is shuffled and
                   moved under the existing main deck cards. */
                if (player->discard.n > 0) {
                    for (int i = 0; i < player->discard.n; i++)
                        player->deck.cards[player->deck.n++] = player->discard.cards[i];
                    player->discard.n = 0;
                    rb_shuffle(player->deck.cards, player->deck.n);
                    player->deck_refreshed_this_turn = 1;
                    rb_deck_refresh_mark_pending(g, seat);
                    rejected = 0;
                    continue;
                }
                break;
            }
        } else if (from_discard) {
            if (player->discard.n > 0)
                card = player->discard.cards[--player->discard.n];
            else
                break;
        } else if (from_hand) {
            if (player->hand.n > 0)
                card = player->hand.cards[--player->hand.n];
            else
                break;
        } else if (from_energy) {
            card = rb_energy_pop_back(player);
            if (card < 0) break;
        } else if (from_success) {
            if (player->success.n > 0)
                card = player->success.cards[--player->success.n];
            else
                break;
        } else if (from_stage) {
            card = -1;
            for (int i = 0; i < RB_STAGE_SIZE; i++)
                if (player->stage[i] != RB_EMPTY_SLOT) {
                    card = player->stage[i];
                    player->stage[i] = RB_EMPTY_SLOT;
                    player->stage_wait[i] = 0;
                    break;
                }
            if (card == -1) break;
        } else {
            break;
        }

        if (card == -1) break;

        /* card_type filter + exclude_self. Rust builds
           `CardFilter::new().card_type_opt(ct).exclude_self_opt(self)` and
           `matches` checks the two independently, so the self-exclusion applies
           even when the effect carries no card_type at all. */
        int matches = draw_card_matches_type(card, card_type_filter) &&
                      draw_exclude_self_passes(card, self_target_id);

        if (matches) {
            draw_place_in_zone(player, card, destination ? destination : "hand");
            drawn++;
            rejected = 0;
        } else {
            /* Not matching: return to the source pile (Rust pushes back to
               main_deck.cards, which is the bottom of the draw pile). */
            if (from_deck) {
                if (player->deck.n < RB_MAX_ZONE)
                    player->deck.cards[player->deck.n++] = card;
            } else if (from_discard) {
                if (player->discard.n < RB_MAX_ZONE)
                    player->discard.cards[player->discard.n++] = card;
            } else if (from_hand) {
                if (player->hand.n < RB_MAX_ZONE)
                    player->hand.cards[player->hand.n++] = card;
            } else if (from_energy) {
                if (player->energy.n < RB_MAX_ZONE)
                    player->energy.cards[player->energy.n++] = card;
            } else if (from_success) {
                if (player->success.n < RB_MAX_ZONE)
                    player->success.cards[player->success.n++] = card;
            }
            /* from_stage: non-matching staged draw stays removed (Rust doesn't
               push back to stage; the caller handles staged draws separately). */
            rejected++;
            if (from_deck && rejected >= player->deck.n) {
                /* no matching cards remain in deck (draw.rs:66) */
                break;
            }
        }
    }
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[DRAW_PLAYER] source=%s dest=%s count=%d drawn=%d hand=%d\n",
                source ? source : "-", destination ? destination : "-",
                (int)count, drawn, player->hand.n);
    return drawn;
}

/* ── Dynamic count resolver (mirrors draw.rs::AbilityResolver::resolve_dynamic_count) ── */

int rb_draw_resolve_dynamic_count(GameState *g, int actor, const AbilityEffect *e,
                                  int host_cid) {
    if (!g || !e) return 0;
    return rb_effect_count(g, actor, host_cid, e, g->last_draw_count);
}

/* ── Target player helper (mirrors draw.rs::resolve_target_player) ────────── */

static int draw_effect_target_player(const AbilityEffect *e, int actor) {
    return draw_target_player(e, actor);
}

/* ── execute_draw_wrapper -> rb_effect_draw_card ────────────────────────────
   Mirrors AbilityResolver::execute_draw_wrapper + execute_draw.
   All count resolution (static / dynamic / zero-special), per_unit,
   target both/self/opponent, optional pay-skip gate, and card_type filter
   are handled here.

   Rule 5.6: drawing takes the top card of the main deck to hand (5.6.1) and
   repeats it per card (5.6.2); the source/destination fields below widen that
   to other zones. */

/* gates.rs:206-222 incomplete_placement_gate (Q118) -- inside an accepted
   conditional_on_optional placement the answering entry carries
   optional_moves_all_moved (position.rs:766-775 arms it true; a move that
   found no card clears it false, move/mod.rs:719-733). While it reads
   Some(false), DrawCard and DrawUntilCount are STOPPED: 「…置いてもよい。
   そうしたとき、カードを1枚引く」 is all-or-nothing.
   ENCODING: 0 = unset (memset's default, Rust None), 1 = armed and everything
   moved (Some(true)), 2 = armed and a move found nothing (Some(false)). Only 2
   blocks -- an entry that was never armed must keep drawing, which is what the
   first two-state version got wrong (0 doubled as Some(false) and suppressed
   every draw on every entry: 13 suites went red). */
static int draw_blocked_by_incomplete_placement(const GameState *g) {
    if (!g) return 0;
    int cur = g->queue.cur;
    if (cur < 0 || cur >= g->queue.n_entries) return 0;
    return g->queue.entries[cur].optional_moves_all_moved == 2;
}

int rb_effect_draw_card(GameState *g, int actor, AbilityEffect *e, int host_cid) {
    if (!g || !e) return 0;
    /* gates.rs:206-222 incomplete_placement_gate (Q118), the EFFECT gate that
       runs before DrawCard / DrawUntilCount. See
       draw_blocked_by_incomplete_placement. */
    if (draw_blocked_by_incomplete_placement(g)) return 0;

    /* draw_until_count is its OWN ActionType in Rust: executor.rs dispatches
       ActionType::DrawUntilCount straight to AbilityResolver::execute_draw_until_count
       and it never goes through execute_draw_wrapper. Return here, BEFORE any
       of the wrapper's count resolution, so none of the wrapper-only rules
       (dynamic count, the count==0 moved-cards special, per_unit, or the
       optional pay/skip gate) can perturb a draw_until_count effect — `count`
       on such an effect is the TARGET hand size, not a draw size. */
    if (rb_effect_action_type(e) == RB_ACTION_DRAW_UNTIL_COUNT) {
        rb_effect_draw_until_count(g, actor, e);
        return g->last_draw_count;
    }

    /* Pull extra fields */
    int is_any_number = 0, is_self_target = 0, per_unit = 0, per_unit_count = 1;
    const char *per_unit_type = NULL, *per_unit_source = NULL;
    const char *source = rb_effect_source_str(e), *destination = rb_effect_dest_str(e);
    const char *card_type = e->card_type_field[0] ? e->card_type_field : NULL;
    { const char *v = rb_effect_extra(e, "any_number"); if (v && !strcmp(v, "true")) is_any_number = 1; }
    { const char *v = rb_effect_extra(e, "self_target"); if (v && !strcmp(v, "true")) is_self_target = 1; }
    { const char *v = rb_effect_extra(e, "per_unit"); if (v && !strcmp(v, "true")) per_unit = 1; }
    { const char *v = rb_effect_extra(e, "per_unit_count"); if (v) per_unit_count = atoi(v); }
    if (rb_effect_has_extra(e, "per_unit_type")) per_unit_type = rb_effect_extra(e, "per_unit_type");
    if (rb_effect_has_extra(e, "per_unit_source")) per_unit_source = rb_effect_extra(e, "per_unit_source");
    if (rb_effect_has_extra(e, "source")) source = rb_effect_extra(e, "source");
    if (rb_effect_has_extra(e, "destination")) destination = rb_effect_extra(e, "destination");
    if (rb_effect_has_extra(e, "card_type")) card_type = rb_effect_extra(e, "card_type");
    /* data.c:968 — the decoded field `per_unit_count` is NEVER written to
       extras (vm.c stores it in e->per_unit_count), so the extra reader above
       alone always leaves pc=1. Rust's per_unit_count_any() reads the typed
       field FIRST. */
    if (e->per_unit_count > 0) per_unit_count = e->per_unit_count;
    if (!source) source = "deck";
    if (!destination) destination = "hand";

    /* Count resolution (mirrors execute_draw_wrapper) */
    int final_count;
    if (e->count < 0) {
        final_count = rb_effect_count(g, actor, host_cid, e, g->last_draw_count);
    } else if (e->count == 0) {
        /* Rust dynamic_count.rs:24-27 / per_unit.rs:161 CountSource::WaivedZero:
           with cost_waived, 「これにより置いた枚数分」 is 0 — never the 起動's
           own cost discard (Q343: 大沢瑠璃乃 draws nothing). */
        if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries &&
            g->queue.entries[g->queue.cur].cost_waived) {
            final_count = 0;
        } else if (g->n_recently_moved > 0)
            final_count = g->n_recently_moved;
        else
            final_count = g->mods.last_cost_discard_count;
    } else {
        final_count = e->count;
    }

    /* target == "both" is the FIRST branch of Rust's execute_draw
       (draw.rs:370-386): it draws for each player using the raw `count`
       argument — i.e. BEFORE the per_unit multiplier, the self_target gate and
       the any_number gate are considered — records step_state.last_draw_count
       = count and returns. Reproduce that order and that count. */
    if (e->target && !strcmp(e->target, "both")) {
        rb_draw_cards_for_player(g, &g->p[0], 0, (uint8_t)final_count, source, destination,
                                 card_type, is_any_number, NULL, NULL, -1);
        rb_draw_cards_for_player(g, &g->p[1], 1, (uint8_t)final_count, source, destination,
                                 card_type, is_any_number, NULL, NULL, -1);
        g->last_draw_count = final_count;
        return g->last_draw_count;
    }

    /* per_unit multiplier (mirrors execute_draw::final_count) */
    if (per_unit) {
        int multiplier = 1;
        if (per_unit_source && !strcmp(per_unit_source, "this_cost_waited")) {
            /* 「これにより…ウェイト状態にしたメンバー1人につき」 (draw.rs:422-425):
               the tracked list of members THIS cost waited replaces the whole
               stage wait scan. */
            multiplier = g->n_last_cost_waited_members;
        } else if (per_unit_type && !strcmp(per_unit_type, "discard")) {
            /* Rust (draw.rs:403-414): resolve_discard_per_unit_count counts the
               tracked moved cards through the effect's own CardFilter and falls
               back to last_cost_discard_count, then divides by per_unit_count.
               The C kept only the raw moved count, so a group/type/property
               filter on the clause counted every card in the batch (full_round
               A5: a μ's member was drawn for). */
            int disc;
            if (g->n_recently_moved > 0) {
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_VAR(RbCardFilter, pf_heap);
                if (!pf_heap) return 0;
#define pf (*pf_heap)
#else
                RbCardFilter pf;
#endif
                rb_effect_filter_subset(e, &pf);
                disc = rb_count_matching_filter(&pf, g->recently_moved, g->n_recently_moved);
#ifdef RB_PROFILE_TIGHT
#undef pf
#endif
            } else {
                disc = g->mods.last_cost_discard_count;
            }
            /* deck.rs:32-41 scale_per_unit_draw_count divides the reservoir
               AFTER resolve_per_unit_matching_count, so keep the raw count
               here and apply the divisor once at the final scale below. */
            multiplier = disc;
        } else {
            /* util::calculate_per_unit_multiplier (util.rs:2274-2313), with
               effect.state as the orientation filter for member counts.
               Rust (deck.rs:238) passes `player`, which is the value of
               `gs.resolve_target_player_mut(target)` resolved at deck.rs:230 --
               NOT the actor. So a per_unit draw with target="opponent" counts
               the OPPONENT's zone. Resolving the same way here; the multiplier
               must be read off the same player the cards are drawn for. */
            int pu_target = actor;
            RbPlayer *resolved = rb_resolve_target_player_mut(g, e->target);
            if (resolved) pu_target = (int)(resolved - g->p);
            const char *pu_group = rb_effect_extra(e, "group_names");
            if (per_unit_type && (!strcmp(per_unit_type, "member") ||
                                  !strcmp(per_unit_type, "members")) &&
                pu_group && pu_group[0]) {
                /* util/per_unit.rs:556-588 GroupedStageMembers (DRAW_PROFILE,
                   ahead of UnfilteredMultiplier): 「自分のステージにいるほかの
                   『CYaRon！』のメンバー1人につき」 counts stage members that
                   match ANY group in group_names, with state + exclude_self
                   applied against activating_card. C previously fell through
                   to RawZoneCount and counted ALL 3 stage cards (7x chika_
                   pb2_010_* PF 0,1 cluster). */
                char gbuf[128];
                snprintf(gbuf, sizeof gbuf, "%s", pu_group);
                const char *names[8];
                int nnames = 0;
                char *gp = gbuf;
                while (*gp && nnames < 8) {
                    names[nnames++] = gp;
                    char *comma = strchr(gp, ',');
                    if (!comma) break;
                    *comma = '\0';
                    gp = comma + 1;
                }
                const char *ex = rb_effect_extra(e, "exclude_self");
                int excl = ex && !strcmp(ex, "true");
                const char *state = rb_effect_extra(e, "state");
                int n = 0;
                for (int s = 0; s < RB_STAGE_SIZE; s++) {
                    int cid = g->p[pu_target].stage[s];
                    if (cid == RB_EMPTY_SLOT) continue;
                    if (excl && cid == g->activating_card) continue;
                    if (state) {
                        const char *o = rb_mods_get_orientation((RbMods *)&g->mods, cid);
                        if (o) { if (strcmp(o, state) != 0) continue; }
                        else if (strcmp(state, "active") != 0) continue;
                    }
                    if (!rb_card_matches_any_group(cid, names, nnames)) continue;
                    n++;
                }
                multiplier = n;
            } else {
                multiplier = draw_per_unit_multiplier(g, &g->p[pu_target], per_unit_type,
                                                      rb_effect_extra(e, "state"), pu_group);
            }
        }
        /* deck.rs:32-41 scale_per_unit_draw_count: `discard` and `energy` are
           whole-group reservoirs (「自分のエネルギー6枚につき」 divides by 6),
           every other per-unit type multiplies by per_unit_count. */
        int pc = per_unit_count > 0 ? per_unit_count : 1;
        if (per_unit_type &&
            (!strcmp(per_unit_type, "discard") || !strcmp(per_unit_type, "energy")))
            final_count *= multiplier / pc;
        else
            final_count *= multiplier * pc;
    }

    /* Optional draw: emit pay/skip gate; draw is performed on resume.
        The saved effect is re-executed on accept with optional stripped
        (mirrors Rust compound.rs:506-516, which re-runs the original effect
        with optional=None so effect-level routing — distinct dedupe, filters,
        destinations — is preserved through the gate). */
    if (e->is_optional) {
        g->queue.resume_eff = e;
        int tgt = draw_effect_target_player(e, actor);
        g->queue.resume_draw_count = final_count;
        g->queue.resume_draw_target = (e->target && !strcmp(e->target, "both")) ? 2 : tgt;
        strncpy(g->queue.resume_draw_source, source ? source : "deck_top",
                sizeof(g->queue.resume_draw_source) - 1);
        g->queue.resume_draw_source[sizeof(g->queue.resume_draw_source) - 1] = '\0';
        strncpy(g->queue.resume_draw_dest, destination ? destination : "hand",
                sizeof(g->queue.resume_draw_dest) - 1);
        g->queue.resume_draw_dest[sizeof(g->queue.resume_draw_dest) - 1] = '\0';
        strncpy(g->queue.resume_draw_ctype, card_type ? card_type : "",
                sizeof(g->queue.resume_draw_ctype) - 1);
        g->queue.resume_draw_ctype[sizeof(g->queue.resume_draw_ctype) - 1] = '\0';
        g->queue.resume_draw_self_id = is_self_target ? host_cid : -1;
        g->queue.resume_mode = RB_RESUME_DRAW_GATE;
        rb_emit_choice(g, actor, RB_CHOICE_SELECT_TARGET, NULL, NULL,
                       final_count, 1, "draw:skip");
    rb_queue_pause_for_choice(g, &g->queue.pending);
        return 0;
    }

    /* Rule 5.6.3: 「（数値）枚まで引く」 -- draw one card at a time, and the
       player may stop early (5.6.3.2); a limit of 0 or less ends it (5.6.3.1). */
    /* any_number: Rust emits a choice; headless draws everything available */
    if (is_any_number) {
        int tgt = draw_effect_target_player(e, actor);
        int available = draw_count_zone_cards(&g->p[tgt], source);
        if (available <= 0) {
            g->last_draw_count = 0;
            return 0;
        }
        int n = rb_draw_cards_for_player(g, &g->p[tgt], tgt, 99, source, destination,
                                         card_type, 0, NULL, NULL, -1);
        g->last_draw_count = n;
        return n;
    }

    int target = draw_effect_target_player(e, actor);

    /* self_target: activating card must be on target's stage (Rust Err -> no draw) */
    if (is_self_target) {
        if (host_cid >= 0) {
            int on_stage = 0;
            for (int s = 0; s < RB_STAGE_SIZE; s++)
                if (g->p[target].stage[s] == host_cid) { on_stage = 1; break; }
            if (!on_stage) return 0;
            int n = rb_draw_cards_for_player(g, &g->p[target], target, (uint8_t)final_count, source,
                                             destination, card_type, 0, NULL, NULL, host_cid);
            g->last_draw_count = final_count;
            return n;
        }
        return 0;
    }

    const char *distinct = rb_effect_extra(e, "distinct");
    int dedupe = e->distinct_flag || (distinct &&
        (!strcmp(distinct, "card_name") || !strcmp(distinct, "true") ||
         !strcmp(distinct, "distinct")));
    int from_discard = !strcmp(source, "discard");
    int from_top = !strcmp(source, "deck") || !strcmp(source, "deck_top");
    if (from_discard || (from_top && dedupe)) {
        RbPlayer *player = &g->p[target];
        RbBag *pile = from_discard ? &player->discard : &player->deck;
        int attempts = pile->n;
        int cards[RB_MAX_ZONE], unique[RB_MAX_ZONE];
        int drawn = 0;
        while (drawn < final_count && attempts-- > 0 && pile->n > 0) {
            int card;
            if (from_discard) {
                card = pile->cards[--pile->n];
            } else {
                card = pile->cards[0];
                memmove(pile->cards, pile->cards + 1, (size_t)(--pile->n) * sizeof(int));
            }
            /* Rust's Zone::Discard branch (draw.rs:546-582) applies ONLY the
               distinct dedupe while popping — no card_type filter. The Deck
               branch (draw.rs:484-531) applies the card_type filter and treats
               a type reject as "return to the bottom, no draw slot consumed". */
            int matches = from_discard ? 1 : draw_card_matches_type(card, card_type);
            cards[drawn] = card;
            if (matches && dedupe)
                matches = rb_apply_distinct_filter(cards, drawn + 1, RB_DISTINCT_CARDNAME, unique, RB_MAX_ZONE) == drawn + 1;
            if (matches) {
                drawn++;
            } else {
                if (from_discard) {
                    memmove(pile->cards + 1, pile->cards, (size_t)pile->n * sizeof(int));
                    pile->cards[0] = card;
                    pile->n++;
                } else {
                    pile->cards[pile->n++] = card;
                }
            }
        }
        for (int i = 0; i < drawn; i++)
            draw_place_in_zone(player, cards[i], destination);
        g->last_draw_count = final_count;
        draw_push_rule_log(g, source, destination, final_count);
        return drawn;
    }
    int n = rb_draw_cards_for_player(g, &g->p[target], target, (uint8_t)final_count, source, destination,
                                     card_type, 0, NULL, NULL, -1);
    g->last_draw_count = final_count;
    draw_push_rule_log(g, source, destination, final_count);
    return n;
}

/* Trampoline: mirrors draw.rs:execute_draw_wrapper entry point */
int rb_execute_draw_wrapper(GameState *g, int actor, AbilityEffect *e, int host_cid) {
    return rb_effect_draw_card(g, actor, e, host_cid);
}

/* Flat ISA native primitive: restricted draw_card slice (deck -> hand, self,
 * fixed count 1..20, no card_type/group/dynamic/per_unit/optional). Calls the
 * exact same native core rb_effect_draw_card reaches at draw.c:718-721. */
int rb_flat_native_draw(GameState *g, int actor, int count) {
    if (!g || count < 1 || count > 20) return 0;
    if (draw_blocked_by_incomplete_placement(g)) return 0;
    int n = rb_draw_cards_for_player(g, &g->p[actor], actor, (uint8_t)count, "deck", "hand",
                                     NULL, 0, NULL, NULL, -1);
    g->last_draw_count = count;
    draw_push_rule_log(g, "deck", "hand", count);
    return n;
}

/* ── execute_select_effect ────────────────────────────────────────────────── */

/* Q359 (look.rs:912-930, util/query.rs:242-349): a deck distinct-by-card-name
   select is a NAME choice over the group-owned constituent names of the
   candidate cards. A multi-name card is offered once per qualifying
   constituent (never as its composite), deduped by constituent name, keeping
   the first candidate id that introduced it. A constituent qualifies iff
   some SINGLE-name print of it matches `group` in the card database. */
static int rb_q359_expand_constituents(const int *cands, int n, const char *group,
                                       int *out, int max) {
    char seen[32][192];
    int nseen = 0, nout = 0;
    uint32_t total = rb_num_cards();
    for (int i = 0; i < n && nout < max; i++) {
        char names[192];
        int nn = rb_card_get_card_names(cands[i], names, sizeof names);
        const char *nm = names;
        for (int k = 0; k < nn && nout < max; k++, nm += strlen(nm) + 1) {
            int qualifies = 0;
            for (uint32_t d = 0; d < total && !qualifies; d++) {
                char dn[192];
                if (rb_card_get_card_names((int)d, dn, sizeof dn) != 1) continue;
                if (strcmp(dn, nm)) continue;
                if (group && *group && !rb_card_matches_group_str((int)d, group)) continue;
                qualifies = 1;
            }
            if (!qualifies) continue;
            int dup = 0;
            for (int s = 0; s < nseen; s++)
                if (!strcmp(seen[s], nm)) { dup = 1; break; }
            if (dup) continue;
            if (nseen < 32) {
                snprintf(seen[nseen], sizeof seen[0], "%s", nm);
                nseen++;
            }
            out[nout++] = cands[i];
        }
    }
    return nout;
}

/* ability_queue.c:619 -- mints a current entry only when `cur` is out of range. */
int rb_queue_ensure_current_entry(GameState *g, const char *player_id);

void rb_effect_select_effect(GameState *g, int actor, AbilityEffect *e, int host_cid) {
    if (!g || !e) return;
    if (rb_ability_debug_enabled())
        fprintf(stderr, "[SEL_ENTER] action=%s src=%s or_ct='%s' ctype_field='%s' host=%d entries=%d cur=%d epid='%s' ecpid='%s'\n",
                rb_effect_action_str(e) ? rb_effect_action_str(e) : "-", rb_effect_source_str(e) ? rb_effect_source_str(e) : "-",
                rb_effect_extra(e, "or_card_types") ? rb_effect_extra(e, "or_card_types") : "-",
                e->card_type_field[0] ? e->card_type_field : "-", host_cid,
                g->queue.n_entries, g->queue.cur,
                (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) ? g->queue.entries[g->queue.cur].player_id : "?",
                (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) ? g->queue.entries[g->queue.cur].choice_player_id : "?");
    char heart_colors_buf[8][24];
    const char *heart_colors_arr[8];
    int n_hc = draw_heart_colors(e, heart_colors_buf, 8);
    for (int i = 0; i < n_hc; i++) heart_colors_arr[i] = heart_colors_buf[i];
    int has_heart_colors = n_hc > 0;
    /* Rust selection.rs:45 `effect.source_any()` reads the DECODED `source`
       FIELD, not an extras-table row. vm.c:728-739 is the only writer and it
       consumes `source`/`zone`/`destination`/`target` by assigning the struct
       field, so `rb_effect_extra(e, "source")` is ALWAYS NULL -- the old
       `... : rb_effect_extra(e, "source")` fallback was dead code that could only
       ever yield NULL. Measured corpus-wide: 39 of 73 select nodes carry
       `source` in the struct field and 0 in the extras table. Every such node
       therefore took the area_select arm at draw.c:672 instead of
       execute_select. Same holds for `destination`/`target`/`action`/`text`/
       `count`/`card_type`/`condition`/`zone`: none are ever written to the
       extras table, so an extras read of them is permanently NULL. */
    const char *src   = (rb_effect_source_str(e) && *rb_effect_source_str(e)) ? rb_effect_source_str(e) : NULL;
    const char *or_ct = rb_effect_extra(e, "or_card_types");
    const char *chars = rb_effect_extra(e, "characters");
    const char *group = rb_effect_extra(e, "group_names");
    /* `card_type` is a TYPED field (vm.c:1120-1134), NOT an extras row: that
       branch `continue`s before the scalar tail, so the extras table never
       holds a `card_type` at all (measured: 0 of 2230 effects). Rust reads
       `effect.card_type_any()` (selection.rs), which is populated only for the
       three names CardType::from_card_str accepts and is None otherwise --
       exactly what card_type_field holds. Reading the extras row here therefore
       yielded a permanent NULL, which silently took the area_select arm below
       (n_hc==0 && !or_ct && !chars && !group) for every node that DOES spell a
       vocabulary card_type, and defaulted `source` to "hand" instead of "stage"
       at line 692. */
    const char *ctype = e->card_type_field[0] ? e->card_type_field : NULL;

    /* or_card_types gate (look.rs::handle_or_card_types): choose ONE card type
       from the printed list before the look proceeds. The C had the fields but
       never wrote or read them, so the "choose live_card or member_card" step
       of PL!-pb1-001-R was silently skipped and the reveal always hunted
       "live_card" (rb_effect_reveal_until_target). */
    if (or_ct && rb_ability_debug_enabled())
        fprintf(stderr, "[OR_GATE] or_ct='%s' answer='%s'\n", or_ct,
                rb_look_or_answer(g) ? rb_look_or_answer(g) : "-");
    if (or_ct && !rb_look_or_answer(g)) {
        const char *types[8]; int nt = 0;
        char buf[128];
        snprintf(buf, sizeof buf, "%s", or_ct);
        char *tok = strtok(buf, ",");
        while (tok && nt < 8) { types[nt++] = tok; tok = strtok(NULL, ","); }
        if (nt > 0) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_VAR(RbChoice, ch_heap);
            if (!ch_heap) return;
#define ch (*ch_heap)
#else
            RbChoice ch;
#endif
            memset(&ch, 0, sizeof(ch));
            ch.kind = RB_CHOICE_SELECT_TARGET;
            snprintf(ch.target, sizeof(ch.target), "or_card_types");
            ch.count = 1;
            for (int i = 0; i < nt; i++)
                snprintf(ch.heart_options[i], 24, "%s", types[i]);
            ch.n_heart_options = nt;
            snprintf(ch.description, sizeof(ch.description), "Choose a card type");
            rb_queue_pause_for_choice(g, &ch);
            g->queue.resume_eff = e;
            return;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
        }
    }

    /* Area select: no source, no heart_colors, no or_card_types, no characters, no group */
    if (!src && n_hc == 0 && !or_ct && !chars && !group) {
        rb_effect_area_select(g, actor, e, host_cid);
        return;
    }
    /* Heart-color select: no source, no card_type, has heart_colors */
    if (!src && !ctype && has_heart_colors) {
        if (rb_ability_debug_enabled())
            fprintf(stderr, "[SELECT_HEART] n_colors=%d first=%s action=%s\n",
                    n_hc, n_hc ? heart_colors_arr[0] : "(none)",
                    rb_effect_action_str(e) ? rb_effect_action_str(e) : "(null)");
        int count = e->count >= 0 ? e->count : 1;
        rb_effect_select_heart_color(g, actor, count, heart_colors_arr, n_hc, e->target);
        return;
    }
    /* C6 keep-N-shuffle-rest */
    if (rb_effect_extra(e, "keep_shuffle_under")) {
        rb_effect_both_hand_keep_shuffle_under(g, actor, e, host_cid);
        return;
    }
    /* Generic card selection */
    const char *source = (!ctype || strcmp(ctype, "member_card") != 0)
                         ? (src ? src : "hand")
                         : (src ? src : "stage");
    int cnt = e->count >= 0 ? e->count : 1;
    /* Stage slots of the candidate pool, kept for the Choice's
       filtered_indices (look.rs:944-945) -- written into `pending` only after
       rb_emit_choice, which memsets it. */
    int sel_stage[RB_STAGE_SIZE];
    int n_sel_stage = 0;
    /* Candidate positions in the scanned zone for every NON-stage source;
       written into `pending` after rb_emit_choice, which memsets it. */
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, sel_pos_heap, RB_MAX_ZONE);
    if (!sel_pos_heap) return;
#define sel_pos sel_pos_heap
#else
    int sel_pos[RB_MAX_ZONE];
#endif
    int n_sel_pos = 0;
    /* Dynamic count (look.rs:742-750: `effect.count.or_else(||
       resolve_dynamic_count(...)).unwrap_or(1)`). The generic select used to
       read a bare 1 whenever `count` was unset, so a 「〜の数まで」 select
       (karin ab#1: reference=opponent_waited_member_count, mode=max) always
       offered exactly one card even with ZERO waited opponent members.
       Rust then clamps: clamp_select_count (look.rs:617-629) returns None for
       a zero count, so NOTHING is offered and nothing moves. */
    if (e->count < 0 && (rb_effect_extra(e, "reference") || rb_effect_extra(e, "count_type")))
        cnt = rb_effect_count(g, actor, host_cid, e, 0);
    if (cnt <= 0) return;
    /* Rust's invariant: execute_effect always runs attached to a queue entry
       (queue.rs:311-409 mints a dummy for Idle), so current_entry_mut() is
       never None and pause_for_choice can stamp choice_player_id. The C
       reaches this select with n_entries == 0 (measured [SEL_ENTER]
       entries=0 for Q118's debut), so rb_emit_choice skipped the pause and the
       seat stayed unstamped -- H1's "step 1 is routed to the ACTIVATOR" read
       -1. Mint only when cur is out of range (the helper's own guard), the
       same safe close misc.c:1853 does for position prompts. */
    /* A selection with NO MATCHING CANDIDATE has nothing to choose: Rust
       auto-completes with NO choice (discard_score_energy_live_recovery_
       edges_test.rs:37-40: an empty waitroom, and a waitroom whose only card
       fails the live-card filter, both must prompt nothing). Relay sources
       (selected_cards / those_cards / looked_at) keep their own pools.
       `src` is the effect's RAW source field; when it is absent Rust still
       collects from the RESOLVED zone (look.rs:761-769 passes `source`, the
       ZoneId execute_select_effect derived at :74-80). Stage is the one zone
       this C derives from card_type alone (member_card with no source), so
       scan it here too instead of skipping the whole block: the Dazzling Game
       select had no source field and therefore never narrowed its candidates
       (parity_wave1a E3). */
    const char *scan_src = src;
    if (!scan_src && !strcmp(source, "stage")) scan_src = "stage";
    if (scan_src && (!strcmp(scan_src,"hand") || !strcmp(scan_src,"deck") ||
                !strcmp(scan_src,"deck_bottom") || !strcmp(scan_src,"discard") ||
                !strcmp(scan_src,"waitroom") || !strcmp(scan_src,"stage") ||
                !strcmp(scan_src,"energy") || !strcmp(scan_src,"live") ||
                !strcmp(scan_src,"live_card_zone") || !strcmp(scan_src,"success") ||
                !strcmp(scan_src,"success_live_zone") || !strcmp(scan_src,"revealed_cards"))) {
        /* The cards come from the EFFECT's target seat, not the answering
           actor: Rust resolves try_resolve_target_player(effect.target_name())
           before scanning (look.rs:758-759). Reading the actor's zone made an
           opponent-discard select scan the activator's empty zone and return
           silently (measured gin_ko). */
        int sel_seat = actor;
        {
            int t = rb_resolve_target_player(g, e->target ? e->target : "self");
            if (t >= 0) sel_seat = t;
        }
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, zids_heap, RB_MAX_ZONE);
        RB_TIGHT_HEAP_ARRAY(int, out_heap, RB_MAX_ZONE);
        if (!zids_heap || !out_heap) return;
#define zids zids_heap
#define out out_heap
#else
        int zids[RB_MAX_ZONE];
        int out[RB_MAX_ZONE];
#endif
        int zn = rb_zone_cards(g, sel_seat, scan_src, zids, RB_MAX_ZONE);
        int nm = 0;
        if (zn > 0) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_VAR(RbCardFilter, sf_heap);
            if (!sf_heap) return;
#define sf (*sf_heap)
#else
            RbCardFilter sf;
#endif
            rb_effect_filter_subset(e, &sf);
            nm = rb_matching_ids(&sf, zids, zn, out, RB_MAX_ZONE);
            /* look.rs:767-780: distinct-by-card-name dedupes the filtered pool
               by normalized name, keeping the first occurrence. Q359 then
               expands deck distinct-name selects to constituent granularity. */
            const char *distinct_str = rb_effect_extra(e, "distinct");
            if (rb_distinct_info_is_distinct(distinct_str) && nm > 0) {
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_ARRAY(int, qbuf_heap, RB_MAX_ZONE);
                if (!qbuf_heap) return;
#define qbuf qbuf_heap
#else
                int qbuf[RB_MAX_ZONE];
#endif
                if (scan_src && !strcmp(scan_src, "deck") &&
                    distinct_str && !strcmp(distinct_str, "card_name"))
                    nm = rb_q359_expand_constituents(out, nm, group, qbuf, RB_MAX_ZONE);
                else
                    nm = rb_dedupe_by_normalized_name(out, nm, qbuf, RB_MAX_ZONE);
                for (int i = 0; i < nm; i++) out[i] = qbuf[i];
#ifdef RB_PROFILE_TIGHT
#undef qbuf
#endif
            }
            /* look.rs:848-851 -- `exclude_selected` drops cards already in this
               resolution's selection (`self.selection.cards`; the C working pool
               is g->selected_cards). Without it the SECOND Dazzling Game select
               re-offered the first pick, so the exclude_selected step could
               never pick the other Liella! member (parity_wave1a E3). */
            const char *excl_sel = rb_effect_extra(e, "exclude_selected");
            if (excl_sel && (!strcmp(excl_sel, "true") || !strcmp(excl_sel, "1"))) {
                int w = 0;
                for (int i = 0; i < nm; i++) {
                    int hit = 0;
                    for (int k = 0; k < g->n_selected_cards; k++)
                        if (g->selected_cards[k] == out[i]) { hit = 1; break; }
                    if (!hit) out[w++] = out[i];
                }
                nm = w;
            }
#ifdef RB_PROFILE_TIGHT
#undef sf
#endif
        }
        /* selection.rs execute_select -- `same_name_from_success_zone`
           derives the names at RESOLUTION time from the 『Aqours』 lives in the
           success zone (`name_fragments` cannot carry them), and the flag is
           also the per-unit gate: an EMPTY success zone means zero units and
           no selection at all. The C had no arm, so PL!S-cl1-012-CL offered
           every Aqours live (or, with a card_type filter, the wrong set).
           Rule 4.10.1: the success live card zone holds the live cards that
           succeeded during the game. */
        if (rb_effect_extra(e, "same_name_from_success_zone") &&
            (!strcmp(rb_effect_extra(e, "same_name_from_success_zone"), "true") ||
             !strcmp(rb_effect_extra(e, "same_name_from_success_zone"), "1"))) {
            /* 48 KB scratch, HEAP and allocated once (2026-12-23 RAM audit):
               as a local it made rb_effect_select_effect's measured frame
               53 880 B, above the Dreamcast's whole 32 KiB KOS main-thread
               stack. It is live only across the decode calls below, none of
               which can re-enter this function. */
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(uint32_t, unit_h_heap, RB_MAX_ZONE);
            if (!unit_h_heap) return;
            int n_units = 0;
            const RbPlayer *SP = &g->p[sel_seat];
            for (int i = 0; i < SP->success.n && n_units < RB_MAX_ZONE; i++) {
                int cid = SP->success.cards[i];
                if (!rb_card_is_live(cid)) continue;
                if (!rb_card_matches_group_str(cid, "Aqours")) continue;
                Card cc;
                if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
                char nbuf[128];
                rb_card_normalize_name(cc.name ? cc.name : "", nbuf, sizeof nbuf);
                uint32_t h = 2166136261u;
                for (const char *s = nbuf; *s; s++) { h ^= (unsigned char)*s; h *= 16777619u; }
                unit_h_heap[n_units++] = h;
                rb_free_card(&cc);
            }
            int w = 0;
            for (int i = 0; i < nm; i++) {
                int cid = out[i];
                if (!rb_card_is_live(cid)) continue;
                Card cc;
                if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
                char key[128];
                rb_card_normalize_name(cc.name ? cc.name : "", key, sizeof key);
                rb_free_card(&cc);
                uint32_t kh = 2166136261u;
                for (const char *s = key; *s; s++) { kh ^= (unsigned char)*s; kh *= 16777619u; }
                for (int u = 0; u < n_units; u++)
                    if (kh == unit_h_heap[u]) { out[w++] = cid; break; }
            }
#else
            static char (*unit_names)[96];
            if (!unit_names)
                unit_names = (char (*)[96])rb_malloc(sizeof(char[96]) * RB_MAX_ZONE);
            if (!unit_names) return;   /* OOM: no name pool, no selection */
            int n_units = 0;
            const RbPlayer *SP = &g->p[sel_seat];
            for (int i = 0; i < SP->success.n && n_units < RB_MAX_ZONE; i++) {
                int cid = SP->success.cards[i];
                if (!rb_card_is_live(cid)) continue;
                if (!rb_card_matches_group_str(cid, "Aqours")) continue;
                Card cc;
                if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
                rb_card_normalize_name(cc.name ? cc.name : "", unit_names[n_units],
                                       sizeof unit_names[0]);
                rb_free_card(&cc);
                n_units++;
            }
            int w = 0;
            for (int i = 0; i < nm; i++) {
                int cid = out[i];
                if (!rb_card_is_live(cid)) continue;
                Card cc;
                if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
                char key[96];
                rb_card_normalize_name(cc.name ? cc.name : "", key, sizeof key);
                rb_free_card(&cc);
                for (int u = 0; u < n_units; u++)
                    if (!strcmp(key, unit_names[u])) { out[w++] = cid; break; }
            }
#endif
            nm = w;
        }
        if (nm == 0) {
            if (getenv("RB_MOVE_DEBUG"))
                fprintf(stderr, "[SEL_EMPTY] src=%s cnt=%d zn=%d group=%s ct=%s distinct=%s\n",
                        src ? src : "-", cnt, zn, group ? group : "-", ctype ? ctype : "-",
                        rb_effect_extra(e, "distinct") ? rb_effect_extra(e, "distinct") : "-");
            return;
        }
        if (getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[SEL_POOL] src=%s cnt=%d zn=%d nm=%d group=%s ct=%s\n",
                    src, cnt, zn, nm, group ? group : "-", ctype ? ctype : "-");
        /* look.rs:617-629 clamp_select_count:
               if count == 0 || pool_len == 0 { return None; }
               if distinct && pool_len < count { return None; }   // Q118 only
               Some(count.min(pool_len))
           A plain 「N枚まで」 select with fewer candidates than N still
           PROMPTS for what exists; only a DISTINCT shortfall is a silent Skip.
           The old guard skipped every non-optional select that could not fill
           its count, so Just Believe!!!'s 「控え室に置いた枚数に等しい数まで」
           stage select (2 discarded, 1 eligible member) never prompted and the
           following blade gain had no selection. */
        {
            const char *dist = rb_effect_extra(e, "distinct");
            int distinct_sel = e->distinct_flag ||
                (dist && strcmp(dist, "false") != 0 && strcmp(dist, "0") != 0);
            if (nm < cnt && distinct_sel) return;
            if (nm < cnt) cnt = nm;
        }
        /* The Choice's filtered_indices for a STAGE source: the stage SLOTS of
           the candidate pool (look.rs:944-945 select_filtered_indices, whose
           Stage branch maps each pool id to its stage position). Recorded here
           and written into `pending` after rb_emit_choice, which memsets it. */
        if (!strcmp(source, "stage"))
            for (int i = 0; i < nm && n_sel_stage < RB_STAGE_SIZE; i++)
                for (int q = 0; q < RB_STAGE_SIZE; q++)
                    if (g->p[sel_seat].stage[q] == out[i]) {
                        sel_stage[n_sel_stage++] = q;
                        break;
                    }
        /* selection.rs:44 `.filtered_indices(filtered_indices)` applies to
           EVERY zone, not only stage: map_choice_index reads the table, and
           with it empty the answer is a RAW zone position, so offer position 0
           could take an ineligible card (PL!S-cl1-012-CL answered 0 and took
           the decoy). */
        if (strcmp(source, "stage"))
            for (int i = 0; i < nm && n_sel_pos < RB_MAX_ZONE; i++)
                for (int q = 0; q < zn; q++)
                    if (zids[q] == out[i]) { sel_pos[n_sel_pos++] = q; break; }
    }
#ifdef RB_PROFILE_TIGHT
#undef zids
#undef out
#endif
    rb_queue_ensure_current_entry(g, actor == 0 ? "p1" : "p2");
    /* selection.rs:39-43 -- Rust stamps the prompt's seat from `action_by`:
       an `action_by: opponent` select is ANSWERED by the opponent
       (debut_two_distinct_live_cards_opponent_picks_one_q118_test asserts
       entry.choice_player_id == Some("p2")). This pairs with the duplicate
       guard in look.c's plain-select recording: together they take
       parity_sequential from 10 to 4 result lines in the mirror. */
    int ab_by_opp = 0;
    {
        const char *ab_by = rb_effect_action_by_any(e);
        ab_by_opp = (ab_by && !strcmp(ab_by, "opponent"));
    }
    rb_emit_choice(g, ab_by_opp ? (actor ^ 1) : actor,
                   RB_CHOICE_SELECT_CARD, source, ctype, cnt,
                   e->is_optional ? 1 : 0, NULL);
    /* look.rs:944-945 `select_filtered_indices` -- for a STAGE source the
       Choice's filtered_indices are the STAGE SLOTS of the candidate pool and
       the answer is an INDEX into that list (`ctx.mfi`, choice.rs:2044). The
       C stage answer path already maps through them when present
       (choice.c rb_resolver_handle_stage_selection -> map_choice_index), so
       leaving the table empty made the answer address the raw stage slot: the
       second Dazzling pick re-picked the first member (parity_wave1a E3). */
    if (!strcmp(source, "stage")) {
        g->queue.pending.n_filtered_indices = n_sel_stage;
        for (int i = 0; i < n_sel_stage; i++)
            g->queue.pending.filtered_indices[i] = sel_stage[i];
    } else if (n_sel_pos > 0) {
        g->queue.pending.n_filtered_indices = n_sel_pos;
        for (int i = 0; i < n_sel_pos; i++)
            g->queue.pending.filtered_indices[i] = sel_pos[i];
    }
    /* The pause's stamp ran inside rb_emit_choice, before this write, so the
       routed seat is written on the entry directly. */
    if (ab_by_opp && g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
        snprintf(g->queue.entries[g->queue.cur].choice_player_id,
                 sizeof g->queue.entries[g->queue.cur].choice_player_id, "%s",
                 (actor == 0) ? "p2" : "p1");
    /* Stamp the seat the candidates come from so the answer resolves the same
       zone the producer scanned (Rust's Choice carries target_player_id,
       selection.rs:39-43). */
    snprintf(g->queue.pending.target_player_id,
             sizeof g->queue.pending.target_player_id, "%s",
             e->target ? e->target : "self");
    rb_queue_pause_for_choice(g, &g->queue.pending);
    g->queue.pending.filter_group[0] = 0;
    if (group)
        snprintf(g->queue.pending.filter_group,
                 sizeof(g->queue.pending.filter_group), "%s", group);
    g->queue.pending.filter_heart = -1;
    if (n_hc)
        g->queue.pending.filter_heart = (int)rb_parse_heart_color(heart_colors_arr[0]);
    snprintf(g->queue.resume_filter_group,
             sizeof(g->queue.resume_filter_group), "%s",
             g->queue.pending.filter_group);
    g->queue.resume_filter_heart = g->queue.pending.filter_heart;
    if (n_hc) {
        g->queue.resume_mode = RB_RESUME_DIRECT;
        g->queue.resume_is_select = 0;
    } else {
        g->queue.resume_mode = RB_RESUME_LOOK_POOL;
        g->queue.resume_is_select = 1;
    }
    g->queue.resume_eff = e;
    g->queue.resume_actor = actor;
    g->queue.resume_host = g->queue.resume_host >= 0 ? g->queue.resume_host : actor;
#ifdef RB_PROFILE_TIGHT
#undef sel_pos
#endif
}

/* ── C6 keep-N-shuffle-rest (draw.rs::execute_both_hand_keep_shuffle_under) ──
   Rule 5.5.1: the non-kept cards are shuffled as a card group before they are
   placed under their owner's deck (both players' halves do this). */

void rb_effect_both_hand_keep_shuffle_under(GameState *g, int actor,
                                             AbilityEffect *e, int host_cid) {
    (void)host_cid;
    if (!g) return;
    int phase = g->keep_shuffle_under_phase;
    /* Phases >= 1 are RE-ENTERED from choice.c:5393 with NO effect node: the
       node that opened the prompt is decoded on the trigger handler STACK and is
       dead by the time the prompt is answered, so forwarding it dereferences
       freed stack. The keep-N count is the only thing phases 1/2 read off it and
       the GameState has a home for that. */
    int count = (phase == 0)
                  ? ((e && e->count >= 0) ? e->count : 1)
                  : (g->keep_shuffle_under_count > 0 ? g->keep_shuffle_under_count : 1);

    if (phase == 0) {
        int pl = actor;
        RbPlayer *P = &g->p[pl];
        int ns = 0;
        for (int i = 0; i < P->hand.n && ns < RB_MAX_HAND; i++)
            g->keep_shuffle_under_snapshot[0][ns++] = P->hand.cards[i];
        g->keep_shuffle_under_snapshot_n[0] = ns;
        int pick = count < P->hand.n ? count : P->hand.n;
        rb_emit_choice(g, pl, RB_CHOICE_SELECT_CARD, "hand", NULL,
                       pick > 0 ? pick : 1, 1, "keep_shuffle_under");
    rb_queue_pause_for_choice(g, &g->queue.pending);
        g->queue.resume_mode = RB_RESUME_KEEP_SHUFFLE;
        /* NOT `g->queue.resume_eff = e`. `e` is the node inside the ability
           tree this prompt was raised from, and for a trigger-driven activation
           that tree is decoded onto the STACK of the trigger handler and is dead
           by the time the prompt is answered (measured: RESUME_CAPTURE printed
           eff=0x7ffff9d20, and choice.c:5393 then dereferenced it). The keep-N
           count is the only thing phases 1/2 read off the node, and the
           GameState already has a home for it. */
        g->keep_shuffle_under_count = count;
        g->queue.resume_actor = actor;
        g->queue.resume_host = g->queue.resume_host >= 0 ? g->queue.resume_host : actor;
        g->keep_shuffle_under_phase = 1;
        return;
    }
    if (phase == 1) {
        RbPlayer *Ps = &g->p[actor];
        int *snap = g->keep_shuffle_under_snapshot[0];
        int ns = g->keep_shuffle_under_snapshot_n[0];
        int kept[RB_MAX_HAND];
        int nk = 0;
        for (int i = 0; i < g->n_selected_cards && nk < RB_MAX_HAND; i++)
            kept[nk++] = g->selected_cards[i];
        /* Remove non-kept cards from hand (hand equals snapshot at selection time) */
        for (int i = 0; i < ns; i++) {
            int is_kept = 0;
            for (int k = 0; k < nk; k++)
                if (kept[k] == snap[i]) { is_kept = 1; break; }
            if (!is_kept) {
                for (int p = 0; p < Ps->hand.n; p++)
                    if (Ps->hand.cards[p] == snap[i]) {
                        for (int q = p; q < Ps->hand.n - 1; q++)
                            Ps->hand.cards[q] = Ps->hand.cards[q + 1];
                        Ps->hand.n--;
                        break;
                    }
            }
        }
        int16_t to_move[RB_MAX_HAND];
        int nm = 0;
        for (int i = 0; i < ns; i++) {
            int is_kept = 0;
            for (int k = 0; k < nk; k++)
                if (kept[k] == snap[i]) { is_kept = 1; break; }
            if (!is_kept && nm < RB_MAX_HAND) to_move[nm++] = snap[i];
        }
        rb_shuffle(to_move, nm);
        for (int i = 0; i < nm; i++)
            if (Ps->deck.n < RB_MAX_ZONE)
                Ps->deck.cards[Ps->deck.n++] = to_move[i];
        /* Snapshot opponent and prompt */
        int opp = actor ^ 1;
        RbPlayer *Po = &g->p[opp];
        int ns2 = 0;
        for (int i = 0; i < Po->hand.n && ns2 < RB_MAX_HAND; i++)
            g->keep_shuffle_under_snapshot[1][ns2++] = Po->hand.cards[i];
        g->keep_shuffle_under_snapshot_n[1] = ns2;
        int pick2 = count < Po->hand.n ? count : Po->hand.n;
        rb_emit_choice(g, opp, RB_CHOICE_SELECT_CARD, "hand", NULL,
                       pick2 > 0 ? pick2 : 1, 1, "keep_shuffle_under");
    rb_queue_pause_for_choice(g, &g->queue.pending);
        g->queue.resume_mode = RB_RESUME_KEEP_SHUFFLE;
        /* NOT `g->queue.resume_eff = e`. `e` is the node inside the ability
           tree this prompt was raised from, and for a trigger-driven activation
           that tree is decoded onto the STACK of the trigger handler and is dead
           by the time the prompt is answered (measured: RESUME_CAPTURE printed
           eff=0x7ffff9d20, and choice.c:5393 then dereferenced it). The keep-N
           count is the only thing phases 1/2 read off the node, and the
           GameState already has a home for it. */
        g->keep_shuffle_under_count = count;
        g->queue.resume_actor = actor;
        g->queue.resume_host = g->queue.resume_host >= 0 ? g->queue.resume_host : actor;
        g->keep_shuffle_under_phase = 2;
        g->n_selected_cards = 0;
        return;
    }
    /* phase == 2: opponent's selection resolved */
    {
        /* `actor` IS the opponent here: phase 1 raised the prompt with
           rb_emit_choice(g, opp, ...) and pause_for_choice publishes that seat
           as g->queue.actor, so the mode-5 answer arrives with actor == the
           seat phase 1 called `opp`. The old `actor ^ 1` therefore moved
           non-kept cards out of the ACTIVATOR's hand (and pushed them under
           the ACTIVATOR's deck) -- measured J1: P2 kept all 4 and drew 3
           (7 vs 6) while P1 lost a card that was never selected. */
        int opp = actor;
        RbPlayer *Po = &g->p[opp];
        int *snap = g->keep_shuffle_under_snapshot[1];
        int ns = g->keep_shuffle_under_snapshot_n[1];
        int kept[RB_MAX_HAND];
        int nk = 0;
        for (int i = 0; i < g->n_selected_cards && nk < RB_MAX_HAND; i++)
            kept[nk++] = g->selected_cards[i];
        for (int i = 0; i < ns; i++) {
            int is_kept = 0;
            for (int k = 0; k < nk; k++)
                if (kept[k] == snap[i]) { is_kept = 1; break; }
            if (!is_kept) {
                for (int p = 0; p < Po->hand.n; p++)
                    if (Po->hand.cards[p] == snap[i]) {
                        for (int q = p; q < Po->hand.n - 1; q++)
                            Po->hand.cards[q] = Po->hand.cards[q + 1];
                        Po->hand.n--;
                        break;
                    }
            }
        }
        int16_t to_move[RB_MAX_HAND];
        int nm = 0;
        for (int i = 0; i < ns; i++) {
            int is_kept = 0;
            for (int k = 0; k < nk; k++)
                if (kept[k] == snap[i]) { is_kept = 1; break; }
            if (!is_kept && nm < RB_MAX_HAND) to_move[nm++] = snap[i];
        }
        rb_shuffle(to_move, nm);
        for (int i = 0; i < nm; i++)
            if (Po->deck.n < RB_MAX_ZONE)
                Po->deck.cards[Po->deck.n++] = to_move[i];
    }
    /* select_card.rs:415-443 -- the sequential's second action is "draw 3 for
       both"; the pending queue may be corrupted (observed [select, draw]), so
       Rust draws directly here and clears the pending draw to avoid a double
       draw. The C only reset the phase, so the draw half was lost (J). */
    for (int d = 0; d < 3; d++) rb_draw(g, 0);
    for (int d = 0; d < 3; d++) rb_draw(g, 1);
    rb_queue_take_pending_actions(g);
    g->keep_shuffle_under_phase = 0;
    g->keep_shuffle_under_count = 0;
    g->keep_shuffle_under_snapshot_n[0] = 0;
    g->keep_shuffle_under_snapshot_n[1] = 0;
    g->keep_shuffle_under_selected_n = 0;
    g->n_selected_cards = 0;
}

/* ── execute_draw_until_count (mirrors draw.rs::execute_draw_until_count) ────
   Rust (engine/src/ability/effects/draw.rs:602-626):
     let target_count: u8 = effect.target_count_any().unwrap_or(0) as u8;
     let target       = effect.target_name();                  // "self" default
     let destination  = effect.destination...unwrap_or(Zone::Hand);
     let player       = gs.resolve_target_player_mut(target);
     let current      = match Zone::from_str(destination) { Some(Hand) => hand.len(), _ => return };
     let to_draw      = (target_count as usize).saturating_sub(current);
     self.execute_draw(gs, &AbilityEffect::default(), to_draw as u8, target,
                       Zone::Deck.to_str(), destination, None, false, 1, None);
   Notes:
     * the source is hard-coded to Deck (not effect.source) and no card filter /
       distinct / any_number is used, because the synthesized effect is default;
     * execute_draw ends with step_state.last_draw_count = final_count, i.e. the
       REQUESTED count, not the number of cards the deck could actually supply;
     * the destination gate is on the destination zone, so a non-Hand destination
       makes the whole effect a no-op.
   Rule 5.6: each card of the top-up is an ordinary draw (5.6.1, card by card),
   so the refresh rule 10.2 applies mid-top-up exactly as in any other draw. */

/* target_count lives on the effect filter in Rust (`effect.target_count_any()`).
   The C bytecode decoder stores unmodelled filter scalars in typed RbEffectExtras, so
   "target_count" is read from there; the decode was verified to carry it
   (RB_DUMP_ABILITY=1 on PL!N-PR-028-PR prints `extra[0]=target_count -> 5`).
   Fallback to `count` is kept for hand-built effects and stays exact for the
   card DB: every draw_until_count effect in cards/abilities.json (lines
   2791-2795 and 10523-10528) carries count == target_count. */
static int draw_until_target_count(const AbilityEffect *e) {
    const char *tc = rb_effect_extra(e, "target_count");
    if (tc) return atoi(tc);
    return e->count > 0 ? e->count : 0;  /* decoder-gap fallback, see above */
}

void rb_effect_draw_until_count(GameState *g, int actor, AbilityEffect *e) {
    if (!g || !e) return;
    /* gates.rs:206-222 incomplete_placement_gate (Q118) also covers
       DrawUntilCount -- reached directly from executor.c:318. */
    if (draw_blocked_by_incomplete_placement(g)) return;
    (void)actor;  /* Rust resolves the target through the ability master, not the caller */

    int target_count = draw_until_target_count(e);
    const char *target = (e->target && *e->target) ? e->target : "self";
    const char *dst = (rb_effect_dest_str(e) && *rb_effect_dest_str(e)) ? rb_effect_dest_str(e) : "hand";

    if (rb_ability_debug_enabled())
        fprintf(stderr, "[DRAW_UNTIL_COUNT] target=%s target_count=%d destination=%s "
                        "effect_count=%d source=%s\n",
                target, target_count, dst, e->count, rb_effect_source_str(e) ? rb_effect_source_str(e) : "-");

    /* draw.rs:609-613 — the current size is read from the RESOLVED target's
       hand, and any destination other than Hand makes the effect a no-op. */
    RbZone z;
    if (rb_zone_of_str(dst, &z) == 0 || z != RB_ZONE_HAND) {
        if (rb_ability_debug_enabled())
            fprintf(stderr, "[DRAW_UNTIL_COUNT] no-op: destination '%s' is not a hand\n", dst);
        return;
    }
    RbPlayer *P = rb_resolve_target_player_mut(g, target);
    if (!P) return;
    int who = (int)(P - g->p);
    int current = P->hand.n;
    /* saturating_sub */
    int to_draw = target_count > current ? target_count - current : 0;

    /* draw.rs:616-627 delegates to execute_draw with a DEFAULT effect, so the
       source is hard-wired to Deck (not effect.source) and there is no card
       filter / distinct / any_number / self_target / per_unit. */
    if (!strcmp(target, "both")) {
        /* draw.rs:370-386 — the same count is drawn for EACH player, and
           last_draw_count is set to the count ONCE (not summed). The deficit
           itself was measured on resolve_target_player_mut("both"), which Rust
           documents as falling back to player1. */
        rb_draw_cards_for_player(g, &g->p[0], 0, (uint8_t)to_draw, "deck", dst, NULL, 0, NULL, NULL, -1);
        rb_draw_cards_for_player(g, &g->p[1], 1, (uint8_t)to_draw, "deck", dst, NULL, 0, NULL, NULL, -1);
    } else {
        rb_draw_cards_for_player(g, P, who, (uint8_t)to_draw, "deck", dst, NULL, 0, NULL, NULL, -1);
    }
    /* execute_draw ends with step_state.last_draw_count = final_count, i.e. the
       REQUESTED deficit, not the number of cards the deck could supply. */
    g->last_draw_count = to_draw;

    if (rb_ability_debug_enabled())
        fprintf(stderr, "[DRAW_UNTIL_COUNT] who=%d current=%d to_draw=%d -> hand=%d "
                        "deck=%d waitroom=%d last_draw_count=%d\n",
                who, current, to_draw, P->hand.n, P->deck.n, P->discard.n,
                g->last_draw_count);
}

/* ── execute_select_heart_color (mirrors draw.rs::execute_select_heart_color) ──
   Dedupes heart_colors; if exactly one remains (and not heart_selection), fixes
   it directly into queue.selected_heart_color; otherwise emits a
   RB_CHOICE_SELECT_HEART_COLOR choice.

   Rule 2.1.1.4: when a player chooses a heart colour, the choosable set is
   pink, red, yellow, green, blue and purple -- orange cannot be chosen.
   Q286: neither orange nor the wildcard `all` icon is choosable -- `all` is
   converted by Rule 8.3.16.1.1 rather than chosen. */

void rb_effect_select_heart_color(GameState *g, int actor, int count,
                                  const char **heart_colors, int n_colors,
                                  const char *target) {
    (void)target;
    if (!g) return;
    const char *unique[8];
    int nu = 0;
    for (int i = 0; i < n_colors; i++) {
        int found = 0;
        for (int j = 0; j < nu; j++)
            if (!strcmp(unique[j], heart_colors[i])) { found = 1; break; }
        if (!found && nu < 8) unique[nu++] = heart_colors[i];
    }
    if (nu == 1) {
        g->queue.selected_heart_color = (int)rb_parse_heart_color(unique[0]);
        return;
    }
    rb_emit_choice(g, actor, RB_CHOICE_SELECT_HEART_COLOR, NULL, NULL,
                   count > 0 ? count : 1, 0, "select_heart_color");
    rb_queue_pause_for_choice(g, &g->queue.pending);
    g->queue.pending.n_heart_options = 0;
    for (int i = 0; i < nu && i < 8; i++) {
        strncpy(g->queue.pending.heart_options[i], unique[i],
                sizeof(g->queue.pending.heart_options[i]) - 1);
        g->queue.pending.heart_options[i][sizeof(g->queue.pending.heart_options[i]) - 1] = '\0';
        g->queue.pending.n_heart_options++;
    }
    if (getenv("RB_MOVE_DEBUG")) {
        fprintf(stderr, "[HEART_OPTS] n=%d:", g->queue.pending.n_heart_options);
        for (int i = 0; i < g->queue.pending.n_heart_options; i++)
            fprintf(stderr, " %s", g->queue.pending.heart_options[i]);
        fprintf(stderr, "\n");
    }
    g->queue.resume_mode = RB_RESUME_DIRECT;
    g->queue.resume_eff = NULL;
}

/* ── execute_select_number (mirrors draw.rs::execute_select_number) ──────────
   Scan all cards to find max_cost, build options 1..max_cost + "67",
   emit the Rust shape Choice::SelectTarget { target: "choice_string" }. */

void rb_effect_select_number(GameState *g, int actor, AbilityEffect *e) {
    if (!g || !e) return;
    int max_cost = 10;
    uint32_t n = rb_num_cards();
    for (uint32_t i = 0; i < n; i++) {
        Card c;
        if (rb_decode_card_by_index(i, &c)) {
            if (c.cost > max_cost) max_cost = c.cost;
            rb_free_card(&c);
        }
    }
    int allow = e->is_optional ? 1 : 0;
    rb_emit_choice(g, actor, RB_CHOICE_SELECT_TARGET, NULL, NULL,
                   max_cost, allow, "choice_string");
    rb_queue_pause_for_choice(g, &g->queue.pending);
    g->queue.resume_mode = RB_RESUME_DIRECT;
    g->queue.resume_eff = e;
    g->queue.resume_actor = actor;
    g->queue.resume_host = g->activating_card >= 0 ? g->activating_card : g->queue.resume_host;
    const char *hc = rb_effect_extra(e, "heart_color");
    if (!hc) hc = rb_effect_extra(e, "heart_colors");
    g->queue.selected_heart_color = (int)rb_parse_heart_color(hc ? hc : "pink");
    char desc[160];
    snprintf(desc, sizeof(desc), "Choose a number: 1..%d, 67", max_cost);
    strncpy(g->queue.pending.description, desc, sizeof(g->queue.pending.description) - 1);
    g->queue.pending.description[sizeof(g->queue.pending.description) - 1] = '\0';
}

/* ── execute_area_select (mirrors draw.rs::execute_area_select) ──────────────
   Offer left/center/right, excluding the activating card's current stage position.

   Rule 4.5.2.1: the three member areas are the left side area, the center area
   and the right side area -- the left/center/right options below. */

void rb_effect_area_select(GameState *g, int actor, AbilityEffect *e, int host_cid) {
    if (!g || !e) return;
    const char *pos_names[3] = { "left", "center", "right" };
    char valid[3][8];
    int nv = 0;
    for (int i = 0; i < 3; i++) {
        if (host_cid >= 0 && g->p[actor].stage[i] == host_cid) continue;
        strncpy(valid[nv], pos_names[i], sizeof(valid[nv]) - 1);
        valid[nv][sizeof(valid[nv]) - 1] = '\0';
        nv++;
    }
    if (nv == 0) return;
    char opts[64];
    opts[0] = '\0';
    for (int i = 0; i < nv; i++) {
        if (i) strncat(opts, ",", sizeof(opts) - strlen(opts) - 1);
        strncat(opts, valid[i], sizeof(opts) - strlen(opts) - 1);
    }
    int allow = e->is_optional ? 1 : 0;
    rb_emit_choice(g, actor, RB_CHOICE_SELECT_TARGET, NULL, NULL, nv, allow, "area_select");
    rb_queue_pause_for_choice(g, &g->queue.pending);
    snprintf(g->queue.pending.description, sizeof(g->queue.pending.description),
             "Choose an area: %s", opts);
    /* The offered list, in the SAME order choice_store_area_select resolves the
       answer against (choice.c:946-963 / selection.rs:182-193). Without it the
       answer is a bare index and a harness can only guess which area it names. */
    g->queue.pending.n_filtered_indices = 0;
    for (int i = 0; i < 3 && g->queue.pending.n_filtered_indices < RB_MAX_ZONE; i++) {
        if (host_cid >= 0 && g->p[actor].stage[i] == host_cid) continue;
        g->queue.pending.filtered_indices[g->queue.pending.n_filtered_indices++] = i;
    }
}

/* ── resolve_gain_heart_color (mirrors draw.rs::resolve_gain_heart_color) ────
   Returns a fixed heart color index, or -1 if a choice was emitted / not a
   heart resource / caller should distribute.

   Rule 2.1.1.4: a heart-colour choice may only offer pink, red, yellow, green,
   blue or purple; orange is never choosable. */

int rb_resolve_gain_heart_color(GameState *g, int actor, AbilityEffect *e,
                                const char *resource, int count,
                                const char **heart_colors, int n_colors,
                                int heart_selection) {
    if (strcmp(resource, "heart") != 0 && strcmp(resource, "ハート") != 0) return -1;
    if (n_colors == 0 && !heart_selection && rb_effect_extra(e, "heart_type") == NULL) return -1;
    const char *colors[8];
    int nc = 0;
    const char *ht = rb_effect_extra(e, "heart_type");
    if (ht) colors[nc++] = ht;
    else for (int i = 0; i < n_colors && nc < 8; i++) colors[nc++] = heart_colors[i];
    if (nc == 0) {
        static const char *def[6] = { "heart01","heart02","heart03","heart04","heart05","heart06" };
        for (int i = 0; i < 6; i++) colors[nc++] = def[i];
    }
    const char *unique[8];
    int nu = 0;
    for (int i = 0; i < nc; i++) {
        int f = 0;
        for (int j = 0; j < nu; j++)
            if (!strcmp(unique[j], colors[i])) { f = 1; break; }
        if (!f && nu < 8) unique[nu++] = colors[i];
    }
    if (nu == 1 && !heart_selection) return (int)rb_parse_heart_color(unique[0]);
    if (!heart_selection && nu > 1 && count >= nu) return -1; /* caller distributes */
    rb_emit_choice(g, actor, RB_CHOICE_SELECT_HEART_COLOR, NULL, NULL,
                   count > 0 ? count : 1, 0, "select_heart_color");
    rb_queue_pause_for_choice(g, &g->queue.pending);
    g->queue.pending.n_heart_options = 0;
    for (int i = 0; i < nu && i < 8; i++) {
        strncpy(g->queue.pending.heart_options[i], unique[i],
                sizeof(g->queue.pending.heart_options[i]) - 1);
        g->queue.pending.heart_options[i][sizeof(g->queue.pending.heart_options[i]) - 1] = '\0';
        g->queue.pending.n_heart_options++;
    }
    if (getenv("RB_MOVE_DEBUG")) {
        fprintf(stderr, "[HEART_OPTS] n=%d:", g->queue.pending.n_heart_options);
        for (int i = 0; i < g->queue.pending.n_heart_options; i++)
            fprintf(stderr, " %s", g->queue.pending.heart_options[i]);
        fprintf(stderr, "\n");
    }
    g->queue.resume_mode = RB_RESUME_DIRECT;
    g->queue.resume_eff = NULL;
    return -1;
}

/* ── make_card_effect_data (mirrors draw.rs::make_card_effect_data) ────────── */

RbEffectDataSingleCard rb_make_card_effect_data(int card_id, int amount, const char *color) {
    RbEffectDataSingleCard d;
    d.card_id = card_id;
    d.amount = amount;
    if (color) {
        strncpy(d.color, color, sizeof(d.color) - 1);
        d.color[sizeof(d.color) - 1] = '\0';
    } else {
        d.color[0] = '\0';
    }
    return d;
}
