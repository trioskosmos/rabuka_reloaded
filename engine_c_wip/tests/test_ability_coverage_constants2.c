/* test_ability_coverage_constants2.c
 *
 * COVERAGE suite: the second wave of 常時 (constant) abilities, each ported
 * from its Rust twin so the assertions are the twin's, not invented here.
 *
 *   A. PL!-pb2-020-N  自分の成功ライブカード置き場にあるカードのスコアの合計が
 *                     ９以上であるかぎり、heart01 heart03 を得る。
 *      Twin: engine/tests/test_modules/effects/gain/hearts/constants/
 *            pb2_success_score_sum_nine_constant_hearts_pl_pb2_020_n_test.rs
 *      The gate is the score SUM (nine score-0 lives do NOT cross it).
 *   B. PL!-pb2-023-N  自分の成功ライブカード置き場にカードがないかぎり、
 *                     ブレードを得る。
 *      Twin: .../gain/blades/constants/
 *            pb2_empty_success_zone_constant_blade_pl_pb2_023_n_test.rs
 *      A NEGATED location gate: the bonus lapses the moment a card arrives.
 *   C. PL!S-PR-039-PR 自分と相手の成功ライブカード置き場にカードが合計4枚以上
 *                     あるかぎり、ブレードを2つ得る。
 *      Twin: .../gain/blades/constants/combined_success_zone_constant_blade_test.rs
 *      BOTH seats' zones count, and the gate is the CARD COUNT.
 *   D. PL!HS-PR-044-PR 自分のステージにコスト13以上のメンバーがいるかぎり、
 *                     このメンバーが元々持つブレードの数は3つになる。
 *      Twin: .../gain/blades/constants/hs_pr044_blade_count_set_test.rs
 *      Printed blade 1 -> the constant appears as a +2 modifier, self-scoped.
 *   E. PL!N-PR-020-PR 自分のステージにいるメンバーがちょうど2人であるかぎり、
 *                     heart05とブレードを得る。
 *      Twin: engine/tests/test_modules/abilities/per_card/
 *            promo_and_bp_edges_test.rs::pr020_gains_heart05_and_blade_only_at_two_or_more_members
 *
 * Every row asserts a NEGATIVE control and its POSITIVE control on the SAME
 * board: a constant that never fires reads exactly like one that is correctly
 * gated.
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_constants2\n"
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

/* ── the family ─────────────────────────────────────────────────────────── */

#define K_PB2_020   0   /* success score sum >= 9 -> heart01 + heart03      */
#define K_PB2_023   1   /* empty success zone    -> blade                 */
#define K_SPR039    2   /* combined success count >= 4 -> 2 blades          */
#define K_HSPR044   3   /* cost>=13 member on stage -> blade count 3        */
#define K_NPR020    4   /* exactly 2 stage members -> heart05 + blade       */
#define K_AZALEA10  5   /* AZALEA heart04 total >= 10 -> 2 blades           */
#define K_EXACT7    6   /* exactly 7 energy -> 2 blades                     */

typedef struct { const char *card_no; int kind; } Row;

static const Row ROWS[] = {
    { "PL!-pb2-020-N",   K_PB2_020 },
    { "PL!-pb2-023-N",   K_PB2_023 },
    { "PL!S-PR-039-PR",  K_SPR039  },
    { "PL!HS-PR-044-PR", K_HSPR044 },
    { "PL!N-PR-020-PR",  K_NPR020  },
    { "PL!S-pb2-021-N",  K_AZALEA10 },
    { "PL!SP-PR-025-PR", K_EXACT7  },
};
#define N_ROWS ((int)(sizeof ROWS / sizeof ROWS[0]))

#define LIVE9  "PL!S-pb1-023-L"  /* score 9 (the Rust twin's LIVE9)         */
#define LIVE0  "PL!-bp3-019-L"   /* score 0 -- many of these are still 0    */
#define FILLER "PL!-sd1-010-SD"  /* deck filler / cheap stage-mate          */
#define COST15 "PL!-sd1-009-SD"  /* cost 15 member (the Rust twin's cost 15) */

#define H01 1
#define H03 3
#define H04 4
#define H05 5
#define H06 6

static int blade(TestGame *g, int cid) { return test_get_blade_modifier(g, cid); }

static void case_constant(int row)
{
    const Row *r = &ROWS[row];
    test_game_new(&tg);

    int me = mid(&tg, r->card_no);
    if (!pin_id(me, r->card_no)) return;
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    test_recalc(&tg);

    if (r->kind == K_PB2_020) {
        CHECK_EQ(test_get_heart_modifier(&tg, me, H01), 0,
                 "%s: empty success zone -> no heart01", r->card_no);
        int live9 = mid(&tg, LIVE9);
        if (!pin_id(live9, LIVE9)) return;
        test_add_to_success(&tg, live9);
        test_recalc(&tg);
        CHECK_EQ(test_get_heart_modifier(&tg, me, H01), 1,
                 "%s: score sum 9 -> heart01", r->card_no);
        CHECK_EQ(test_get_heart_modifier(&tg, me, H03), 1,
                 "%s: score sum 9 -> heart03", r->card_no);
        CHECK_EQ(test_get_heart_modifier(&tg, me, H06), 0,
                 "%s: no collateral heart06", r->card_no);
        /* The gate is the SUM, not the card count: nine score-0 lives. */
        tg.state.p[0].success.n = 0;
        for (int i = 0; i < 9; i++) {
            int z = mid(&tg, LIVE0);
            if (z < 0) return;
            test_add_to_success(&tg, z);
        }
        test_recalc(&tg);
        CHECK_EQ(test_get_heart_modifier(&tg, me, H01), 0,
                 "%s: nine score-0 lives are still a sum of 0", r->card_no);
        /* かぎり: the bonus lapses when the sum drops. */
        tg.state.p[0].success.n = 0;
        test_recalc(&tg);
        CHECK_EQ(test_get_heart_modifier(&tg, me, H03), 0,
                 "%s: emptied zone drops the constant", r->card_no);
    } else if (r->kind == K_PB2_023) {
        CHECK_EQ(blade(&tg, me), 1,
                 "%s: empty success zone grants one blade", r->card_no);
        /* The condition's card_type is live_card, so the card that breaks the
         * empty gate must BE one -- a member in the success zone is not what
         * the printed text counts (PL!-pb2-023-N, abilities.json). */
        int live = mid(&tg, LIVE0);
        if (live < 0) return;
        test_add_to_success(&tg, live);
        test_recalc(&tg);
        CHECK_EQ(blade(&tg, me), 0,
                 "%s: one card breaks カードがない", r->card_no);
        tg.state.p[0].success.n = 0;
        test_recalc(&tg);
        CHECK_EQ(blade(&tg, me), 1,
                 "%s: emptying the zone restores the blade", r->card_no);
        /* The OPPONENT's zone is not 自分の. */
        int opp = mid(&tg, LIVE0);
        if (opp < 0) return;
        test_add_to_opp_success(&tg, opp);
        test_recalc(&tg);
        CHECK_EQ(blade(&tg, me), 1,
                 "%s: opponent's success card does not break the gate",
                 r->card_no);
    } else if (r->kind == K_SPR039) {
        int a = mid(&tg, FILLER);
        int b = mid(&tg, FILLER);
        if (a < 0 || b < 0) return;
        test_add_to_success(&tg, a);
        test_add_to_opp_success(&tg, b);
        test_recalc(&tg);
        CHECK_EQ(blade(&tg, me), 0,
                 "%s: combined 2 cards -> no blades", r->card_no);
        int c = mid(&tg, FILLER);
        int d = mid(&tg, FILLER);
        if (c < 0 || d < 0) return;
        test_add_to_success(&tg, c);
        test_add_to_opp_success(&tg, d);
        test_recalc(&tg);
        CHECK_EQ(blade(&tg, me), 2,
                 "%s: combined 4 cards -> two blades", r->card_no);
        /* The gate is the CARD COUNT, not the score: score-0 lives count. */
        tg.state.p[0].success.n = 0;
        tg.state.p[1].success.n = 0;
        for (int i = 0; i < 4; i++) {
            int z = mid(&tg, LIVE0);
            if (z < 0) return;
            if (i < 2) test_add_to_success(&tg, z);
            else       test_add_to_opp_success(&tg, z);
        }
        test_recalc(&tg);
        CHECK_EQ(blade(&tg, me), 2,
                 "%s: four score-0 lives still satisfy the count", r->card_no);
    } else if (r->kind == K_HSPR044) {
        CHECK_EQ(blade(&tg, me), 0,
                 "%s: nobody cost>=13 -> printed blade only", r->card_no);
        int big = mid(&tg, COST15);
        if (!pin_id(big, COST15)) return;
        tg.state.p[0].stage[0] = big;
        test_recalc(&tg);
        CHECK_EQ(blade(&tg, me), 2,
                 "%s: cost-15 on stage -> blade count set to 3 (1 -> +2)",
                 r->card_no);
        CHECK_EQ(blade(&tg, big), 0,
                 "%s: the set is self-scoped", r->card_no);
        tg.state.p[0].stage[0] = RB_EMPTY_SLOT;
        test_recalc(&tg);
        CHECK_EQ(blade(&tg, me), 0,
                 "%s: いるかぎり -- the set revokes when the member leaves",
                 r->card_no);
    } else if (r->kind == K_NPR020) {
        /* Exactly two stage members. */
        CHECK_EQ(test_get_heart_modifier(&tg, me, H05), 0,
                 "%s: one member -> no heart05", r->card_no);
        CHECK_EQ(blade(&tg, me), 0,
                 "%s: one member -> no blade", r->card_no);
        int ally = mid(&tg, FILLER);
        if (ally < 0) return;
        tg.state.p[0].stage[0] = ally;
        test_recalc(&tg);
        CHECK_EQ(test_get_heart_modifier(&tg, me, H05), 1,
                 "%s: two members -> heart05", r->card_no);
        CHECK_EQ(blade(&tg, me), 1,
                 "%s: two members -> one blade", r->card_no);
        int third = mid(&tg, FILLER);
        if (third < 0) return;
        tg.state.p[0].stage[2] = third;
        test_recalc(&tg);
        CHECK_EQ(test_get_heart_modifier(&tg, me, H05), 0,
                 "%s: ちょうど2人 -- a third member lapses the constant",
                 r->card_no);
        CHECK_EQ(blade(&tg, me), 0,
                 "%s: ちょうど2人 -- a third member lapses the blade",
                 r->card_no);
    } else if (r->kind == K_AZALEA10) {
        /* AZALEA heart04 total. Rust twin:
           engine/tests/test_modules/effects/gain/blades/constants/
           kanan_pb2_021_azalea_heart04_ten_blades_test.rs
           Kanan heart04 1 + Dia 5 + Hana 3 = 9 printed: the threshold needs a
           gained heart, and the かぎり lapses when Hana leaves. */
        int dia = mid(&tg, "PL!S-pb2-013-P\xEF\xBC\x8B");
        int hana = mid(&tg, "PL!S-pb2-016-P\xEF\xBC\x8B");
        if (dia < 0 || hana < 0) return;
        tg.state.p[0].stage[0] = dia;
        tg.state.p[0].stage[2] = hana;
        test_recalc(&tg);
        CHECK_EQ(blade(&tg, me), 0,
                 "%s: printed heart04 total 9 < 10 -> no blades", r->card_no);
        rb_mods_add_heart(&tg.state.mods, me, H04, 1);
        test_recalc(&tg);
        CHECK_EQ(blade(&tg, me), 2,
                 "%s: heart04 total 10 -> two blades", r->card_no);
        tg.state.p[0].stage[2] = RB_EMPTY_SLOT;
        test_recalc(&tg);
        CHECK_EQ(blade(&tg, me), 0,
                 "%s: かぎり -- dropping below 10 lapses the blades", r->card_no);
    } else {
        /* Exactly seven energy. 「ちょうど7枚」 is an EQUALITY gate: 6 and 8
           both grant nothing. No Rust twin file exists for this printing; the
           printed text is the specification and the constant scan is the
           generic one cited throughout this suite. */
        test_give_energy(&tg, 6);
        test_recalc(&tg);
        CHECK_EQ(blade(&tg, me), 0,
                 "%s: 6 energy -> no blades", r->card_no);
        test_give_energy(&tg, 1);
        test_recalc(&tg);
        CHECK_EQ(blade(&tg, me), 2,
                 "%s: exactly 7 energy -> two blades", r->card_no);
        test_give_energy(&tg, 1);
        test_recalc(&tg);
        CHECK_EQ(blade(&tg, me), 0,
                 "%s: 8 energy -> ちょうど7 is no longer true", r->card_no);
    }
}

#define ROW_FN(n) \
    static void case_row_##n(void) { case_constant(n); }
ROW_FN(0) ROW_FN(1) ROW_FN(2) ROW_FN(3) ROW_FN(4) ROW_FN(5) ROW_FN(6)

static void (*const ROW_FNS[])(void) = {
    case_row_0, case_row_1, case_row_2, case_row_3, case_row_4, case_row_5,
    case_row_6,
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
    printf("==== test_ability_coverage_constants2 (%d rows) ====\n", N_ROWS);

    for (int i = 0; i < N_ROWS; i++) {
        char name[96];
        snprintf(name, sizeof name, "row_%02d", i);
        run(name, ROW_FNS[i]);
    }

    printf("\n==== constants2: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
