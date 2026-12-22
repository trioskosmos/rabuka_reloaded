/* test_ability_coverage_hs_singles.c
 *
 * COVERAGE suite for PL!HS (蓮ノ空) singles that no other C test names.
 * Every case drives the card's own printed ability and asserts an observable
 * outcome; every negative keeps the board and breaks ONE gate.
 *
 *   K1. PL!HS-PR-043-PR  ライブ開始時: may put 2 member cards from the discard
 *                       under the deck; if their heart total is >= 12, gain
 *                       3 blades until live end.
 *
 * RUST TWINS
 *   engine/src/ability/condition/location.rs:493-521 (the deck + moved-batch
 *     heart-total gate this card prints)
 *   engine/tests/test_modules/abilities/new_pr_cards/promo_pr_abilities_test.rs:200-238
 *     (the same gate driven on PL!N-PR-037)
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_hs_singles\n"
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

static int printed_heart_total(int cid)
{
    Card c;
    int v = -1;
    if (cid >= 0 && rb_decode_card_by_index((uint32_t)cid, &c)) {
        v = 0;
        for (int h = 0; h < c.num_base && h < c.n_hearts; h++)
            v += c.heart_count[h];
        rb_free_card(&c);
    }
    return v;
}

/* ── prompts ───────────────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

static const RbChoice *choice(TestGame *g) { return rb_get_pending_choice(&g->state); }

/* ライブ開始時 */
#define TRIG_LIVE_START \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE9\x96\x8B\xE5\xA7\x8B\xE6\x99\x82"

/* ── K1. PL!HS-PR-043-PR -- deck-bottom heart total ────────────────────── */

#define K1_CARD "PL!HS-PR-043-PR"
#define K1_SIX  "PL!-sd1-009-SD"   /* 6 hearts */
#define K1_TWO  "PL!-sd1-010-SD"   /* 2 hearts */

static void k1_live_start(int big)
{
    test_game_new(&tg);
    int me = mid(&tg, K1_CARD);
    int six = mid(&tg, K1_SIX);
    int six2 = mid(&tg, K1_SIX);
    int two = mid(&tg, K1_TWO);
    if (!pin_id(me, K1_CARD) || !pin_id(six, K1_SIX) ||
        !pin_id(six2, K1_SIX) || !pin_id(two, K1_TWO)) return;

    CHECK_EQ(printed_heart_total(six), 6, "fixture: K1_SIX prints 6 hearts");
    CHECK_EQ(printed_heart_total(two), 2, "fixture: K1_TWO prints 2 hearts");

    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    test_add_to_discard(&tg, six);
    test_add_to_discard(&tg, big ? six2 : two);
    test_recalc(&tg);
    int deck0 = tg.state.p[0].deck.n;

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START),
          "%s: the ライブ開始時 ability is queued", K1_CARD);
    rb_process_pending_auto_abilities(&tg.state);

    int guard = 0;
    while (pending(&tg) && guard++ < 16) {
        const RbChoice *c = choice(&tg);
        if (c && c->kind == RB_CHOICE_SELECT_CARD) {
            const int two_idx[2] = { 0, 1 };
            rb_resume_with_choice_indices(&tg.state, two_idx, 2);
        } else {
            const int one[1] = { 1 };   /* accept the optional cost */
            rb_resume_with_choice_indices(&tg.state, one, 1);
        }
    }

    int expect = big ? 3 : 0;
    CHECK_EQ(test_get_blade_modifier(&tg, me), expect,
             "%s: heart total %d -> %d blade(s)",
             K1_CARD, big ? 12 : 8, expect);
    CHECK_EQ(tg.state.p[0].deck.n, deck0 + 2,
             "%s: both member cards went under the deck", K1_CARD);
}

/* ── case table ───────────────────────────────────────────────────────── */

static void case_k1_big(void)   { k1_live_start(1); }
static void case_k1_small(void) { k1_live_start(0); }

struct Case { const char *name; void (*fn)(void); };
static const struct Case CASES[] = {
    { "k1_pr_043_big",    case_k1_big },
    { "k1_pr_043_small",  case_k1_small },
};
#define N_CASES ((int)(sizeof CASES / sizeof CASES[0]))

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
    printf("==== test_ability_coverage_hs_singles (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) run(CASES[i].name, CASES[i].fn);

    printf("\n==== hs_singles: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
