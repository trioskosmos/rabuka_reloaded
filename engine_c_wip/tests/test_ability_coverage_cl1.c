/* test_ability_coverage_cl1.c
 *
 * COVERAGE suite for three PL!S-cl1-CL abilities, each ported from its Rust
 * twin with the twin's assertions (not weaker ones):
 *
 *   A. PL!S-cl1-005-CL  ライブ開始時 自分のデッキの一番上のカードを見る。
 *      それをデッキの一番下に置いてもよい。
 *      Twin: engine/tests/test_modules/effects/look_select/
 *            s_cl1_005_look_top_optional_deck_bottom_test.rs
 *      Pins: the look TAKES the top card out of the deck; declining leaves the
 *      deck byte-identical; accepting ROTATES the top card to the bottom.
 *
 *   B. PL!S-cl1-006-CL  ライブ開始時 手札を1枚デッキの一番下に置いてもよい：
 *      ライブ終了時まで、ブレード ブレードを得る。
 *      Twin: .../effects/compound/cost_and_effect/
 *            s_cl1_006_optional_hand_bottom_two_blades_test.rs
 *      Pins the cost DESTINATION (deck bottom, not the 控え室) and the EXACT
 *      blade amount, with the decline arm at 0.
 *
 *   C. PL!S-cl1-007-CL  ライブ開始時 手札を1枚控え室に置いてもよい：
 *      ライブ終了時まで、自分のエールは、デッキの上から行う代わりに
 *      デッキの下から行う。
 *      Twin: .../effects/ability_mod/
 *            s_cl1_007_optional_discard_bottom_yell_source_test.rs
 *      Pins the cost-gated yell source: paid -> the cheer check reveals the
 *      BOTTOM cards; declined -> the TOP cards, exactly as with no ability.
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_cl1\n"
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

/* ── trigger keyword, byte exact ───────────────────────────────────────── */
/* ライブ開始時 */
#define TRIG_LIVE_START \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE9\x96\x8B\xE5\xA7\x8B\xE6\x99\x82"

/* ── prompt plumbing ───────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

/* Answer prompts with a per-kind policy:
 *   hand SelectCard      -> pay ? [0] : decline
 *   looked_at SelectCard -> take ? [0] : decline
 *   anything else        -> first option / proceed
 * Returns the number of prompts seen, and the looked_at option count. */
static int drain(int pay, int take, int *take_options)
{
    int seen = 0;
    if (take_options) *take_options = -1;
    while (pending(&tg) && seen < 30) {
        seen++;
        const RbChoice *c = rb_get_pending_choice(&tg.state);
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_CARD &&
            c->zone[0] && !strcmp(c->zone, "hand")) {
            if (pay) rb_resume_with_choice_indices(&tg.state, (const int[]){0}, 1);
            else     rb_resume_with_choice_indices(&tg.state, NULL, 0);
        } else if (c->kind == RB_CHOICE_SELECT_CARD &&
                   c->zone[0] && !strcmp(c->zone, "looked_at")) {
            if (take_options && *take_options < 0)
                *take_options = test_pending_choice_count(&tg);
            if (take) rb_resume_with_choice_indices(&tg.state, (const int[]){0}, 1);
            else      rb_resume_with_choice_indices(&tg.state, NULL, 0);
        } else if (c->kind == RB_CHOICE_SELECT_AUTO_ABILITY) {
            rb_resume_with_choice(&tg.state, 0);
        } else {
            rb_resume_with_choice(&tg.state, 0);
        }
    }
    return seen;
}

/* ── A. PL!S-cl1-005-CL: look top, optional deck bottom ────────────────── */

#define S_CL1_005 "PL!S-cl1-005-CL"
#define TOP_MARKER "PL!S-bp7-006-R"
#define BOTTOM_MARKER "PL!SP-sd1-001-SD"
#define FILLER "PL!-sd1-010-SD"

/* deck = [top, 8 filler, bottom]; returns the marker ids through out. */
static int setup_deck_s005(int *top_out, int *bottom_out)
{
    test_game_new(&tg);
    int yoh = mid(&tg, S_CL1_005);
    if (!pin_id(yoh, S_CL1_005)) return -1;
    tg.state.p[0].stage[1] = yoh;
    tg.state.p[0].stage_wait[1] = 0;

    int top = mid(&tg, TOP_MARKER);
    int bottom = mid(&tg, BOTTOM_MARKER);
    int filler = mid(&tg, FILLER);
    if (top < 0 || bottom < 0 || filler < 0) return -1;
    tg.state.p[0].deck.n = 0;
    tg.state.p[0].deck.cards[tg.state.p[0].deck.n++] = top;
    for (int i = 0; i < 8; i++)
        tg.state.p[0].deck.cards[tg.state.p[0].deck.n++] = filler;
    tg.state.p[0].deck.cards[tg.state.p[0].deck.n++] = bottom;
    *top_out = top;
    *bottom_out = bottom;
    return yoh;
}

static void case_s005_look_removes_top(void)
{
    int top, bottom;
    int yoh = setup_deck_s005(&top, &bottom);
    if (yoh < 0) return;
    int fired = test_fire_trigger_on_card(&tg, yoh, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", S_CL1_005);
    if (!fired) return;
    CHECK_EQ(tg.state.p[0].deck.n, 9,
             "%s: the look takes the top card out of the deck (10 -> 9)",
             S_CL1_005);
    CHECK(!bag_has(&tg.state.p[0].deck, top),
          "%s: the looked-at top card is no longer in the deck body",
          S_CL1_005);
    const char *t = test_pending_choice_type(&tg);
    CHECK(t && !strcmp(t, "SelectCard"),
          "%s: the optional reposition is a SelectCard", S_CL1_005);
}

static void case_s005_decline(void)
{
    int top, bottom;
    int yoh = setup_deck_s005(&top, &bottom);
    if (yoh < 0) return;
    int before[16];
    int n_before = test_zone_ids(&tg, 0, "deck", before, 16);
    int fired = test_fire_trigger_on_card(&tg, yoh, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", S_CL1_005);
    if (!fired) return;
    drain(0, 0, NULL);
    int after[16];
    int n_after = test_zone_ids(&tg, 0, "deck", after, 16);
    CHECK_EQ(n_after, n_before,
              "%s: declining leaves the deck the same size", S_CL1_005);
    int same = (n_after == n_before);
    for (int i = 0; same && i < n_after; i++) same = (after[i] == before[i]);
    CHECK(same,
          "%s: declining 「それをデッキの一番下に置いてもよい」 leaves the deck identical",
          S_CL1_005);
    CHECK_EQ(after[0], top, "%s: the top card stays on top", S_CL1_005);
    CHECK_EQ(after[n_after - 1], bottom,
             "%s: the previous bottom card stays at the bottom", S_CL1_005);
}

static void case_s005_accept(void)
{
    int top, bottom;
    int yoh = setup_deck_s005(&top, &bottom);
    if (yoh < 0) return;
    int fired = test_fire_trigger_on_card(&tg, yoh, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", S_CL1_005);
    if (!fired) return;
    drain(0, 1, NULL);
    int after[16];
    int n = test_zone_ids(&tg, 0, "deck", after, 16);
    CHECK_EQ(n, 10, "%s: no card enters or leaves the deck", S_CL1_005);
    CHECK_EQ(after[n - 1], top,
             "%s: the looked-at top card is now the bottom card", S_CL1_005);
    int top_still_above = 0;
    for (int i = 0; i < n - 1; i++) if (after[i] == top) top_still_above = 1;
    CHECK(!top_still_above,
          "%s: the moved card must not also remain in the deck body", S_CL1_005);
    CHECK_EQ(after[8], bottom,
             "%s: the old bottom card shifts up one slot (a rotation, not a swap)",
             S_CL1_005);
}

/* ── B. PL!S-cl1-006-CL: optional hand -> deck bottom, two blades ──────── */

#define S_CL1_006 "PL!S-cl1-006-CL"
#define COST_CARD "PL!S-sd1-019-SD"

static int setup_s006(int *cost_out)
{
    test_game_new(&tg);
    int yohane = mid(&tg, S_CL1_006);
    if (!pin_id(yohane, S_CL1_006)) return -1;
    int cost = mid(&tg, COST_CARD);
    int filler = mid(&tg, FILLER);
    if (cost < 0 || filler < 0) return -1;
    tg.state.p[0].deck.n = 0;
    for (int i = 0; i < 10; i++) tg.state.p[0].deck.cards[tg.state.p[0].deck.n++] = filler;
    tg.state.p[0].hand.n = 0;
    test_add_to_hand(&tg, cost);
    tg.state.p[0].stage[1] = yohane;
    tg.state.p[0].stage_wait[1] = 0;
    *cost_out = cost;
    return yohane;
}

static void case_s006_pay(void)
{
    int cost;
    int me = setup_s006(&cost);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", S_CL1_006);
    if (!fired) return;
    CHECK(pending(&tg), "%s: the optional cost must be offered", S_CL1_006);
    const char *t = test_pending_choice_type(&tg);
    CHECK(t && !strcmp(t, "SelectCard"),
          "%s: the optional hand cost is a SelectCard", S_CL1_006);
    drain(1, 0, NULL);

    CHECK_EQ(test_get_blade_modifier(&tg, me), 2,
             "%s: 「ブレードブレードを得る」 is EXACTLY two blades", S_CL1_006);
    CHECK(!bag_has(&tg.state.p[0].hand, cost),
          "%s: the cost removes the chosen hand card", S_CL1_006);
    CHECK_EQ(tg.state.p[0].deck.cards[tg.state.p[0].deck.n - 1], cost,
             "%s: the cost destination is デッキの一番下, not the 控え室",
             S_CL1_006);
    CHECK(!bag_has(&tg.state.p[0].discard, cost),
             "%s: the cost card must NOT be in the 控え室", S_CL1_006);
    CHECK_EQ(tg.state.p[0].deck.n, 11,
             "%s: the card stays in the deck, just at the bottom", S_CL1_006);
}

static void case_s006_decline(void)
{
    int cost;
    int me = setup_s006(&cost);
    if (me < 0) return;
    int deck_before[16];
    int n_before = test_zone_ids(&tg, 0, "deck", deck_before, 16);
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", S_CL1_006);
    if (!fired) return;
    drain(0, 0, NULL);

    CHECK_EQ(test_get_blade_modifier(&tg, me), 0,
             "%s: declining the optional cost grants nothing", S_CL1_006);
    CHECK(bag_has(&tg.state.p[0].hand, cost),
          "%s: declining leaves the hand card in hand", S_CL1_006);
    int deck_after[16];
    int n_after = test_zone_ids(&tg, 0, "deck", deck_after, 16);
    int same = (n_after == n_before);
    for (int i = 0; same && i < n_after; i++) same = (deck_after[i] == deck_before[i]);
    CHECK(same, "%s: declining leaves the deck untouched", S_CL1_006);
}

/* ── C. PL!S-cl1-007-CL: optional discard -> yell from deck bottom ────── */

#define S_CL1_007 "PL!S-cl1-007-CL"
#define DECK_TOP_CARD "PL!S-sd1-001-SD"
#define DECK_BOTTOM_CARD "PL!N-bp1-001-R"

/* deck = 3 top + 3 bottom; returns through out arrays. */
static int setup_s007(int *cost_out, int *top_out, int *bottom_out)
{
    test_game_new(&tg);
    int maru = mid(&tg, S_CL1_007);
    if (!pin_id(maru, S_CL1_007)) return -1;
    int cost = mid(&tg, COST_CARD);
    if (cost < 0) return -1;
    tg.state.p[0].deck.n = 0;
    for (int i = 0; i < 3; i++) {
        int t = mid(&tg, DECK_TOP_CARD);
        if (t < 0) return -1;
        top_out[i] = t;
        tg.state.p[0].deck.cards[tg.state.p[0].deck.n++] = t;
    }
    for (int i = 0; i < 3; i++) {
        int b = mid(&tg, DECK_BOTTOM_CARD);
        if (b < 0) return -1;
        bottom_out[i] = b;
        tg.state.p[0].deck.cards[tg.state.p[0].deck.n++] = b;
    }
    tg.state.p[0].hand.n = 0;
    test_add_to_hand(&tg, cost);
    tg.state.p[0].stage[1] = maru;
    tg.state.p[0].stage_wait[1] = 0;
    *cost_out = cost;
    return maru;
}

/* Run one cheer check and return the revealed ids (order-insensitive
 * comparison is the caller's job); the deck is restored and the resolution
 * zone cleared exactly as the Rust twin's `yell_revealed` does. */
static int yell_revealed(int count, int *out)
{
    int deck_before[RB_MAX_ZONE];
    int n_before = tg.state.p[0].deck.n;
    for (int i = 0; i < n_before; i++) deck_before[i] = tg.state.p[0].deck.cards[i];
    tg.state.resolution.n = 0;
    rb_perform_cheer_check(&tg.state, "p1", (uint8_t)count);
    int n = tg.state.resolution.n;
    for (int i = 0; i < n && i < 8; i++) out[i] = tg.state.resolution.cards[i];
    tg.state.p[0].deck.n = 0;
    for (int i = 0; i < n_before; i++) tg.state.p[0].deck.cards[tg.state.p[0].deck.n++] = deck_before[i];
    tg.state.resolution.n = 0;
    return n;
}

static int same_set(const int *a, int na, const int *b, int nb)
{
    if (na != nb) return 0;
    int used[8] = { 0 };
    for (int i = 0; i < na; i++) {
        int hit = 0;
        for (int j = 0; j < nb && !hit; j++)
            if (!used[j] && b[j] == a[i]) { used[j] = 1; hit = 1; }
        if (!hit) return 0;
    }
    return 1;
}

static void case_s007_pay(void)
{
    int cost, top[3], bottom[3];
    int me = setup_s007(&cost, top, bottom);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", S_CL1_007);
    if (!fired) return;
    CHECK(pending(&tg), "%s: the optional discard cost must be offered",
          S_CL1_007);
    drain(1, 0, NULL);
    CHECK(bag_has(&tg.state.p[0].discard, cost),
          "%s: this cost DISCARDS to the 控え室", S_CL1_007);
    CHECK_EQ(tg.state.p[0].yell_from_bottom, 1,
             "%s: paying switches the yell source to the deck bottom", S_CL1_007);

    int revealed[8];
    int n = yell_revealed(3, revealed);
    CHECK(same_set(revealed, n, bottom, 3),
          "%s: after paying, the yell must reveal the 3 BOTTOM cards",
          S_CL1_007);
}

static void case_s007_decline(void)
{
    int cost, top[3], bottom[3];
    (void)bottom;
    int me = setup_s007(&cost, top, bottom);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", S_CL1_007);
    if (!fired) return;
    drain(0, 0, NULL);
    CHECK(bag_has(&tg.state.p[0].hand, cost),
          "%s: declining leaves the cost card in hand", S_CL1_007);
    CHECK_EQ(tg.state.p[0].yell_from_bottom, 0,
             "%s: declining installs no yell-source modifier", S_CL1_007);

    int revealed[8];
    int n = yell_revealed(3, revealed);
    CHECK(n == 3 && same_set(revealed, n, top, 3),
          "%s: with the cost declined the yell reveals the TOP cards",
          S_CL1_007);
}

/* ── registry ──────────────────────────────────────────────────────────── */

static void (*const CASE_FNS[])(void) = {
    case_s005_look_removes_top,
    case_s005_decline,
    case_s005_accept,
    case_s006_pay,
    case_s006_decline,
    case_s007_pay,
    case_s007_decline,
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
    printf("==== test_ability_coverage_cl1 (%d cases) ====\n", N_CASES);

    for (int i = 0; i < N_CASES; i++) {
        char name[96];
        snprintf(name, sizeof name, "case_%02d", i);
        run(name, CASE_FNS[i]);
    }

    printf("\n==== cl1: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
