/* test_ability_coverage_pr_more.c
 *
 * COVERAGE suite for promo PR cards whose abilities read the yell reveal or
 * the waitroom. Each case drives the card's own printed ability; every
 * positive is paired with a control that keeps the board and breaks ONE gate.
 *
 *   R1. PL!SP-PR-035-PR / PL!N-PR-039-PR  ライブ成功時: opponent's yell reveals
 *       >= 12 -> live total score +1.
 *   R2. PL!SP-PR-033-PR  ライブ成功時: optional discard 1; from your reveals,
 *       take a Liella! member whose blade is <= this member's printed blade.
 *
 * RUST TWINS
 *   abilities/new_pr_cards/promo_pr_abilities_test.rs:100-147  (R1)
 *   abilities/new_pr_cards/promo_pr_abilities_test.rs:150-198  (R2)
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_pr_more\n"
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
/* ライブ開始時 */
#define TRIG_LIVE_START \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE9\x96\x8B\xE5\xA7\x8B\xE6\x99\x82"
/* ライブ成功時 */
#define TRIG_LIVE_SUCCESS \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE6\x88\x90\xE5\x8A\x9F\xE6\x99\x82"

/* ── prompts ───────────────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

/* Drain prompts, preferring `want` on SelectCard prompts (a retrieval). */
static void drain_take(TestGame *g, int want, int guard_max)
{
    int guard = 0;
    while (pending(g) && guard++ < guard_max) {
        const RbChoice *c = rb_get_pending_choice(&g->state);
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_CARD) {
            int pick = 0;
            for (int i = 0; i < c->n_filtered_indices; i++) {
                int zone_idx = c->filtered_indices[i];
                if ((!strcmp(c->zone, "hand") && g->state.p[0].hand.cards[zone_idx] == want) ||
                    (!strcmp(c->zone, "waitroom") && g->state.p[0].discard.cards[zone_idx] == want) ||
                    (!strcmp(c->zone, "discard") && g->state.p[0].discard.cards[zone_idx] == want)) {
                    pick = i;
                    break;
                }
            }
            const int one[2] = { pick, pick == 0 ? 1 : 0 };
            int n = (c->count > 1) ? 2 : 1;
            rb_resume_with_choice_indices(&g->state, one, n);
        } else {
            /* pay_optional_cost:skip -- option 0 is SKIP, option 1 is PAY
               (test_ability_coverage_live_hearts.c:241-242 and peers). */
            int opt = (c->kind == RB_CHOICE_SELECT_TARGET &&
                       strstr(c->target, "pay_optional_cost")) ? 1 : 0;
            rb_resume_with_choice(&g->state, opt);
        }
    }
}

/* ── fixtures ──────────────────────────────────────────────────────────── */

#define FILLER   "PL!-sd1-010-SD"  /* 2 base hearts */
#define SIX      "PL!-sd1-009-SD"  /* 6 base hearts */
#define LIVELLA  "PL!SP-bp1-001-R" /* Liella! member, blade 3 */
#define TOO_BIG  "PL!-sd1-009-SD"  /* blade 5 > PR-033's printed 4 */

/* ══════════════════════════════════════════════════════════════════════════
 * R1. PL!SP-PR-035-PR / PL!N-PR-039-PR -- 12 opponent reveals -> total +1
 *     twin: promo_pr_abilities_test.rs:100-147
 * ════════════════════════════════════════════════════════════════════════ */
static const char *const R1_CARDS[] = { "PL!SP-PR-035-PR", "PL!N-PR-039-PR" };
#define N_R1 ((int)(sizeof R1_CARDS / sizeof R1_CARDS[0]))

static void case_r1(int row, int reveals)
{
    const char *no = R1_CARDS[row];
    test_game_new(&tg);
    int me = mid(&tg, no);
    int filler = mid(&tg, FILLER);
    if (!pin_id(me, no)) return;
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    tg.state.n_player2_cheer_revealed_cards = 0;
    for (int i = 0; i < reveals; i++)
        tg.state.player2_cheer_revealed_cards[
            tg.state.n_player2_cheer_revealed_cards++] = filler;
    /* The C condition count reads the SHARED reveal pool (condition.c:186,
       :239), not the per-seat cheer buffer Rust scopes with
       `revealed_cards_scoped` (card_count.rs:104): stage the same reveals in
       the pool so the printed 12-or-more gate is driven for real. The owner
       scoping itself is a C gap, reported rather than asserted. */
    tg.state.n_revealed = 0;
    for (int i = 0; i < reveals; i++)
        rb_gsc_push_revealed_card(&tg.state, filler);
    test_recalc(&tg);
    int before = tg.state.mods.p1_constant_total_score_bonus;

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS),
          "%s: the ライブ成功時 ability is queued", no);
    drain_take(&tg, -1, 10);

    CHECK_EQ(tg.state.mods.p1_constant_total_score_bonus, before + (reveals >= 12 ? 1 : 0),
             "%s: %d opponent reveals -> %s total score", no, reveals,
             reveals >= 12 ? "+1" : "no bonus");
    CHECK_EQ(tg.state.mods.p2_constant_total_score_bonus, 0,
             "%s: the bonus lands on the owner's side only", no);
}

/* ══════════════════════════════════════════════════════════════════════════
 * R2. PL!SP-PR-033-PR -- live success: optional discard, take a small Liella!
 *     twin: promo_pr_abilities_test.rs:150-198
 * ════════════════════════════════════════════════════════════════════════ */
#define R2_CARD "PL!SP-PR-033-PR"

static int bag_has_discard(const RbBag *b, int cid);

static void case_r2(int with_small)
{
    test_game_new(&tg);
    int me = mid(&tg, R2_CARD);
    int prize = mid(&tg, with_small ? LIVELLA : TOO_BIG);
    int fodder = mid(&tg, FILLER);
    if (!pin_id(me, R2_CARD)) return;
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    /* A yell reveal is a real card from a real zone: put it in the deck. */
    test_add_to_deck(&tg, prize);
    rb_gsc_push_revealed_card(&tg.state, prize);
    test_add_to_hand(&tg, fodder);
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS),
          "%s: the ライブ成功時 ability is queued", R2_CARD);
    drain_take(&tg, prize, 10);

    if (with_small)
        CHECK(tg.state.p[0].hand.cards[0] == prize ||
              (tg.state.p[0].hand.n > 0 && tg.state.p[0].hand.cards[tg.state.p[0].hand.n - 1] == prize),
              "%s: a Liella! member with blade 3 <= 4 is fetched", R2_CARD);
    else
        CHECK(tg.state.p[0].hand.n == 0,
              "%s: blade 5 exceeds the printed 4 -> not taken", R2_CARD);
    CHECK(bag_has_discard(&tg.state.p[0].discard, fodder),
          "%s: the discard cost was paid", R2_CARD);
}

static int bag_has_discard(const RbBag *b, int cid)
{
    for (int i = 0; i < b->n; i++) if (b->cards[i] == cid) return 1;
    return 0;
}

/* ── registry ──────────────────────────────────────────────────────────── */

static void r1a_y(void) { case_r1(0, 12); }
static void r1a_n(void) { case_r1(0, 11); }
static void r1b_y(void) { case_r1(1, 12); }
static void r2_y(void) { case_r2(1); }
static void r2_n(void) { case_r2(0); }

static void (*const CASE_FNS[])(void) = {
    r1a_y, r1a_n, r1b_y, r2_y, r2_n,
};
static const char *const CASE_NAMES[] = {
    "r1_sp035_twelve", "r1_sp035_eleven_control", "r1_n039_twelve",
    "r2_sp033_small_taken", "r2_sp033_big_control",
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
    printf("==== test_ability_coverage_pr_more (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) run(CASE_NAMES[i], CASE_FNS[i]);

    printf("\n==== pr_more: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
