/* test_ability_coverage_bp8_mixed.c
 *
 * COVERAGE suite for a MIXED batch of BP08 abilities from the PL!HS-bp8 and
 * PL!-bp8 waves. One case per card (plus a paired control where the ability
 * has a single gate), each driving the card's own printed ability.
 *
 * RUST TWINS
 *   engine/tests/test_modules/rules/ver109_bp08_wave.rs
 *   engine/tests/test_modules/rules/bp08_sections/ (per-card files)
 *   (the exact twin file is named on each section)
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_bp8_mixed\n"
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

/* ══════════════════════════════════════════════════════════════════════════
 * HS-bp8-004 -- 登場: draw 1
 *   twin: rules/ver109_bp08_sections5_9_test.rs
 * ════════════════════════════════════════════════════════════════════════ */
static void case_hs004(void)
{
    const char *no = "PL!HS-bp8-004-P";
    test_game_new(&tg);
    int me = mid(&tg, no);
    if (!pin_id(me, no)) return;
    int filler = mid(&tg, "PL!-sd1-013-SD");
    fill_decks_append(&tg, filler, 10);
    tg.state.p[0].stage[1] = me;
    test_recalc(&tg);
    int hand0 = tg.state.p[0].hand.n;
    int deck0 = tg.state.p[0].deck.n;

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_DEBUT),
          "%s: the 登場 ability is queued", no);
    drain_accept(&tg, 8);

    CHECK_EQ(tg.state.p[0].hand.n, hand0 + 1, "%s: drew one", no);
    CHECK_EQ(tg.state.p[0].deck.n, deck0 - 1, "%s: deck lost one", no);
}

/* ══════════════════════════════════════════════════════════════════════════
 * HS-bp8-013 -- ライブ開始時: a DOLLCHESTRA card in the live zone -> 3 blades
 *   twin: rules/ver109_bp08_sections15_18_test.rs
 * ════════════════════════════════════════════════════════════════════════ */
static void case_hs013(int doll)
{
    const char *no = "PL!HS-bp8-013-N";
    const char *doll_live = "PL!HS-PR-011-PR";   /* DOLLCHESTRA live */
    const char *mus_live  = "PL!-sd1-020-SD";
    test_game_new(&tg);
    int me = mid(&tg, no);
    int live = mid(&tg, doll ? doll_live : mus_live);
    if (!pin_id(me, no)) return;
    if (!pin_id(live, doll ? doll_live : mus_live)) return;
    int filler = mid(&tg, "PL!-sd1-013-SD");
    fill_decks_append(&tg, filler, 10);
    tg.state.p[0].stage[1] = me;
    test_add_to_live(&tg, live);
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START),
          "%s: the ライブ開始時 ability is queued", no);
    drain_accept(&tg, 8);

    CHECK_EQ(test_get_blade_modifier(&tg, me), doll ? 3 : 0,
             "%s: %s live -> %s", no, doll ? "DOLLCHESTRA" : "μ's",
             doll ? "3 blades" : "no blades");
}

/* ══════════════════════════════════════════════════════════════════════════
 * HS-bp8-001 -- 登場: mill 3; if all are スリーズブーケ, activate 2 energy
 *   twin: rules/ver109_bp08_sections15_18_test.rs
 * ════════════════════════════════════════════════════════════════════════ */
static void case_hs001(int all_same)
{
    const char *no = "PL!HS-bp8-001-P";
    const char *s1 = "PL!HS-PR-001-PR";
    const char *s2 = "PL!HS-PR-003-PR";
    const char *s3 = "PL!HS-PR-007-PR";
    const char *other = "PL!-sd1-013-SD";
    test_game_new(&tg);
    int me = mid(&tg, no);
    if (!pin_id(me, no)) return;
    int filler = mid(&tg, "PL!-sd1-013-SD");
    fill_decks_append(&tg, filler, 10);
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].deck.cards[0] = mid(&tg, s1);
    tg.state.p[0].deck.cards[1] = mid(&tg, all_same ? s2 : other);
    tg.state.p[0].deck.cards[2] = mid(&tg, s3);
    test_give_energy(&tg, 2);
    test_set_energy_active(&tg, 0, 0);   /* both energy cards waited */
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_DEBUT),
          "%s: the 登場 ability is queued", no);
    drain_accept(&tg, 8);

    CHECK_EQ(tg.state.p[0].energy_active, all_same ? 2 : 0,
             "%s: %s mill -> %s", no, all_same ? "all-スリーズ" : "mixed",
             all_same ? "2 energy activated" : "no energy activated");
    CHECK_EQ(tg.state.p[0].discard.n >= 3, 1, "%s: three cards were milled", no);
}

/* ══════════════════════════════════════════════════════════════════════════
 * PL!-bp8-007 -- 登場: mill 4; if a μ's live is among them, gain a blade
 *   twin: rules/bp08_sections/nozomi_test.rs
 * ════════════════════════════════════════════════════════════════════════ */
static void case_mus007(int with_live)
{
    const char *no = "PL!-bp8-007-P";
    test_game_new(&tg);
    int me = mid(&tg, no);
    if (!pin_id(me, no)) return;
    int filler = mid(&tg, "PL!-sd1-013-SD");
    fill_decks_append(&tg, filler, 10);
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].deck.cards[0] = with_live ? mid(&tg, "PL!-sd1-020-SD") : filler;
    tg.state.p[0].deck.cards[1] = filler;
    tg.state.p[0].deck.cards[2] = filler;
    tg.state.p[0].deck.cards[3] = filler;
    int discard0 = tg.state.p[0].discard.n;
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_DEBUT),
          "%s: the 登場 ability is queued", no);
    drain_accept(&tg, 8);

    CHECK_EQ(tg.state.p[0].discard.n, discard0 + 4, "%s: four cards milled", no);
    CHECK_EQ(test_get_blade_modifier(&tg, me), with_live ? 1 : 0,
             "%s: %s μ's live in the mill -> %s", no,
             with_live ? "a" : "no", with_live ? "1 blade" : "no blade");
}

/* ══════════════════════════════════════════════════════════════════════════
 * PL!-bp8-019 -- ライブ開始時: at most 1 live placed this turn -> score +2
 *   twin: effects/score/card_score/live_start_single_live_zone_card_bonus_pl_bp8_019_real_walk_test.rs
 * ════════════════════════════════════════════════════════════════════════ */
static void case_mus019(void)
{
    const char *no = "PL!-bp8-019-L";
    test_game_new(&tg);
    int me = mid(&tg, no);
    if (!pin_id(me, no)) return;
    int filler = mid(&tg, "PL!-sd1-013-SD");
    fill_decks_append(&tg, filler, 10);
    test_add_to_live(&tg, me);
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START),
          "%s: the ライブ開始時 ability is queued", no);
    drain_accept(&tg, 8);

    CHECK_EQ(test_get_score_modifier(&tg, me), 2,
             "%s: one live in the zone (<=1 placed) -> +2 score", no);
}

/* ══════════════════════════════════════════════════════════════════════════
 * PL!-bp8-008 -- ライブ成功時 optional discard 1: take a μ's card from your
 *        yell reveal
 *   twin: rules/bp08_sections/hanayo_yell_test.rs
 * ════════════════════════════════════════════════════════════════════════ */
static void case_mus008(void)
{
    const char *no = "PL!-bp8-008-P";
    const char *match = "PL!-sd1-001-SD";   /* μ's member */
    const char *decoy = "PL!S-PR-013-PR";   /* Aqours, wrong group */
    test_game_new(&tg);
    int me = mid(&tg, no);
    int take = mid(&tg, match);
    int fodder = mid(&tg, "PL!-sd1-010-SD");
    if (!pin_id(me, no)) return;
    if (!pin_id(take, match)) return;
    int filler = mid(&tg, "PL!-sd1-013-SD");
    fill_decks_append(&tg, filler, 10);
    test_add_to_live(&tg, me);
    test_add_to_hand(&tg, fodder);
    rb_gsc_push_revealed_card(&tg.state, take);
    rb_gsc_push_revealed_card(&tg.state, mid(&tg, decoy));
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS),
          "%s: the ライブ成功時 ability is queued", no);
    CHECK(pending(&tg), "%s: the optional discard is offered", no);
    const int zero[1] = { 0 };
    rb_resume_with_choice_indices(&tg.state, zero, 1);
    drain_accept(&tg, 8);

    CHECK(bag_has(&tg.state.p[0].hand, take),
          "%s: the μ's card was taken from the reveal", no);
    CHECK(bag_has(&tg.state.p[0].discard, fodder),
          "%s: the discard cost was paid", no);
}

/* ══════════════════════════════════════════════════════════════════════════ */

static void hs013_y(void) { case_hs013(1); }
static void hs013_n(void) { case_hs013(0); }
static void hs001_y(void) { case_hs001(1); }
static void hs001_n(void) { case_hs001(0); }
static void mus007_y(void) { case_mus007(1); }
static void mus007_n(void) { case_mus007(0); }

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
    printf("==== test_ability_coverage_bp8_mixed ====\n");

    run("hs004_debut_draw", case_hs004);
    run("hs013_doll_live", hs013_y);
    run("hs013_mus_live_control", hs013_n);
    run("hs001_all_same_energy", hs001_y);
    run("hs001_mixed_control", hs001_n);
    run("mus007_mill_mus_live", mus007_y);
    run("mus007_mill_no_live_control", mus007_n);
    run("mus019_live_start_score", case_mus019);
    run("mus008_reveal_take", case_mus008);

    printf("\n==== bp8_mixed: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
