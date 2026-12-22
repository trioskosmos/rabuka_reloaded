/* test_ability_coverage_cl1_more.c
 *
 * COVERAGE suite for the PL!S-cl1 (CL1) cards the existing
 * test_ability_coverage_cl1.c does not name. Each case drives the card's own
 * printed ability and asserts an observable outcome (orientation), with a
 * paired control that breaks ONE gate on the same board.
 *
 *   C1. PL!S-cl1-004-CL  自動 [センター][turn 1]: on yell, 2+ live cards among
 *                        the reveals -> wait one opponent member with <=4
 *                        original hearts.
 *
 * RUST TWIN
 *   effects/auto/s_cl1_004_center_yell_two_lives_wait_small_opponent_test.rs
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_cl1_more\n"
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

static TestGame tg;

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

/* ── trigger keywords, byte exact ──────────────────────────────────────── */
/* 自動 */
#define TRIG_AUTO \
    "\xE8\x87\xAA\xE5\x8B\x95"

/* ── prompts ───────────────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

static void answer_all_zero(TestGame *g, int guard_max)
{
    int guard = 0;
    while (pending(g) && guard++ < guard_max) {
        const RbChoice *c = rb_get_pending_choice(&g->state);
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_CARD) {
            const int zero[1] = { 0 };
            rb_resume_with_choice_indices(&g->state, zero, 1);
        } else {
            rb_resume_with_choice(&g->state, 0);
        }
    }
}

/* ── fixtures ──────────────────────────────────────────────────────────── */

#define LIVE  "PL!S-sd1-019-SD"  /* an Aqours live card */
#define SMALL "PL!-PR-001-PR"    /* base heart total 2 */
#define BIG   "LL-bp2-001-R\xEF\xBC\x8B" /* base heart total 6 */

static int is_wait(int cid)
{
    const char *o = rb_mods_get_orientation(&tg.state.mods, cid);
    return o && !strcmp(o, "wait");
}

/* ══════════════════════════════════════════════════════════════════════════
 * C1. PL!S-cl1-004-CL -- centre yell auto waits a <=4-heart opponent member
 *     twin: effects/auto/s_cl1_004_center_yell_two_lives_wait_small_opponent_test.rs
 * ════════════════════════════════════════════════════════════════════════ */
#define C1_CARD "PL!S-cl1-004-CL"

static int c1_setup(int centre, int lives)
{
    test_game_new(&tg);
    int me = mid(&tg, C1_CARD);
    int live = mid(&tg, LIVE);
    int small = mid(&tg, SMALL);
    int big = mid(&tg, BIG);
    if (!pin_id(me, C1_CARD)) return -1;
    tg.state.p[0].stage[centre ? 1 : 0] = me;
    tg.state.p[1].stage[1] = small;
    tg.state.p[1].stage[0] = big;
    for (int i = 0; i < lives; i++) rb_gsc_push_revealed_card(&tg.state, live);
    tg.state.yell_occurred = 1;
    test_recalc(&tg);
    return me;
}

static void case_c1_two_lives_waits_small(void)
{
    int me = c1_setup(1, 2);
    if (me < 0) return;
    int small = tg.state.p[1].stage[1];
    int big = tg.state.p[1].stage[0];
    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_AUTO),
          "%s: the yell 自動 ability is queued", C1_CARD);
    answer_all_zero(&tg, 10);
    CHECK(is_wait(small), "%s: the <=4-heart opponent member is waited", C1_CARD);
    CHECK(!is_wait(big), "%s: the 6-heart member is over the bound", C1_CARD);
}

static void case_c1_one_live_control(void)
{
    int me = c1_setup(1, 1);
    if (me < 0) return;
    int small = tg.state.p[1].stage[1];
    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_AUTO),
          "%s: the yell 自動 ability is queued", C1_CARD);
    answer_all_zero(&tg, 10);
    CHECK(!is_wait(small), "%s: one revealed live is below '2枚以上'", C1_CARD);
}

static void case_c1_off_centre_control(void)
{
    int me = c1_setup(0, 2);
    if (me < 0) return;
    int small = tg.state.p[1].stage[1];
    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_AUTO),
          "%s: the yell 自動 ability is queued", C1_CARD);
    answer_all_zero(&tg, 10);
    CHECK(!is_wait(small), "%s: [センター] gates the ability off-centre", C1_CARD);
}

/* ── registry ──────────────────────────────────────────────────────────── */

static void (*const CASE_FNS[])(void) = {
    case_c1_two_lives_waits_small,
    case_c1_one_live_control,
    case_c1_off_centre_control,
};
static const char *const CASE_NAMES[] = {
    "c1_004_two_lives_wait",
    "c1_004_one_live_control",
    "c1_004_off_centre_control",
};
#define N_CASES ((int)(sizeof CASE_FNS / sizeof CASE_FNS[0]))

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
    printf("==== test_ability_coverage_cl1_more (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) run(CASE_NAMES[i], CASE_FNS[i]);

    printf("\n==== cl1_more: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
