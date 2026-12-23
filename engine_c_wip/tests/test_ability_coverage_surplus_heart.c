/* test_ability_coverage_surplus_heart.c
 *
 * COVERAGE suite for the three surplus-heart cards no C test named:
 *
 *   H1. PL!-bp4-023-L  ライブ成功時: 余剰ハート heart01 が1つ以上なら1枚引く。
 *   H2. PL!S-bp5-020-L ライブ成功時: 余剰ハートが3つ以上なら全部失い、スコア+1。
 *   H3. PL!N-bp8-029-L ライブ成功時: 余剰 heart02 2つにつきスコア+1 (上限+3)、
 *                      その後、余剰ハートをすべて失う。
 *
 * RUST TWINS
 *   effects/draw/flat/surplus_heart01_live_success_draw_test.rs   (bp4-023)
 *   rules/trigger_paths/fodder_only_abilities_test.rs:236-277     (bp4-023,
 *       the DIRECT-trigger twin: stage heart01 providers -> draw; a heart05
 *       stage -> no draw)
 *   rules/conditions/q354_circle_surplus_snapshot_frozen_test.rs   (N-bp8-029)
 *   rules/conditions/q283_q284_q285_q286_orange_heart_rulings_test.rs:40
 *       (N-bp8-029 required hearts)
 *
 * The surplus is the quantity the condition evaluator reads
 * (src/ability/condition.c count_surplus_heart, Rust
 * game_state/conditions/card_count.rs:1788-1895):
 *   - before a live was cleared it falls back to stage hearts minus the
 *     live/success requirement (Rust :1861-1895),
 *   - after clearance it reads the recorded count / snapshot
 *     (Rust :1826-1842).
 * Each arm seeds EXACTLY the source its condition reads, so a case is not a
 * no-op: H1 uses the fallback (real stage members), H2/H3 the recorded
 * performance values. Every positive has a paired arm that breaks ONE gate.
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_surplus_heart\n"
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

/* ── trigger keyword, byte exact ───────────────────────────────────────── */
/* ライブ成功時 */
#define TRIG_LIVE_SUCCESS \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE6\x88\x90\xE5\x8A\x9F\xE6\x99\x82"

#define FILLER "PL!-sd1-010-SD"

/* ── board helpers ─────────────────────────────────────────────────────── */

static void stage_member(TestGame *g, int area, int cid)
{
    g->state.p[0].stage[area] = cid;
    g->state.p[0].stage_wait[area] = 0;
}

static void place_live(TestGame *g, int cid)
{
    RbPlayer *P = &g->state.p[0];
    if (P->live.n < RB_MAX_ZONE) P->live.cards[P->live.n++] = cid;
}

static void fill_deck(TestGame *g, int filler, int n)
{
    for (int i = 0; i < n; i++) test_add_to_deck(g, filler);
}

/* The recorded post-clearance surplus the condition reads when
 * live_surplus_ready_this_turn is set (condition.c:6101-6118, Rust
 * card_count.rs:1826-1842). `scalar` backs the colourless condition, the
 * per-colour array backs the heart_colors ones. */
static void seed_recorded_surplus(TestGame *g, int scalar,
                                  int heart01, int heart02)
{
    g->state.live_surplus_ready_this_turn = 1;
    g->state.self_live_surplus_count = scalar;
    if (!rb_gsc_snapshot_reserve(&g->state, 1)) return;
    g->state.n_snapshots = 1;
    g->state.snapshots[0].player = 0;
    g->state.snapshots[0].surplus_hearts = scalar;
    g->state.snapshots[0].surplus_per_color[0] = 0;
    g->state.snapshots[0].surplus_per_color[1] = heart01; /* heart01 */
    g->state.snapshots[0].surplus_per_color[2] = heart02; /* heart02 */
}

/* ── H1. PL!-bp4-023-L: surplus heart01 >= 1 -> draw one ────────────────── */

#define H1_CARD "PL!-bp4-023-L"
#define H1_H01  "PL!-sd1-001-SD"    /* heart01=1 heart03=2 heart06=1 */
#define H1_H05  "PL!HS-bp2-002-P"   /* heart05 only -- no heart01     */

static void h1(int use_heart01_members)
{
    test_game_new(&tg);
    int me = mid(&tg, H1_CARD);
    int m = mid(&tg, use_heart01_members ? H1_H01 : H1_H05);
    int filler = mid(&tg, FILLER);
    int drawn = mid(&tg, "PL!-sd1-019-SD");
    if (!pin_id(me, H1_CARD) ||
        !pin_id(m, use_heart01_members ? H1_H01 : H1_H05)) return;

    place_live(&tg, me);
    for (int i = 0; i < RB_STAGE_SIZE; i++) stage_member(&tg, i, m);
    fill_deck(&tg, filler, 12);
    test_insert_deck_top(&tg, 0, drawn);
    test_recalc(&tg);

    int deck_before = tg.state.p[0].deck.n;
    int hand_before = tg.state.p[0].hand.n;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS);
    CHECK_EQ(fired, 1, "%s: the ライブ成功時 ability is queued", H1_CARD);
    if (!fired) return;
    test_drain_auto_choices(&tg);

    if (use_heart01_members) {
        CHECK_EQ(tg.state.p[0].deck.n, deck_before - 1,
                 "%s: heart01 surplus >= 1 draws exactly one", H1_CARD);
        CHECK_EQ(tg.state.p[0].hand.n, hand_before + 1,
                 "%s: the drawn card reaches the hand", H1_CARD);
        CHECK(test_hand_has(&tg, drawn),
              "%s: the card drawn is the one that was on top", H1_CARD);
    } else {
        CHECK_EQ(tg.state.p[0].deck.n, deck_before,
                 "%s: no heart01 surplus -> no draw", H1_CARD);
        CHECK_EQ(tg.state.p[0].hand.n, hand_before,
                 "%s: and the hand does not grow", H1_CARD);
        CHECK(!test_hand_has(&tg, drawn),
              "%s: the top card stays in the deck", H1_CARD);
    }
}

/* ── H2. PL!S-bp5-020-L: surplus >= 3 -> lose all, score +1 ────────────── */

#define H2_CARD "PL!S-bp5-020-L"

static void h2(int surplus)
{
    test_game_new(&tg);
    int me = mid(&tg, H2_CARD);
    if (!pin_id(me, H2_CARD)) return;
    place_live(&tg, me);
    seed_recorded_surplus(&tg, surplus, surplus, 0);
    test_recalc(&tg);

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS);
    CHECK_EQ(fired, 1, "%s: the ライブ成功時 ability is queued", H2_CARD);
    if (!fired) return;
    test_drain_auto_choices(&tg);

    if (surplus >= 3) {
        CHECK_EQ(test_get_score_modifier(&tg, me), 1,
                 "%s: surplus >= 3 scores the live card +1", H2_CARD);
        CHECK_EQ(tg.state.last_surplus_loss_count[0], surplus,
                 "%s: 「すべて失い」 records the whole surplus as lost", H2_CARD);
    } else {
        CHECK_EQ(test_get_score_modifier(&tg, me), 0,
                 "%s: surplus 2 -> no score (paired control)", H2_CARD);
        CHECK_EQ(tg.state.last_surplus_loss_count[0], 0,
                 "%s: and nothing is lost", H2_CARD);
    }
}

/* ── H3. PL!N-bp8-029-L: per 2 surplus heart02, +1 score, max +3 ───────── */

#define H3_CARD "PL!N-bp8-029-L"

static void h3(int heart02)
{
    test_game_new(&tg);
    int me = mid(&tg, H3_CARD);
    if (!pin_id(me, H3_CARD)) return;
    place_live(&tg, me);
    seed_recorded_surplus(&tg, heart02, 0, heart02);
    test_recalc(&tg);

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS);
    CHECK_EQ(fired, 1, "%s: the ライブ成功時 ability is queued", H3_CARD);
    if (!fired) return;
    test_drain_auto_choices(&tg);

    int expect = heart02 / 2;
    if (expect > 3) expect = 3;
    CHECK_EQ(test_get_score_modifier(&tg, me), expect,
             "%s: floor(surplus heart02 / 2) capped at 3 (surplus %d)",
             H3_CARD, heart02);
    CHECK_EQ(tg.state.last_surplus_loss_count[0], heart02,
             "%s: 「余剰ハートをすべて失う」 records the whole surplus", H3_CARD);
}

/* ── case table ───────────────────────────────────────────────────────── */

static void case_h1_draw(void)     { h1(1); }
static void case_h1_no_draw(void)  { h1(0); }
static void case_h2_score(void)    { h2(4); }
static void case_h2_below(void)    { h2(2); }
static void case_h3_two(void)      { h3(5); }
static void case_h3_boundary(void){ h3(1); }
static void case_h3_cap(void)      { h3(8); }

struct Case { const char *name; void (*fn)(void); };
static const struct Case CASES[] = {
    { "h1_bp4_023_draw",      case_h1_draw },
    { "h1_bp4_023_no_draw",   case_h1_no_draw },
    { "h2_s_bp5_020_score",   case_h2_score },
    { "h2_s_bp5_020_below",   case_h2_below },
    { "h3_n_bp8_029_two",     case_h3_two },
    { "h3_n_bp8_029_boundary", case_h3_boundary },
    { "h3_n_bp8_029_cap",     case_h3_cap },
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
    printf("==== test_ability_coverage_surplus_heart (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) run(CASES[i].name, CASES[i].fn);

    printf("\n==== surplus_heart: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
