/* ============================================================================
 * tests/test_match_runner.c -- the C twin of Rust's shared embedded match
 * runner (engine/src/game/match_runner.rs), exercised as a REAL MATCH.
 *
 * WHAT THIS PROVES, AND WHY "winner set" IS NOT ENOUGH
 * The failure mode this suite exists to catch is the one rb_turn documents
 * about itself (src/engine.c:2037-2052): the phase machine can walk a whole
 * game while the board stays EMPTY, because Main and the live-card-set windows
 * are passed rather than played. A match runner that merely reaches a winner
 * would look identical to that -- an empty board can also end a game. So every
 * case here samples the state BETWEEN steps and asserts on the PLAY: members
 * that reached a stage, prompts that were answered, cards that left hand, and
 * success/score that advanced.
 *
 * The Rust oracle for these counters is run_match_state
 * (engine/src/game/match_runner.rs:648-737): the loop that settles automatic
 * work, answers prompts through can_player_act routing, and executes one
 * generated action per decision.
 *
 * DECKS. Two real decks built from the card database: 30 member cards and 18
 * live cards (48 main), with the energy deck filled by the deck builder from
 * the default energy template. Every card number is pinned exactly, and a
 * premise check asserts every one resolves -- rb_find_card_by_no is forgiving
 * (it can resolve a typo to a DIFFERENT real card), so "the deck built" alone
 * is not evidence that it is the deck asked for.
 * ==========================================================================*/

#include "match_runner.h"
#include "test_game.h"

#include <stdio.h>
#include <string.h>

static int failures;

#define CHECK(condition, message) do { \
    if (!(condition)) { \
        fprintf(stderr, "FAIL: %s\n", message); \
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
        failures++; \
    } else { \
        printf("ok: %s\n", message); \
    } \
} while (0)

/* ── Pinned real Aqours deck lists (exact prints) ───────────────────────────
 * Every entry exists in cards/cards.json; the premise check below asserts
 * rb_find_card_by_no resolves each one. Kept ASCII-only on purpose: the C
 * toolchain carries UTF-8 card numbers badly, and a base number is enough to
 * name a card (rarity suffixes are printings of the same card). */
static const char *const k_deck_members[] = {
    "PL!S-PR-025-PR", "PL!S-PR-026-PR", "PL!S-PR-027-PR", "PL!S-bp2-009-P",
    "PL!S-bp2-016-N", "PL!S-bp5-004-AR", "PL!S-bp5-012-N", "PL!S-bp5-018-N",
    "PL!S-bp6-005-P", "PL!S-bp6-012-N", "PL!S-bp6-014-N", "PL!S-bp7-006-P",
    "PL!S-bp7-009-P", "PL!S-bp7-014-N", "PL!S-cl1-001-CL", "PL!S-cl1-009-CL",
    "PL!S-pb1-004-R", "PL!S-pb2-001-PP", "PL!S-pb2-020-N", "PL!S-pb2-022-N",
    "PL!S-pb2-028-N", "PL!S-pb2-029-N", "PL!S-pb2-034-N", "PL!S-pb2-035-N",
    "PL!S-pb2-036-N", "PL!S-sd1-008-SD", "PL!S-sd1-014-SD", "PL!S-sd1-015-SD",
    "PL!S-PR-015-PR", "PL!S-PR-017-PR",
};
static const char *const k_deck_lives[] = {
    "PL!S-PR-022-PR", "PL!S-PR-023-PR", "PL!S-PR-024-PR", "PL!S-bp2-019-L",
    "PL!S-bp2-020-L", "PL!S-bp2-021-L", "PL!S-bp2-022-L", "PL!S-bp2-023-L",
    "PL!S-bp2-024-L", "PL!S-bp2-025-L", "PL!S-bp2-026-L", "PL!S-bp3-019-L",
    "PL!S-bp3-020-L", "PL!S-bp3-021-L", "PL!S-bp3-022-L", "PL!S-bp3-023-L",
    "PL!S-bp3-024-L", "PL!S-bp3-025-L",
};

#define DECK_CAP 64

/* Fill `out` with the card-record indices of the pinned deck. Returns the
 * count, or -1 when a pinned number does not resolve (a broken fixture must
 * fail, not silently shrink the deck -- the Rust deck builder's own comment,
 * game_setup.rs:457-463, is about exactly that silent-skip trap). */
static int build_pinned_deck(uint32_t *out, int max) {
    int n = 0;
    for (size_t i = 0; i < sizeof(k_deck_members) / sizeof(k_deck_members[0]); i++) {
        if (n >= max) return -1;
        int id = rb_find_card_by_no(k_deck_members[i]);
        if (id < 0) { fprintf(stderr, "FAIL: deck member %s not in the database\n", k_deck_members[i]); return -1; }
        if (!test_assert_card_no(id, k_deck_members[i])) return -1;
        out[n++] = (uint32_t)id;
    }
    for (size_t i = 0; i < sizeof(k_deck_lives) / sizeof(k_deck_lives[0]); i++) {
        if (n >= max) return -1;
        int id = rb_find_card_by_no(k_deck_lives[i]);
        if (id < 0) { fprintf(stderr, "FAIL: deck live %s not in the database\n", k_deck_lives[i]); return -1; }
        if (!test_assert_card_no(id, k_deck_lives[i])) return -1;
        out[n++] = (uint32_t)id;
    }
    return n;
}

static int stage_count(const GameState *g) {
    int n = 0;
    for (int pl = 0; pl < 2; pl++)
        for (int s = 0; s < RB_STAGE_SIZE; s++)
            if (g->p[pl].stage[s] != RB_EMPTY_SLOT) n++;
    return n;
}

static int hand_total(const GameState *g) {
    return g->p[0].hand.n + g->p[1].hand.n;
}

static int max_success(const GameState *g) {
    int a = g->p[0].success.n;
    int b = g->p[1].success.n;
    return a > b ? a : b;
}

static int max_score(const GameState *g) {
    int a = g->p[0].score;
    int b = g->p[1].score;
    return a > b ? a : b;
}

/* One sampled match: drive it with the same single-decision step
 * rb_match_run_ai uses, sampling between steps.
 *
 * `payload_play_rows` / `payload_ability_rows` count Main-phase rows whose
 * executable payload (RbMatchOption's card_id / stage_area_index /
 * ability_index -- the fields include/match_runner.h:36-53 added) is
 * actually populated. A row that drops them can never execute its action
 * (game_setup.rs:681-693 reads all six fields), so this is the contract
 * check a shell would otherwise discover at runtime. */
typedef struct {
    int steps;
    int prompts;
    int max_stage;
    int max_success;
    int max_score;
    int cards_left_hand;
    int payload_play_rows;
    int payload_ability_rows;
    int finished;
} MatchStats;

#define MATCH_STEP_CAP 6000

static MatchStats play_sampled_match(GameState *g) {
    MatchStats st;
    memset(&st, 0, sizeof(st));
    int prev_hand = hand_total(g);
    while (!rb_match_finished(g) && st.steps < MATCH_STEP_CAP) {
        int had_choice = rb_has_pending_choice(g);
        if (!rb_match_ai_step(g)) break;
        st.steps++;
        if (had_choice) st.prompts++;
        int sc = stage_count(g);
        if (sc > st.max_stage) st.max_stage = sc;
        int su = max_success(g);
        if (su > st.max_success) st.max_success = su;
        int so = max_score(g);
        if (so > st.max_score) st.max_score = so;
        int hand = hand_total(g);
        if (hand < prev_hand) st.cards_left_hand += prev_hand - hand;
        prev_hand = hand;
        if (!rb_has_pending_choice(g) && g->phase == RB_PHASE_MAIN) {
            RbMatchOption rows[RB_MATCH_MAX_OPTIONS];
            int n = rb_match_options(g, rows, RB_MATCH_MAX_OPTIONS);
            for (int i = 0; i < n; i++) {
                if (rows[i].kind != 0) continue;
                if (rows[i].action_type == RB_SETUP_ACT_PLAY_MEMBER_TO_STAGE &&
                    rows[i].has_card_id && rows[i].card_id >= 0 &&
                    rows[i].has_stage_area &&
                    rows[i].stage_area_index >= 0 &&
                    rows[i].stage_area_index < RB_STAGE_SIZE)
                    st.payload_play_rows++;
                if (rows[i].action_type == RB_SETUP_ACT_USE_ABILITY &&
                    rows[i].has_card_id && rows[i].card_id >= 0 &&
                    rows[i].has_ability_index && rows[i].ability_index >= 0)
                    st.payload_ability_rows++;
            }
        }
    }
    st.finished = rb_match_finished(g);
    return st;
}

/* Case 1 -- a real match is played: the board is NOT empty, prompts are
 * answered, cards leave hand, and a live actually succeeds. */
static void test_ai_vs_ai_plays_a_real_match(void) {
    uint32_t deck[DECK_CAP];
    int n = build_pinned_deck(deck, DECK_CAP);
    CHECK(n > 0, "pinned deck resolves every card number");
    if (n <= 0) return;

    static TestGame tg;
    test_game_new(&tg);          /* full fixture reset (harness norm) */
    GameState *g = &tg.state;
    rb_seed(0x5EED5EEDu);
    CHECK_EQ(rb_match_start(g, deck, n, deck, n), 0, "match starts");

    /* The opening decision point: P1's Rock/Paper/Scissors gesture, offered as
     * three phase rows with the RbSetupActionType ordinals (not the legacy
     * "pass == 1" numbering phase.c warns about at :2228-2239). */
    CHECK_EQ(rb_match_decision_seat(g), 0, "the first decision is P1's RPS pick");
    {
        RbMatchOption rows[RB_MATCH_MAX_OPTIONS];
        int nr = rb_match_options(g, rows, RB_MATCH_MAX_OPTIONS);
        CHECK_EQ(nr, 3, "the opening offers the three RPS gestures");
        CHECK(rows[0].kind == 0 && rows[0].action_type == RB_SETUP_ACT_ROCK_CHOICE,
              "row 0 is a Rock phase action");
        CHECK(rows[1].kind == 0 && rows[1].action_type == RB_SETUP_ACT_PAPER_CHOICE,
              "row 1 is a Paper phase action");
        CHECK(rows[2].kind == 0 && rows[2].action_type == RB_SETUP_ACT_SCISSORS_CHOICE,
              "row 2 is a Scissors phase action");
    }

    MatchStats st = play_sampled_match(g);

    CHECK(st.finished, "the AI vs AI match finishes within the step cap");
    CHECK(st.steps > 0, "the runner took at least one decision");
    CHECK(st.max_stage > 0, "at least one member reached a stage");
    CHECK(st.prompts > 0, "at least one prompt was answered");
    CHECK(st.cards_left_hand >= 10, "cards moved out of hand (play / live set)");
    CHECK(st.max_success > 0 || st.max_score > 0,
          "a live succeeded or scored (success/score advanced)");
    CHECK(st.payload_play_rows > 0,
          "Main-phase play rows carry card_id + stage_area payload");
    CHECK(st.payload_ability_rows > 0,
          "Main-phase ability rows carry card_id + ability_index payload");
    CHECK(g->p[0].success.n + g->p[1].success.n + g->p[0].score + g->p[1].score > 0,
          "the final board is not empty (success/score advanced)");
    CHECK(g->winner >= 0 && g->winner <= 2, "the match ended with a seat or a draw");
    CHECK_EQ(rb_match_decision_seat(g), -1, "nobody has a decision after the match");
    CHECK(g->turn >= 1, "the turn counter is sane");
}

/* Case 2 -- the counters that would catch an empty-board loop: a full match
 * through rb_match_run_ai must take FAR more decisions than turns and move far
 * more cards than a pass-only loop could. */
static void test_run_ai_takes_many_decisions_per_turn(void) {
    uint32_t deck[DECK_CAP];
    int n = build_pinned_deck(deck, DECK_CAP);
    CHECK(n > 0, "pinned deck resolves every card number");
    if (n <= 0) return;

    static TestGame tg;
    test_game_new(&tg);          /* full fixture reset (harness norm) */
    GameState *g = &tg.state;
    rb_seed(0xC0FFEEu);
    CHECK_EQ(rb_match_start(g, deck, n, deck, n), 0, "second match starts");
    int finished = 0;
    int steps = rb_match_run_ai(g, MATCH_STEP_CAP, &finished);
    CHECK_EQ(finished, 1, "rb_match_run_ai reports a terminal result");
    CHECK(steps > 0, "rb_match_run_ai took decisions");
    int turns = g->turn > 0 ? g->turn : 1;
    CHECK(steps >= 8 * turns,
          "decisions taken are far above the number of turns (empty-board loop would fail this)");
    CHECK(stage_count(g) > 0 || max_success(g) > 0 || max_score(g) > 0,
          "the board advanced (stage / success / score)");
}

/* Case 3 -- seat routing. The AI driver must progress on EVERY decision the
 * decision-seat routing hands to it. The Dreamcast shell showed "AI THINKING"
 * and flashed forever because the old helper keyed off g->active only: on a
 * pre-game P2 decision (second mulligan, RPS after P1 picked) it returned 0
 * while the shell was waiting for the AI. */
static void test_run_ai_seat_routing(void) {
    uint32_t deck[DECK_CAP];
    int n = build_pinned_deck(deck, DECK_CAP);
    CHECK(n > 0, "routing deck resolves every card number");
    if (n <= 0) return;

    static TestGame tg;
    test_game_new(&tg);
    GameState *g = &tg.state;
    rb_seed(0x5EA7u);
    CHECK_EQ(rb_match_start(g, deck, n, deck, n), 0, "routing match starts");

    /* P1's RPS pick is the human's: the AI must decline without acting. */
    CHECK_EQ(rb_match_decision_seat(g), 0, "the first decision is P1's");
    CHECK_EQ(rb_match_run_ai_seat(g, 1, 64), 0,
             "the AI takes no step on the human seat's decision");
    CHECK_EQ(rb_match_decision_seat(g), 0, "the human decision is still pending");

    /* Answer it, then follow the ceremony: every decision routed to seat 1
       must be progress, never a zero-step no-op. */
    RbMatchOption rows[RB_MATCH_MAX_OPTIONS];
    int nr = rb_match_options(g, rows, RB_MATCH_MAX_OPTIONS);
    CHECK(nr > 0, "the human RPS decision offers rows");
    if (nr > 0) CHECK(rb_match_choose(g, 0) != 0, "the human RPS pick executes");

    int ai_steps = 0;
    for (int guard = 0; guard < 64 && !rb_match_finished(g); guard++) {
        int seat = rb_match_decision_seat(g);
        if (seat < 0) { rb_match_advance(g); continue; }
        if (seat == 0) break;
        int s = rb_match_run_ai_seat(g, 1, 4096);
        CHECK(s > 0, "the AI progresses on a decision routed to its seat");
        if (s <= 0) break;
        ai_steps += s;
    }
    CHECK(ai_steps > 0, "the AI played the ceremony decisions it owned");

    /* The any-seat form is the shell's ai_p1 "auto" mode: it drives the rest
       of the match to a terminal result. */
    int total = rb_match_run_ai_seat(g, -1, MATCH_STEP_CAP);
    CHECK(total > 0, "the any-seat driver took steps");
    CHECK(rb_match_finished(g), "the any-seat driver finishes the match");
}

/* Case 4 -- choice labels are descriptive, not "Option N" placeholders.
 * The Rust engine renders each choice option with its real meaning (effect
 * description, " / "-split option text, Yes/No, Draw N, area name, card name).
 * The console shell's rb_match_options must do the same: a player staring at
 * "Option 0" / "Option 1" cannot tell what a conditional-choice prompt asks.
 * Labels are UI-only, so this test also guards that no generic placeholder
 * survives while the AI still drives the exact same answer payloads. */
static void test_choice_labels_are_descriptive(void) {
    uint32_t deck[DECK_CAP];
    int n = build_pinned_deck(deck, DECK_CAP);
    CHECK(n > 0, "labels deck resolves every card number");
    if (n <= 0) return;

    static TestGame tg;
    test_game_new(&tg);
    GameState *g = &tg.state;
    rb_seed(0x5EA7u);
    CHECK_EQ(rb_match_start(g, deck, n, deck, n), 0, "labels match starts");

    int prompts = 0, rows = 0, generic = 0, effect_labels = 0, prompt_fallbacks = 0;
    for (int step = 0; step < MATCH_STEP_CAP && !rb_match_finished(g); step++) {
        if (rb_has_pending_choice(g)) {
            const RbChoice *ch = rb_get_pending_choice(g);
            const char *prompt = rb_match_prompt(g);
            RbMatchOption opts[RB_MATCH_MAX_OPTIONS];
            int nr = rb_match_options(g, opts, RB_MATCH_MAX_OPTIONS);
            prompts++;
            if (!strcmp(prompt, "Choice") &&
                ch && ch->kind == RB_CHOICE_SELECT_CARD &&
                ch->description_en[0] == '\0' && ch->description[0] == '\0')
                prompt_fallbacks++;
            for (int i = 0; i < nr; i++) {
                rows++;
                const char *l = opts[i].label;
                if (strstr(l, "Option ") || strstr(l, "Resolve option") ||
                    !strcmp(l, "Answer 0"))
                    generic++;
                if (strstr(l, "Gain ") || strstr(l, "Change position") ||
                    strstr(l, "Draw ") || strstr(l, "Move to ") ||
                    strstr(l, "Yes") || strstr(l, "No"))
                    effect_labels++;
            }
        }
        if (!rb_match_ai_step(g)) break;
    }
    CHECK(prompts > 0, "labels match raised prompts");
    CHECK_EQ(generic, 0, "no generic 'Option N' placeholder labels in a full match");
    CHECK(effect_labels > 0, "at least one choice row carries a descriptive label");
    CHECK_EQ(prompt_fallbacks, 0, "empty SelectCard descriptions get a zone/count prompt");
}

int main(void) {
    if (rb_load("src") != 0) {
        fprintf(stderr, "FAIL: database load\n");
        return 1;
    }
    rb_card_copy_pool_reset();
    test_ai_vs_ai_plays_a_real_match();
    rb_card_copy_pool_reset();
    test_run_ai_takes_many_decisions_per_turn();
    rb_card_copy_pool_reset();
    test_run_ai_seat_routing();
    rb_card_copy_pool_reset();
    test_choice_labels_are_descriptive();
    rb_unload();
    if (failures) {
        fprintf(stderr, "FAILED: %d match runner check(s)\n", failures);
        return 1;
    }
    printf("ALL MATCH RUNNER CHECKS PASSED\n");
    return 0;
}
