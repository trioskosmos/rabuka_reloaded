/* test_ability_coverage_dups.c
 *
 * COVERAGE suite for ability texts that SEVERAL uncovered cards print
 * verbatim (measured against cards/abilities.json). One case per shared
 * text covers every row in its table.
 *
 *   SECTION 1  position change on debut            (3 cards)
 *   SECTION 2  live success: discard 1, take a <=2-cost member or a
 *              <=2-score live from the yell reveal (2 cards)
 *   SECTION 3  debut: look (10 - hand), take up to 2  (2 cards)
 *
 * Rust twins are named per section; every fixture number is identity-pinned.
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_dups\n"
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

/* ── trigger keywords, byte exact ──────────────────────────────────────── */
/* 登場 */
#define TRIG_DEBUT \
    "\xE7\x99\xBB\xE5\xA0\xB4"
/* ライブ開始時 */
#define TRIG_LIVE_START \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE9\x96\x8B\xE5\xA7\x8B\xE6\x99\x82"
/* ライブ成功時 */
#define TRIG_LIVE_SUCCESS \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE6\x88\x90\xE5\x8A\x9F\xE6\x99\x82"

/* ── prompts ───────────────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

/* Accept the first offered option of every standing prompt. For the
 * pay_optional_cost:skip gate the ACCEPT is option 1; everywhere else the
 * first option is the action. */
static int drain_accept(TestGame *g, int guard_max)
{
    int guard = 0;
    while (pending(g) && guard++ < guard_max) {
        const RbChoice *c = rb_get_pending_choice(&g->state);
        if (!c) break;
        int idx = 0;
        if (c->kind != RB_CHOICE_SELECT_CARD &&
            strstr(c->target, "optional_cost")) idx = 1;
        if (getenv("RB_COV_DEBUG"))
            fprintf(stderr, "[DRAIN] kind=%d target='%s' zone='%s' nf=%d idx=%d\n",
                    (int)c->kind, c->target[0] ? c->target : "",
                    c->zone[0] ? c->zone : "", c->n_filtered_indices, idx);
        if (c->kind == RB_CHOICE_SELECT_CARD) {
            const int zero[1] = { 0 };
            rb_resume_with_choice_indices(&g->state, zero, 1);
        } else {
            rb_resume_with_choice(&g->state, idx);
        }
    }
    return guard;
}

/* ══════════════════════════════════════════════════════════════════════════
 * SECTION 1 -- debut: you may position-change this member
 *
 *   twin: engine/tests/test_modules/effects/position/area_move/
 *         (Rust module for このメンバーをポジションチェンジしてもよい)
 * ════════════════════════════════════════════════════════════════════════ */

static const char *const ROWS_S1[] = {
    "PL!SP-sd2-005-SD2",
    "PL!SP-sd2-007-SD2",
    "PL!SP-sd2-016-SD2",
};
#define N_ROWS_S1 ((int)(sizeof ROWS_S1 / sizeof ROWS_S1[0]))

static void case_s1_position_change(int row, int accept)
{
    const char *no = ROWS_S1[row];
    test_game_new(&tg);
    int me = mid(&tg, no);
    int other = mid(&tg, "PL!-sd1-001-SD");
    if (!pin_id(me, no)) return;
    if (!pin_id(other, "PL!-sd1-001-SD")) return;
    int filler = mid(&tg, "PL!-sd1-010-SD");
    fill_decks_append(&tg, filler, 10);

    tg.state.p[0].stage[0] = me;
    tg.state.p[0].stage[1] = other;
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_DEBUT),
          "%s: the 登場 ability is queued", no);
    if (accept) drain_accept(&tg, 8);
    else {
        int guard = 0;
        while (pending(&tg) && guard++ < 8) rb_resume_with_choice(&tg.state, -1);
    }

    if (accept) {
        CHECK_EQ(tg.state.p[0].stage[1], me,
                 "%s: this member moved into the occupied centre", no);
        CHECK_EQ(tg.state.p[0].stage[0], other,
                 "%s: the occupant swapped into the vacated left", no);
    } else {
        CHECK_EQ(tg.state.p[0].stage[0], me,
                 "%s: declining leaves this member in place", no);
        CHECK_EQ(tg.state.p[0].stage[1], other,
                 "%s: and the occupant untouched", no);
    }
}

/* ══════════════════════════════════════════════════════════════════════════
 * SECTION 2 -- live success: optional discard -> take a cost<=2 member or a
 *              score<=2 live from your yell reveal
 *
 *   twin: engine/tests/test_modules/abilities/per_card/promo_and_bp_edges_test.rs
 *         (PL!HS-PR-027 / PL!SP-PR-016)
 * ════════════════════════════════════════════════════════════════════════ */

static const char *const ROWS_S2[] = {
    "PL!HS-PR-027-PR",
    "PL!SP-PR-016-PR",
};
#define N_ROWS_S2 ((int)(sizeof ROWS_S2 / sizeof ROWS_S2[0]))

static void case_s2_reveal_take(int row)
{
    const char *no = ROWS_S2[row];
    const char *cheap = "PL!S-pb2-001-R";   /* cost 2 member   */
    test_game_new(&tg);
    int me = mid(&tg, no);
    int take = mid(&tg, cheap);
    int fodder = mid(&tg, "PL!-sd1-010-SD");
    if (!pin_id(me, no)) return;
    if (!pin_id(take, cheap)) return;
    int filler = mid(&tg, "PL!-sd1-013-SD");
    fill_decks_append(&tg, filler, 10);
    test_add_to_live(&tg, me);
    test_add_to_hand(&tg, fodder);
    rb_gsc_push_revealed_card(&tg.state, take);
    rb_gsc_push_revealed_card(&tg.state, mid(&tg, "PL!-sd1-020-SD"));
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS),
          "%s: the ライブ成功時 ability is queued", no);
    CHECK(pending(&tg), "%s: the optional discard is offered", no);
    const int zero[1] = { 0 };
    rb_resume_with_choice_indices(&tg.state, zero, 1);
    drain_accept(&tg, 8);

    CHECK(bag_has(&tg.state.p[0].hand, take),
          "%s: the cost<=2 member was taken from the reveal", no);
    CHECK(bag_has(&tg.state.p[0].discard, fodder),
          "%s: the discard cost was paid", no);
}

/* ══════════════════════════════════════════════════════════════════════════
 * SECTION 3 -- debut: look at (10 - hand size) cards, take up to 2
 *
 *   twin: engine/tests/test_modules/effects/look_select/
 *         hand_size_minus_look_take_two_pl_hs_pr_039_pr_test.rs
 * ════════════════════════════════════════════════════════════════════════ */

static const char *const ROWS_S3[] = {
    "PL!HS-PR-039-PR",
    "PL!SP-PR-028-PR",
};
#define N_ROWS_S3 ((int)(sizeof ROWS_S3 / sizeof ROWS_S3[0]))

static void case_s3_hand_sized_look(int row)
{
    const char *no = ROWS_S3[row];
    test_game_new(&tg);
    int me = mid(&tg, no);
    if (!pin_id(me, no)) return;
    int filler = mid(&tg, "PL!-sd1-013-SD");
    fill_decks_append(&tg, filler, 12);
    tg.state.p[0].stage[1] = me;
    /* hand = 8 -> look at exactly 2 */
    for (int i = 0; i < 8; i++) test_add_to_hand(&tg, mid(&tg, "PL!-sd1-013-SD"));
    int a = mid(&tg, "PL!-sd1-011-SD");
    int b = mid(&tg, "PL!-sd1-012-SD");
    tg.state.p[0].deck.cards[0] = a;
    tg.state.p[0].deck.cards[1] = b;
    int hand0 = tg.state.p[0].hand.n;
    int deck0 = tg.state.p[0].deck.n;
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_DEBUT),
          "%s: the 登場 ability is queued (idx=%d)", no,
          test_ability_index_for_trigger(me, TRIG_DEBUT, 0));
    CHECK(pending(&tg), "%s: the look prompt is offered", no);
    const int two[2] = { 0, 1 };
    rb_resume_with_choice_indices(&tg.state, two, 2);
    drain_accept(&tg, 8);

    CHECK_EQ(tg.state.p[0].hand.n, hand0 + 2,
             "%s: both looked-at cards were taken", no);
    CHECK_EQ(tg.state.p[0].deck.n, deck0 - 2,
             "%s: the look window left the deck", no);
    CHECK(bag_has(&tg.state.p[0].hand, a) && bag_has(&tg.state.p[0].hand, b),
          "%s: taken by identity", no);
}

/* ══════════════════════════════════════════════════════════════════════════ */

static void s1_0a(void) { case_s1_position_change(0, 1); }
static void s1_1a(void) { case_s1_position_change(1, 1); }
static void s1_2a(void) { case_s1_position_change(2, 1); }
static void s1_0d(void) { case_s1_position_change(0, 0); }
static void s2_0(void)  { case_s2_reveal_take(0); }
static void s2_1(void)  { case_s2_reveal_take(1); }
static void s3_0(void)  { case_s3_hand_sized_look(0); }
static void s3_1(void)  { case_s3_hand_sized_look(1); }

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
    printf("==== test_ability_coverage_dups ====\n");

    run("s1_pos_00_accept", s1_0a);
    run("s1_pos_01_accept", s1_1a);
    run("s1_pos_02_accept", s1_2a);
    run("s1_pos_00_decline", s1_0d);
    run("s2_reveal_00", s2_0);
    run("s2_reveal_01", s2_1);
    run("s3_look_00", s3_0);
    run("s3_look_01", s3_1);

    printf("\n==== dups: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
