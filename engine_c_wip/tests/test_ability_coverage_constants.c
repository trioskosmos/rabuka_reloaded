/* test_ability_coverage_constants.c
 *
 * COVERAGE suite for 常時 (constant) abilities that grant a resource:
 *
 *   A. 「自分か相手のステージにコスト13以上のメンバーがいる場合、
 *       ブレードを2つ得る。」
 *   B. 「自分のエネルギーが相手より多いかぎり、heart06を得る。」
 *   C. 「自分と相手の成功ライブカード置き場にあるすべてのライブカードの
 *       スコアの合計が10以上であるかぎり、heart01を得る。」
 *
 * RUST CLUSTERS
 *   engine/tests/test_modules/effects/gain/hearts/constants/
 *     cross_side_success_score_sum_ten_pr_024_pr_034_pr_test.rs:29-197
 *       -- C: the opponent's success zone is part of the sum, and 9 alone is
 *          short of the threshold;
 *   engine/tests/test_modules/effects/gain/blades/... (the cost-13 pair)
 *   engine/tests/test_modules/effects/gain/hearts/...  (the energy pair)
 *
 * Every row asserts a NEGATIVE control and its POSITIVE control on the same
 * board, because a constant that never fires reads exactly like one that is
 * correctly gated.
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_constants\n"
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

/* ── modifiers ─────────────────────────────────────────────────────────── */

static int blade(TestGame *g, int cid) { return test_get_blade_modifier(g, cid); }
/* Heart colour goes straight into rb_mods_get_heart; 6 == heart06
 * (include/test_game.h:339-346, src/core/state.c:2002). */
#define H06 6
#define H01 1

/* ── the family ─────────────────────────────────────────────────────────── */

#define K_COST13   0   /* stage cost>=13 member present -> 2 blades       */
#define K_ENERGY   1   /* own energy > opponent's -> heart06               */
#define K_SUM10    2   /* cross-side success score sum >= 10 -> heart01    */

typedef struct { const char *card_no; int kind; } Row;

static const Row ROWS[] = {
    { "PL!S-PR-030-PR", K_COST13 },
    { "PL!S-PR-031-PR", K_COST13 },
    { "PL!SP-bp4-021-N", K_ENERGY },
    { "PL!SP-bp7-021-N", K_ENERGY },
    { "PL!-PR-024-PR", K_SUM10 },
    { "PL!N-PR-034-PR", K_SUM10 },
};
#define N_ROWS ((int)(sizeof ROWS / sizeof ROWS[0]))

#define COST13_MEMBER "PL!-bp3-001-P"   /* 南ことり, cost 13 (cards.json)  */
#define LIVE9         "PL!S-pb1-023-L"  /* score 9 (the Rust twin's LIVE9) */
#define LIVE1         "LL-bp5-001-L"    /* score 1 (the Rust twin's LIVE1) */

static void case_constant(int row)
{
    const Row *r = &ROWS[row];
    test_game_new(&tg);

    int me = mid(&tg, r->card_no);
    if (!pin_id(me, r->card_no)) return;
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    test_recalc(&tg);

    if (r->kind == K_COST13) {
        CHECK_EQ(blade(&tg, me), 0,
                 "%s: no cost>=13 member -> no blade", r->card_no);
        int big = mid(&tg, COST13_MEMBER);
        if (!pin_id(big, COST13_MEMBER)) return;
        /* On the OPPONENT's stage: the text says 自分か相手. */
        tg.state.p[1].stage[0] = big;
        test_recalc(&tg);
        CHECK_EQ(blade(&tg, me), 2,
                 "%s: an OPPONENT cost>=13 member counts -> two blades",
                 r->card_no);
    } else if (r->kind == K_ENERGY) {
        test_give_energy(&tg, 3);
        test_give_opp_energy(&tg, 3);
        test_recalc(&tg);
        CHECK_EQ(test_get_heart_modifier(&tg, me, H06), 0,
                 "%s: equal energy -> no heart06", r->card_no);
        test_give_energy(&tg, 2);
        test_recalc(&tg);
        CHECK_EQ(test_get_heart_modifier(&tg, me, H06), 1,
                 "%s: more energy than the opponent -> heart06", r->card_no);
    } else {
        int live9 = mid(&tg, LIVE9);
        if (!pin_id(live9, LIVE9)) return;
        test_add_to_success(&tg, live9);
        test_recalc(&tg);
        CHECK_EQ(test_get_heart_modifier(&tg, me, H01), 0,
                 "%s: my zone alone is 9 -- the threshold is 10", r->card_no);
        int live1 = mid(&tg, LIVE1);
        if (!pin_id(live1, LIVE1)) return;
        test_add_to_opp_success(&tg, live1);
        test_recalc(&tg);
        CHECK_EQ(test_get_heart_modifier(&tg, me, H01), 1,
                 "%s: the OPPONENT's zone completes 9 + 1", r->card_no);
        CHECK_EQ(test_get_heart_modifier(&tg, me, H06), 0,
                 "%s: and nothing leaks into heart06", r->card_no);
    }
}

#define ROW_FN(n) \
    static void case_row_##n(void) { case_constant(n); }
ROW_FN(0) ROW_FN(1) ROW_FN(2) ROW_FN(3) ROW_FN(4) ROW_FN(5)

static void (*const ROW_FNS[])(void) = {
    case_row_0, case_row_1, case_row_2, case_row_3, case_row_4, case_row_5,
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
    printf("==== test_ability_coverage_constants (%d rows) ====\n", N_ROWS);

    for (int i = 0; i < N_ROWS; i++) {
        char name[96];
        snprintf(name, sizeof name, "row_%02d", i);
        run(name, ROW_FNS[i]);
    }

    printf("\n==== constants: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
