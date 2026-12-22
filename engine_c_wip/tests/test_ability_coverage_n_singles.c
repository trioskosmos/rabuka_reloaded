/* test_ability_coverage_n_singles.c
 *
 * COVERAGE suite for PL!N (虹ヶ咲) singles that no other C test names.
 * Every case drives the card's own printed ability and asserts an observable
 * outcome; every negative has a paired positive control.
 *
 *   N1. PL!N-sd1-008-P   登場: activate 2 energy.
 *   N2. PL!N-PR-023-PR  自動 [turn 1] on yell: if 3+ revealed member cards
 *                       share one group name -> heart01 + heart04.
 *   N3. PL!N-PR-037-PR  ライブ開始時: may put 2 member cards from the discard
 *                       under the deck; if their heart total is >= 12,
 *                       gain 3 blades.
 *
 * RUST TWINS
 *   engine/tests/test_modules/effects/energy/
 *       debut_activate_two_energies_hs_bp1_001_kaho_n_sd1_008_emma_test.rs:76-96
 *   engine/tests/test_modules/effects/gain/blades/per_card/
 *       yell_same_group_members_multi_color_hearts_test.rs
 *   engine/tests/test_modules/abilities/new_pr_cards/promo_pr_abilities_test.rs:200-238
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_n_singles\n"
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

static int printed_cost(int cid)
{
    Card c;
    int v = -1;
    if (cid >= 0 && rb_decode_card_by_index((uint32_t)cid, &c)) { v = c.cost; rb_free_card(&c); }
    return v;
}

/* Total printed base hearts (card.rs::total_hearts, the base-heart branch). */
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

static void drain_auto(TestGame *g)
{
    int guard = 0;
    while (pending(g) && guard++ < 64) {
        const char *t = test_pending_choice_type(g);
        if (t && !strcmp(t, "SelectAutoAbility")) pick(g, 0);
        else skip(g);
    }
}

static void tas(TestGame *g, int pl)
{
    rb_queue_trigger_abilities(&g->state, pl, RB_TSTR_AUTO);
    rb_process_pending_auto_abilities(&g->state);
    rb_drain_ability_queue(&g->state);
}

/* ── N1. PL!N-sd1-008-P -- debut activates 2 energy ────────────────────── */

static void n1_debut(const char *no)
{
    test_game_new(&tg);
    int me = mid(&tg, no);
    if (!pin_id(me, no)) return;
    int cost = printed_cost(me);
    CHECK(cost > 0, "%s: has a printed cost", no);

    /* Seed more cards than the cost, mark only `cost` active (the Rust twin's
     * active prefix + wait-side tail), then debut through the real play path. */
    test_give_energy(&tg, cost + 2);
    test_set_energy_active(&tg, 0, cost);
    CHECK_EQ(tg.state.p[0].energy_active, cost, "%s: setup guard", no);
    test_add_to_hand(&tg, me);

    int r = test_play_to_stage(&tg, me, 1);
    CHECK_EQ(r, 1, "%s: the debut play succeeds", no);

    int expect = strcmp(no, "PL!N-sd1-008-P") == 0 ? 2 : 0;
    CHECK_EQ(tg.state.p[0].energy_active, expect,
             "%s: cost paid to 0, the 登場 re-activates exactly %d", no, expect);
    CHECK_EQ(tg.state.p[0].energy.n, cost + 2,
             "%s: activating supplies and consumes nothing", no);
}

/* ── N2. PL!N-PR-023-PR -- yell, 3 same-group members -> heart01+04 ────── */

#define N2_CARD "PL!N-PR-023-PR"
/* Fixtures already named by other suites -- never a gap card, or the census
 * would count a mere mention as coverage. */
#define N2_M1   "PL!N-PR-003-PR"
#define N2_M2   "PL!N-PR-009-PR"
#define N2_OTH  "PL!-sd1-010-SD"   /* mu's, a different group */

static void n2_yell(int same_group)
{
    test_game_new(&tg);
    int me = mid(&tg, N2_CARD);
    int m1 = mid(&tg, N2_M1);
    int m2 = mid(&tg, N2_M2);
    int ot = mid(&tg, N2_OTH);
    if (!pin_id(me, N2_CARD) || !pin_id(m1, N2_M1) ||
        !pin_id(m2, N2_M2) || !pin_id(ot, N2_OTH)) return;

    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    rb_gsc_push_revealed_card(&tg.state, m1);
    rb_gsc_push_revealed_card(&tg.state, m2);
    rb_gsc_push_revealed_card(&tg.state, same_group ? mid(&tg, N2_M1) : ot);
    tg.state.yell_occurred = 1;
    test_recalc(&tg);

    tas(&tg, 0);
    drain_auto(&tg);

    if (same_group) {
        CHECK_EQ(test_get_heart_modifier(&tg, me, 1), 1,
                 "%s: three same-group reveals -> heart01 x1", N2_CARD);
        CHECK_EQ(test_get_heart_modifier(&tg, me, 4), 1,
                 "%s: three same-group reveals -> heart04 x1", N2_CARD);
    } else {
        CHECK_EQ(test_get_heart_modifier(&tg, me, 1), 0,
                 "%s: only two share a group -> no heart01", N2_CARD);
        CHECK_EQ(test_get_heart_modifier(&tg, me, 4), 0,
                 "%s: only two share a group -> no heart04", N2_CARD);
    }
}

/* ── N3. PL!N-PR-037-PR -- live start, deck-bottom heart total ──────────── */

#define N3_CARD "PL!N-PR-037-PR"
#define N3_SIX  "PL!-sd1-009-SD"   /* 6 hearts (the Rust twin's fixture) */
#define N3_TWO  "PL!-sd1-010-SD"   /* 2 hearts (the Rust twin's fixture) */
/* ライブ開始時 */
#define TRIG_LIVE_START \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE9\x96\x8B\xE5\xA7\x8B\xE6\x99\x82"

static void n3_live_start(int big)
{
    test_game_new(&tg);
    int me = mid(&tg, N3_CARD);
    int six = mid(&tg, N3_SIX);
    int six2 = mid(&tg, N3_SIX);
    int two = mid(&tg, N3_TWO);
    if (!pin_id(me, N3_CARD) || !pin_id(six, N3_SIX) ||
        !pin_id(six2, N3_SIX) || !pin_id(two, N3_TWO)) return;

    CHECK_EQ(printed_heart_total(six), 6, "fixture: N3_SIX prints 6 hearts");
    CHECK_EQ(printed_heart_total(two), 2, "fixture: N3_TWO prints 2 hearts");

    /* Mirror promo_pr_abilities_test.rs:205-218: the card on the STAGE, the
     * two member cards in the waitroom, the trigger fired on the card. */
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    test_add_to_discard(&tg, six);
    test_add_to_discard(&tg, big ? six2 : two);
    test_recalc(&tg);

    int deck0 = tg.state.p[0].deck.n;
    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START),
          "%s: the ライブ開始時 ability is queued", N3_CARD);
    rb_process_pending_auto_abilities(&tg.state);

    /* The optional deck-bottom cost: PAY it (index 1 on the SelectTarget
     * pay/skip gate, as test_parity_deploy_recover.c:1128-1131 does), then take
     * both members from the discard. */
    int guard = 0;
    while (pending(&tg) && guard++ < 16) {
        const RbChoice *c = rb_get_pending_choice(&tg.state);
        if (c && c->kind == RB_CHOICE_SELECT_CARD) {
            const int two[2] = { 0, 1 };
            rb_resume_with_choice_indices(&tg.state, two, 2);
        } else {
            const int one[1] = { 1 };
            rb_resume_with_choice_indices(&tg.state, one, 1);
        }
    }

    int expect = big ? 3 : 0;
    CHECK_EQ(test_get_blade_modifier(&tg, me), expect,
             "%s: heart total %d -> %d blade(s)",
             N3_CARD, big ? 12 : 8, expect);
    CHECK_EQ(tg.state.p[0].deck.n, deck0 + 2,
             "%s: both member cards went under the deck", N3_CARD);
}

/* ── case table ───────────────────────────────────────────────────────── */

static void case_n1_emma(void) { n1_debut("PL!N-sd1-008-P"); }
static void case_n1_plain(void) { n1_debut("PL!-sd1-010-SD"); }
static void case_n2_same(void) { n2_yell(1); }
static void case_n2_mixed(void) { n2_yell(0); }
static void case_n3_big(void) { n3_live_start(1); }
static void case_n3_small(void) { n3_live_start(0); }

struct Case { const char *name; void (*fn)(void); };
static const struct Case CASES[] = {
    { "n1_sd1_008_debut",  case_n1_emma },
    { "n1_plain_control", case_n1_plain },
    { "n2_pr_023_same",    case_n2_same },
    { "n2_pr_023_mixed",   case_n2_mixed },
    { "n3_pr_037_big",     case_n3_big },
    { "n3_pr_037_small",   case_n3_small },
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
    printf("==== test_ability_coverage_n_singles (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) run(CASES[i].name, CASES[i].fn);

    printf("\n==== n_singles: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
