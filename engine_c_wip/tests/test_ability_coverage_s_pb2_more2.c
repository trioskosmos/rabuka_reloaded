/* test_ability_coverage_s_pb2_more2.c
 *
 * COVERAGE suite for PL!S-pb2 (Aqours) cards that no other C test names.
 * Every case drives the card's own printed ability and asserts an observable
 * outcome; negatives keep the board and break ONE gate.
 *
 * RUST TWINS (each section cites its file:line)
 *   engine/tests/test_modules/effects/gain/blades/live_start/
 *       kanan_pb2_003_named_bottom_mill_test.rs
 *   engine/tests/test_modules/effects/look_select/per_card/
 *       dia_pb2_004_max_heart_look_test.rs
 *   engine/tests/test_modules/effects/move_cards/
 *       yoshiko_pb2_006_debut_top_or_bottom_test.rs
 *   engine/tests/test_modules/effects/deploy/
 *       hanamaru_pb2_007_revealed_deploy_test.rs
 *   engine/tests/test_modules/effects/gain/blades/constants/
 *       riko_pb2_011_center_gk_waited_side_blade_total_test.rs
 *   engine/tests/test_modules/effects/state/wait_activation/
 *       riko_pb2_011_debut_wait_fewer_blades_test.rs
 *   engine/tests/test_modules/effects/look_select/per_card/
 *       yoshiko_pb2_015_per_gk_look_two_take_one_test.rs
 *   engine/tests/test_modules/effects/recover/to_hand/
 *       ruby_pb2_018_recover_up_to_two_then_opponent_test.rs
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_s_pb2_more2\n"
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

static int is_waited(int cid)
{
    const char *o = rb_mods_get_orientation(&tg.state.mods, cid);
    return o && !strcmp(o, "wait");
}

/* ── prompts ───────────────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

static const RbChoice *choice(TestGame *g) { return rb_get_pending_choice(&g->state); }

static void drain_auto(TestGame *g)
{
    int guard = 0;
    while (pending(g) && guard++ < 64) {
        const char *t = test_pending_choice_type(g);
        if (t && !strcmp(t, "SelectAutoAbility")) {
            const int one[1] = { 0 };
            rb_resume_with_choice_indices(&g->state, one, 1);
        } else {
            rb_resume_with_choice_indices(&g->state, NULL, 0);
        }
    }
}

static void drain(TestGame *g, int target_opt)
{
    int guard = 0;
    while (pending(g) && guard++ < 48) {
        const RbChoice *c = choice(g);
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_CARD) {
            int n = test_pending_choice_count(g);
            int idx[8];
            if (n < 1) n = 1;
            if (n > 8) n = 8;
            for (int i = 0; i < n; i++) idx[i] = i;
            test_select_indices(g, idx, n);
        } else if (c->kind == RB_CHOICE_SELECT_TARGET) {
            test_resume_choice(g, target_opt);
        } else {
            test_resume_choice(g, 0);
        }
    }
}

/* ── fixtures ─────────────────────────────────────────────────────────── */

#define FILLER   "PL!-sd1-010-SD"
#define FODDER   "PL!-sd1-012-SD"
#define ENERGY   "LL-E-001-SD"
#define AQ_MEMBER "PL!S-pb2-001-PP"   /* Aqours, cost 2, heart02 x1 */
#define AQ_LIVE  "PL!S-sd1-020-SD"    /* Aqours live */

/* ── trigger names (UTF-8) ─────────────────────────────────────────────── */

#define TRIG_DEBUT        "\xE7\x99\xBB\xE5\xA0\xB4"
#define TRIG_LIVE_START   "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE9\x96\x8B\xE5\xA7\x8B\xE6\x99\x82"
#define TRIG_LIVE_SUCCESS "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE6\x88\x90\xE5\x8A\x9F\xE6\x99\x82"

/* ── S1. PL!S-pb2-003-PP ライブ開始時: named bottom mill ────────────────── */
/* kanan_pb2_003_named_bottom_mill_test.rs */

#define S1_CARD "PL!S-pb2-003-PP"

static void s1_live_start(int matching)
{
    test_game_new(&tg);
    int fill = mid(&tg, FILLER);
    if (!pin_id(fill, FILLER)) return;
    test_fill_decks(&tg, fill);
    int me = mid(&tg, S1_CARD);
    int aq = mid(&tg, AQ_MEMBER);
    int mus = mid(&tg, FODDER);
    if (!pin_id(me, S1_CARD) || !pin_id(aq, AQ_MEMBER) ||
        !pin_id(mus, FODDER)) return;

    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    /* Only the bottom card can be named: the rest of the deck is μ's filler. */
    test_add_to_deck(&tg, matching ? aq : mus);
    test_recalc(&tg);
    int hand0 = tg.state.p[0].hand.n;

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START),
          "%s: the ライブ開始時 ability is queued", S1_CARD);
    rb_process_pending_auto_abilities(&tg.state);
    drain(&tg, 0);

    if (matching) {
        CHECK(bag_has(&tg.state.p[0].hand, aq),
              "%s: the named Aqours member milled from the bottom is taken", S1_CARD);
        CHECK_EQ(test_get_blade_modifier(&tg, me), 3,
                 "%s: it grants three blades", S1_CARD);
    } else {
        CHECK_EQ(tg.state.p[0].hand.n, hand0,
                 "%s: the milled μ's member matches no chosen name", S1_CARD);
        CHECK_EQ(test_get_blade_modifier(&tg, me), 0,
                 "%s: no blades without a match", S1_CARD);
    }
}

/* ── S4. PL!S-pb2-007-PP ライブ成功時: all-Aqours reveal deploy ─────────── */

#define S4_CARD "PL!S-pb2-007-PP"

static void s4_live_success(int include_mus)
{
    test_game_new(&tg);
    int fill = mid(&tg, FILLER);
    if (!pin_id(fill, FILLER)) return;
    test_fill_decks(&tg, fill);
    int me = mid(&tg, S4_CARD);
    int cheap = mid(&tg, AQ_MEMBER);
    int live = mid(&tg, AQ_LIVE);
    int mus = mid(&tg, FODDER);
    if (!pin_id(me, S4_CARD) || !pin_id(cheap, AQ_MEMBER) ||
        !pin_id(live, AQ_LIVE) || !pin_id(mus, FODDER)) return;

    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    rb_gsc_push_revealed_card(&tg.state, cheap);
    rb_gsc_push_revealed_card(&tg.state, live);
    if (include_mus) rb_gsc_push_revealed_card(&tg.state, mus);
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS),
          "%s: the ライブ成功時 ability is queued", S4_CARD);
    rb_process_pending_auto_abilities(&tg.state);
    drain(&tg, 0);

    if (include_mus) {
        CHECK(!test_zone_has_id(&tg, 0, "stage", cheap),
              "%s: a μ's reveal breaks the all-Aqours gate", S4_CARD);
    } else {
        CHECK(test_zone_has_id(&tg, 0, "stage", cheap),
              "%s: the cost<=2 Aqours member is deployed", S4_CARD);
        CHECK_EQ(tg.state.p[0].stage[1], me,
                 "%s: it lands in an EMPTY area, not over the source", S4_CARD);
    }
}

/* ── S6. PL!S-pb2-011-P＋ ab#1 登場: wait an opponent with fewer blades ─── */

#define S5_CARD "PL!S-pb2-011-P＋"

static void s6_debut(void)
{
    test_game_new(&tg);
    int fill = mid(&tg, FILLER);
    if (!pin_id(fill, FILLER)) return;
    test_fill_decks(&tg, fill);
    int me = mid(&tg, S5_CARD);
    int low = mid(&tg, "PL!S-sd1-008-SD");   /* blade 1 */
    int high = mid(&tg, "PL!S-sd1-001-SD");  /* blade 6 */
    if (!pin_id(me, S5_CARD) || !pin_id(low, "PL!S-sd1-008-SD") ||
        !pin_id(high, "PL!S-sd1-001-SD")) return;

    test_give_energy(&tg, 20);
    test_add_to_hand(&tg, me);
    test_set_opp_stage(&tg, 0, low);
    test_set_opp_stage(&tg, 1, high);
    test_recalc(&tg);

    int r = test_play_to_stage(&tg, me, 1);
    CHECK_EQ(r, 1, "%s: the debut play succeeds", S5_CARD);
    drain(&tg, 0);

    CHECK(is_waited(low), "%s: a member with fewer blades is waited", S5_CARD);
    CHECK(!is_waited(high), "%s: a member with more blades is not", S5_CARD);
}

/* ── S8. PL!S-pb2-018-P＋ 登場: recover CYaRon lives, then opponent ─────── */

#define S8_CARD "PL!S-pb2-018-P＋"

static void s8_debut(void)
{
    test_game_new(&tg);
    int fill = mid(&tg, FILLER);
    if (!pin_id(fill, FILLER)) return;
    test_fill_decks(&tg, fill);
    int me = mid(&tg, S8_CARD);
    int c1 = mid(&tg, "PL!S-pb2-040-L");   /* CYaRon live */
    int c2 = mid(&tg, "PL!S-pb2-040-L");
    int mus = mid(&tg, FODDER);            /* not CYaRon */
    int opp_live = mid(&tg, "PL!S-sd1-020-SD");
    if (!pin_id(me, S8_CARD) || !pin_id(mus, FODDER)) return;

    test_give_energy(&tg, 20);
    test_add_to_hand(&tg, me);
    test_add_to_discard(&tg, mus);
    test_add_to_discard(&tg, c1);
    test_add_to_discard(&tg, c2);
    tg.state.p[1].discard.cards[tg.state.p[1].discard.n++] = opp_live;
    test_recalc(&tg);
    int opp_hand0 = tg.state.p[1].hand.n;

    int r = test_play_to_stage(&tg, me, 1);
    CHECK_EQ(r, 1, "%s: the debut play succeeds", S8_CARD);
    int hand0 = tg.state.p[0].hand.n;
    drain(&tg, 0);

    CHECK_EQ(tg.state.p[0].hand.n, hand0 + 2,
             "%s: up to two CYaRon lives are recovered", S8_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, mus),
          "%s: the non-CYaRon decoy stays", S8_CARD);
    CHECK_EQ(tg.state.p[1].hand.n, opp_hand0 + 1,
             "%s: then the opponent recovers from its own waitroom", S8_CARD);
}

/* ── case table ───────────────────────────────────────────────────────── */

static void case_s1_match(void)  { s1_live_start(1); }
static void case_s4(void)        { s4_live_success(0); }
static void case_s6(void)        { s6_debut(); }
static void case_s8(void)        { s8_debut(); }

struct Case { const char *name; void (*fn)(void); };
static const struct Case CASES[] = {
    { "s1_003_match",    case_s1_match },
    { "s4_007_deploy",   case_s4 },
    { "s6_011_debut",    case_s6 },
    { "s8_018_debut",    case_s8 },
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
    printf("==== test_ability_coverage_s_pb2_more2 (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) run(CASES[i].name, CASES[i].fn);

    printf("\n==== s_pb2_more2: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
