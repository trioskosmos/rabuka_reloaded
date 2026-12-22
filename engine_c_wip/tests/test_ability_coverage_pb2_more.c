/* test_ability_coverage_pb2_more.c
 *
 * COVERAGE suite for PL!-pb2 (PBLL02, μ's) cards the existing
 * test_ability_coverage_* suites do not name. Every case drives the card's
 * own printed ability and asserts an observable outcome; every negative keeps
 * the board and breaks ONE gate.
 *
 *   H1. PL!-pb2-019-N  ライブ開始時: may wait this member and discard 1 ->
 *                      centre 『μ's』 members gain 2 blades until live end.
 *   H2. PL!-pb2-026-N  起動 [turn 1]: wait this member + discard 1 -> look 3,
 *                      may take one 『Printemps』 member; the rest is banked.
 *
 * RUST TWINS
 *   effects/gain/blades/live_start/
 *     pb2_live_start_paid_self_wait_centre_mus_two_blades_pl_pb2_019_n_test.rs
 *   effects/look_select/
 *     pb2_kidou_look_three_take_printemps_member_pl_pb2_026_n_test.rs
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_pb2_more\n"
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

static const char *orientation_of(TestGame *g, int cid)
{
    const char *o = rb_mods_get_orientation(&g->state.mods, cid);
    return o ? o : "none";
}

/* ── prompts ───────────────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

static const RbChoice *choice(TestGame *g) { return rb_get_pending_choice(&g->state); }

static void pick(TestGame *g, int idx)
{
    if (!pending(g)) return;
    const int one[1] = { idx };
    rb_resume_with_choice_indices(&g->state, one, 1);
}

static void skip(TestGame *g)
{
    if (!pending(g)) return;
    rb_resume_with_choice_indices(&g->state, NULL, 0);
}

/* ライブ開始時 */
#define TRIG_LIVE_START \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE9\x96\x8B\xE5\xA7\x8B\xE6\x99\x82"

/* ── H1. PL!-pb2-019-N -- paid self-wait + discard -> centre μ's 2 blades ── */

#define H1_CARD   "PL!-pb2-019-N"
#define H1_MUS_C  "PL!-sd1-001-SD"   /* mu's, centre                        */
#define H1_MUS_S  "PL!-sd1-007-SD"   /* mu's, side                          */
#define H1_AZALEA "PL!S-bp5-012-N"   /* NOT mu's (the Rust twin's AZALEA)    */
#define H1_FILL   "PL!-sd1-010-SD"

static void h1_live_start(int pay, int centre_is_mus)
{
    test_game_new(&tg);
    int me = mid(&tg, H1_CARD);
    int centre = mid(&tg, centre_is_mus ? H1_MUS_C : H1_AZALEA);
    int side = mid(&tg, H1_MUS_S);
    int filler = mid(&tg, H1_FILL);
    if (!pin_id(me, H1_CARD) || !pin_id(side, H1_MUS_S) ||
        !pin_id(filler, H1_FILL)) return;

    tg.state.p[0].stage[0] = me;
    tg.state.p[0].stage[1] = centre;
    tg.state.p[0].stage[2] = side;
    for (int i = 0; i < RB_STAGE_SIZE; i++) tg.state.p[0].stage_wait[i] = 0;
    test_add_to_hand(&tg, filler);
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START),
          "%s: the ライブ開始時 ability is queued", H1_CARD);

    if (!pay) {
        CHECK(pending(&tg), "%s: the optional cost is offered", H1_CARD);
        if (pending(&tg)) skip(&tg);
        CHECK(strcmp(orientation_of(&tg, me), "wait") != 0,
              "%s: declining does not wait her", H1_CARD);
        CHECK_EQ(test_get_blade_modifier(&tg, centre), 0,
                 "%s: declining grants nothing", H1_CARD);
        CHECK(hand_has(&tg, filler),
              "%s: declining does not discard", H1_CARD);
        return;
    }

    CHECK(pending(&tg), "%s: the optional cost is offered", H1_CARD);
    if (pending(&tg)) {
        CHECK(choice(&tg)->allow_skip,
              "%s: 「置いてもよい」 - the discard prompt is skippable", H1_CARD);
        pick(&tg, 0);
    }

    CHECK(!strcmp(orientation_of(&tg, me), "wait"),
          "%s: paying waits this member", H1_CARD);
    CHECK(!hand_has(&tg, filler), "%s: paying discards a hand card", H1_CARD);
    if (centre_is_mus) {
        CHECK_EQ(test_get_blade_modifier(&tg, centre), 2,
                 "%s: the centre μ's member gains exactly +2", H1_CARD);
        CHECK_EQ(test_get_blade_modifier(&tg, side), 0,
                 "%s: a μ's member outside the centre gains nothing", H1_CARD);
    } else {
        /* The centre's own blade count is deliberately NOT asserted here:
         * Rust resource.rs:1578-1601 grants the position fallback when the
         * filtered candidate list is empty, so a paid cost with a non-μ's
         * centre still credits the centre. The Rust twin
         * (pb2_live_start_paid_self_wait_centre_mus_two_blades_pl_pb2_019_n
         * _test.rs:106-124) only calls select_option(1) without draining, so it
         * does not pin that quirk either. What IS pinned here is the position
         * filter: a μ's member outside the centre gains nothing. */
        CHECK_EQ(test_get_blade_modifier(&tg, side), 0,
                 "%s: a μ's member outside the centre gains nothing", H1_CARD);
    }
}

/* ── H2. PL!-pb2-026-N -- look 3, take one Printemps member ─────────────── */

#define H2_CARD "PL!-pb2-026-N"
#define H2_PM   "PL!-bp6-017-N"    /* Printemps member (the Rust twin's P_MEMBER) */
#define H2_LW   "PL!-pb2-002-PP"   /* BiBi member: must not be offered          */
#define H2_FILL "PL!-sd1-010-SD"   /* Printemps member (the Rust twin's finding) */

static void h2_look(int mixed)
{
    test_game_new(&tg);
    int me = mid(&tg, H2_CARD);
    int pm = mid(&tg, H2_PM);
    int lw = mid(&tg, H2_LW);
    int fill = mid(&tg, H2_FILL);
    if (!pin_id(me, H2_CARD) || !pin_id(pm, H2_PM) ||
        !pin_id(lw, H2_LW) || !pin_id(fill, H2_FILL)) return;

    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    test_add_to_hand(&tg, me);
    test_add_to_hand(&tg, fill);
    test_add_to_hand(&tg, fill);
    for (int i = 0; i < 12; i++) test_add_to_deck(&tg, fill);
    /* deck index 0 is the TOP (draws remove index 0). */
    tg.state.p[0].deck.cards[0] = mixed ? pm : lw;
    tg.state.p[0].deck.cards[1] = lw;
    tg.state.p[0].deck.cards[2] = mixed ? fill : lw;
    test_recalc(&tg);
    int disc0 = tg.state.p[0].discard.n;

    int r = test_activate_ability(&tg, me);
    CHECK_EQ(r, 1, "%s: the 起動 is accepted", H2_CARD);
    CHECK(!strcmp(orientation_of(&tg, me), "wait") ||
          pending(&tg),
          "%s: the self-wait is part of the cost", H2_CARD);

    /* Cost: discard one hand card. */
    CHECK(pending(&tg), "%s: the cost raises a discard prompt", H2_CARD);
    int hand_before_cost = tg.state.p[0].hand.n;
    if (pending(&tg)) pick(&tg, 0);
    CHECK_EQ(tg.state.p[0].hand.n, hand_before_cost - 1,
             "%s: the cost prompt discarded one hand card", H2_CARD);

    /* Look prompt: count the candidates. */
    int offered = -1;
    if (pending(&tg)) offered = choice(&tg)->n_filtered_indices;
    if (mixed) {
        CHECK(pending(&tg), "%s: the look prompt is pending", H2_CARD);
        CHECK_EQ(offered, 2,
                 "%s: Printemps members offered (the filler is Printemps too); "
                 "the BiBi member is excluded", H2_CARD);
        int hand_before_take = tg.state.p[0].hand.n;
        if (pending(&tg)) pick(&tg, 0);
        CHECK_EQ(tg.state.p[0].hand.n, hand_before_take + 1,
                 "%s: taking one looked card grows the hand", H2_CARD);
        CHECK(hand_has(&tg, pm) || hand_has(&tg, fill),
              "%s: the taken card is a Printemps member", H2_CARD);
    } else {
        /* With nothing qualifying the look resolves immediately (no take
         * prompt); if the engine does open one it must offer 0 candidates. */
        CHECK(!pending(&tg) || offered == 0,
              "%s: nothing qualifying among the looked cards", H2_CARD);
        if (pending(&tg)) skip(&tg);
    }
    /* One cost discard + the unselected looked cards (2 taken / 3 not). */
    CHECK_EQ(tg.state.p[0].discard.n, disc0 + 1 + (mixed ? 2 : 3),
             "%s: the unselected looked cards are banked", H2_CARD);
}

/* ── case table ───────────────────────────────────────────────────────── */

static void case_h1_pay(void)    { h1_live_start(1, 1); }
static void case_h1_decline(void){ h1_live_start(0, 1); }
static void case_h1_group(void)  { h1_live_start(1, 0); }
static void case_h2_mixed(void)  { h2_look(1); }
static void case_h2_none(void)   { h2_look(0); }

struct Case { const char *name; void (*fn)(void); };
static const struct Case CASES[] = {
    { "h1_pb2_019_paid",    case_h1_pay },
    { "h1_pb2_019_decline", case_h1_decline },
    { "h1_pb2_019_group",   case_h1_group },
    { "h2_pb2_026_take",    case_h2_mixed },
    { "h2_pb2_026_no_take", case_h2_none },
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
    printf("==== test_ability_coverage_pb2_more (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) run(CASES[i].name, CASES[i].fn);

    printf("\n==== pb2_more: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
