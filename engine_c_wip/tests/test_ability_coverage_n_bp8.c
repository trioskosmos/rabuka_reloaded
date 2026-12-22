/* test_ability_coverage_n_bp8.c
 *
 * COVERAGE suite for the PL!N-bp8 wave (虹ヶ咲, BP08). Each case drives the
 * card's own printed ability and asserts an observable outcome.
 *
 * RUST TWINS
 *   engine/tests/test_modules/rules/ver109_bp08_wave*.rs and the per-card
 *   files named on each section.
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_n_bp8\n"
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

static int is_waited(TestGame *g, int cid)
{
    const char *o = rb_mods_get_orientation(&g->state.mods, cid);
    return o && !strcmp(o, "wait");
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

static void answer_zero(TestGame *g)
{
    const RbChoice *c = rb_get_pending_choice(&g->state);
    if (!c) return;
    if (c->kind == RB_CHOICE_SELECT_CARD) {
        const int zero[1] = { 0 };
        rb_resume_with_choice_indices(&g->state, zero, 1);
    } else {
        rb_resume_with_choice(&g->state, 0);
    }
}

static int drain_accept(TestGame *g, int guard_max)
{
    int guard = 0;
    while (pending(g) && guard++ < guard_max) {
        const RbChoice *c = rb_get_pending_choice(&g->state);
        if (!c) break;
        if (getenv("RB_COV_DEBUG"))
            fprintf(stderr, "[DRAIN] kind=%d target='%s' zone='%s' skip=%d nf=%d\n",
                    (int)c->kind, c->target[0] ? c->target : "",
                    c->zone[0] ? c->zone : "", c->allow_skip,
                    c->n_filtered_indices);
        answer_zero(g);
    }
    return guard;
}

/* A 虹ヶ咲 member with no blade heart (fixture). */
#define NIJI_NOBH "PL!N-PR-003-PR"
/* A 虹ヶ咲 member WITH a blade heart (fixture). */
#define NIJI_BH   "PL!N-PR-009-PR"

/* ══════════════════════════════════════════════════════════════════════════
 * 012 -- ライブ成功時: draw 1
 *   twin: rules/ver109_bp08_wave9_test.rs (PL!N-bp8-012)
 * ════════════════════════════════════════════════════════════════════════ */
static void case_012(void)
{
    const char *no = "PL!N-bp8-012-P";
    test_game_new(&tg);
    int me = mid(&tg, no);
    if (!pin_id(me, no)) return;
    int filler = mid(&tg, "PL!-sd1-013-SD");
    fill_decks_append(&tg, filler, 10);
    test_add_to_live(&tg, me);
    test_recalc(&tg);
    int hand0 = tg.state.p[0].hand.n;
    int deck0 = tg.state.p[0].deck.n;

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS),
          "%s: the ライブ成功時 ability is queued", no);
    drain_accept(&tg, 8);

    CHECK_EQ(tg.state.p[0].hand.n, hand0 + 1, "%s: drew one", no);
    CHECK_EQ(tg.state.p[0].deck.n, deck0 - 1, "%s: deck lost exactly one", no);
}

/* ══════════════════════════════════════════════════════════════════════════
 * 022 -- 常時: 1 blade per OTHER 虹ヶ咲 member on your stage
 *   twin: rules/ver109_bp08_wave10_first_test.rs (PL!N-bp8-022)
 * ════════════════════════════════════════════════════════════════════════ */
static void case_022(int others)
{
    const char *no = "PL!N-bp8-022-N";
    test_game_new(&tg);
    int me = mid(&tg, no);
    if (!pin_id(me, no)) return;
    int filler = mid(&tg, "PL!-sd1-013-SD");
    fill_decks_append(&tg, filler, 10);
    tg.state.p[0].stage[1] = me;
    for (int i = 0; i < others; i++) {
        int id = mid(&tg, NIJI_NOBH);
        if (!pin_id(id, NIJI_NOBH)) return;
        tg.state.p[0].stage[i == 0 ? 0 : 2] = id;
    }
    test_recalc(&tg);

    CHECK_EQ(test_get_blade_modifier(&tg, me), others,
             "%s: %d other 虹 member(s) -> %d blade(s)", no, others, others);
}

/* ══════════════════════════════════════════════════════════════════════════
 * 009 -- 起動 ターン1回: put a hand card on the deck bottom, draw 2
 *   twin: rules/ver109_bp08_wave10_first_test.rs (PL!N-bp8-009)
 * ════════════════════════════════════════════════════════════════════════ */
static void case_009(void)
{
    const char *no = "PL!N-bp8-009-P";
    test_game_new(&tg);
    int me = mid(&tg, no);
    int fodder = mid(&tg, "PL!-sd1-011-SD");
    if (!pin_id(me, no)) return;
    int filler = mid(&tg, "PL!-sd1-013-SD");
    fill_decks_append(&tg, filler, 10);
    tg.state.p[0].stage[1] = me;
    test_add_to_hand(&tg, fodder);
    test_recalc(&tg);
    int hand0 = tg.state.p[0].hand.n;
    int deck0 = tg.state.p[0].deck.n;

    CHECK(test_activate_ability(&tg, me), "%s: activation accepted", no);
    if (pending(&tg)) answer_zero(&tg);   /* the hand card to the deck bottom */
    drain_accept(&tg, 8);

    CHECK_EQ(tg.state.p[0].hand.n, hand0 + 1, "%s: discard 1 draw 2 = net +1", no);
    CHECK_EQ(tg.state.p[0].deck.n, deck0 - 1, "%s: deck net -1", no);
    CHECK_EQ(tg.state.p[0].deck.cards[tg.state.p[0].deck.n - 1], fodder,
             "%s: the discarded card sits on the deck bottom", no);
}

/* ══════════════════════════════════════════════════════════════════════════
 * 003 -- ライブ成功時: look 5, take a blade-heart-less 虹ヶ咲 member, rest
 *        to the waitroom
 *   twin: rules/bp08_sections/shizuku_test.rs (PL!N-bp8-003)
 * ════════════════════════════════════════════════════════════════════════ */
static void case_003(void)
{
    const char *no = "PL!N-bp8-003-P";
    test_game_new(&tg);
    int me = mid(&tg, no);
    int good = mid(&tg, NIJI_NOBH);
    int bh = mid(&tg, NIJI_BH);
    int group_decoy = mid(&tg, "PL!-sd1-001-SD");
    if (!pin_id(me, no)) return;
    if (!pin_id(good, NIJI_NOBH)) return;
    if (!pin_id(bh, NIJI_BH)) return;
    int filler = mid(&tg, "PL!-sd1-013-SD");
    fill_decks_append(&tg, filler, 10);
    test_add_to_live(&tg, me);
    tg.state.p[0].deck.cards[0] = bh;
    tg.state.p[0].deck.cards[1] = good;
    tg.state.p[0].deck.cards[2] = group_decoy;
    tg.state.p[0].deck.cards[3] = filler;
    tg.state.p[0].deck.cards[4] = filler;
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS),
          "%s: the ライブ成功時 ability is queued", no);
    CHECK(pending(&tg), "%s: the look prompt is offered", no);
    answer_zero(&tg);
    drain_accept(&tg, 8);

    CHECK(bag_has(&tg.state.p[0].hand, good),
          "%s: the blade-less 虹 member was taken", no);
    CHECK(bag_has(&tg.state.p[0].discard, bh),
          "%s: the blade-heart member was discarded", no);
    CHECK(bag_has(&tg.state.p[0].discard, group_decoy),
          "%s: the non-虹 decoy was discarded (group filter)", no);
}

/* ══════════════════════════════════════════════════════════════════════════
 * 006 -- 登場 optional discard 1: look 5, take a 虹ヶ咲 member, rest to the
 *        waitroom
 *   twin: rules/ver109_bp08_wave11_late_test.rs (PL!N-bp8-006)
 * ════════════════════════════════════════════════════════════════════════ */
static void case_006(void)
{
    const char *no = "PL!N-bp8-006-P";
    test_game_new(&tg);
    int me = mid(&tg, no);
    int good = mid(&tg, NIJI_NOBH);
    int fodder = mid(&tg, "PL!-sd1-011-SD");
    if (!pin_id(me, no)) return;
    if (!pin_id(good, NIJI_NOBH)) return;
    int filler = mid(&tg, "PL!-sd1-013-SD");
    fill_decks_append(&tg, filler, 10);
    tg.state.p[0].stage[1] = me;
    test_add_to_hand(&tg, fodder);
    tg.state.p[0].deck.cards[0] = filler;
    tg.state.p[0].deck.cards[1] = good;
    tg.state.p[0].deck.cards[2] = filler;
    tg.state.p[0].deck.cards[3] = filler;
    tg.state.p[0].deck.cards[4] = filler;
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_DEBUT),
          "%s: the 登場 ability is queued", no);
    CHECK(pending(&tg), "%s: the optional discard is offered", no);
    const int zero[1] = { 0 };
    rb_resume_with_choice_indices(&tg.state, zero, 1);
    CHECK(pending(&tg), "%s: the look prompt follows", no);
    answer_zero(&tg);
    drain_accept(&tg, 8);

    CHECK(bag_has(&tg.state.p[0].hand, good),
          "%s: the 虹 member was taken", no);
    CHECK(bag_has(&tg.state.p[0].discard, fodder),
          "%s: the discard cost was paid", no);
}

/* ══════════════════════════════════════════════════════════════════════════
 * 023 -- ライブ開始時 optional discard a 虹 card: gain heart03
 *   twin: rules/ver109_bp08_wave10_first_test.rs (PL!N-bp8-023)
 * ════════════════════════════════════════════════════════════════════════ */
static void case_023(void)
{
    const char *no = "PL!N-bp8-023-N";
    test_game_new(&tg);
    int me = mid(&tg, no);
    int fodder = mid(&tg, NIJI_NOBH);
    if (!pin_id(me, no)) return;
    if (!pin_id(fodder, NIJI_NOBH)) return;
    int filler = mid(&tg, "PL!-sd1-013-SD");
    fill_decks_append(&tg, filler, 10);
    tg.state.p[0].stage[1] = me;
    test_add_to_hand(&tg, fodder);
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START),
          "%s: the ライブ開始時 ability is queued", no);
    CHECK(pending(&tg), "%s: the optional discard is offered", no);
    const int zero[1] = { 0 };
    rb_resume_with_choice_indices(&tg.state, zero, 1);
    drain_accept(&tg, 8);

    CHECK_EQ(test_get_heart_modifier(&tg, me, RB_HEART_GREEN), 1,
             "%s: gained heart03", no);
    CHECK(bag_has(&tg.state.p[0].discard, fodder),
          "%s: the 虹 card was discarded", no);
}

/* ══════════════════════════════════════════════════════════════════════════
 * 014 -- ライブ開始時 optional bottom a blade-less member from the waitroom:
 *        gain 2 blades
 *   twin: abilities/bp08/boundary_batch2_test.rs (PL!N-bp8-014)
 * ════════════════════════════════════════════════════════════════════════ */
static void case_014(void)
{
    const char *no = "PL!N-bp8-014-N";
    test_game_new(&tg);
    int me = mid(&tg, no);
    int fodder = mid(&tg, NIJI_NOBH);
    if (!pin_id(me, no)) return;
    if (!pin_id(fodder, NIJI_NOBH)) return;
    int filler = mid(&tg, "PL!-sd1-013-SD");
    fill_decks_append(&tg, filler, 10);
    tg.state.p[0].stage[1] = me;
    test_add_to_discard(&tg, fodder);
    int deck0 = tg.state.p[0].deck.n;
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START),
          "%s: the ライブ開始時 ability is queued", no);
    CHECK(pending(&tg), "%s: the optional bottom cost is offered", no);
    rb_resume_with_choice(&tg.state, 1);       /* pay */
    if (pending(&tg)) answer_zero(&tg);        /* pick the one candidate */
    drain_accept(&tg, 8);

    CHECK_EQ(test_get_blade_modifier(&tg, me), 2, "%s: gained 2 blades", no);
    CHECK_EQ(tg.state.p[0].deck.n, deck0 + 1,
             "%s: the member reached the deck bottom", no);
}

/* ══════════════════════════════════════════════════════════════════════════
 * 018 -- ライブ開始時 reveal a cost>=11 blade-less 虹 member from hand:
 *        put it on the deck bottom, wait an opponent member with cost<=11
 *   twin: rules/ver109_bp08_wave11_late_test.rs (PL!N-bp8-018)
 * ════════════════════════════════════════════════════════════════════════ */
static void case_018(void)
{
    const char *no = "PL!N-bp8-018-N";
    const char *big = "PL!N-PR-011-PR";     /* cost 13, 虹, no blade heart */
    const char *cheap = "PL!-PR-001-PR";    /* cost 4  -> eligible to wait */
    const char *dear  = "PL!S-sd1-001-SD";  /* cost 17 -> over the filter  */
    test_game_new(&tg);
    int me = mid(&tg, no);
    int hand_card = mid(&tg, big);
    int c1 = mid(&tg, cheap);
    int c2 = mid(&tg, dear);
    if (!pin_id(me, no)) return;
    if (!pin_id(hand_card, big)) return;
    int filler = mid(&tg, "PL!-sd1-013-SD");
    fill_decks_append(&tg, filler, 10);
    tg.state.p[0].stage[1] = me;
    test_add_to_hand(&tg, hand_card);
    tg.state.p[1].stage[0] = c1;
    tg.state.p[1].stage[2] = c2;
    int deck0 = tg.state.p[0].deck.n;
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START),
          "%s: the ライブ開始時 ability is queued", no);
    if (!pending(&tg)) { CHECK(0, "%s: reveal prompt expected", no); return; }
    answer_zero(&tg);   /* reveal the one eligible hand card */
    drain_accept(&tg, 8);

    CHECK_EQ(tg.state.p[0].deck.cards[tg.state.p[0].deck.n - 1], hand_card,
             "%s: the revealed card went to the deck bottom", no);
    CHECK_EQ(tg.state.p[0].deck.n, deck0 + 1,
             "%s: exactly one card reached the deck", no);
    CHECK_EQ(is_waited(&tg, c1), 1,
             "%s: the cost<=11 opponent member is waited", no);
    CHECK_EQ(is_waited(&tg, c2), 0,
             "%s: the cost-17 opponent member is NOT waited (the filter)", no);
}

/* ══════════════════════════════════════════════════════════════════════════ */

static void case_022_wrap2(void) { case_022(2); }
static void case_022_wrap0(void) { case_022(0); }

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
    printf("==== test_ability_coverage_n_bp8 ====\n");

    run("c012_live_success_draw", case_012);
    run("c022_two_other", case_022_wrap2);
    run("c022_no_other_control", case_022_wrap0);
    run("c009_kidou_discard_draw", case_009);
    run("c023_live_start_heart03", case_023);
    run("c014_bottom_two_blades", case_014);
    run("c018_reveal_wait", case_018);
    run("c003_look_take_niji", case_003);
    run("c006_debut_look_take", case_006);

    printf("\n==== n_bp8: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
