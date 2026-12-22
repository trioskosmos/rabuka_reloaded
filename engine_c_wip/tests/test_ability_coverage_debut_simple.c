/* test_ability_coverage_debut_simple.c
 *
 * COVERAGE suite for two simple 登場 (debut) shapes:
 *
 *   M. 「自分のデッキの上からカードを5枚控え室に置く。」
 *   B. 「ライブ終了時まで、ブレードを得る。」
 *
 * RUST CLUSTERS
 *   engine/tests/test_modules/effects/mill/  (mill to discard on debut)
 *   engine/tests/test_modules/effects/gain/blades/ (flat blade grant)
 *   The trigger plumbing is fire_trigger (engine/tests/helpers/mod.rs:114),
 *   which targets ONE ability of ONE card -- the C entry point is
 *   test_fire_trigger_on_card (include/test_game.h:437-450).
 *
 * Each row drives its own card. The mill rows assert the deck/mill DELTA
 * (5 out of the deck, 5 into the waitroom, the identity of the milled cards
 * checked through the zone contents), the blade rows assert the modifier.
 */
#include "rabuka.h"
#include "test_game.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <signal.h>
#include <unistd.h>
#include <sys/wait.h>

/* ── assertions ─────────────────────────────────────────────────────────── */

static long checks;
static int failures;
static int setup_bugs;
static int n_ok, n_failed, n_crashed;
static const char *current_case = "(none)";
static const char *only_case;

#define CHECK(condition, ...) do {                                   \
        checks++;                                                    \
        if (!(condition)) {                                          \
            failures++;                                              \
            fprintf(stderr, "FAIL: ");                                \
            fprintf(stderr, __VA_ARGS__);                             \
            fprintf(stderr, "   [%s]\n", current_case);              \
        }                                                            \
    } while (0)

#define CHECK_EQ(actual, expected, ...) do {                          \
        checks++;                                                    \
        long a_ = (long)(actual);                                     \
        long e_ = (long)(expected);                                   \
        if (a_ != e_) {                                              \
            failures++;                                              \
            fprintf(stderr, "FAIL: ");                                \
            fprintf(stderr, __VA_ARGS__);                             \
            fprintf(stderr, "  (got %ld, expected %ld)  [%s]\n",     \
                    a_, e_, current_case);                           \
        }                                                            \
    } while (0)

/* ── crash harness (fork per case) ─────────────────────────────────────── */

static void on_signal(int sig)
{
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_debut_simple\n"
                    "*** case in flight: %s\n*** checks: %ld failures: %d\n",
            sig, current_case, checks, failures);
    fflush(stderr);
    _Exit(128 + sig);
}

#define CHILD_OK       0
#define CHILD_FAILURES 1

struct child_totals { long checks; int failures; };
static int g_pipe[2];

static void run(const char *name, void (*fn)(void))
{
    if (only_case && !strstr(name, only_case)) return;
    fflush(stdout);
    fflush(stderr);

    pid_t pid = fork();
    if (pid < 0) {
        long c0 = checks;
        int f0 = failures;
        current_case = name;
        fn();
        if (failures > f0) n_failed++; else n_ok++;
        printf("%-8s %s  [%ld checks]\n", failures > f0 ? "FAILED" : "ok",
               name, checks - c0);
        fflush(stdout);
        return;
    }
    if (pid == 0) {
        long c0 = checks;
        int f0 = failures;
        current_case = name;
        fn();
        struct child_totals t = { checks - c0, failures - f0 };
        ssize_t ignored = write(g_pipe[1], &t, sizeof t);
        (void)ignored;
        fflush(stdout);
        fflush(stderr);
        _Exit(failures > f0 ? CHILD_FAILURES : CHILD_OK);
    }

    int status = 0;
    waitpid(pid, &status, 0);
    struct child_totals t;
    memset(&t, 0, sizeof t);
    ssize_t got = read(g_pipe[0], &t, sizeof t);
    if (got == (ssize_t)sizeof t) { checks += t.checks; failures += t.failures; }
    if (WIFSIGNALED(status)) {
        n_crashed++;
        printf("%-8s %s  <-- CRASHED on signal %d (engine fault)\n",
               "CRASH", name, WTERMSIG(status));
    } else if (!WIFEXITED(status)) {
        n_crashed++;
        printf("%-8s %s  <-- abnormal exit\n", "CRASH", name);
    } else if (WEXITSTATUS(status) == CHILD_OK) {
        n_ok++;
        printf("%-8s %s\n", "ok", name);
    } else if (WEXITSTATUS(status) == CHILD_FAILURES) {
        n_failed++;
        printf("%-8s %s\n", "FAILED", name);
    } else {
        n_crashed++;
        printf("%-8s %s  <-- unexpected child exit %d\n", "CRASH", name,
               WEXITSTATUS(status));
    }
    fflush(stdout);
}

/* ── card database / identity ──────────────────────────────────────────── */

static TestGame tg;   /* ~1 MB: static; cases run in separate forks. */

static int load_card_db(void)
{
    if (rb_load("src") == 0) return 0;
    if (rb_load("../cards/build") == 0) return 0;
    return -1;
}

static const char *card_no_of(int cid)
{
    static char buf[160];
    Card c;
    buf[0] = 0;
    if (cid >= 0 && rb_decode_card_by_index((uint32_t)cid, &c)) {
        const char *s = rb_card_string(c.card_no_idx);
        if (s) snprintf(buf, sizeof buf, "%s", s);
        rb_free_card(&c);
    }
    return buf;
}

static int mid(TestGame *g, const char *no)
{
    int id = test_new_id(g, no);
    if (id < 0) {
        checks++; setup_bugs++; failures++;
        fprintf(stderr, "SETUP BUG: card \"%s\" is not in cards.json\n", no);
    }
    return id;
}

static int pin_id(int cid, const char *no)
{
    checks++;
    if (cid < 0) { setup_bugs++; failures++;
        fprintf(stderr, "SETUP BUG: cannot resolve '%s'\n", no); return 0; }
    if (strcmp(card_no_of(cid), no) != 0) {
        setup_bugs++; failures++;
        fprintf(stderr, "SETUP BUG: identity - want '%s', resolved '%s'\n",
                no, card_no_of(cid));
        return 0;
    }
    return 1;
}

/* ── trigger keyword, byte exact ───────────────────────────────────────── */
/* 登場 */
#define TRIG_DEBUT \
    "\xE7\x99\xBB\xE5\xA0\xB4"

static void fill_decks_append(TestGame *g, int filler, int n)
{
    for (int pl = 0; pl < 2; pl++) {
        RbPlayer *P = &g->state.p[pl];
        for (int i = 0; i < n && P->deck.n < RB_MAX_ZONE; i++)
            P->deck.cards[P->deck.n++] = filler;
    }
}

/* ── the family ─────────────────────────────────────────────────────────── */

#define K_MILL5  0
#define K_BLADE  1
#define K_DRAW1  2
#define K_OPP_DRAW1 3
#define K_OPP_DRAW2 4
#define K_DRAW_IF_HASU 5
#define K_DRAW_IF_SUCCESS3 6

typedef struct { const char *card_no; int kind; } Row;

static const Row ROWS[] = {
    { "PL!S-bp6-012-N",  K_MILL5 },
    { "PL!S-bp6-017-N",  K_MILL5 },
    { "PL!S-cl1-001-CL", K_MILL5 },
    { "PL!S-PR-020-PR",  K_BLADE },
    { "PL!S-PR-021-PR",  K_BLADE },
    { "PL!SP-sd2-009-SD2", K_DRAW1 },
    { "PL!S-pb2-009-PP", K_OPP_DRAW2 },
    { "PL!S-pb2-010-P\xEF\xBC\x8B", K_OPP_DRAW1 },
    { "PL!HS-bp8-014-N", K_DRAW_IF_HASU },
    { "PL!-bp4-016-N",   K_DRAW_IF_SUCCESS3 },
};
#define N_ROWS ((int)(sizeof ROWS / sizeof ROWS[0]))

#define MILL_COUNT 5
#define HASU_MEMBER "PL!HS-PR-001-PR"   /* 蓮ノ空 member (cards.json unit スリーズブーケ) */
#define SCORE5_LIVE "PL!-bp3-022-L"     /* a live with score 5 */

static void case_debut_simple(int row)
{
    const Row *r = &ROWS[row];

    /* Conditional draws: one paired control (condition FALSE) and one
     * positive (condition TRUE) on the same board shape. */
    if (r->kind == K_DRAW_IF_HASU || r->kind == K_DRAW_IF_SUCCESS3) {
        for (int pass = 0; pass < 2; pass++) {
            test_game_new(&tg);
            int me = mid(&tg, r->card_no);
            if (!pin_id(me, r->card_no)) return;
            tg.state.p[0].stage[1] = me;
            tg.state.p[0].stage_wait[1] = 0;
            if (pass == 1 && r->kind == K_DRAW_IF_HASU) {
                int h = mid(&tg, HASU_MEMBER);
                if (!pin_id(h, HASU_MEMBER)) return;
                tg.state.p[0].stage[0] = h;   /* ほかの『蓮ノ空』のメンバー */
            }
            if (pass == 1 && r->kind == K_DRAW_IF_SUCCESS3) {
                int l = mid(&tg, SCORE5_LIVE);
                if (!pin_id(l, SCORE5_LIVE)) return;
                test_add_to_success(&tg, l);  /* success score 5 >= 3 */
            }
            fill_decks_append(&tg, mid(&tg, "PL!-sd1-010-SD"), 20);
            test_recalc(&tg);
            int hand_before = tg.state.p[0].hand.n;
            int deck_before = tg.state.p[0].deck.n;
            int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
            CHECK(fired == 1, "%s: the 登場 ability is queued (pass %d)",
                  r->card_no, pass);
            if (!fired) return;
            test_drain_auto_choices(&tg);
            if (pass == 0) {
                CHECK_EQ(tg.state.p[0].hand.n, hand_before,
                         "%s: condition false -> no draw", r->card_no);
                CHECK_EQ(tg.state.p[0].deck.n, deck_before,
                         "%s: condition false -> deck untouched", r->card_no);
            } else {
                CHECK_EQ(tg.state.p[0].hand.n, hand_before + 1,
                         "%s: condition true -> one card drawn", r->card_no);
                CHECK_EQ(tg.state.p[0].deck.n, deck_before - 1,
                         "%s: and it came off the deck", r->card_no);
            }
        }
        return;
    }

    test_game_new(&tg);

    int me = mid(&tg, r->card_no);
    if (!pin_id(me, r->card_no)) return;
    int filler = mid(&tg, "PL!-sd1-010-SD");
    if (filler < 0) return;

    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    fill_decks_append(&tg, filler, 20);
    /* Five DISTINCT cards on TOP of the deck, so the mill can be checked by
     * identity and not only by count. (A deck of one repeated id would make
     * "is it gone from the deck?" vacuous: the same id is still there.) */
    int milled[MILL_COUNT] = { 0 };
    if (r->kind == K_MILL5)
        for (int i = 0; i < MILL_COUNT; i++) {
            milled[i] = mid(&tg, "PL!-sd1-010-SD");
            if (milled[i] < 0) return;
            test_insert_deck_top(&tg, 0, milled[i]);
        }
    test_recalc(&tg);

    int deck_before = tg.state.p[0].deck.n;
    int wait_before = tg.state.p[0].discard.n;
    int hand_before0 = tg.state.p[0].hand.n;

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK(fired == 1, "%s: the 登場 ability is queued", r->card_no);
    if (!fired) return;
    test_drain_auto_choices(&tg);

    if (r->kind == K_MILL5) {
        CHECK_EQ(tg.state.p[0].deck.n, deck_before - MILL_COUNT,
                 "%s: five cards left the deck", r->card_no);
        CHECK_EQ(tg.state.p[0].discard.n, wait_before + MILL_COUNT,
                 "%s: five cards reached the waitroom", r->card_no);
        /* The milled cards are the TOP five of the deck: each distinct id is
         * now in the waitroom, and none is still in the deck. */
        for (int i = 0; i < MILL_COUNT; i++) {
            int in_wait = 0, in_deck = 0;
            for (int j = 0; j < tg.state.p[0].discard.n; j++)
                if (tg.state.p[0].discard.cards[j] == milled[i]) in_wait = 1;
            for (int j = 0; j < tg.state.p[0].deck.n; j++)
                if (tg.state.p[0].deck.cards[j] == milled[i]) in_deck = 1;
            CHECK(in_wait && !in_deck,
                  "%s: top card %d was milled (wait=%d deck=%d)",
                  r->card_no, i, in_wait, in_deck);
        }
    } else if (r->kind == K_BLADE) {
        CHECK_EQ(test_get_blade_modifier(&tg, me), 1,
                 "%s: the debut grants exactly one blade", r->card_no);
    } else if (r->kind == K_DRAW1) {
        CHECK_EQ(tg.state.p[0].hand.n, hand_before0 + 1,
                 "%s: the debut draws one card", r->card_no);
        CHECK_EQ(tg.state.p[0].deck.n, deck_before - 1,
                 "%s: and it came off the deck", r->card_no);
    } else if (r->kind == K_OPP_DRAW1 || r->kind == K_OPP_DRAW2) {
        int n = (r->kind == K_OPP_DRAW2) ? 2 : 1;
        CHECK_EQ(tg.state.p[1].hand.n, n,
                 "%s: the OPPONENT draws %d", r->card_no, n);
        CHECK_EQ(tg.state.p[0].hand.n, hand_before0,
                 "%s: my hand is untouched", r->card_no);
        CHECK_EQ(tg.state.p[0].deck.n, deck_before,
                 "%s: and my deck is untouched", r->card_no);
    }
}

#define ROW_FN(n) \
    static void case_row_##n(void) { case_debut_simple(n); }
ROW_FN(0) ROW_FN(1) ROW_FN(2) ROW_FN(3) ROW_FN(4) ROW_FN(5) ROW_FN(6) ROW_FN(7) ROW_FN(8) ROW_FN(9)

static void (*const ROW_FNS[])(void) = {
    case_row_0, case_row_1, case_row_2, case_row_3, case_row_4,
    case_row_5, case_row_6, case_row_7, case_row_8, case_row_9,
};

int main(int argc, char **argv)
{
    setvbuf(stdout, NULL, _IOLBF, 0);
    setvbuf(stderr, NULL, _IOLBF, 0);
    signal(SIGSEGV, on_signal);
    signal(SIGBUS, on_signal);
    signal(SIGABRT, on_signal);

    if (pipe(g_pipe) != 0) {
        fprintf(stderr, "FAIL: could not create the child-report pipe\n");
        return 1;
    }
    if (load_card_db() != 0) {
        fprintf(stderr, "FAIL: could not load the card database\n");
        return 1;
    }

    only_case = (argc > 1) ? argv[1] : NULL;
    printf("==== test_ability_coverage_debut_simple (%d rows) ====\n", N_ROWS);

    for (int i = 0; i < N_ROWS; i++) {
        char name[96];
        snprintf(name, sizeof name, "row_%02d", i);
        run(name, ROW_FNS[i]);
    }

    printf("\n==== debut_simple: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
