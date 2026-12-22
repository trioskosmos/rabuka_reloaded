/* test_ability_coverage_live_start_blades.c
 *
 * COVERAGE suite for the 12-card ライブ開始時 family
 *
 *     {{live_start}}{{E}}支払ってもよい：ライブ終了時まで、ブレードを2つ得る。
 *
 * RUST CLUSTER
 *   engine/tests/test_modules/effects/gain/blades/live_start/
 *     live_start_optional_energy_self_blades_test.rs
 *       -- the C twin of this case is test_parity_blades_live_start.c's
 *          b_optional_energy_declined_and_paid (B14), which drives the same
 *          printed text on PL!HS-PR-018-PR.
 *
 * Every row is driven on its OWN card. The case is the DECLINED-vs-PAID twin:
 * declining must grant NOTHING (a pay-gate that always pays is caught only by
 * the declined half), paying must grant exactly two blades AND spend exactly
 * one energy. Both halves run on the same board.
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_live_start_blades\n"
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

static TestGame tg;   /* ~1 MB: static. One slot; cases run in separate forks. */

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

/* ── trigger keyword, byte exact (src/ability/triggers.c) ──────────────── */
/* ライブ開始時 */
#define TRIG_LIVE_START \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE9\x96\x8B\xE5\xA7\x8B\xE6\x99\x82"

/* ── modifiers ─────────────────────────────────────────────────────────── */

static int blade(TestGame *g, int cid) { return test_get_blade_modifier(g, cid); }
static int energy_active(TestGame *g) { return rb_energy_active_count(&g->state.p[0]); }

static void fill_decks_append(TestGame *g, int filler, int n)
{
    for (int pl = 0; pl < 2; pl++) {
        RbPlayer *P = &g->state.p[pl];
        for (int i = 0; i < n && P->deck.n < RB_MAX_ZONE; i++)
            P->deck.cards[P->deck.n++] = filler;
    }
}

/* ── choice answering (mirrors the Rust drains named per helper) ───────── */

#define BL_SKIP   (-1)
#define BL_ACCEPT (0)

/* skip_optional_card_and_target_choices (live_start_optional_energy_self_
 * blades_test.rs): decline every skippable gate, accept a SelectTarget.
 * A SelectAutoAbility is DECLINED here (select_indices(&[])) -- that is the
 * whole difference from the paid drain: the ability is not used at all. */
static void drain_decline_optional(TestGame *g)
{
    int guard = 0;
    while (test_has_pending_choice(g) && guard++ < 30) {
        const RbChoice *c = rb_get_pending_choice(&g->state);
        int idx;
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_AUTO_ABILITY) idx = BL_SKIP;
        else if (c->kind == RB_CHOICE_SELECT_CARD && c->allow_skip) idx = BL_SKIP;
        else if (c->kind == RB_CHOICE_SELECT_TARGET && c->allow_skip) idx = BL_ACCEPT;
        else break;
        rb_resume_with_choice(&g->state, idx);
        if (getenv("RB_COV_DEBUG"))
            fprintf(stderr, "[DRAIN_DECLINE] kind=%d allow_skip=%d idx=%d\n",
                    c ? (int)c->kind : -1, c ? c->allow_skip : -1, idx);
    }
}

/* pay_optional_costs_selecting_last_hand_card: proceed with the auto ability,
 * accept the cost, take the last hand card for a hand SelectCard.
 * (test_parity_blades_live_start.c:234-253) */
static void drain_pay_costs(TestGame *g)
{
    int guard = 0;
    while (test_has_pending_choice(g) && guard++ < 30) {
        const RbChoice *c = rb_get_pending_choice(&g->state);
        int idx;
        if (c && c->kind == RB_CHOICE_SELECT_AUTO_ABILITY) {
            idx = BL_ACCEPT;
        } else if (c && c->kind == RB_CHOICE_SELECT_CARD) {
            /* A hand-zone pick takes the last hand card (the peer's rule); any
             * other SelectCard is the ENERGY to pay with, so take index 0. */
            if (c->zone[0] && !strcmp(c->zone, "hand")) {
                idx = g->state.p[0].hand.n - 1;
                if (idx < 0) return;
            } else {
                idx = 0;
            }
        } else if (c && c->kind == RB_CHOICE_SELECT_TARGET) {
            /* Rust handle_optional_cost_payment (handlers.rs:2378):
             *   if selected == "skip_optional_cost" || selected == "0" { skip }
             * so on this gate index 0 is the DECLINE and 1 is the PAY. Other
             * SelectTarget prompts keep their accept-at-0 convention. */
            idx = (c->target[0] && strstr(c->target, "pay_optional")) ? 1 : BL_ACCEPT;
        } else {
            idx = BL_SKIP;
        }
        rb_resume_with_choice(&g->state, idx);
        if (getenv("RB_COV_DEBUG"))
            fprintf(stderr, "[DRAIN_PAY] kind=%d allow_skip=%d idx=%d\n",
                    c ? (int)c->kind : -1, c ? c->allow_skip : -1, idx);
    }
}

/* ── the family ─────────────────────────────────────────────────────────── */

static const char *const ROWS[] = {
    "PL!-bp4-010-N",
    "PL!-bp8-018-N",
    "PL!HS-cl1-005-CL",
    "PL!N-bp4-013-N",
    "PL!N-sd2-004-SD2",
    "PL!N-sd2-008-SD2",
    "PL!S-pb1-016-N",
    "PL!S-pb1-017-N",
    "PL!SP-bp1-006-P",
    "PL!SP-bp2-019-N",
    "PL!SP-bp2-022-N",
    "PL!SP-pb2-040-N",
};
#define N_ROWS ((int)(sizeof ROWS / sizeof ROWS[0]))

/* The printed text grants two blades. */
#define EXPECTED_BLADES 2

static void case_live_start_blades(int row)
{
    const char *no = ROWS[row];

    /* ── half 1: DECLINED ─────────────────────────────────────────────── */
    /* Driving mirrors the peer b_optional_energy_declined_and_paid
     * (test_parity_blades_live_start.c:1766-1795) and the Rust
     * live_start_optional_energy_self_blades_test.rs: walk the phase machine
     * to the live-card-set window and answer as it arrives -- firing the
     * ability by hand in MAIN is not the same path. */
    test_game_new(&tg);
    int me = mid(&tg, no);
    if (!pin_id(me, no)) return;
    fill_decks_append(&tg, mid(&tg, "PL!-sd1-010-SD"), 20);
    tg.state.p[0].stage[1] = me;
    test_recalc(&tg);
    test_give_energy(&tg, 15);
    int e_before = energy_active(&tg);
    for (int i = 0; i < 5; i++) test_pass(&tg);
    for (int i = 0; i < 3; i++) {
        test_pass(&tg);
        drain_decline_optional(&tg);
    }

    CHECK_EQ(blade(&tg, me), 0,
             "%s: declining 「E 支払ってもよい」 grants no blade at all", no);
    CHECK_EQ(energy_active(&tg), e_before,
             "%s: declining spends no energy", no);

    /* ── half 2: PAID, same board ─────────────────────────────────────── */
    test_game_new(&tg);
    me = mid(&tg, no);
    if (!pin_id(me, no)) return;
    fill_decks_append(&tg, mid(&tg, "PL!-sd1-010-SD"), 20);
    tg.state.p[0].stage[1] = me;
    test_recalc(&tg);
    test_give_energy(&tg, 15);
    e_before = energy_active(&tg);
    for (int i = 0; i < 7; i++) {
        test_pass(&tg);
        drain_pay_costs(&tg);
    }

    CHECK_EQ(blade(&tg, me), EXPECTED_BLADES,
             "%s: paying E grants exactly two blades", no);
    CHECK_EQ(energy_active(&tg), e_before - 1,
             "%s: paying E spends exactly one energy", no);
}

#define ROW_FN(n) \
    static void case_row_##n(void) { case_live_start_blades(n); }
ROW_FN(0)  ROW_FN(1)  ROW_FN(2)  ROW_FN(3)  ROW_FN(4)  ROW_FN(5)
ROW_FN(6)  ROW_FN(7)  ROW_FN(8)  ROW_FN(9)  ROW_FN(10) ROW_FN(11)

static void (*const ROW_FNS[])(void) = {
    case_row_0, case_row_1, case_row_2,  case_row_3,
    case_row_4, case_row_5, case_row_6,  case_row_7,
    case_row_8, case_row_9, case_row_10, case_row_11,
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
    printf("==== test_ability_coverage_live_start_blades (%d rows) ====\n",
           N_ROWS);

    for (int i = 0; i < N_ROWS; i++) {
        char name[96];
        snprintf(name, sizeof name, "row_%02d", i);
        run(name, ROW_FNS[i]);
    }

    printf("\n==== live_start_blades: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
