#include "rabuka.h"
#include <string.h>
#include <stdio.h>
#include <stdint.h>

/* Helpers ported from modifiers.rs / abilities.rs — minimal stubs that mirror
   the Rust clear/reset helpers so tracking.rs can call them. */

/* Rules 9.7.2-9.7.2.1: every satisfied auto-ability trigger puts the ability
   in standby once per occurrence; this drops those counts. */
static void rb_clear_auto_ability_trigger_tracking(GameState *g){
    g->n_auto_ability_trigger_counts = 0;
}



void rb_reset_loop_detection(GameState *g){
    g->n_game_state_history = 0;
    g->loop_detected = 0;
}

static void rb_clear_area_placement_tracking(GameState *g){
    g->n_areas_placed_this_turn = 0;
}

/* Mirror GameState::reset_keyword_tracking —
   engine/src/core/game_state/tracking.rs:6-36.

   Call site in Rust: engine/src/turn/phases.rs:98, the `Phase::Active` arm of
   advance_phase, i.e. on entry to EACH player's Active phase (twice per round).
   The C turn rollover in src/turn/phase.c has no equivalent call; see the
   report for the exact insertion point.

   NOT cleared here, deliberately (Rust tracking.rs:9-17): debut counts and the
   card-appearance / movement trackers. This method runs twice per round while
   「このターン」 spans the whole round, so clearing them here truncated
   first-attacker-window facts before live-start / live-success conditions could
   read them (PL!N-pb1-037-L Q203, PL!N-bp3-005-R＋, PL!HS-bp2-021-L). They are
   cleared together at the turn rollover (phases.rs:310 → rb_clear_card_movement_tracking).

   Rules 7.1.1-7.1.2: a turn is the unit the game repeats; it contains both
   players' normal phases (7.3) and the live phase (7.8), which is why
   「このターン」 trackers must survive the mid-round Active-phase reset. */
void rb_reset_keyword_tracking(GameState *g){
    if(!g) return;
    g->n_turn1_abilities_played = 0;
    g->n_turn2_abilities_played = 0;
    g->player1_cheer_blade_heart_count = 0;
    g->player2_cheer_blade_heart_count = 0;
    g->p[0].deck_refreshed_this_turn = 0;
    g->p[1].deck_refreshed_this_turn = 0;
    g->last_resolution_cards_p1.n = 0;
    g->last_resolution_cards_p2.n = 0;
    rb_clear_auto_ability_trigger_tracking(g);
    /* reset_change_flags (abilities.rs:3152-3173) owns the live-success /
       change-of-state "this turn" flags. C keeps a two-slot mirror in
       g->live_success[]; clearing it here matches Rust semantics (Rust clears
       p1/p2_live_success_this_turn inside reset_change_flags). C does NOT
       track turn_state_changes (Rust abilities.rs:3168-3171 explicitly does not
       clear it here either) or recently_state_changed. */
    rb_reset_change_flags(g);
    g->live_success[0] = 0;
    g->live_success[1] = 0;
    g->cheer_check_completed = 0;
    rb_reset_loop_detection(g);
    /* Baton-touch tracking (tracking.rs:28-34). Rust clears the same seven
       fields in clear_baton_touch_tracking; delegate so the two entry points
       can never drift. */
    rb_clear_baton_touch_tracking(g);
    rb_clear_area_placement_tracking(g);
}

/* Mirror GameState::clear_play_scoped_baton_touch —
   engine/src/core/game_state/modifiers.rs:1442-1447.
   Call site in Rust: engine/src/turn/phases.rs:1154, the first statement of
   handle_play_member_to_stage (i.e. at the head of every member play).

   Only the PLAY-scoped half of the baton state is reset: the replaced-member
   identity/cost, the zero-cost flag and the last arriving id. The TURN-scoped
   history — per-player counts and the arriving-id list — intentionally
   SURVIVES across plays within a turn, because
   「このターン中にバトンタッチして登場したメンバーが2人以上」
   (PL!HS-bp2-023-L / PL!HS-bp2-025-L) requires two separate baton plays to
   ACCUMULATE. Only the full rb_clear_baton_touch_tracking (via
   rb_reset_keyword_tracking at the Active-phase boundary) drops those.

   Rules 9.6.2.3.3-9.6.2.3.3.1: paying a member's cost by putting one of your
   members in the designated area into the waitroom is called 'バトンタッチ'
   and raises that event; 9.6.2.4.1 then puts the played member in the area. */
void rb_clear_play_scoped_baton_touch(GameState *g){
    if(!g) return;
    g->baton_touch_zero_cost = 0;
    g->baton_touch_replaced_member_cost = -1;
    g->baton_touch_replaced_member_id = -1;
    g->baton_touch_arriving_card_id = -1;
}

/* Rules 8.3.11-8.3.12: the yell count is the sum of the active members'
   blades; these modifiers adjust it on read rather than mutating the base. */
void rb_add_yell_count_modifier(GameState *g, uint8_t player_slot, int32_t delta){
    if(g->n_yell_count_modifiers >= (int)(sizeof(g->yell_count_modifiers) / sizeof(g->yell_count_modifiers[0]))) return;
    g->yell_count_modifiers[g->n_yell_count_modifiers].slot = player_slot;
    g->yell_count_modifiers[g->n_yell_count_modifiers].delta = delta;
    g->n_yell_count_modifiers++;
}

/* Rules 8.3.12: the number of cards the yell reveals; the per-seat
   modify_yell_count deltas registered above are summed here on read. */
uint8_t rb_effective_cheer_checks_required(const GameState *g, const char *player_id, uint8_t base){
    uint8_t slot = 2;
    if(player_id && !strcmp(player_id, "p1")) slot = 1;
    int eff_base = (g->cheer_check_base >= 0) ? g->cheer_check_base : (int)base;
    int64_t sum = 0;
    for(int i=0;i<g->n_yell_count_modifiers;i++){
        if(g->yell_count_modifiers[i].slot == slot) sum += g->yell_count_modifiers[i].delta;
    }
    int64_t total = eff_base + sum;
    if(total < 0) total = 0;
    if(total > 255) total = 255;
    return (uint8_t)total;
}

/* Rules 8.3.11-8.3.14: sum the active members' blades, move that many cards
   from the main deck to the resolution zone (the yell), handle their blade
   hearts, then the check timing. 4.14: the resolution zone is a public,
   order-managed zone. */
int rb_perform_cheer_check(GameState *g, const char *player_id, uint8_t blade_count){
    if(g->cheer_check_base < 0){
        g->cheer_check_base = blade_count;
    }
    g->cheer_checks_required = rb_effective_cheer_checks_required(g, player_id, blade_count);

    int pl = (player_id && !strcmp(player_id, "p1")) ? 0 : 1;
    RbPlayer *player = &g->p[pl];
    int from_bottom = player->yell_from_bottom;

    for(int i=0;i<blade_count;i++){
        if(player->deck.n==0 && player->discard.n==0) break;
        /* Rule 10.2.2.1 (deck empty, waitroom non-empty) + QA Q339: refresh.
           Q104: running out mid-draw refreshes from the waitroom and the
           draw continues (tracking.rs:118).
           Rule 10.2.1: a refresh interrupts the ongoing process and resumes
           it afterwards; 10.2.3: shuffle the waitroom and move it to the deck. */
        if(player->deck.n==0 && player->discard.n>0){
            rb_shuffle(player->discard.cards, player->discard.n);
            memcpy(player->deck.cards, player->discard.cards,
                   (size_t)player->discard.n * sizeof(player->deck.cards[0]));
            player->deck.n = player->discard.n;
            player->discard.n = 0;
            player->deck_refreshed_this_turn = 1;
            rb_deck_refresh_mark_pending(pl);
        }
        int card_id;
        if(from_bottom){
            card_id = player->deck.cards[--player->deck.n];
        } else {
            card_id = player->deck.cards[0];
            player->deck.n--;
            memmove(player->deck.cards, player->deck.cards + 1,
                    (size_t)player->deck.n * sizeof(player->deck.cards[0]));
        }
        /* Rust's resolution_zone is an unbounded Vec (mod.rs:
           `pub resolution_zone: ResolutionZone`), pushed unconditionally at
           tracking.rs:93 `add_card_for_owner(card_id, owner)`, and
           perform_cheer_check returns Ok(()) unconditionally. RB_MAX_ZONE (512)
           is the only bound an RbBag can express, so saturate here exactly as
           every other RbBag write in the tree does (zones.c rb_resolution_add,
           rb_waitroom_add, rb_success_add; util.c / cost.c / engine.c follow
           the same `if(n < RB_MAX_ZONE) cards[n++] = ...` shape).

           The previous body instead did `if(g->resolution.n >= RB_MAX_ZONE)
           return -1;` at the TOP of the loop, which both (a) diverges from
           Rust — an error return Rust can never produce, so a caller reading
           the result sees a failed yell — and (b) abandoned the remaining
           blades, skipping their draws, their cheer_checks_done increments and
           the trailing cheer_check_completed update. Saturating keeps every
           card accounted for and can never walk off the array. */
        /* OWNER STAMP. tracking.rs:92-93 is
              self.resolution_zone.add_card_for_owner(card_id, owner);
           where `owner` is the seat that YELLED — the same `pl` this loop's
           yell_from_bottom / deck draw above already resolved at :115, and
           Rust's own tracking.rs hands the caller's seat in rather than
           reading game_state.active_player. The C called the 2-argument
           rb_resolution_add, which stamps RB_RESOLUTION_OWNER_UNKNOWN (0xFF)
           (zones.c:752-753), so the owner was NEVER recorded and
           rb_check_invalid_resolution_zone (turn/phase.c, the drain named at
           its :777) fell back to g->active for every card — the wrong waitroom
           for whichever seat was not attacking.

           Measured: rb_resolution_add's ONLY production caller is this line
           (the other 8 hits are tests/test_parity_rules*.c and
           test_live_card_zone_movement.c calling it directly), so this was
           every owner the drain ever saw in a played game.

           Two tests were affected and are now honest rather than coincidental:
             * d2_invalid_resolution_card_returns_to_its_owner calls the plain
               2-argument form, so it still exercises the UNKNOWN -> g->active
               fallback (Rust's twin adds for owner 1 explicitly:
               live_card_zone_movement_test.rs:93), and
             * D4 was passing only because it sets g->active = 1, which makes
               both routings coincide. It is still correct after this change;
               it is just no longer passing by coincidence.

           Rules 8.3.12-8.3.13: the yell and the resolution-zone reads are
           performed by the 手番プレイヤー, so the cards must be attributed to
           that seat (4.14: the resolution zone is public and order-managed). */
        rb_resolution_add_for_owner(g, card_id, pl);
        g->cheer_checks_done++;
    }
    /* Rules 8.3.13-8.3.14: after the blade hearts are processed, the check
       timing runs; this flag records that the required checks were done. */
    if(g->cheer_checks_done >= g->cheer_checks_required){
        g->cheer_check_completed = 1;
    }
    return 0;
}

/* Rules 8.3.15-8.3.16.1 + 2.11: the live succeeds only when the ライブ所有ハート
   satisfy each live card's 必要ハート; -1 means "not satisfied yet". */
int rb_check_required_hearts(const GameState *g){
    if(g->cheer_checks_done < g->cheer_checks_required){
        return -1;
    }
    return 0;
}

/* Rules 1.3.3: when an effect prohibits an action at the same time another
   effect instructs it, the prohibition always wins. */
int rb_is_action_prohibited(const GameState *g, const char *action){
    if(!action) return 0;
    for(int i=0;i<g->n_prohibition_effects;i++){
        if(strstr(g->prohibition_effects[i], action)) return 1;
    }
    for(int i=0;i<g->n_prohibition;i++){
        if(strstr(g->prohibition[i], action)) return 1;
    }
    return 0;
}

/* Mirror modifiers.rs::refresh_yell_sources — recompute each player's
    yell_from_bottom flag from the constant (常時) ModifyYellSource("deck_bottom")
    abilities on their live-card and success-live-card zones.

   Rules 8.3.12: the yell normally reveals from the top of the main deck; a
   constant ability (9.1.1.3) can change the source to the bottom. */
void rb_refresh_yell_sources(GameState *g){
    for (int pl = 0; pl < 2; pl++) {
        g->p[pl].yell_from_bottom = 0;
        const RbBag *live = &g->p[pl].live;
        const RbBag *success = &g->p[pl].success;
        for (int k = 0; k < live->n + success->n; k++) {
            int cid = k < live->n ? live->cards[k] : success->cards[k - live->n];
            if (cid < 0) continue;
            int n = rb_card_num_abilities((uint32_t)cid);
            int found = 0;
            for (int ai = 0; ai < n && !found; ai++) {
                Ability ab; if (!rb_decode_card_ability((uint32_t)cid, ai, &ab)) continue;
                if (ab.triggers && strstr(ab.triggers, RB_TSTR_CONSTANT) && ab.effect) {
                    AbilityEffect *e = ab.effect;
                    if (e->action && rb_effect_action_type(e) == RB_ACTION_MODIFY_YELL_SOURCE) {
                        const char *src = NULL;
                        for (int i = 0; i < e->n_extra; i++) {
                            if (e->extra_k[i] && !strcmp(e->extra_k[i], "yell_source")) {
                                src = e->extra_v[i];
                                break;
                            }
                        }
                        if (src && !strcmp(src, "deck_bottom")) found = 1;
                    }
                }
                rb_free_ability(&ab);
            }
            if (found) { g->p[pl].yell_from_bottom = 1; break; }
        }
    }
}
