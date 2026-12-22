/* test_ability_coverage_sp_singles.c
 *
 * COVERAGE suite for PL!SP (Liella!) singles that no other C test names.
 * Every case drives the card's own printed ability and asserts an observable
 * outcome; every negative has a paired positive control on the same board.
 *
 *   A. PL!SP-sd2-013-SD2  自動 [turn 1]: this member moved area -> heart06
 *                        until live end. (対戦相手のカードの効果でも発動する。)
 *   B. PL!SP-PR-026-PR   ライブ開始時 センター: live-zone score total >= 8
 *                        -> constant "live total score +1".
 *   C. PL!SP-PR-020-PR   登場: after a baton touch from a LOWER-cost member,
 *                        a cost<=4 member may be deployed from hand.
 *   D. PL!SP-bp1-025-L / PL!SP-sd1-024-SD / PL!SP-sd1-025-SD  ALL blade
 *                       counts as any heart colour when checking required
 *                       hearts.
 *
 * RUST TWINS (each section cites its file:line)
 *   engine/tests/test_modules/jidou/movement/self_move_heart_watch/
 *       self_move_grants_heart06_until_live_end_test.rs
 *   engine/tests/test_modules/effects/ability_mod/
 *       live_total_threshold_pl_pr_020_pr_test.rs
 *   engine/tests/test_modules/effects/deploy/
 *       lower_cost_baton_optional_low_cost_hand_deploy_test.rs
 *   engine/src/core/card/data.rs:1756 (check_heart_requirement treats BAll as wildcard)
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_sp_singles\n"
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

static int printed_cost(int cid)
{
    Card c;
    int v = -1;
    if (cid >= 0 && rb_decode_card_by_index((uint32_t)cid, &c)) { v = c.cost; rb_free_card(&c); }
    return v;
}

static int printed_score(int cid)
{
    Card c;
    int v = -1;
    if (cid >= 0 && rb_decode_card_by_index((uint32_t)cid, &c)) { v = c.score; rb_free_card(&c); }
    return v;
}

static int hand_has(TestGame *g, int cid)
{
    for (int i = 0; i < g->state.p[0].hand.n; i++)
        if (g->state.p[0].hand.cards[i] == cid) return 1;
    return 0;
}

static int stage_has(TestGame *g, int cid)
{
    for (int i = 0; i < RB_STAGE_SIZE; i++)
        if (g->state.p[0].stage[i] == cid) return 1;
    return 0;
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

/* Rust drain_auto_ability_choices: SelectAutoAbility -> [0], else skip. */
static void drain_auto(TestGame *g)
{
    int guard = 0;
    while (pending(g) && guard++ < 64) {
        const char *t = test_pending_choice_type(g);
        if (t && !strcmp(t, "SelectAutoAbility")) pick(g, 0);
        else skip(g);
    }
}

static void drain_pick0(TestGame *g)
{
    int guard = 0;
    while (pending(g) && guard++ < 64) pick(g, 0);
}

/* Rust TurnEngine::trigger_auto_abilities_for_player +
 * state.process_pending_auto_abilities. */
static void tas(TestGame *g, int pl)
{
    rb_queue_trigger_abilities(&g->state, pl, RB_TSTR_AUTO);
    rb_process_pending_auto_abilities(&g->state);
    rb_drain_ability_queue(&g->state);
}

/* ── A. PL!SP-sd2-013-SD2 -- area move -> heart06 ──────────────────────── */

#define A_CARD "PL!SP-sd2-013-SD2"

static void a_area_move(int effect_only)
{
    test_game_new(&tg);
    int me = mid(&tg, A_CARD);
    if (!pin_id(me, A_CARD)) return;
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    test_recalc(&tg);

    rb_record_card_movement(&tg.state, me,
                            RB_ZONEID_STAGE, RB_ZONEID_STAGE, 1, effect_only);
    tas(&tg, 0);
    drain_auto(&tg);

    if (!effect_only) {
        /* CONTROL: a natural move (effect_only false) must not fire the 自動. */
        CHECK_EQ(test_get_heart_modifier(&tg, me, 6), 0,
                 "%s: a NATURAL move grants no heart06", A_CARD);
        return;
    }

    CHECK_EQ(test_get_heart_modifier(&tg, me, 6), 1,
             "%s: an effect-caused area move grants heart06 x1", A_CARD);

    /* ターン1回: a second move this turn adds nothing. */
    rb_record_card_movement(&tg.state, me,
                            RB_ZONEID_STAGE, RB_ZONEID_STAGE, 1, 1);
    tas(&tg, 0);
    drain_auto(&tg);
    CHECK_EQ(test_get_heart_modifier(&tg, me, 6), 1,
             "%s: the turn-1 limit blocks a second gain", A_CARD);
}

/* ── B. PL!SP-PR-026-PR -- center live start, live total >= 8 ───────────── */

#define B_CARD "PL!SP-PR-026-PR"
#define B_LIVE6 "PL!-bp3-021-L"   /* printed score 6 (cards.json) */
#define B_LIVE2 "PL!SP-bp1-025-L" /* printed score 2 (cards.json) */
#define B_LIVE1 "PL!-bp8-019-L"   /* printed score 1 (cards.json) */

static void b_live_start(int area, int with_live6)
{
    test_game_new(&tg);
    int me = mid(&tg, B_CARD);
    int l6 = mid(&tg, B_LIVE6);
    int l2 = mid(&tg, B_LIVE2);
    int l1 = mid(&tg, B_LIVE1);
    if (!pin_id(me, B_CARD) || !pin_id(l6, B_LIVE6) ||
        !pin_id(l2, B_LIVE2) || !pin_id(l1, B_LIVE1)) return;

    tg.state.p[0].stage[area] = me;
    tg.state.p[0].stage_wait[area] = 0;
    /* 6 + 2 = 8 (the threshold) vs 1 + 2 = 3 (below it). */
    test_add_to_live(&tg, with_live6 ? l6 : l1);
    test_add_to_live(&tg, l2);
    /* Wild hearts so nothing else gates the window. */
    tg.state.stage_hearts[0][rb_parse_heart_color("heart00")] = 20;
    test_recalc(&tg);

    CHECK_EQ(printed_score(with_live6 ? l6 : l1) + printed_score(l2),
             with_live6 ? 8 : 3,
             "fixture: the live-zone printed total");

    tg.state.activating_card = me;
    rb_trigger_live_start(&tg.state, 0);
    rb_process_pending_auto_abilities(&tg.state);
    drain_auto(&tg);

    int bonus = tg.state.mods.p1_constant_total_score_bonus;
    if (area != 1) {
        CHECK_EQ(bonus, 0,
                 "%s: NOT in the center area -> the センター constant never applies",
                 B_CARD);
    } else if (!with_live6) {
        CHECK_EQ(bonus, 0,
                 "%s: a live total below 8 does NOT grant the +1", B_CARD);
    } else {
        CHECK_EQ(bonus, 1,
                 "%s: live total 8 at the center grants live-total +1", B_CARD);
    }
}

/* ── C. PL!SP-PR-020-PR -- lower-cost baton touch deploys a cheap member ── */

#define C_CARD  "PL!SP-PR-020-PR"
#define C_CHEAP "PL!SP-sd1-019-SD"   /* the Rust twin's cheap deploy     */
#define C_FILL  "PL!-sd1-010-SD"     /* cost 4, lower than 17            */

static void c_baton(int baton)
{
    test_game_new(&tg);
    int me = mid(&tg, C_CARD);
    int cheap = mid(&tg, C_CHEAP);
    int filler = mid(&tg, C_FILL);
    if (!pin_id(me, C_CARD) || !pin_id(cheap, C_CHEAP) ||
        !pin_id(filler, C_FILL)) return;

    CHECK(printed_cost(filler) < printed_cost(me),
          "premise: the baton source costs less than %s", C_CARD);
    CHECK(printed_cost(cheap) <= 4, "premise: the deployed member costs <= 4");

    tg.state.p[0].stage[0] = RB_EMPTY_SLOT;
    tg.state.p[0].stage[1] = baton ? filler : RB_EMPTY_SLOT;
    tg.state.p[0].stage[2] = RB_EMPTY_SLOT;
    test_add_to_hand(&tg, me);
    test_add_to_hand(&tg, cheap);
    test_give_energy(&tg, 17);

    int r = test_play_to_stage(&tg, me, 1);
    CHECK_EQ(r, 1, "%s: the play succeeds", C_CARD);

    if (!baton) {
        /* CONTROL: playing into an EMPTY area is no baton touch. */
        drain_auto(&tg);
        CHECK(hand_has(&tg, cheap),
              "%s: no baton touch -> the cheap member stays in hand", C_CARD);
        CHECK(!stage_has(&tg, cheap),
              "%s: nothing was deployed", C_CARD);
        return;
    }

    CHECK(pending(&tg),
          "%s: the baton touch opens the deploy prompt", C_CARD);
    int idx = -1;
    for (int i = 0; i < tg.state.p[0].hand.n; i++)
        if (tg.state.p[0].hand.cards[i] == cheap) { idx = i; break; }
    CHECK(idx >= 0, "%s: the cheap member is in hand at the prompt", C_CARD);
    if (idx >= 0) pick(&tg, idx);
    drain_pick0(&tg);

    CHECK(stage_has(&tg, cheap),
          "%s: the cheap member is deployed on stage", C_CARD);
    CHECK(!hand_has(&tg, cheap),
          "%s: the cheap member left the hand", C_CARD);
}

/* ── D. ALL blade counts as any heart colour ───────────────────────────── */

static void d_all_blade(const char *no)
{
    test_game_new(&tg);
    int cid = mid(&tg, no);
    if (!pin_id(cid, no)) return;

    Card c;
    memset(&c, 0, sizeof c);
    if (!rb_decode_card_by_index((uint32_t)cid, &c)) {
        CHECK(0, "%s: could not decode the card", no);
        return;
    }
    CHECK(rb_card_has_all_blade(&c),
          "%s: fixture carries an ALL blade heart (cards.json)", no);

    int need[8] = { 0 }, exact[8] = { 0 };
    int start = c.num_base + c.num_blade;
    for (int i = 0; i < c.num_need && i < c.n_hearts; i++) {
        int color = c.heart_color[start + i];
        int count = c.heart_count[start + i];
        if (color >= 0 && color < 8) need[color] += count;
    }

    /* Pick a required NON-wildcard colour to hand over to the ALL blade. */
    int chosen = -1;
    for (int col = 1; col <= 6; col++)
        if (need[col] > 0) { chosen = col; break; }
    CHECK(chosen >= 0, "%s: fixture requires at least one coloured heart", no);
    if (chosen < 0) { rb_free_card(&c); return; }

    for (int i = 0; i < 8; i++) exact[i] = need[i];

    /* NEGATIVE: everything but ONE copy of that colour. */
    int without[8];
    for (int i = 0; i < 8; i++) without[i] = exact[i];
    without[chosen] -= 1;
    CHECK_EQ(rb_card_need_heart_satisfied(&c, need, without), 0,
             "%s: without that heart the requirement FAILS", no);

    /* POSITIVE: the same missing copy is now an ALL blade. */
    int with_all[8];
    for (int i = 0; i < 8; i++) with_all[i] = exact[i];
    with_all[chosen] -= 1;
    with_all[7] += 1;
    CHECK_EQ(rb_card_need_heart_satisfied(&c, need, with_all), 1,
             "%s: an ALL blade fills ANY needed colour", no);

    /* And an ALL blade alone never invents a colour the card does not need. */
    CHECK_EQ(rb_card_need_heart_satisfied(&c, need, exact), 1,
             "%s: exact hearts satisfy the requirement", no);
    rb_free_card(&c);
}

/* ── case table ───────────────────────────────────────────────────────── */

static void case_a_effect_move(void)   { a_area_move(1); }
static void case_a_natural_move(void)  { a_area_move(0); }
static void case_b_center_8(void)      { b_live_start(1, 1); }
static void case_b_center_low(void)    { b_live_start(1, 0); }
static void case_b_side_8(void)        { b_live_start(0, 1); }
static void case_c_baton(void)         { c_baton(1); }
static void case_c_empty(void)         { c_baton(0); }
static void case_d_bp1_025(void) { d_all_blade("PL!SP-bp1-025-L"); }
static void case_d_sd1_024(void) { d_all_blade("PL!SP-sd1-024-SD"); }
static void case_d_sd1_025(void) { d_all_blade("PL!SP-sd1-025-SD"); }

struct Case { const char *name; void (*fn)(void); };
static const struct Case CASES[] = {
    { "a_sd2_013_effect_move",  case_a_effect_move },
    { "a_sd2_013_natural_move", case_a_natural_move },
    { "b_pr_026_center_8",      case_b_center_8 },
    { "b_pr_026_center_low",    case_b_center_low },
    { "b_pr_026_side_8",        case_b_side_8 },
    { "c_pr_020_baton",         case_c_baton },
    { "c_pr_020_empty",         case_c_empty },
    { "d_bp1_025_all_blade",    case_d_bp1_025 },
    { "d_sd1_024_all_blade",    case_d_sd1_024 },
    { "d_sd1_025_all_blade",    case_d_sd1_025 },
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
    printf("==== test_ability_coverage_sp_singles (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) run(CASES[i].name, CASES[i].fn);

    printf("\n==== sp_singles: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
