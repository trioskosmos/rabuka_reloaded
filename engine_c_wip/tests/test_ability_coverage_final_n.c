/* test_ability_coverage_final_n.c
 *
 * LAST-WAVE COVERAGE suite for PL!N cards no other C test names:
 *
 *   N1. PL!N-PR-033-PR 中須かすみ 自動/ターン1回:
 *       自分の控え室からメンバーが登場したとき、カードを1枚引く。
 *       twin: engine/tests/test_modules/effects/draw/flat/
 *             discard_appearance_draw_one_turn_once_pl_n_pr_033_pr_test.rs
 *
 *   N2. PL!N-bp8-031-L Eutopia ライブ成功時:
 *       自分と相手のステージの中で、ほかのすべてのメンバーより多くのハートを
 *       持つメンバーは、ライブ終了時まで、「常時 ライブの合計スコアを＋１する。」
 *       を得る。
 *       twin: engine/tests/test_modules/rules/ver109_bp08_sections19_24_test.rs
 *             §20 (eutopia_*)
 */
#include "rabuka.h"
#include "test_game.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <signal.h>
#include <unistd.h>
#include <sys/wait.h>
#include <fcntl.h>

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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_final_n\n"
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

static const RbChoice *choice(TestGame *g) { return rb_get_pending_choice(&g->state); }

static void drain(TestGame *g, int opt)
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
        } else {
            test_resume_choice(g, opt);
        }
    }
}

/* ── fixtures ─────────────────────────────────────────────────────────── */

#define FILLER "PL!-sd1-010-SD"

#define TRIG_LIVE_SUCCESS \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE6\x88\x90\xE5\x8A\x9F\xE6\x99\x82"

/* ══════════════════════════════════════════════════════════════════════════
 * N1. PL!N-PR-033-PR -- 控え室から登場 draws one, once per turn.
 * ════════════════════════════════════════════════════════════════════════ */
#define N1_CARD    "PL!N-PR-033-PR"
#define N1_MARI    "PL!S-bp6-008-R"    /* 起動: revive a <=17 Aqours member */
#define N1_REVIVED "PL!S-bp2-014-N"    /* abilityless Aqours member, cost 4 */

/* Empty the hand/waitroom, give both seats a real deck, and stage Kasumi.
 * Returns Kasumi or -1. */
static int n1_setup(void)
{
    int kasumi = mid(&tg, N1_CARD);
    int filler = mid(&tg, FILLER);
    if (!pin_id(kasumi, N1_CARD)) return -1;
    tg.state.p[0].hand.n = 0;
    tg.state.p[0].discard.n = 0;
    tg.state.p[0].deck.n = 0;
    for (int i = 0; i < 40; i++) test_add_to_deck(&tg, filler);
    tg.state.p[0].stage[0] = kasumi;
    tg.state.p[0].stage_wait[0] = 0;
    return kasumi;
}

static void n1_from_discard(void)
{
    test_game_new(&tg);
    int kasumi = n1_setup();
    int revived = mid(&tg, N1_REVIVED);
    if (kasumi < 0 || !pin_id(revived, N1_REVIVED)) return;

    /* A member arriving FROM THE WAITROOM: land it on the stage and record the
     * appearance with the source zone a revival pushes (modifiers.rs:514-541,
     * RB_ZONE_DISCARD = waitroom). This is the same event rb_record_card_
     * appearance produces for PL!S-bp6-008-R's revival; the revival chain
     * itself is exercised by parity_trigger_paths, not by this card's clause. */
    tg.state.p[0].stage[2] = revived;
    tg.state.p[0].stage_wait[2] = 0;
    test_add_to_discard(&tg, revived);
    test_recalc(&tg);

    int hand0 = tg.state.p[0].hand.n;
    int deck0 = tg.state.p[0].deck.n;

    rb_record_card_appearance(&tg.state, revived, RB_ZONE_DISCARD);
    int queued = rb_trigger_auto_abilities_for_player(&tg.state, 0);
    rb_process_pending_auto_abilities(&tg.state);
    int guard = 0;
    while (pending(&tg) && guard++ < 12) rb_resume_with_choice(&tg.state, 0);

    CHECK(queued >= 1, "%s: the waitroom appearance enqueues the 自動", N1_CARD);
    CHECK_EQ(tg.state.p[0].deck.n, deck0 - 1,
             "%s: 控え室からメンバーが登場したとき、カードを1枚引く", N1_CARD);
    CHECK_EQ(tg.state.p[0].hand.n, hand0 + 1,
             "%s: the drawn card reached the hand", N1_CARD);
}

static void n1_from_hand(void)
{
    test_game_new(&tg);
    int kasumi = n1_setup();
    int from_hand = mid(&tg, N1_REVIVED);
    int filler = mid(&tg, FILLER);
    if (kasumi < 0 || !pin_id(from_hand, N1_REVIVED)) return;

    test_add_to_hand(&tg, from_hand);
    test_give_energy(&tg, 20);
    test_recalc(&tg);
    int hand0 = tg.state.p[0].hand.n;
    int deck0 = tg.state.p[0].deck.n;

    CHECK(test_play_to_stage(&tg, from_hand, 2),
          "%s: the member is played from the hand", N1_CARD);
    drain(&tg, 0);

    CHECK_EQ(tg.state.p[0].deck.n, deck0,
             "%s: 手札からの登場 is not 「控え室から」 -- no draw", N1_CARD);
    CHECK_EQ(tg.state.p[0].hand.n, hand0 - 1,
             "%s: only the played card left the hand", N1_CARD);
    (void)filler;
}

/* ══════════════════════════════════════════════════════════════════════════
 * N2. PL!N-bp8-031-L Eutopia -- the strictly-most-hearts member gains
 *     「常時 ライブの合計スコアを＋１する」.
 * ════════════════════════════════════════════════════════════════════════ */
#define N2_LIVE  "PL!N-bp8-031-L"
#define N2_H6A   "PL!SP-bp1-022-N"     /* 6 hearts */
#define N2_H6B   "PL!S-bp2-017-N"      /* 6 hearts */
#define N2_H5    "PL!SP-sd2-019-SD2"   /* 5 hearts */

/* tie == 0: own stage = [H6A, FILLER], opp stage = [H5]   -> H6A unique max
 * tie == 1: own stage = [H6A, FILLER], opp stage = [H6B]   -> 6-heart tie
 * own_first == 0 flips which stage holds H6A, to prove the search covers both.
 */
static void n2_most_hearts(int tie, int own_first)
{
    test_game_new(&tg);
    int live  = mid(&tg, N2_LIVE);
    int h6a   = mid(&tg, N2_H6A);
    int h6b   = mid(&tg, N2_H6B);
    int h5    = mid(&tg, N2_H5);
    int fill  = mid(&tg, FILLER);
    if (!pin_id(live, N2_LIVE) || !pin_id(h6a, N2_H6A) ||
        !pin_id(h6b, N2_H6B) || !pin_id(h5, N2_H5)) return;

    CHECK_EQ(printed_heart_total(h6a), 6, "fixture: %s prints 6 hearts", N2_H6A);
    CHECK_EQ(printed_heart_total(h6b), 6, "fixture: %s prints 6 hearts", N2_H6B);
    CHECK_EQ(printed_heart_total(h5), 5, "fixture: %s prints 5 hearts", N2_H5);
    CHECK_EQ(printed_heart_total(fill) < 6, 1, "fixture: filler is below 6");

    test_add_to_live(&tg, live);
    if (own_first) {
        tg.state.p[0].stage[0] = h6a;
        tg.state.p[0].stage[1] = fill;
        tg.state.p[1].stage[0] = tie ? h6b : h5;
    } else {
        tg.state.p[1].stage[0] = h6a;
        tg.state.p[1].stage[1] = fill;
        tg.state.p[0].stage[0] = tie ? h6b : h5;
    }
    for (int s = 0; s < RB_STAGE_SIZE; s++) {
        tg.state.p[0].stage_wait[s] = 0;
        tg.state.p[1].stage_wait[s] = 0;
    }
    test_recalc(&tg);
    int p1_before = tg.state.mods.p1_constant_total_score_bonus;
    int p2_before = tg.state.mods.p2_constant_total_score_bonus;

    CHECK(test_fire_trigger_on_card(&tg, live, TRIG_LIVE_SUCCESS),
          "%s: the ライブ成功時 ability is queued", N2_LIVE);
    drain(&tg, 0);

    if (tie) {
        CHECK_EQ(rb_card_num_gained_abilities(&tg.state, h6a), 0,
                 "%s: a tie grants the ability to nobody (より多く is strict)", N2_LIVE);
        CHECK_EQ(rb_card_num_gained_abilities(&tg.state, h6b), 0,
                 "%s: the other tied member gains nothing either", N2_LIVE);
    } else {
        CHECK_EQ(rb_card_num_gained_abilities(&tg.state, h6a), 1,
                 "%s: the unique most-hearts member gains the 常時", N2_LIVE);
        CHECK_EQ(rb_card_num_gained_abilities(&tg.state, h5), 0,
                 "%s: a lower-heart member gains nothing", N2_LIVE);
        CHECK_EQ(rb_card_num_gained_abilities(&tg.state, live), 0,
                 "%s: the live card itself is not a stage member", N2_LIVE);
    }

    test_recalc(&tg);
    /* The gained 常時 is a live_total bonus for the seat that OWNS the
     * winning member: Rust's constant scan routes it by `belongs_to_p1`
     * (modifiers.rs:1297-1303), so an opponent winner raises P2's bonus. */
    int winner_on_p2 = !own_first;
    int want_p1 = (tie || winner_on_p2) ? 0 : 1;
    int want_p2 = (tie || !winner_on_p2) ? 0 : 1;
    CHECK_EQ(tg.state.mods.p1_constant_total_score_bonus - p1_before, want_p1,
             "%s: P1's live total %s", N2_LIVE,
             want_p1 ? "gets the gained +1" : "gets nothing");
    CHECK_EQ(tg.state.mods.p2_constant_total_score_bonus - p2_before, want_p2,
             "%s: P2's live total %s", N2_LIVE,
             want_p2 ? "gets the gained +1" : "gets nothing");
}

/* ── case table ───────────────────────────────────────────────────────── */

static void case_n1_discard(void) { n1_from_discard(); }
static void case_n1_hand(void)    { n1_from_hand(); }
static void case_n2_own(void)     { n2_most_hearts(0, 1); }
static void case_n2_opp(void)     { n2_most_hearts(0, 0); }
static void case_n2_tie(void)     { n2_most_hearts(1, 1); }

struct Case { const char *name; void (*fn)(void); };
static const struct Case CASES[] = {
    { "n1_pr_033_from_discard", case_n1_discard },
    { "n1_pr_033_from_hand",    case_n1_hand },
    { "n2_bp8_031_own_max",     case_n2_own },
    { "n2_bp8_031_opp_max",     case_n2_opp },
    { "n2_bp8_031_tie",         case_n2_tie },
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
    /* The parent keeps the write end open, so a child that dies BEFORE
       writing its totals would leave the parent's read() blocked forever.
       Non-blocking makes that read a no-op and lets the wait status classify
       the case as a crash instead of hanging the suite. The child always
       writes before _Exit, so a completed case still reports its totals. */
    fcntl(g_pipe[0], F_SETFL, fcntl(g_pipe[0], F_GETFL, 0) | O_NONBLOCK);
    if (load_card_db() != 0) {
        fprintf(stderr, "FAIL: could not load the card database\n");
        return 1;
    }

    only_case = (argc > 1) ? argv[1] : NULL;
    printf("==== test_ability_coverage_final_n (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) run(CASES[i].name, CASES[i].fn);

    printf("\n==== final_n: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
