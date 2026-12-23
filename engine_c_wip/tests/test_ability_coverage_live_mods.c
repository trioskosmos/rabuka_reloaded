/* test_ability_coverage_live_mods.c
 *
 * COVERAGE suite for ライブ cards whose printed ability MODIFIES a score,
 * read back through the modifier store (test_get_score_modifier). Each row
 * asserts the exact modifier the text prints and pairs it with a control that
 * keeps the board but breaks ONE gate, so a modifier that ignores its
 * condition cannot pass.
 *
 *   Z1. PL!-bp3-024-L ab#1 ライブ開始時 成功ライブカード置き場にカードが2枚以上 -> スコア+1
 *   Z2. PL!HS-bp8-019-L ab#1 ライブ開始時 ステージに『スリーズブーケ』がおり、
 *       かつデッキが35枚以上 -> スコア+2
 *   Z3. PL!HS-bp8-023-L ab#0 ライブ開始時 成功置き場の『Edel Note』1枚につきスコア+3
 *   Z4. PL!N-bp8-030-L ab#1 ライブ成功時 上から5枚を控え室に置き、その中に
 *       コスト9以上ブレードハートを持たない『虹ヶ咲』のメンバーがいればスコア+1
 *   Z5. PL!-bp8-022-L ライブ成功時 エールで公開された自分のカードに b_heart05 が5枚以上 -> スコア+1
 *
 * RUST TWINS
 *   .../effects/score/card_score/live_zone_mus_two_score_pl_bp3_019_test.rs
 *   .../rules/ver109_bp08_sections26_37_test.rs
 *   .../rules/ver109_bp08_wave10_test.rs
 *   .../rules/ver109_bp08_sections19_24_test.rs
 *   .../effects/score/revealed_count_score_cluster_test.rs
 */
#include "rabuka.h"
#include "test_game.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <signal.h>
#include <unistd.h>
#include <sys/wait.h>

/* -- assertions --------------------------------------------------------- */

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

/* -- crash harness (fork per case) -------------------------------------- */

static void on_signal(int sig)
{
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_live_mods\n"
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

/* -- card database / identity ------------------------------------------- */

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

/* -- trigger keywords, byte exact --------------------------------------- */
/* ライブ開始時 */
#define TRIG_LIVE_START \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE9\x96\x8B\xE5\xA7\x8B\xE6\x99\x82"
/* ライブ成功時 */
#define TRIG_LIVE_SUCCESS \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE6\x88\x90\xE5\x8A\x9F\xE6\x99\x82"

/* -- fixtures ----------------------------------------------------------- */

#define FILLER        "PL!-sd1-010-SD"  /* μ's member                    */
#define SB_MEMBER     "PL!HS-PR-001-PR" /* スリーズブーケ member          */
#define EDEL_MEMBER   "PL!HS-PR-022-PR" /* Edel Note member               */
#define NIJI_BLADELESS "PL!N-PR-003-PR" /* 虹ヶ咲 member cost 9, no blade  */
#define BLADE05_CARD  "PL!HS-bp1-004-P" /* blade_heart b_heart05          */

/* -- prompt plumbing ---------------------------------------------------- */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

static void drain(TestGame *g, int guard_max)
{
    int guard = 0;
    while (pending(g) && guard++ < guard_max) {
        const RbChoice *c = rb_get_pending_choice(&g->state);
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_CARD) {
            int idx[8];
            int n = test_pending_choice_count(g);
            if (n < 1) n = 1;
            if (n > 8) n = 8;
            for (int i = 0; i < n; i++) idx[i] = i;
            test_select_indices(g, idx, n);
        } else {
            test_resume_choice(g, 0);
        }
    }
}

static int setup_live(const char *no)
{
    test_game_new(&tg);
    int me = mid(&tg, no);
    if (!pin_id(me, no)) return -1;
    test_add_to_live(&tg, me);
    int filler = mid(&tg, FILLER);
    if (filler < 0) return -1;
    for (int i = 0; i < 10; i++) test_add_to_deck(&tg, filler);
    test_recalc(&tg);
    return me;
}

/* -- Z1. PL!-bp3-024-L ab#1: success zone >= 2 -> score +1 --------------- */

#define Z1_CARD "PL!-bp3-024-L"

static void case_Z1_two_success_scores(void)
{
    int me = setup_live(Z1_CARD);
    if (me < 0) return;
    for (int i = 0; i < 2; i++) {
        int live = mid(&tg, FILLER);
        if (live < 0) return;
        test_add_to_success(&tg, live);
    }
    int fired = test_fire_trigger_on_card_nth(&tg, me, TRIG_LIVE_START, 1);
    CHECK_EQ(fired, 1, "%s: the score ライブ開始時 is queued", Z1_CARD);
    if (!fired) return;
    drain(&tg, 10);
    CHECK_EQ(test_get_score_modifier(&tg, me), 1,
             "%s: two success cards -> +1 score", Z1_CARD);
}

static void case_Z1_one_success_no_score(void)
{
    int me = setup_live(Z1_CARD);
    if (me < 0) return;
    int live = mid(&tg, FILLER);
    if (live < 0) return;
    test_add_to_success(&tg, live);
    int fired = test_fire_trigger_on_card_nth(&tg, me, TRIG_LIVE_START, 1);
    CHECK_EQ(fired, 1, "%s: the score ライブ開始時 is queued", Z1_CARD);
    if (!fired) return;
    drain(&tg, 10);
    CHECK_EQ(test_get_score_modifier(&tg, me), 0,
             "%s: one success card is below '2枚以上'", Z1_CARD);
}

/* -- Z2. PL!HS-bp8-019-L ab#1: SB member + deck>=35 -> score +2 --------- */

#define Z2_CARD "PL!HS-bp8-019-L"

static int setup_Z2(int with_sb_member, int deck_cards)
{
    int me = setup_live(Z2_CARD);
    if (me < 0) return -1;
    if (with_sb_member) {
        int sb = mid(&tg, SB_MEMBER);
        if (sb < 0) return -1;
        tg.state.p[0].stage[0] = sb;
        tg.state.p[0].stage_wait[0] = 0;
    }
    /* setup_live left `deck_cards` in the deck; pad it to the wanted size. */
    int filler = mid(&tg, FILLER);
    if (filler < 0) return -1;
    for (int i = tg.state.p[0].deck.n; i < deck_cards; i++)
        test_add_to_deck(&tg, filler);
    test_recalc(&tg);
    return me;
}

static void case_Z2_sb_and_35_deck_scores(void)
{
    int me = setup_Z2(1, 35);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card_nth(&tg, me, TRIG_LIVE_START, 1);
    CHECK_EQ(fired, 1, "%s: the score ライブ開始時 is queued", Z2_CARD);
    if (!fired) return;
    drain(&tg, 10);
    CHECK_EQ(test_get_score_modifier(&tg, me), 2,
             "%s: SB member + 35-card deck -> +2 score", Z2_CARD);
}

static void case_Z2_no_sb_no_score(void)
{
    int me = setup_Z2(0, 35);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card_nth(&tg, me, TRIG_LIVE_START, 1);
    CHECK_EQ(fired, 1, "%s: the score ライブ開始時 is queued", Z2_CARD);
    if (!fired) return;
    drain(&tg, 10);
    CHECK_EQ(test_get_score_modifier(&tg, me), 0,
             "%s: no スリーズブーケ member -> no score", Z2_CARD);
}

static void case_Z2_small_deck_no_score(void)
{
    int me = setup_Z2(1, 34);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card_nth(&tg, me, TRIG_LIVE_START, 1);
    CHECK_EQ(fired, 1, "%s: the score ライブ開始時 is queued", Z2_CARD);
    if (!fired) return;
    drain(&tg, 10);
    CHECK_EQ(test_get_score_modifier(&tg, me), 0,
             "%s: a 34-card deck is below '35枚以上'", Z2_CARD);
}

/* -- Z3. PL!HS-bp8-023-L ab#0: per Edel Note success card -> +3 -------- */

#define Z3_CARD "PL!HS-bp8-023-L"

static void case_Z3_one_edel_scores_three(void)
{
    int me = setup_live(Z3_CARD);
    if (me < 0) return;
    int edel = mid(&tg, EDEL_MEMBER);
    if (edel < 0) return;
    test_add_to_success(&tg, edel);
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", Z3_CARD);
    if (!fired) return;
    drain(&tg, 10);
    CHECK_EQ(test_get_score_modifier(&tg, me), 3,
             "%s: one Edel Note card -> +3 score", Z3_CARD);
}

static void case_Z3_no_edel_no_score(void)
{
    int me = setup_live(Z3_CARD);
    if (me < 0) return;
    int mus = mid(&tg, FILLER);
    if (mus < 0) return;
    test_add_to_success(&tg, mus);
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", Z3_CARD);
    if (!fired) return;
    drain(&tg, 10);
    CHECK_EQ(test_get_score_modifier(&tg, me), 0,
             "%s: a non-Edel-Note success card scores nothing", Z3_CARD);
}

/* -- Z4. PL!N-bp8-030-L ab#1: mill 5, cost>=9 blade-less Niji -> +1 ---- */

#define Z4_CARD "PL!N-bp8-030-L"

static int setup_Z4(int with_match)
{
    int me = setup_live(Z4_CARD);
    if (me < 0) return -1;
    int filler = mid(&tg, FILLER);
    if (filler < 0) return -1;
    for (int i = 0; i < 5; i++) test_insert_deck_top(&tg, 0, filler);
    if (with_match) {
        int hit = mid(&tg, NIJI_BLADELESS);
        if (hit < 0) return -1;
        test_insert_deck_top(&tg, 0, hit);
    }
    return me;
}

static void case_Z4_cost9_niji_milled_scores(void)
{
    int me = setup_Z4(1);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS);
    CHECK_EQ(fired, 1, "%s: the ライブ成功時 ability is queued", Z4_CARD);
    if (!fired) return;
    drain(&tg, 15);
    CHECK_EQ(test_get_score_modifier(&tg, me), 1,
             "%s: a milled cost-9 blade-less 虹ヶ咲 member -> +1", Z4_CARD);
}

static void case_Z4_no_match_no_score(void)
{
    int me = setup_Z4(0);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS);
    CHECK_EQ(fired, 1, "%s: the ライブ成功時 ability is queued", Z4_CARD);
    if (!fired) return;
    drain(&tg, 15);
    CHECK_EQ(test_get_score_modifier(&tg, me), 0,
             "%s: no matching milled card -> no score", Z4_CARD);
}

/* -- Z5. PL!-bp8-022-L: five revealed b_heart05 -> +1 ------------------- */

#define Z5_CARD "PL!-bp8-022-L"

static int setup_Z5(int n_revealed)
{
    int me = setup_live(Z5_CARD);
    if (me < 0) return -1;
    for (int i = 0; i < n_revealed; i++) {
        int c = mid(&tg, BLADE05_CARD);
        if (c < 0) return -1;
        rb_gsc_push_revealed_card(&tg.state, c);
    }
    return me;
}

static void case_Z5_five_revealed_scores(void)
{
    int me = setup_Z5(5);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS);
    CHECK_EQ(fired, 1, "%s: the ライブ成功時 ability is queued", Z5_CARD);
    if (!fired) return;
    drain(&tg, 15);
    CHECK_EQ(test_get_score_modifier(&tg, me), 1,
             "%s: five b_heart05 reveals -> +1 score", Z5_CARD);
}

static void case_Z5_four_revealed_no_score(void)
{
    int me = setup_Z5(4);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS);
    CHECK_EQ(fired, 1, "%s: the ライブ成功時 ability is queued", Z5_CARD);
    if (!fired) return;
    drain(&tg, 15);
    CHECK_EQ(test_get_score_modifier(&tg, me), 0,
             "%s: four b_heart05 reveals are below '5枚以上'", Z5_CARD);
}

/* Mix revealed cards that HOLD b_heart05 with ones that do not. The count is
   of holders (card_count.rs:139-169), not of revealed cards, so 4 holders + 1
   other must stay below the '5枚以上' gate even though 5 cards were revealed. */
static int setup_Z5_mixed(int n_holders, int n_other)
{
    int me = setup_live(Z5_CARD);
    if (me < 0) return -1;
    for (int i = 0; i < n_holders; i++) {
        int c = mid(&tg, BLADE05_CARD);
        if (c < 0) return -1;
        rb_gsc_push_revealed_card(&tg.state, c);
    }
    for (int i = 0; i < n_other; i++) {
        int c = mid(&tg, FILLER);   /* blade_heart b_heart03, not b_heart05 */
        if (c < 0) return -1;
        rb_gsc_push_revealed_card(&tg.state, c);
    }
    return me;
}

static void case_Z5_five_revealed_four_holders_no_score(void)
{
    int me = setup_Z5_mixed(4, 1);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS);
    CHECK_EQ(fired, 1, "%s: the ライブ成功時 ability is queued", Z5_CARD);
    if (!fired) return;
    drain(&tg, 15);
    CHECK_EQ(test_get_score_modifier(&tg, me), 0,
             "%s: five reveals but only four hold b_heart05 -> no score", Z5_CARD);
}

static void case_Z5_six_revealed_five_holders_scores(void)
{
    int me = setup_Z5_mixed(5, 1);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS);
    CHECK_EQ(fired, 1, "%s: the ライブ成功時 ability is queued", Z5_CARD);
    if (!fired) return;
    drain(&tg, 15);
    CHECK_EQ(test_get_score_modifier(&tg, me), 1,
             "%s: five holders among six reveals -> +1 score", Z5_CARD);
}

/* -- Z6. PL!S-pb2-040-L: three independent gates -- */

#define Z6_CARD "PL!S-pb2-040-L"
#define CYARON "PL!S-pb2-001-R"

static int setup_Z6(int with_cyaron, int hand_total, int energy_total)
{
    int me = setup_live(Z6_CARD);
    if (me < 0) return -1;
    if (with_cyaron) {
        for (int slot = 0; slot < 2; slot++) {
            int cy = mid(&tg, CYARON);
            if (cy < 0) return -1;
            tg.state.p[0].stage[slot] = cy;
            tg.state.p[0].stage_wait[slot] = 0;
        }
    }
    int filler = mid(&tg, FILLER);
    if (filler < 0) return -1;
    int half = hand_total / 2;
    for (int i = 0; i < half; i++) test_add_to_hand(&tg, filler);
    for (int i = half; i < hand_total; i++) test_add_to_hand_for(&tg, 1, filler);
    test_give_energy(&tg, energy_total > 5 ? 5 : energy_total);
    test_give_opp_energy(&tg, energy_total > 5 ? energy_total - 5 : 0);
    test_recalc(&tg);
    return me;
}

static void case_Z6_all_gates_two_scores(void)
{
    int me = setup_Z6(1, 12, 15);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", Z6_CARD);
    if (!fired) return;
    drain(&tg, 10);
    CHECK_EQ(test_get_score_modifier(&tg, me), 2,
             "%s: 2 CYaRon + hand 12 + energy 15 -> +2", Z6_CARD);
}

static void case_Z6_hand_below_one_score(void)
{
    int me = setup_Z6(1, 11, 15);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", Z6_CARD);
    if (!fired) return;
    drain(&tg, 10);
    CHECK_EQ(test_get_score_modifier(&tg, me), 1,
             "%s: hand total 11 drops only the hand clause", Z6_CARD);
}

static void case_Z6_no_cyaron_no_score(void)
{
    int me = setup_Z6(0, 12, 15);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", Z6_CARD);
    if (!fired) return;
    drain(&tg, 10);
    CHECK_EQ(test_get_score_modifier(&tg, me), 0,
             "%s: fewer than 2 CYaRon members -> the whole effect is gated",
             Z6_CARD);
}

/* -- registry ----------------------------------------------------------- */

static void (*const CASE_FNS[])(void) = {
    case_Z1_two_success_scores,
    case_Z1_one_success_no_score,
    case_Z2_sb_and_35_deck_scores,
    case_Z2_no_sb_no_score,
    case_Z2_small_deck_no_score,
    case_Z3_one_edel_scores_three,
    case_Z3_no_edel_no_score,
    case_Z4_cost9_niji_milled_scores,
    case_Z4_no_match_no_score,
    case_Z5_five_revealed_scores,
    case_Z5_four_revealed_no_score,
    case_Z5_five_revealed_four_holders_no_score,
    case_Z5_six_revealed_five_holders_scores,
    case_Z6_all_gates_two_scores,
    case_Z6_hand_below_one_score,
    case_Z6_no_cyaron_no_score,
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
    printf("==== test_ability_coverage_live_mods (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) {
        char name[96];
        snprintf(name, sizeof name, "case_%02d", i);
        run(name, CASE_FNS[i]);
    }

    printf("\n==== live_mods: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
