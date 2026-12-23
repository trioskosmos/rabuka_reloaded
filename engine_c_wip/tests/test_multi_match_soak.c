/* ============================================================================
 * tests/test_multi_match_soak.c -- MANY MATCHES IN ONE PROCESS.
 *
 * THE BUG THIS SUITE EXISTS FOR
 * A console shell reuses one GameState for the whole session: press A on the
 * game-over screen and the next rb_match_start runs on top of the previous
 * match's state. Two failures were measured on that path:
 *
 *   1. WITHOUT rb_card_copy_pool_reset() before each start, a later
 *      rb_match_start fails -- the process-global card-copy pool
 *      (src/core/data.c rb_create_card_copy) is monotonic and deck building
 *      consumes it. The shell now resets it (dreamcast_main.c restart path).
 *   2. WITH the pool reset, the process SEGFAULTED after 2-3 matches. That is
 *      the interesting one: some global/static engine state (parked effects,
 *      keep-alive rings, choice statics, cached decoded cards) outlived a
 *      match and was freed or reused by the next one.
 *
 * THIS SUITE pins the whole contract: SOAK_MATCHES consecutive matches started
 * on ONE GameState with only the pool reset between them, each one asserting
 * rb_match_start succeeds and the AI reaches a terminal result. Any dangling
 * global that survives one match and is touched by the next shows up as a
 * crash or a failed start inside this loop.
 *
 * The decks are pinned real Aqours lists (same fixture style as
 * tests/test_match_runner.c): 30 members + 18 lives, energy from the default
 * template.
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

/* ── Pinned real Aqours deck lists (exact prints, ASCII-only) ─────────────── */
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
#define SOAK_MATCHES 20
#define MATCH_STEP_CAP 6000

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

/* ── THE SOAK ──────────────────────────────────────────────────────────────
 * One GameState, SOAK_MATCHES matches in a row, only the card-copy pool reset
 * between starts -- exactly the console shell's restart path
 * (platforms/dreamcast/dreamcast_main.c:356-373). Deliberately NOT
 * test_game_new() between matches: that helper wipes the rules side tables and
 * look pools, which is precisely the per-match cleanup a match start must do
 * for itself. If the engine needs a test-only reset to survive, that is the
 * bug.
 *
 * Each iteration asserts:
 *   - rb_match_start returns 0 (the pool reset is sufficient; no exhaustion);
 *   - the AI reaches a terminal result within the step cap;
 *   - the board was actually played (not an empty-board pass loop).
 */
static void test_many_matches_one_process(void) {
    uint32_t deck[DECK_CAP];
    int n = build_pinned_deck(deck, DECK_CAP);
    CHECK(n > 0, "soak: pinned deck resolves");
    if (n <= 0) return;

    static TestGame tg;
    test_game_new(&tg);
    GameState *g = &tg.state;

    int finished_count = 0;
    int played_count = 0;
    int first_bad_start = -1;
    int first_unfinished = -1;

    for (int m = 0; m < SOAK_MATCHES; m++) {
        rb_seed(0x5000u + (uint32_t)m);
        rb_card_copy_pool_reset();
        int rc = rb_match_start(g, deck, n, deck, n);
        if (rc != 0) { first_bad_start = m; break; }

        int finished = 0;
        int steps = rb_match_run_ai(g, MATCH_STEP_CAP, &finished);
        if (finished) finished_count++;
        else if (first_unfinished < 0) first_unfinished = m;
        if (steps > 0 && (stage_count(g) > 0 || g->p[0].success.n + g->p[1].success.n +
                          g->p[0].score + g->p[1].score > 0))
            played_count++;
    }

    if (first_bad_start >= 0) {
        fprintf(stderr, "FAIL: rb_match_start failed on match %d of %d "
                        "(pool reset was not enough)\n", first_bad_start, SOAK_MATCHES);
        failures++;
    } else {
        printf("ok: %d consecutive matches started on one GameState\n", SOAK_MATCHES);
    }
    if (first_unfinished >= 0) {
        fprintf(stderr, "FAIL: match %d did not reach a terminal result "
                        "(%d/%d finished)\n", first_unfinished, finished_count, SOAK_MATCHES);
        failures++;
    } else {
        printf("ok: all %d matches reached a terminal result\n", SOAK_MATCHES);
    }
    if (played_count != SOAK_MATCHES) {
        fprintf(stderr, "FAIL: only %d/%d matches actually played a board\n",
                played_count, SOAK_MATCHES);
        failures++;
    } else {
        printf("ok: all %d matches played a real board\n", SOAK_MATCHES);
    }
}

int main(void) {
    if (rb_load("src") != 0) {
        fprintf(stderr, "FAIL: database load\n");
        return 1;
    }
    rb_card_copy_pool_reset();
    test_many_matches_one_process();
    rb_unload();
    if (failures) {
        fprintf(stderr, "FAILED: %d multi-match soak check(s)\n", failures);
        return 1;
    }
    printf("ALL MULTI-MATCH SOAK CHECKS PASSED\n");
    return 0;
}
