/* test_ability_coverage_look2_reorder.c
 *
 * COVERAGE suite for the debut "look at the top 2, put any number back on top
 * in any order, discard the rest" family:
 *
 *     {{toujyou}}このメンバーをウェイトにしてもよい：
 *     自分のデッキの上からカードを2枚見る。その中から好きな枚数を好きな順番で
 *     デッキの上に置き、残りを控え室に置く。
 *
 * and its cost-free twin (PL!HS-pb1-024-N, no wait cost).
 *
 * RUST CLUSTER
 *   engine/tests/test_modules/effects/look_select/reorder_top/
 *   debut_optional_wait_look_two_reorder_test.rs
 *   (the same ability on PL!-bp3-014-PR / PL!-bp3-017-N / PL!-bp3-018-N; the
 *   rows here are the cards that Rust test's header lists as sharing it but
 *   which no C test names).
 *
 * Each row asserts the OBSERVABLE outcome, not the prompt:
 *   * ACCEPT: the member is WAITED (the cost), the chosen looked card is on
 *     the deck top and the unchosen one is in the waitroom;
 *   * DECLINE: the member is NOT waited -- the optional cost is a real gate.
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_look2_reorder\n"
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

static int bag_has(const RbBag *b, int cid)
{
    for (int i = 0; i < b->n; i++) if (b->cards[i] == cid) return 1;
    return 0;
}

static void fill_decks_append(TestGame *g, int filler, int n)
{
    for (int pl = 0; pl < 2; pl++) {
        RbPlayer *P = &g->state.p[pl];
        for (int i = 0; i < n && P->deck.n < RB_MAX_ZONE; i++)
            P->deck.cards[P->deck.n++] = filler;
    }
}

/* ── trigger keyword, byte exact ───────────────────────────────────────── */
/* 登場 */
#define TRIG_DEBUT \
    "\xE7\x99\xBB\xE5\xA0\xB4"

/* ── prompts ───────────────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

/* Declines every skippable gate and takes the first option of anything that
 * is not skippable (Rust drain_choices: decline what can be declined). */
static int drain_decline(TestGame *g, int guard_max)
{
    int guard = 0;
    while (pending(g) && guard++ < guard_max) {
        const RbChoice *c = rb_get_pending_choice(&g->state);
        if (!c) break;
        if (getenv("RB_COV_DEBUG"))
            fprintf(stderr, "[DRAIN_DECLINE] kind=%d target='%s' zone='%s' "
                            "allow_skip=%d\n",
                    (int)c->kind, c->target[0] ? c->target : "",
                    c->zone[0] ? c->zone : "", c->allow_skip);
        rb_resume_with_choice(&g->state, -1);
    }
    return guard;
}

static const char *orientation_of(TestGame *g, int cid)
{
    return rb_mods_get_orientation(&g->state.mods, cid);
}

/* NULL-safe: a member with no orientation modifier must read as "not wait",
 * never crash the suite (rb_mods_get_orientation returns NULL for none). */
static int is_waited(TestGame *g, int cid)
{
    const char *o = orientation_of(g, cid);
    return o && !strcmp(o, "wait");
}

/* ══════════════════════════════════════════════════════════════════════════
 * SECTION 1 -- debut optional wait self -> look 2, reorder top, discard rest
 * ════════════════════════════════════════════════════════════════════════ */

static const char *const ROWS_S1[] = {
    "PL!HS-bp8-015-N",
    "PL!N-bp4-016-N",
    "PL!S-bp6-018-N",
};
#define N_ROWS_S1 ((int)(sizeof ROWS_S1 / sizeof ROWS_S1[0]))

/* The no-cost twin: same look 2 / reorder / discard effect without the wait. */
static const char *const ROWS_S1_NC[] = {
    "PL!HS-pb1-024-N",
};
#define N_ROWS_S1_NC ((int)(sizeof ROWS_S1_NC / sizeof ROWS_S1_NC[0]))

#define LOOK_A "PL!-bp3-017-N"
#define LOOK_B "PL!-bp3-018-N"

/* One row: play the member, answer the optional wait cost (`accept`), then
 * keep the FIRST looked card on top and discard the second. */
static void case_s1_look2(int row, int accept, int has_cost)
{
    const char *no = has_cost ? ROWS_S1[row] : ROWS_S1_NC[row];
    test_game_new(&tg);

    int me = mid(&tg, no);
    if (!pin_id(me, no)) return;
    int a = mid(&tg, LOOK_A);
    if (!pin_id(a, LOOK_A)) return;
    int b = mid(&tg, LOOK_B);
    if (!pin_id(b, LOOK_B)) return;
    int filler = mid(&tg, "PL!-sd1-010-SD");
    if (filler < 0) return;

    fill_decks_append(&tg, filler, 10);
    /* The top two cards are the looked-at pool, in this order. */
    tg.state.p[0].deck.cards[0] = a;
    tg.state.p[0].deck.cards[1] = b;

    test_add_to_hand(&tg, me);
    test_give_energy(&tg, 20);
    test_recalc(&tg);

    CHECK(test_play_to_stage(&tg, me, 0), "%s is played to left", no);
    CHECK(pending(&tg), "%s: the debut ability raises a prompt", no);
    if (!pending(&tg)) return;

    if (has_cost) rb_resume_with_choice(&tg.state, accept ? 1 : 0);

    if (accept) {
        CHECK(pending(&tg), "%s: the look prompt follows the paid cost", no);
        if (!pending(&tg)) return;
        const int zero[1] = { 0 };
        rb_resume_with_choice_indices(&tg.state, zero, 1);
        drain_decline(&tg, 8);

        CHECK_EQ(is_waited(&tg, me), has_cost ? 1 : 0,
                 "%s: waiting is the COST, so it is paid only when printed", no);        CHECK_EQ(tg.state.p[0].deck.cards[0], a,
                 "%s: the chosen looked card is on the deck top", no);
        CHECK(bag_has(&tg.state.p[0].discard, b),
              "%s: the unchosen looked card is discarded", no);
        CHECK(!bag_has(&tg.state.p[0].discard, a),
              "%s: the kept card was NOT discarded", no);
    } else {
        drain_decline(&tg, 8);
        CHECK_EQ(is_waited(&tg, me), 0,
                 "%s: declining the optional cost does NOT wait this member", no);
    }
}

static void case_s1_row_0a(void) { case_s1_look2(0, 1, 1); }
static void case_s1_row_1a(void) { case_s1_look2(1, 1, 1); }
static void case_s1_row_2a(void) { case_s1_look2(2, 1, 1); }
static void case_s1_row_0d(void) { case_s1_look2(0, 0, 1); }
static void case_s1_row_1d(void) { case_s1_look2(1, 0, 1); }
static void case_s1_row_2d(void) { case_s1_look2(2, 0, 1); }
static void case_s1_nc_0(void)  { case_s1_look2(0, 1, 0); }

/* ══════════════════════════════════════════════════════════════════════════ */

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
    printf("==== test_ability_coverage_look2_reorder ====\n");

    printf("--- SECTION 1: debut look 2 / reorder top / discard rest ---\n");
    run("s1_row_00_accept", case_s1_row_0a);
    run("s1_row_01_accept", case_s1_row_1a);
    run("s1_row_02_accept", case_s1_row_2a);
    run("s1_row_00_decline", case_s1_row_0d);
    run("s1_row_01_decline", case_s1_row_1d);
    run("s1_row_02_decline", case_s1_row_2d);
    run("s1_nc_00", case_s1_nc_0);

    printf("\n==== look2_reorder: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
