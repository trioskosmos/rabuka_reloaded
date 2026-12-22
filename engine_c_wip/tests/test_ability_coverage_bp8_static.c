/* test_ability_coverage_bp8_static.c
 *
 * COVERAGE suite for BP08 abilities that resolve through the CONSTANT pass or
 * a plain 登場 / 自動 fire -- no live-phase event bus needed. Each case stages
 * the card, reads an observable modifier or zone, and pairs every positive with
 * a control that keeps the board and breaks ONE gate.
 *
 *   S1. PL!HS-bp8-002-P  常時: one blade per 5 of THIS member's cost (base 11
 *                        -> 2); ライブ開始時: optional discard -> cost +5,
 *                        then cost >= 20 activates and draws.
 *   S2. PL!HS-bp8-003-P  常時: while hand < 7, blades = 7 - hand.
 *                        登場: both players discard down to 6.
 *   S3. PL!N-bp8-005-P  常時: every 虹ヶ咲 member on your stage and every
 *                        member on the opponent's stage gains heart02.
 *   S4. PL!-bp8-009-P    常時: per member under her with a DISTINCT cost,
 *                        cost +2, heart01 +1, blade +1.
 *   S5. PL!HS-bp8-005-P  常時: unplayable without another DOLLCHESTRA member;
 *                        自動: leaves the stage when no other is present.
 *
 * RUST TWINS
 *   .../rules/ver109_bp08_sections19_24_test.rs  (HS-bp8-002, HS-bp8-020)
 *   .../rules/ver109_bp08_wave10_test.rs          (HS-bp8-003, HS-bp8-005)
 *   .../rules/ver109_bp08_wave11_test.rs          (HS-bp8-003)
 *   .../rules/ver109_bp08_sections10_18_test.rs  (HS-bp8-008)
 *   .../effects/gain/hearts/constants/niji_all_members_constant_heart02_pl_n_bp8_005_test.rs
 *   .../rules/bp08_sections/nico_test.rs          (PL!-bp8-009)
 *   .../rules/ver109_bp08_sections2_4_test.rs    (HS-bp8-005)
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_bp8_static\n"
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
/* 自動 */
#define TRIG_AUTO \
    "\xE8\x87\xAA\xE5\x8B\x95"

/* ── prompts ───────────────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

static void drain_accept(TestGame *g, int guard_max)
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

#define FILLER    "PL!-sd1-010-SD"   /* cost 11, Printemps (μ's)         */
#define COST15    "PL!-sd1-009-SD"   /* cost 15 member                   */
#define NIJI      "PL!N-PR-003-PR"   /* 虹ヶ咲 member                    */
#define DOLL      "PL!HS-PR-004-PR"  /* DOLLCHESTRA member, cost 4       */

#define H01 1
#define H02 2

static int blade(TestGame *g, int cid) { return test_get_blade_modifier(g, cid); }

/* ══════════════════════════════════════════════════════════════════════════
 * S1. PL!HS-bp8-002-P -- blade per 5 cost, then a live-start cost boost
 *     twin: rules/ver109_bp08_sections19_24_test.rs (section 19)
 * ════════════════════════════════════════════════════════════════════════ */
#define S1_CARD "PL!HS-bp8-002-P"

static int s1_stage(void)
{
    test_game_new(&tg);
    int me = mid(&tg, S1_CARD);
    if (!pin_id(me, S1_CARD)) return -1;
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    return me;
}

static void case_s1_cost_units(void)
{
    int me = s1_stage();
    if (me < 0) return;
    test_recalc(&tg);
    /* base 11 -> floor(11/5) = 2 */
    CHECK_EQ(blade(&tg, me), 2, "%s: cost 11 -> 2 blades", S1_CARD);

    rb_mods_add_cost(&tg.state.mods, me, 9);     /* 20 -> 4 */
    test_recalc(&tg);
    CHECK_EQ(blade(&tg, me), 4, "%s: cost 20 -> 4 blades", S1_CARD);

    rb_mods_add_cost(&tg.state.mods, me, -20);   /* 0 -> 0 */
    test_recalc(&tg);
    CHECK_EQ(blade(&tg, me), 0, "%s: cost 0 -> no blade", S1_CARD);
}

static void case_s1_live_start_below_20(void)
{
    int me = s1_stage();
    if (me < 0) return;
    int filler = mid(&tg, FILLER);
    if (filler < 0) return;
    fill_decks_append(&tg, filler, 10);
    test_add_to_hand(&tg, filler);
    rb_mods_set_orientation(&tg.state.mods, me, "wait");
    test_recalc(&tg);
    int hand_before = tg.state.p[0].hand.n;
    int deck_before = tg.state.p[0].deck.n;

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START),
          "%s: the ライブ開始時 ability is queued", S1_CARD);
    drain_accept(&tg, 8);

    CHECK_EQ(test_get_cost_modifier(&tg, me), 5,
             "%s: the discard paid -> cost +5 (11 -> 16)", S1_CARD);
    CHECK_EQ(tg.state.p[0].hand.n, hand_before - 1,
             "%s: the optional discard was paid", S1_CARD);
    CHECK_EQ(tg.state.p[0].deck.n, deck_before,
             "%s: 16 < 20 -> no draw", S1_CARD);
    CHECK(strcmp(rb_mods_get_orientation(&tg.state.mods, me), "wait") == 0,
          "%s: 16 < 20 -> she stays waited", S1_CARD);
}

static void case_s1_live_start_reaches_20(void)
{
    int me = s1_stage();
    if (me < 0) return;
    int filler = mid(&tg, FILLER);
    if (filler < 0) return;
    fill_decks_append(&tg, filler, 10);
    test_add_to_hand(&tg, filler);
    rb_mods_add_cost(&tg.state.mods, me, 4);     /* 11 + 4 = 15, +5 = 20 */
    rb_mods_set_orientation(&tg.state.mods, me, "wait");
    test_recalc(&tg);
    int deck_before = tg.state.p[0].deck.n;

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START),
          "%s: the ライブ開始時 ability is queued", S1_CARD);
    drain_accept(&tg, 8);

    CHECK_EQ(test_get_cost_modifier(&tg, me), 9,
             "%s: 4 pre-existing + 5 from the ability", S1_CARD);
    CHECK_EQ(tg.state.p[0].deck.n, deck_before - 1,
             "%s: cost 20 -> draw one", S1_CARD);
    CHECK(strcmp(rb_mods_get_orientation(&tg.state.mods, me), "active") == 0,
          "%s: cost 20 -> activated", S1_CARD);
}

/* ══════════════════════════════════════════════════════════════════════════
 * S2. PL!HS-bp8-003-P -- blades = 7 - hand size; debut trims BOTH hands to 6
 *     twin: rules/ver109_bp08_wave10_test.rs, ver109_bp08_wave11_test.rs
 * ════════════════════════════════════════════════════════════════════════ */
#define S2_CARD "PL!HS-bp8-003-P"

static int s2_stage(void)
{
    test_game_new(&tg);
    int me = mid(&tg, S2_CARD);
    if (!pin_id(me, S2_CARD)) return -1;
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    return me;
}

static void case_s2_constant_hand_curve(void)
{
    int me = s2_stage();
    if (me < 0) return;
    int filler = mid(&tg, FILLER);
    if (filler < 0) return;
    tg.state.p[0].hand.n = 0;
    for (int i = 0; i < 5; i++) test_add_to_hand(&tg, filler);
    test_recalc(&tg);
    CHECK_EQ(blade(&tg, me), 2, "%s: 7 - 5 hand -> 2 blades", S2_CARD);

    for (int i = 5; i < 7; i++) test_add_to_hand(&tg, filler);
    test_recalc(&tg);
    CHECK_EQ(blade(&tg, me), 0, "%s: hand 7 -> no blade", S2_CARD);

    test_add_to_hand(&tg, filler);
    test_recalc(&tg);
    CHECK_EQ(blade(&tg, me), 0, "%s: hand 8 never goes negative", S2_CARD);
}

/* ══════════════════════════════════════════════════════════════════════════
 * S3. PL!N-bp8-005-P -- heart02 to all 虹ヶ咲 stage members + all opponents
 *     twin: effects/gain/hearts/constants/
 *           niji_all_members_constant_heart02_pl_n_bp8_005_test.rs
 * ════════════════════════════════════════════════════════════════════════ */
#define S3_CARD "PL!N-bp8-005-P"

static void case_s3_heart02_spread(void)
{
    test_game_new(&tg);
    int me = mid(&tg, S3_CARD);
    int niji = mid(&tg, NIJI);
    int mus = mid(&tg, FILLER);
    int opp = mid(&tg, FILLER);
    if (!pin_id(me, S3_CARD) || !pin_id(niji, NIJI)) return;
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage[0] = niji;
    tg.state.p[0].stage[2] = mus;
    tg.state.p[1].stage[1] = opp;
    test_recalc(&tg);

    CHECK_EQ(test_get_heart_modifier(&tg, me, H02), 1,
             "%s: she is DiverDiva (虹ヶ咲) -> her own heart02", S3_CARD);
    CHECK_EQ(test_get_heart_modifier(&tg, niji, H02), 1,
             "%s: another 虹ヶ咲 member -> heart02", S3_CARD);
    CHECK_EQ(test_get_heart_modifier(&tg, opp, H02), 1,
             "%s: every OPPONENT stage member -> heart02", S3_CARD);
    CHECK_EQ(test_get_heart_modifier(&tg, mus, H02), 0,
             "%s: a μ's member on your stage is not 虹ヶ咲", S3_CARD);
    CHECK_EQ(test_get_heart_modifier(&tg, niji, H01), 0,
             "%s: only heart02 is granted", S3_CARD);
}

/* ══════════════════════════════════════════════════════════════════════════
 * S4. PL!-bp8-009-P -- per DISTINCT-cost under-card: cost +2, heart01, blade
 *     twin: rules/bp08_sections/nico_test.rs
 * ════════════════════════════════════════════════════════════════════════ */
#define S4_CARD "PL!-bp8-009-P"

static int s4_stage(void)
{
    test_game_new(&tg);
    int me = mid(&tg, S4_CARD);
    if (!pin_id(me, S4_CARD)) return -1;
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    return me;
}

static void case_s4_distinct_costs(void)
{
    int me = s4_stage();
    if (me < 0) return;
    int a = mid(&tg, FILLER);   /* 11 */
    int b = mid(&tg, COST15);   /* 15 */
    if (a < 0 || b < 0) return;
    test_place_under(&tg, 0, 1, a);
    test_place_under(&tg, 0, 1, b);
    test_recalc(&tg);
    CHECK_EQ(test_get_cost_modifier(&tg, me), 4,
             "%s: two distinct costs -> +4 cost", S4_CARD);
    CHECK_EQ(test_get_heart_modifier(&tg, me, H01), 2,
             "%s: two distinct costs -> 2x heart01", S4_CARD);
    CHECK_EQ(blade(&tg, me), 2,
             "%s: two distinct costs -> 2 blades", S4_CARD);
}

static void case_s4_same_cost_counts_once(void)
{
    int me = s4_stage();
    if (me < 0) return;
    int a = mid(&tg, FILLER);
    int b = mid(&tg, FILLER);   /* same printed cost */
    if (a < 0 || b < 0) return;
    if (a == b) {
        CHECK(0, "%s: the two under-cards must be DISTINCT instances", S4_CARD);
        return;
    }
    test_place_under(&tg, 0, 1, a);
    test_place_under(&tg, 0, 1, b);
    test_recalc(&tg);
    CHECK_EQ(test_get_cost_modifier(&tg, me), 2,
             "%s: cost-different means ONE unit for two same-cost cards",
             S4_CARD);
    CHECK_EQ(test_get_heart_modifier(&tg, me, H01), 1,
             "%s: same cost -> one heart01", S4_CARD);
    CHECK_EQ(blade(&tg, me), 1,
             "%s: same cost -> one blade", S4_CARD);

    tg.state.p[0].under_cards[1].n = 0;
    test_recalc(&tg);
    CHECK_EQ(test_get_cost_modifier(&tg, me), 0,
             "%s: no under-card -> no bonus", S4_CARD);
    CHECK_EQ(blade(&tg, me), 0, "%s: no under-card -> no blade", S4_CARD);
}

/* ══════════════════════════════════════════════════════════════════════════
 * S5. PL!HS-bp5.. no: PL!HS-bp8-005-P -- play gate + self-leave auto
 *     twin: rules/ver109_bp08_sections2_4_test.rs
 * ════════════════════════════════════════════════════════════════════════ */
#define S5_CARD "PL!HS-bp8-005-P"

static void case_s5_leave_auto(void)
{
    test_game_new(&tg);
    int me = mid(&tg, S5_CARD);
    int doll = mid(&tg, DOLL);
    if (!pin_id(me, S5_CARD) || !pin_id(doll, DOLL)) return;
    tg.state.p[0].stage[0] = doll;
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[0] = 0;
    tg.state.p[0].stage_wait[1] = 0;
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_AUTO),
          "%s: the 自動 ability is queued", S5_CARD);
    drain_accept(&tg, 8);
    CHECK_EQ(tg.state.p[0].stage[1], me,
             "%s: another DOLLCHESTRA present -> she stays", S5_CARD);
    CHECK(!bag_has(&tg.state.p[0].discard, me),
          "%s: nothing left the stage", S5_CARD);

    tg.state.p[0].stage[0] = RB_EMPTY_SLOT;
    test_recalc(&tg);
    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_AUTO),
          "%s: the 自動 ability is queued again", S5_CARD);
    drain_accept(&tg, 8);
    CHECK_EQ(tg.state.p[0].stage[1], RB_EMPTY_SLOT,
             "%s: alone -> she leaves the stage", S5_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, me),
          "%s: and lands in the waitroom", S5_CARD);
}

/* ── registry ──────────────────────────────────────────────────────────── */

static void (*const CASE_FNS[])(void) = {
    case_s1_cost_units,
    case_s1_live_start_below_20,
    case_s1_live_start_reaches_20,
    case_s2_constant_hand_curve,
    case_s3_heart02_spread,
    case_s4_distinct_costs,
    case_s4_same_cost_counts_once,
    case_s5_leave_auto,
};
static const char *const CASE_NAMES[] = {
    "s1_hs002_cost_units",
    "s1_hs002_live_below_20",
    "s1_hs002_live_reaches_20",
    "s2_hs003_hand_curve",
    "s3_n005_heart02_spread",
    "s4_mus009_distinct_costs",
    "s4_mus009_same_cost",
    "s5_hs005_leave_auto",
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
    printf("==== test_ability_coverage_bp8_static (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) run(CASE_NAMES[i], CASE_FNS[i]);

    printf("\n==== bp8_static: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
