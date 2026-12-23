/* test_parity_choose_target_player.c -- C twin of Rust
 *   engine/tests/test_modules/effects/choice/target_player/
 *     target_player_deck_routing_pl_n_bp3_010_r_pl_n_bp4_002_r_test.rs
 *
 * 三船栞子 PL!N-bp3-010-R (ライブ開始時): choose_target_player with
 * choice_options [自分, 相手] and one effect_step
 * (move_cards discard -> deck_bottom, count 2, placement_order any_order).
 *
 * The C defects this suite pins as fixed:
 *   1. h_choose_target_player (misc.c) never parked the effect, so the
 *      resume continuation had no effect_steps to run -- the decoded step
 *      was unreachable (audit_fields ROW 15).
 *   2. The self_or_opponent answer arm compared the resume INDEX string
 *      ("0"/"1") against the option WORDS ("self"/"opponent"), so every
 *      answer collapsed to "self" (choice.c rb_resolver_handle_select_target).
 *
 * Both cases assert OBSERVABLE HAND STATE: the chosen seat's discard empties
 * into its deck bottom. Answering with the wrong seat (defect 2) or never
 * running the step (defect 1) both fail these assertions outright.
 */
#include "rabuka.h"
#include "test_game.h"

#include <stdio.h>
#include <string.h>
#include <stdlib.h>

static int failures;
static int checks;

#define CHECK(condition, message) do { \
    checks++; \
    if (!(condition)) { \
        fprintf(stderr, "FAIL: %s\n", message); \
        failures++; \
        FLAT_VERDICT(); \
    } else { \
        printf("ok: %s\n", message); \
    } \
} while (0)

#define CHECK_EQ(actual, expected, message) do { \
    checks++; \
    int actual_value = (actual); \
    int expected_value = (expected); \
    if (actual_value != expected_value) { \
        fprintf(stderr, "FAIL: %s (got %d expected %d)\n", message, actual_value, expected_value); \
        failures++; \
        FLAT_VERDICT(); \
    } else { \
        printf("ok: %s\n", message); \
    } \
} while (0)

static int load_card_db(void)
{
    if (rb_load("src") == 0) return 0;
    if (rb_load("../cards/build") == 0) return 0;
    return -1;
}

#define AZUNA_NO   "PL!N-bp3-010-R"
#define FILLER_NO  "PL!-sd1-010-SD"
/* ライブ開始時 as UTF-8 bytes (7-bit-clean source). */
#define TRIG_LIVE_START "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE9\x96\x8B\xE5\xA7\x8B\xE6\x99\x82"

static int bag_contains(const int16_t *cards, int n, int cid)
{
    for (int i = 0; i < n; i++)
        if (cards[i] == cid) return 1;
    return 0;
}

/* Drain any trailing prompts (placement-order SelectTarget etc.) the way the
 * Rust twin's drain loop does: answer option 0 / first index, bounded. */
static void drain_rest(TestGame *tg)
{
    for (int guard = 0; guard < 12 && rb_has_pending_choice(&tg->state); guard++) {
        const RbChoice *ch = rb_get_pending_choice(&tg->state);
        if (ch && ch->kind == RB_CHOICE_SELECT_CARD) {
            int idx[1] = { 0 };
            test_select_indices(tg, idx, 1);
        } else {
            test_resume_choice(tg, 0);
        }
    }
}

static void test_choose_opponent_recycles_opponent_waitroom(void)
{
    TestGame tg;
    test_game_new(&tg);

    int azuna = test_new_id(&tg, AZUNA_NO);
    int m3 = test_new_id(&tg, FILLER_NO);
    int m4 = test_new_id(&tg, FILLER_NO);
    CHECK(azuna >= 0 && m3 >= 0 && m4 >= 0 && m3 != m4,
          "fixtures resolve: Azuna + two distinct fillers");
    if (azuna < 0 || m3 < 0 || m4 < 0) return;

    test_add_to_stage(&tg, 1, azuna);
    tg.state.p[1].discard.cards[tg.state.p[1].discard.n++] = m3;
    tg.state.p[1].discard.cards[tg.state.p[1].discard.n++] = m4;
    for (int i = 0; i < 5; i++) {
        int f = test_new_id(&tg, FILLER_NO);
        if (f >= 0) test_add_to_deck_pl(&tg, 1, f);
    }
    int opp_deck_before = tg.state.p[1].deck.n;
    CHECK_EQ(tg.state.p[1].discard.n, 2, "precondition: opponent waitroom holds 2");

    int fired = test_fire_trigger_on_card(&tg, azuna, TRIG_LIVE_START);
    CHECK(fired, "Azuna's live-start ability fires");
    CHECK(rb_has_pending_choice(&tg.state),
          "choose_target_player opens a prompt");
    const RbChoice *ch = rb_get_pending_choice(&tg.state);
    CHECK(ch && ch->kind == RB_CHOICE_SELECT_TARGET,
          "the prompt is SelectTarget (self_or_opponent)");

    test_resume_choice(&tg, 1);   /* option 1 = 相手 (opponent) */
    ch = rb_get_pending_choice(&tg.state);
    CHECK(ch && ch->kind == RB_CHOICE_SELECT_CARD,
          "after choosing opponent, the move_cards step prompts SelectCard on the discard");
    if (ch) {
        CHECK(ch->zone && !strcmp(ch->zone, "discard"),
              "the SelectCard zone is the chosen seat's discard");
    }
    {
        int both[2] = { 0, 1 };
        test_select_indices(&tg, both, 2);
    }
    drain_rest(&tg);

    CHECK_EQ(tg.state.p[1].discard.n, 0,
             "opponent waitroom emptied into the deck bottom");
    CHECK_EQ(tg.state.p[1].deck.n, opp_deck_before + 2,
             "opponent deck gained exactly the 2 recycled cards");
    CHECK(bag_contains(tg.state.p[1].deck.cards, tg.state.p[1].deck.n, m3) &&
          bag_contains(tg.state.p[1].deck.cards, tg.state.p[1].deck.n, m4),
          "both recycled fillers are in the opponent deck");
    CHECK_EQ(tg.state.p[0].discard.n, 0,
             "own waitroom untouched by an opponent choice");
}

static void test_choose_self_recycles_own_waitroom(void)
{
    TestGame tg;
    test_game_new(&tg);

    int azuna = test_new_id(&tg, AZUNA_NO);
    int m1 = test_new_id(&tg, FILLER_NO);
    int m2 = test_new_id(&tg, FILLER_NO);
    CHECK(azuna >= 0 && m1 >= 0 && m2 >= 0 && m1 != m2,
          "fixtures resolve: Azuna + two distinct fillers");
    if (azuna < 0 || m1 < 0 || m2 < 0) return;

    test_add_to_stage(&tg, 1, azuna);
    tg.state.p[0].discard.cards[tg.state.p[0].discard.n++] = m1;
    tg.state.p[0].discard.cards[tg.state.p[0].discard.n++] = m2;
    for (int i = 0; i < 5; i++) {
        int f = test_new_id(&tg, FILLER_NO);
        if (f >= 0) test_add_to_deck_pl(&tg, 0, f);
    }
    int own_deck_before = tg.state.p[0].deck.n;

    int fired = test_fire_trigger_on_card(&tg, azuna, TRIG_LIVE_START);
    CHECK(fired, "Azuna's live-start ability fires");
    const RbChoice *ch = rb_get_pending_choice(&tg.state);
    CHECK(ch && ch->kind == RB_CHOICE_SELECT_TARGET,
          "the prompt is SelectTarget (self_or_opponent)");

    test_resume_choice(&tg, 0);   /* option 0 = 自分 (self) */
    ch = rb_get_pending_choice(&tg.state);
    CHECK(ch && ch->kind == RB_CHOICE_SELECT_CARD,
          "after choosing self, the move_cards step prompts SelectCard on the discard");
    {
        int both[2] = { 0, 1 };
        test_select_indices(&tg, both, 2);
    }
    drain_rest(&tg);

    CHECK_EQ(tg.state.p[0].discard.n, 0,
             "own waitroom emptied into the deck bottom");
    CHECK_EQ(tg.state.p[0].deck.n, own_deck_before + 2,
             "own deck gained exactly the 2 recycled cards");
    CHECK(bag_contains(tg.state.p[0].deck.cards, tg.state.p[0].deck.n, m1) &&
          bag_contains(tg.state.p[0].deck.cards, tg.state.p[0].deck.n, m2),
          "both recycled fillers are in the own deck");
}

int main(void)
{
    if (load_card_db() != 0) {
        fprintf(stderr, "FAIL: card DB load failed\n");
        return 1;
    }
    test_choose_opponent_recycles_opponent_waitroom();
    test_choose_self_recycles_own_waitroom();
    printf("%d checks, %d failures\n", checks, failures);
    return failures ? 1 : 0;
}
