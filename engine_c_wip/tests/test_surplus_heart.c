#include "rabuka_internal.h"
#include "test_game.h"
#include <stdio.h>
#include <string.h>

/* ── per-test verdict layer (see test_parity_integration.c for the rationale):
 * a FLAT suite's FAIL lines name an assertion, never a test, so this suite
 * reported no per-test verdict and its FAIL lines were unattributable. This
 * adds exactly one `FAILED: <test body>` per failing test body, in the shape
 * every FORK suite prints. No assertion is added, removed or relaxed. */
static const char *g_flat_failed[512];
static int g_flat_failed_n;
static void flat_verdict_failed(const char *fn)
{
    for (int i = 0; i < g_flat_failed_n; i++)
        if (g_flat_failed[i] == fn) return;
    if (g_flat_failed_n >= 512) return;
    g_flat_failed[g_flat_failed_n++] = fn;
    printf("FAILED: %s\n", fn);
    fflush(stdout);
}
#define FLAT_VERDICT() flat_verdict_failed(__func__)

static int failures;

#define CHECK(condition, message) do { \
    if (!(condition)) { \
        fprintf(stderr, "FAIL: %s\n", message); \
        FLAT_VERDICT(); \
        failures++; \
    } else { \
        printf("ok: %s\n", message); \
    } \
} while (0)

#define CHECK_EQ(actual, expected, message) do { \
    int actual_value = (actual); \
    int expected_value = (expected); \
    if (actual_value != expected_value) { \
        fprintf(stderr, "FAIL: %s (got %d expected %d)\n", message, actual_value, expected_value); \
        FLAT_VERDICT(); \
        failures++; \
    } else { \
        printf("ok: %s\n", message); \
    } \
} while (0)

static int drain_prompts(TestGame *tg) {
    int guard = 0;
    while (test_has_pending_choice(tg) && guard < 40) {
        const char *type = test_pending_choice_type(tg);
        if (strcmp(type, "SelectAutoAbility") == 0) {
            guard++;
            test_select_indices(tg, NULL, 0);
            continue;
        }
        const RbChoice *choice = rb_get_pending_choice(&tg->state);
        if (strcmp(type, "SelectCard") == 0 && choice &&
            !strcmp(rb_cstr(choice->zone), "live_card_zone") &&
            !strcmp(rb_cstr(choice->target), "select_live_success")) {
            guard++;
            test_resume_choice(tg, 0);
            continue;
        }
        return 0;
    }
    return !test_has_pending_choice(tg);
}

static void setup_bellas(TestGame *tg, int keep_second) {
    /* DISTINCT copies: Rust does `game.new_id(...)` twice and asserts h0 != h1
       (surplus_heart_test.rs:98). test_id() returns the SHARED TEMPLATE index,
       so two calls gave ONE id, and the batch-key dedupe then suppressed the
       second Bella live's trigger -- only one energy was ever placed and the
       "2" in the zone was the natural turn-2 energy-phase draw. */
    int bella1 = test_new_id(tg, "PL!N-bp3-027-L");
    int bella2 = keep_second ? test_new_id(tg, "PL!N-bp3-027-L") : -1;
    int emma = test_id(tg, "PL!N-pb1-008-R");
    int ayumu = test_id(tg, "PL!N-PR-003-PR");
    int hasu = test_id(tg, "PL!HS-pb1-023-N");
    int filler = test_id(tg, "PL!-sd1-010-SD");
    int energy = test_id(tg, "LL-E-001-SD");

    for (int i = 0; i < 15; i++) {
        test_add_to_deck(tg, filler);
        test_add_to_deck_pl(tg, 1, filler);
    }
    for (int i = 0; i < 3; i++) test_add_to_energy_deck(tg, 0, energy);

    tg->state.p[0].stage[0] = emma;
    tg->state.p[0].stage[1] = ayumu;
    tg->state.p[0].stage[2] = hasu;
    test_add_to_hand(tg, bella1);
    if (keep_second && bella2 >= 0) test_add_to_hand(tg, bella2);
}

static int set_live_card(TestGame *tg, int card_id) {
    RbPlayer *player = &tg->state.p[0];
    for (int i = 0; i < player->hand.n; i++) {
        if (player->hand.cards[i] != card_id) continue;
        int card = rb_hand_remove_card(player, i);
        return card >= 0 && rb_live_add_card(player, card) == 0;
    }
    return 0;
}

static int drive_past_placement(TestGame *tg, int want) {
    /* The Rust driver (surplus_heart_test.rs:64-84) returns as soon as the
       energy zone holds `want` cards: the placement lands while the phase is
       still Live. This port additionally required phase == ACTIVE && turn > 1,
       so it drove into the NEXT round, whose natural Active phase refreshes
       waited energy -- exactly the pollution the Rust file's header warns
       about (active_count read 2 instead of 0). */
    for (int i = 0; i < 14; i++) {
        if (!test_has_pending_choice(tg)) {
            test_pass(tg);
        }
        if (!drain_prompts(tg)) return 0;
        if (tg->state.p[0].energy.n >= want) return 1;
    }
    return 0;
}

static void bella_q173_two_lives_succeed_both_trigger_waited_placement(void) {
static    TestGame tg;
    test_game_new(&tg);
    setup_bellas(&tg, 1);

    for (int i = 0; i < 5; i++) test_pass(&tg);

    int h0 = tg.state.p[0].hand.cards[0];
    int h1 = tg.state.p[0].hand.cards[1];
    CHECK(tg.state.p[0].hand.n >= 2, "two Bella copies are in hand");
    CHECK(h0 != h1, "two distinct Bella copies in hand");
    CHECK(rb_card_no_eq(h0, "PL!N-bp3-027-L") &&
          rb_card_no_eq(h1, "PL!N-bp3-027-L"), "both hand entries are Bella");
    CHECK(set_live_card(&tg, h0), "first Bella enters the live set");
    CHECK(set_live_card(&tg, h1), "second Bella enters the live set");
    CHECK(drive_past_placement(&tg, 2), "driver reaches the post-rollover placement window");

    CHECK_EQ(tg.state.p[0].energy.n, 2, "both successful Bella lives place one energy each");
    CHECK_EQ(tg.state.p[0].energy_deck.n, 1, "3 seeded minus 2 placed leaves exactly 1 energy in deck");
    CHECK_EQ(rb_energy_active_count(&tg.state.p[0]), 0, "Q173 energy must be placed in WAIT state");
}

static void bella_q173_single_life_places_single_waited_energy(void) {
static    TestGame tg;
    test_game_new(&tg);
    setup_bellas(&tg, 0);

    for (int i = 0; i < 5; i++) test_pass(&tg);

    int h0 = tg.state.p[0].hand.cards[0];
    CHECK(rb_card_no_eq(h0, "PL!N-bp3-027-L"), "single hand entry is Bella");
    CHECK(set_live_card(&tg, h0), "Bella enters the live set");
    CHECK(drive_past_placement(&tg, 1), "driver reaches the post-rollover placement window");

    CHECK_EQ(tg.state.p[0].energy.n, 1, "one successful life places exactly one energy");
    CHECK_EQ(rb_energy_active_count(&tg.state.p[0]), 0, "single placement is also WAITED");
}

int main(void) {
    if (rb_load("src") != 0) {
        fprintf(stderr, "FAIL: database load\n");
        return 1;
    }
    bella_q173_two_lives_succeed_both_trigger_waited_placement();
    bella_q173_single_life_places_single_waited_energy();
    rb_unload();
    if (failures) return 1;
    printf("ALL SURPLUS HEART CHECKS PASSED\n");
    return 0;
}
