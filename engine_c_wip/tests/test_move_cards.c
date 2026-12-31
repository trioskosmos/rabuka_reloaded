#include "rabuka_internal.h"
#include "test_game.h"
#include <stdio.h>
#include <string.h>

static int failures;

#define CHECK(condition, message) do { \
    if (!(condition)) { fprintf(stderr, "FAIL: %s\n", message); failures++;FLAT_VERDICT();  } \
    else printf("ok: %s\n", message); \
} while (0)
#define CHECK_EQ(actual, expected, message) do { \
    int actual_value = (actual); int expected_value = (expected); \
    if (actual_value != expected_value) { \
        fprintf(stderr, "FAIL: %s (got %d expected %d)\n", message, actual_value, expected_value); \
        failures++; \
        FLAT_VERDICT(); \
    } else printf("ok: %s\n", message); \
} while (0)

static void test_mandatory_selection_takes_count(void) {
static    TestGame game;
    test_game_new(&game);
    int member = test_new_id(&game, "PL!-sd1-010-SD");
    int other = test_new_id(&game, "PL!-sd1-002-SD");
    test_add_to_hand(&game, member);
    test_add_to_hand(&game, other);
    AbilityEffect effect = {0};
    rb_effect_set_action_str(&effect, "move_cards");
    rb_effect_set_source_str(&effect, "hand");
    rb_effect_set_dest_str(&effect, "discard");
    effect.count = 1;
    rb_execute_effect_ex(&game.state, 0, &effect, -1);
    /* Rust resolves 2 candidates for count 1 as SelectionOutcome::Prompt and
       raises the card selection (selection.rs:196-208), so the prompt IS the
       faithful behaviour -- the old "does not prompt" expectation was
       C-authored. Answer it with one card. */
    CHECK(test_has_pending_choice(&game),
          "mandatory move with more candidates than count prompts");
    int one[1] = { 0 };
    test_select_indices(&game, one, 1);
    CHECK_EQ(game.state.p[0].discard.n, 1, "mandatory move takes exactly one hand card");
    CHECK_EQ(game.state.p[0].hand.n, 1, "mandatory move leaves the remainder in hand");
}

static void test_deck_bottom_and_top_placement(void) {
static    TestGame game;
    test_game_new(&game);
    int member = test_new_id(&game, "PL!-sd1-010-SD");
    int second = test_new_id(&game, "PL!-sd1-002-SD");
    test_add_to_hand(&game, member);
    AbilityEffect effect = {0};
    rb_effect_set_action_str(&effect, "move_cards");
    rb_effect_set_source_str(&effect, "hand");
    rb_effect_set_dest_str(&effect, "deck_bottom");
    effect.count = 1;
    rb_execute_effect_ex(&game.state, 0, &effect, -1);
    CHECK(test_zone_has_id(&game, 0, "deck", member), "deck bottom receives the moved card");
    CHECK_EQ(game.state.p[0].deck.n, 1, "deck bottom placement conserves card count");
    test_add_to_hand(&game, second);
    rb_effect_set_dest_str(&effect, "deck_top");
    rb_execute_effect_ex(&game.state, 0, &effect, -1);
    CHECK(game.state.p[0].deck.n == 2 && game.state.p[0].deck.cards[0] == second,
          "deck top placement inserts at index zero");
}

static void test_under_member_single_host(void) {
static    TestGame game;
    test_game_new(&game);
    int host = test_new_id(&game, "PL!-sd1-010-SD");
    int energy = test_new_id(&game, "LL-E-001-SD");
    test_add_to_stage(&game, 0, host);
    test_add_to_hand(&game, energy);
    AbilityEffect effect = {0};
    rb_effect_set_action_str(&effect, "move_cards");
    rb_effect_set_source_str(&effect, "hand");
    rb_effect_set_dest_str(&effect, "under_member");
    effect.count = 1;
    rb_execute_effect_ex(&game.state, 0, &effect, -1);
    CHECK(!test_has_pending_choice(&game), "single host under-member placement is automatic");
    CHECK(game.state.p[0].under_cards[0].n == 1 &&
              game.state.p[0].under_cards[0].cards[0] == energy,
          "card is placed under the member");
}

static void test_success_replacement_move(void) {
static    TestGame game;
    test_game_new(&game);
    int original = test_new_id(&game, "PL!-bp6-024-L");
    /* Rust fixture: engine/tests/test_modules/effects/conditional/zone_source/
       live_phase_success_zone_replacement_q256_test.rs:19 — the substitute is
       「僕らのLIVE 君とのLIFE」, the μ's live. PL!HS-bp1-019-L is 蓮ノ空
       (Dream Believers) and must NOT satisfy a 「『μ's』の…」 group filter
       (engine/src/ability/util.rs:602-637), so it is not a legal replacement. */
    int replacement = test_new_id(&game, "PL!-bp3-019-L");
    test_add_to_hand(&game, original);
    test_add_to_discard(&game, replacement);
    AbilityEffect effect = {0};
    rb_effect_set_action_str(&effect, "move_cards");
    rb_effect_set_source_str(&effect, "hand");
    rb_effect_set_dest_str(&effect, "success_live_zone");
    effect.count = 1;
    rb_execute_effect_ex(&game.state, 0, &effect, -1);
    CHECK(test_has_pending_choice(&game), "success-zone move prompts for replacement");
    CHECK(rb_get_pending_choice(&game.state) &&
              rb_get_pending_choice(&game.state)->filtered_indices.n == 1,
          "success replacement filters legal waitroom lives");
    test_resume_choice(&game, 0);
    CHECK(test_zone_has_id(&game, 0, "success", replacement),
          "selected replacement reaches success zone");
    CHECK(test_zone_has_id(&game, 0, "hand", original),
          "Q301: original moved from hand returns concealed to hand");
}

static void test_looked_at_remainder(void) {
static    TestGame game;
    test_game_new(&game);
    int member = test_new_id(&game, "PL!-sd1-010-SD");
    int live = test_new_id(&game, "PL!N-bp1-027-L");
    rb_look_add(&game.state, 0, member);
    rb_look_add(&game.state, 0, live);
    AbilityEffect effect = {0};
    rb_effect_set_action_str(&effect, "move_cards");
    rb_effect_set_source_str(&effect, "looked_at");
    rb_effect_set_dest_str(&effect, "hand");
    effect.count = 1;
    strcpy(effect.card_type_field, "member_card");
    rb_execute_effect_ex(&game.state, 0, &effect, -1);
    CHECK(test_zone_has_id(&game, 0, "hand", member), "looked-at selection moves the matching card");
    int pool[8];
    CHECK_EQ(rb_looked_at_pool(&game.state, 0, pool, 8), 1, "unselected looked-at card remains in the pool");
    rb_effect_set_source_str(&effect, "looked_at_remaining");
    rb_effect_set_dest_str(&effect, "discard");
    effect.count = -1;
    effect.card_type_field[0] = '\0';
    rb_execute_effect_ex(&game.state, 0, &effect, -1);
    CHECK(test_zone_has_id(&game, 0, "discard", live), "looked-at remainder uses requested destination");
    CHECK_EQ(rb_looked_at_pool(&game.state, 0, pool, 8), 0, "looked-at remainder is consumed exactly once");
}

static void test_generic_move_preserves_reveal_snapshot(void) {
    static TestGame game;
    test_game_new(&game);
    int member = test_new_id(&game, "PL!-sd1-010-SD");
    CHECK(member >= 0, "reveal-snapshot move fixture resolves");
    if (member < 0) return;

    /* Synthetic fixtures alias every physical copy to one Rust id. Rust's
     * generic execute_move_cards path takes from the deck and places the card
     * without purging revealed_cards; only the selection-answer move primitive
     * util::move_cards purges. Pin that distinction here. */
    rb_revealed_push_source(&game.state, member, RB_REVEAL_YELL, 0, member);
    rb_revealed_push_source(&game.state, member, RB_REVEAL_YELL, 0, member);
    test_add_to_deck(&game, member);
    test_add_to_deck(&game, member);

    AbilityEffect effect = {0};
    rb_effect_set_action_str(&effect, "move_cards");
    rb_effect_set_source_str(&effect, "deck_top");
    rb_effect_set_dest_str(&effect, "discard");
    effect.count = 1;
    rb_execute_effect_ex(&game.state, 0, &effect, -1);

    CHECK_EQ(game.state.p[0].deck.n, 1, "generic deck move takes exactly one card");
    CHECK_EQ(game.state.p[0].discard.n, 1, "generic deck move places one card in waitroom");
    CHECK_EQ(game.state.n_revealed, 2,
             "generic move_cards does not purge unrelated reveal snapshots");
}

int main(void) {
    if (rb_load("src") != 0) return 1;
    test_mandatory_selection_takes_count();
    test_deck_bottom_and_top_placement();
    test_under_member_single_host();
    test_success_replacement_move();
    test_looked_at_remainder();
    test_generic_move_preserves_reveal_snapshot();
    rb_unload();
    if (failures) return 1;
    printf("ALL MOVE CARD CHECKS PASSED\n");
    return 0;
}
