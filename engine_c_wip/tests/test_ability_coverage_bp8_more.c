/* test_ability_coverage_bp8_more.c
 *
 * COVERAGE suite for PL!-bp8 (μ's, BP08) cards the existing
 * test_ability_coverage_bp8_{static,mixed}.c do not name. Every case drives
 * the card's own printed ability and asserts an observable outcome, with a
 * paired control that keeps the board and breaks ONE gate.
 *
 *   U1. PL!-bp8-006-P  起動 E E: put this card from the waitroom on the deck
 *                      bottom -> recover a 『μ's』 LIVE card from the waitroom.
 *                      (Activatable only while this card is in the waitroom.)
 *   U2. PL!-bp8-004-P  起動 [turn 1]: put 2 bladeless 『μ's』 member cards from
 *                      the waitroom under the deck -> this member's cost +2.
 *
 * RUST TWINS
 *   engine/tests/test_modules/rules/bp08_sections/maki_test.rs:48-158
 *   engine/tests/test_modules/rules/ver109_bp08_wave10_first_test.rs:474-553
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_bp8_more\n"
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

static int bag_has(const RbBag *b, int cid)
{
    for (int i = 0; i < b->n; i++) if (b->cards[i] == cid) return 1;
    return 0;
}

static int hand_has(TestGame *g, int cid) { return bag_has(&g->state.p[0].hand, cid); }
static int disc_has(TestGame *g, int cid) { return bag_has(&g->state.p[0].discard, cid); }

static int deck_has(TestGame *g, int cid)
{
    return bag_has(&g->state.p[0].deck, cid);
}

/* ── prompts ───────────────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

static void pick(TestGame *g, int idx)
{
    if (!pending(g)) return;
    const int one[1] = { idx };
    rb_resume_with_choice_indices(&g->state, one, 1);
}

static void pick_n(TestGame *g, const int *idx, int n)
{
    if (!pending(g)) return;
    rb_resume_with_choice_indices(&g->state, idx, n);
}

static void skip(TestGame *g)
{
    if (!pending(g)) return;
    rb_resume_with_choice_indices(&g->state, NULL, 0);
}

/* Answer every prompt: a 2-pick SelectCard takes both, SelectAutoAbility takes
 * its first option, anything else is skipped. */
static void drain_all(TestGame *g)
{
    int guard = 0;
    while (pending(g) && guard++ < 64) {
        const RbChoice *c = rb_get_pending_choice(&g->state);
        if (c && !strcmp(c->target, "order")) {
            /* 「好きな順番でデッキの下に置く」: the order prompt re-arms one card
             * at a time; take the first remaining card each step
             * (test_parity_search_reorder.c:2190-2200 answers it this way). */
            rb_resume_with_choice(&g->state, 0);
        } else if (c && c->kind == RB_CHOICE_SELECT_CARD && c->count == 2) {
            const int two[2] = { 0, 1 };
            pick_n(g, two, 2);
        } else if (c && c->kind == RB_CHOICE_SELECT_AUTO_ABILITY) {
            pick(g, 0);
        } else if (c && c->kind == RB_CHOICE_SELECT_CARD) {
            pick(g, 0);
        } else {
            skip(g);
        }
    }
}

/* ── U1. PL!-bp8-006-P -- waitroom self-cost recovers a μ's live ────────── */

#define U1_CARD "PL!-bp8-006-P"
#define U1_MUS_LIVE "PL!-bp3-020-L"   /* μ's live, score 2 */
#define U1_DOLL_LIVE "PL!HS-bp2-023-L" /* 蓮ノ空 live: not a μ's card */
#define U1_MUS_MEMBER "PL!-sd1-010-SD" /* μ's member: not a live card */

static void u1_activate(void)
{
    test_game_new(&tg);
    int maki = mid(&tg, U1_CARD);
    int mus = mid(&tg, U1_MUS_LIVE);
    int doll = mid(&tg, U1_DOLL_LIVE);
    int mem = mid(&tg, U1_MUS_MEMBER);
    if (!pin_id(maki, U1_CARD) || !pin_id(mus, U1_MUS_LIVE) ||
        !pin_id(doll, U1_DOLL_LIVE)) return;

    test_add_to_discard(&tg, maki);
    test_add_to_discard(&tg, doll);   /* the wrong type sits FIRST */
    test_add_to_discard(&tg, mus);
    test_add_to_discard(&tg, mem);
    test_give_energy(&tg, 4);
    int deck0 = tg.state.p[0].deck.n;

    int r = test_activate_ability(&tg, maki);
    CHECK_EQ(r, 1, "%s: the 起動 from the waitroom is accepted", U1_CARD);
    drain_all(&tg);

    CHECK_EQ(tg.state.p[0].deck.cards[tg.state.p[0].deck.n - 1], maki,
             "%s: the self-cost puts the activating card on the deck bottom",
             U1_CARD);
    CHECK(!disc_has(&tg, maki), "%s: and she leaves the waitroom", U1_CARD);
    CHECK(!hand_has(&tg, maki), "%s: never into the hand", U1_CARD);
    CHECK_EQ(tg.state.p[0].energy_active, 2,
             "%s: exactly two energy were paid out of four", U1_CARD);
    CHECK_EQ(tg.state.p[0].deck.n, deck0 + 1,
             "%s: only the self-cost went under the deck", U1_CARD);

    CHECK(hand_has(&tg, mus), "%s: the μ's live card is recovered", U1_CARD);
    CHECK(!disc_has(&tg, mus), "%s: and leaves the waitroom", U1_CARD);
    CHECK(!hand_has(&tg, doll),
          "%s: a 蓮ノ空 live card is NOT a μ's live card", U1_CARD);
    CHECK(disc_has(&tg, doll), "%s: it stays in the waitroom", U1_CARD);
    CHECK(!hand_has(&tg, mem), "%s: a member card is not a live card", U1_CARD);
}

static void u1_gate_from_hand(void)
{
    test_game_new(&tg);
    int maki = mid(&tg, U1_CARD);
    if (!pin_id(maki, U1_CARD)) return;
    test_add_to_hand(&tg, maki);
    test_give_energy(&tg, 4);

    int r = test_activate_ability(&tg, maki);
    CHECK_EQ(r, 0,
             "%s: 「このカードが控え室にある場合のみ起動できる」 - refused from hand",
             U1_CARD);
    CHECK(!pending(&tg),
          "%s: a refused activation leaves no prompt parked", U1_CARD);
    CHECK(hand_has(&tg, maki), "%s: the card did not move", U1_CARD);
}

/* ── U2. PL!-bp8-004-P -- 2 bladeless μ's members -> cost +2 ────────────── */

#define U2_CARD "PL!-bp8-004-P"
#define U2_MUS_NOBLADE "PL!-PR-001-PR"   /* μ's member, NO blade heart (cards.json) */
#define U2_MUS_BLADE   "PL!-PR-003-PR"   /* μ's member WITH blade heart (cards.json) */

static void u2_cost_up(int legal)
{
    test_game_new(&tg);
    int umi = mid(&tg, U2_CARD);
    int a = mid(&tg, U2_MUS_NOBLADE);
    int b = mid(&tg, legal ? U2_MUS_NOBLADE : U2_MUS_BLADE);
    if (!pin_id(umi, U2_CARD) || !pin_id(a, U2_MUS_NOBLADE) ||
        !pin_id(b, legal ? U2_MUS_NOBLADE : U2_MUS_BLADE)) return;

    tg.state.p[0].stage[1] = umi;
    tg.state.p[0].stage_wait[1] = 0;
    test_add_to_discard(&tg, a);
    test_add_to_discard(&tg, b);
    test_recalc(&tg);
    int deck0 = tg.state.p[0].deck.n;

    int r = test_activate_ability(&tg, umi);
    drain_all(&tg);

    if (!legal) {
        CHECK_EQ(r, 0,
                 "%s: a blade-heart μ's member is not a legal cost", U2_CARD);
        CHECK(!pending(&tg),
                 "%s: an unpayable exact cost offers no shortfall selection",
                 U2_CARD);
        CHECK_EQ(test_get_cost_modifier(&tg, umi), 0,
                 "%s: the +2 is gated on the full cost", U2_CARD);
        CHECK(disc_has(&tg, a) && disc_has(&tg, b),
                 "%s: a refused activation leaves both cards alone", U2_CARD);
        CHECK_EQ(tg.state.p[0].deck.n, deck0, "%s: nothing moved", U2_CARD);
        return;
    }

    CHECK_EQ(r, 1, "%s: the 起動 is accepted", U2_CARD);
    CHECK_EQ(test_get_cost_modifier(&tg, umi), 2,
             "%s: 「このメンバーのコストを＋２する」", U2_CARD);

    CHECK(!disc_has(&tg, a) && !disc_has(&tg, b),
             "%s: both cost cards left the waitroom", U2_CARD);
    CHECK(deck_has(&tg, a) && deck_has(&tg, b),
             "%s: both cost cards reached the deck bottom", U2_CARD);
    CHECK_EQ(tg.state.p[0].deck.n, deck0 + 2,
             "%s: exactly two cards moved", U2_CARD);
}

/* ── case table ───────────────────────────────────────────────────────── */

static void case_u1(void) { u1_activate(); }
static void case_u1_gate(void) { u1_gate_from_hand(); }
static void case_u2_ok(void) { u2_cost_up(1); }
static void case_u2_bad(void) { u2_cost_up(0); }

struct Case { const char *name; void (*fn)(void); };
static const struct Case CASES[] = {
    { "u1_bp8_006_recover",     case_u1 },
    { "u1_bp8_006_gate_hand",    case_u1_gate },
    { "u2_bp8_004_cost_up",      case_u2_ok },
    { "u2_bp8_004_blade_refuse", case_u2_bad },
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
    printf("==== test_ability_coverage_bp8_more (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) run(CASES[i].name, CASES[i].fn);

    printf("\n==== bp8_more: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
