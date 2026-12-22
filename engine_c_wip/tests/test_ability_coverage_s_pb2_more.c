/* test_ability_coverage_s_pb2_more.c
 *
 * COVERAGE suite for the remaining PL!S-pb2 (PBLS02) cards the existing
 * test_ability_coverage_s_pb2.c does not name. One case per card (plus a
 * paired control that keeps the board and breaks ONE gate), every assertion an
 * observable outcome: a zone move, a modifier value, a hand/deck size.
 *
 *   P2. PL!S-pb2-020-N   登場: mill 4; if all share one unit name, choose
 *                        heart02/04/05 and gain one of it.
 *   P3. PL!S-pb2-033-N   自動 [turn 1]: when you yell and a live card is among
 *                        the reveals, gain heart05 x2 until live end.
 *   P4. PL!S-pb2-017-P＋ 登場: with another Guilty Kiss member, choose draw 1
 *                        OR heart05 + a gained auto; alone, no choice.
 *
 * RUST TWINS (each case cites its file)
 *   effects/gain/hearts/per_card/riko_pb2_020_mill4_same_unit_choose_heart_test.rs
 *   jidou/yell/yoshiko_pb2_033_yell_live_heart05_test.rs
 *   effects/choice/per_card/mari_pb2_017_debut_choice_draw_or_heart05_gain_test.rs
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_s_pb2_more\n"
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
/* 登場 */
#define TRIG_DEBUT \
    "\xE7\x99\xBB\xE5\xA0\xB4"
/* 自動 */
#define TRIG_AUTO \
    "\xE8\x87\xAA\xE5\x8B\x95"

/* ── prompts ───────────────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

static const RbChoice *choice(TestGame *g) { return rb_get_pending_choice(&g->state); }

/* Answer a heart-colour prompt by the option text (e.g. "heart05"). */
static int answer_heart_by_text(TestGame *g, const char *want)
{
    const RbChoice *c = choice(g);
    if (!c || c->kind != RB_CHOICE_SELECT_HEART_COLOR) return -1;
    for (int i = 0; i < c->n_heart_options; i++)
        if (!strcmp(c->heart_options[i], want)) {
            rb_resume_with_choice(&g->state, i);
            return i;
        }
    return -1;
}

/* ── fixtures ──────────────────────────────────────────────────────────── */

#define FILLER      "PL!-sd1-010-SD"   /* μ's member, cost 4           */
#define AQ_MEMBER   "PL!S-PR-013-PR"   /* Aqours/CYaRon member         */
#define MUS_MEMBER  "PL!-sd1-001-SD"   /* μ's member                   */
#define GK_MEMBER   "PL!S-PR-018-PR"   /* Guilty Kiss member           */
#define YELL_LIVE   "PL!-sd1-020-SD"   /* a live card                  */

#define H05 5

static int hand_has(TestGame *g, int cid)
{
    for (int i = 0; i < g->state.p[0].hand.n; i++)
        if (g->state.p[0].hand.cards[i] == cid) return 1;
    return 0;
}

/* ══════════════════════════════════════════════════════════════════════════
 * P2. PL!S-pb2-020-N -- mill 4; same unit name -> choose a heart
 *     twin: effects/gain/hearts/per_card/riko_pb2_020_mill4_same_unit_choose_heart_test.rs
 * ════════════════════════════════════════════════════════════════════════ */
#define P2_CARD "PL!S-pb2-020-N"

static int p2_setup(int same_unit)
{
    test_game_new(&tg);
    int me = mid(&tg, P2_CARD);
    int filler = mid(&tg, FILLER);
    if (!pin_id(me, P2_CARD)) return -1;
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    /* A real deck first: the mill draws from deck.n, not from raw slots. */
    for (int i = 0; i < 10; i++) test_add_to_deck(&tg, filler);
    for (int i = 0; i < 4; i++)
        tg.state.p[0].deck.cards[i] =
            mid(&tg, same_unit ? MUS_MEMBER : (i == 3 ? AQ_MEMBER : MUS_MEMBER));
    test_recalc(&tg);
    return me;
}

static void case_p2_same_unit_heart(void)
{
    int me = p2_setup(1);
    if (me < 0) return;
    int deck0 = tg.state.p[0].deck.n;

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_DEBUT),
          "%s: the 登場 ability is queued", P2_CARD);
    CHECK(pending(&tg), "%s: same-unit mill offers the heart choice", P2_CARD);
    int picked = answer_heart_by_text(&tg, "heart05");
    CHECK(picked >= 0, "%s: heart05 is among the offered colours", P2_CARD);
    while (pending(&tg)) rb_resume_with_choice(&tg.state, 0);

    CHECK_EQ(tg.state.p[0].deck.n, deck0 - 4, "%s: four cards were milled", P2_CARD);
    CHECK_EQ(test_get_heart_modifier(&tg, me, H05), 1,
             "%s: the chosen heart05 is GAINED (additive, not converted)", P2_CARD);
    CHECK_EQ(test_get_heart_modifier(&tg, me, 2), 0,
             "%s: unchosen colours gain nothing", P2_CARD);
}

static void case_p2_mixed_unit_no_heart(void)
{
    int me = p2_setup(0);
    if (me < 0) return;
    int deck0 = tg.state.p[0].deck.n;

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_DEBUT),
          "%s: the 登場 ability is queued", P2_CARD);
    CHECK(!pending(&tg), "%s: mixed unit names -> no heart choice", P2_CARD);
    CHECK_EQ(tg.state.p[0].deck.n, deck0 - 4, "%s: the mill still happens", P2_CARD);
    CHECK_EQ(test_get_heart_modifier(&tg, me, H05), 0,
             "%s: no heart is gained", P2_CARD);
}

/* ══════════════════════════════════════════════════════════════════════════
 * P3. PL!S-pb2-033-N -- yell auto: live among reveals -> heart05 x2
 *     twin: jidou/yell/yoshiko_pb2_033_yell_live_heart05_test.rs
 * ════════════════════════════════════════════════════════════════════════ */
#define P3_CARD "PL!S-pb2-033-N"

static int p3_setup(int with_live)
{
    test_game_new(&tg);
    int me = mid(&tg, P3_CARD);
    int live = mid(&tg, YELL_LIVE);
    int filler = mid(&tg, FILLER);
    if (!pin_id(me, P3_CARD)) return -1;
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    if (with_live) rb_gsc_push_revealed_card(&tg.state, live);
    rb_gsc_push_revealed_card(&tg.state, filler);
    tg.state.yell_occurred = 1;
    test_recalc(&tg);
    return me;
}

static void case_p3_live_revealed(void)
{
    int me = p3_setup(1);
    if (me < 0) return;
    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_AUTO),
          "%s: the yell 自動 ability is queued", P3_CARD);
    while (pending(&tg)) rb_resume_with_choice(&tg.state, 0);
    CHECK_EQ(test_get_heart_modifier(&tg, me, H05), 2,
             "%s: live among reveals -> heart05 x2", P3_CARD);

    /* ターン1回: firing again this turn adds nothing. */
    tg.state.yell_occurred = 1;
    test_fire_trigger_on_card(&tg, me, TRIG_AUTO);
    while (pending(&tg)) rb_resume_with_choice(&tg.state, 0);
    CHECK_EQ(test_get_heart_modifier(&tg, me, H05), 2,
             "%s: turn-1 limit blocks the second gain", P3_CARD);
}

static void case_p3_no_live(void)
{
    int me = p3_setup(0);
    if (me < 0) return;
    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_AUTO),
          "%s: the yell 自動 ability is queued", P3_CARD);
    while (pending(&tg)) rb_resume_with_choice(&tg.state, 0);
    CHECK_EQ(test_get_heart_modifier(&tg, me, H05), 0,
             "%s: no live among reveals -> no heart05", P3_CARD);
}

/* ══════════════════════════════════════════════════════════════════════════
 * P4. PL!S-pb2-017-P＋ -- debut choice: draw 1 OR heart05 + gained auto
 *     twin: effects/choice/per_card/mari_pb2_017_debut_choice_draw_or_heart05_gain_test.rs
 * ════════════════════════════════════════════════════════════════════════ */
#define P4_CARD "PL!S-pb2-017-P\xEF\xBC\x8B"

static int p4_setup(int with_gk)
{
    test_game_new(&tg);
    int me = mid(&tg, P4_CARD);
    if (!pin_id(me, P4_CARD)) return -1;
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    if (with_gk) {
        int gk = mid(&tg, GK_MEMBER);
        if (!pin_id(gk, GK_MEMBER)) return -1;
        tg.state.p[0].stage[0] = gk;
        tg.state.p[0].stage_wait[0] = 0;
    }
    int filler = mid(&tg, FILLER);
    for (int i = 0; i < 10; i++) test_add_to_deck(&tg, filler);
    test_recalc(&tg);
    return me;
}

static void case_p4_draw_branch(void)
{
    int me = p4_setup(1);
    if (me < 0) return;
    int hand0 = tg.state.p[0].hand.n;
    int deck0 = tg.state.p[0].deck.n;

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_DEBUT),
          "%s: the 登場 ability is queued", P4_CARD);
    CHECK(pending(&tg), "%s: the choice is offered with another GK member", P4_CARD);
    if (pending(&tg)) rb_resume_with_choice(&tg.state, 0);   /* draw 1 */
    while (pending(&tg)) rb_resume_with_choice(&tg.state, 0);

    CHECK_EQ(tg.state.p[0].hand.n, hand0 + 1, "%s: draw branch drew one", P4_CARD);
    CHECK_EQ(tg.state.p[0].deck.n, deck0 - 1, "%s: from the deck", P4_CARD);
    CHECK_EQ(test_get_heart_modifier(&tg, me, H05), 0,
             "%s: draw branch grants no heart05", P4_CARD);
}

static void case_p4_heart_branch(void)
{
    int me = p4_setup(1);
    if (me < 0) return;
    int hand0 = tg.state.p[0].hand.n;

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_DEBUT),
          "%s: the 登場 ability is queued", P4_CARD);
    CHECK(pending(&tg), "%s: the choice is offered with another GK member", P4_CARD);
    if (pending(&tg)) rb_resume_with_choice(&tg.state, 1);   /* heart05 + auto */
    while (pending(&tg)) rb_resume_with_choice(&tg.state, 0);

    CHECK_EQ(tg.state.p[0].hand.n, hand0, "%s: the gain branch draws nothing", P4_CARD);
    CHECK_EQ(test_get_heart_modifier(&tg, me, H05), 1,
             "%s: the gain branch grants heart05", P4_CARD);
    CHECK_EQ(test_get_heart_modifier(&tg, me, 2), 0,
             "%s: only heart05 is granted", P4_CARD);
}

static void case_p4_alone_no_choice(void)
{
    int me = p4_setup(0);
    if (me < 0) return;
    int hand0 = tg.state.p[0].hand.n;

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_DEBUT),
          "%s: the 登場 ability is queued", P4_CARD);
    CHECK(!pending(&tg), "%s: alone (self excluded) -> no choice", P4_CARD);
    CHECK_EQ(tg.state.p[0].hand.n, hand0, "%s: nothing drawn", P4_CARD);
    CHECK_EQ(test_get_heart_modifier(&tg, me, H05), 0,
             "%s: no heart05 without the choice", P4_CARD);
}

/* ── registry ──────────────────────────────────────────────────────────── */

static void (*const CASE_FNS[])(void) = {
    case_p2_same_unit_heart,
    case_p2_mixed_unit_no_heart,
    case_p3_live_revealed,
    case_p3_no_live,
    case_p4_draw_branch,
    case_p4_heart_branch,
    case_p4_alone_no_choice,
};
static const char *const CASE_NAMES[] = {
    "p2_pb2_020_same_unit",
    "p2_pb2_020_mixed_control",
    "p3_pb2_033_live",
    "p3_pb2_033_no_live_control",
    "p4_pb2_017_draw",
    "p4_pb2_017_heart",
    "p4_pb2_017_alone_control",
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
    printf("==== test_ability_coverage_s_pb2_more (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) run(CASE_NAMES[i], CASE_FNS[i]);

    printf("\n==== s_pb2_more: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
