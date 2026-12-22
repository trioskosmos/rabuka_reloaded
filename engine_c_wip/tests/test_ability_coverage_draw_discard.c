/* test_ability_coverage_draw_discard.c
 *
 * COVERAGE suite for the 15-card 「カードをN枚引き、手札をN枚…に置く」 family
 * (debut and live-success triggers):
 *
 *     {{toujyou}}    カードを1枚引き、手札を1枚控え室に置く。
 *     {{live_success}}カードを2枚引き、手札を2枚控え室に置く。   … etc.
 *
 * RUST CLUSTER
 *   engine/tests/test_modules/effects/draw/chains/draw_then_discard_test.rs
 *     live_success_draw_then_discard_test.rs:8-70
 *       -- PL!S-pb1-024-L: draw N then discard N; the discard is a SelectCard
 *          over the hand, and a pre-existing hand card can be kept.
 *   The trigger plumbing is the shared fire_trigger helper
 *   (engine/tests/helpers/mod.rs:114), which targets ONE ability of ONE card.
 *
 * Each row drives its own card's ability and asserts the OBSERVABLE delta:
 *   - the deck loses exactly N (the draw),
 *   - the waitroom gains exactly N (the discard), or for the deck-bottom
 *     variant the deck is back to its size (drawn N, put N on the bottom) and
 *     the waitroom does not move,
 *   - the hand is back to its starting size.
 * So a dropped draw, a dropped discard, or a discard routed to the wrong
 * destination each fail.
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_draw_discard\n"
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

/* ── trigger keywords, byte exact ──────────────────────────────────────── */
/* 登場 */
#define TRIG_DEBUT \
    "\xE7\x99\xBB\xE5\xA0\xB4"
/* ライブ成功時 */
#define TRIG_LIVE_SUCCESS \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE6\x88\x90\xE5\x8A\x9F\xE6\x99\x82"

/* ── board helpers ─────────────────────────────────────────────────────── */

static void fill_decks_append(TestGame *g, int filler, int n)
{
    for (int pl = 0; pl < 2; pl++) {
        RbPlayer *P = &g->state.p[pl];
        for (int i = 0; i < n && P->deck.n < RB_MAX_ZONE; i++)
            P->deck.cards[P->deck.n++] = filler;
    }
}

/* Put the subject where its trigger can see it: a member on stage, a live in
 * the live zone. (Rust sets the zone explicitly per test, e.g.
 * live_success_draw_then_discard_test.rs:12 pushes the live card.) */
static void place_subject(TestGame *g, int cid)
{
    Card c;
    int is_member = 0;
    if (rb_decode_card_by_index((uint32_t)cid, &c)) {
        /* type_flags & 3: 0 member, 1 live, 2 energy (src/core/card.c:228). */
        is_member = ((c.type_flags & 3u) == 0u);
        rb_free_card(&c);
    }
    if (is_member) {
        g->state.p[0].stage[1] = cid;
        g->state.p[0].stage_wait[1] = 0;
    } else {
        RbPlayer *P = &g->state.p[0];
        if (P->live.n < RB_MAX_ZONE) P->live.cards[P->live.n++] = cid;
    }
}

/* Answer the whole resolution: proceed with an auto-ability offer, take the
 * first `count` indices of a SelectCard, accept anything else. Mirrors
 * drain_choices_taking(&["SelectCard"]) (helpers/choices.rs) for the discard
 * pick and the auto-ability proceed. */
static int drain_take(TestGame *g, int count, int guard_max)
{
    int guard = 0;
    while (test_has_pending_choice(g) && guard++ < guard_max) {
        const RbChoice *c = rb_get_pending_choice(&g->state);
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_AUTO_ABILITY) {
            rb_resume_with_choice(&g->state, 0);
        } else if (c->kind == RB_CHOICE_SELECT_CARD) {
            int avail = g->state.p[0].hand.n;
            int take = count < avail ? count : avail;
            int idx[8];
            if (take > 8) take = 8;
            for (int i = 0; i < take; i++) idx[i] = i;
            rb_resume_with_choice_indices(&g->state, idx, take);
        } else {
            rb_resume_with_choice(&g->state, 0);
        }
    }
    return guard;
}

/* ── the family ─────────────────────────────────────────────────────────── */

#define T_DEBUT        0
#define T_LIVE_SUCCESS 1
#define D_WAIT         0   /* discarded to the waitroom        */
#define D_BOTTOM       1   /* put on the bottom of the deck    */

typedef struct {
    const char *card_no;
    int trigger;
    int count;
    int dest;
} Row;

static const Row ROWS[] = {
    { "PL!-bp6-011-N",      T_LIVE_SUCCESS, 2, D_WAIT },
    { "PL!-bp8-015-N",      T_LIVE_SUCCESS, 1, D_WAIT },
    { "PL!HS-bp6-020-N",    T_DEBUT,        1, D_WAIT },
    { "PL!N-PR-007-PR",     T_DEBUT,        2, D_WAIT },
    { "PL!N-PR-011-PR",     T_DEBUT,        2, D_WAIT },
    { "PL!N-bp1-019-N",     T_DEBUT,        1, D_WAIT },
    { "PL!N-bp3-024-N",     T_DEBUT,        2, D_WAIT },
    { "PL!N-bp5-023-N",     T_LIVE_SUCCESS, 1, D_WAIT },
    { "PL!N-sd1-021-PR",    T_DEBUT,        1, D_WAIT },
    { "PL!N-sd1-022-PR",    T_DEBUT,        1, D_WAIT },
    { "PL!S-bp2-010-N",     T_DEBUT,        2, D_WAIT },
    { "PL!S-pb2-000-DUO",   T_DEBUT,        2, D_WAIT },
    { "PL!S-pb2-036-N",     T_LIVE_SUCCESS, 1, D_BOTTOM },
    { "PL!S-sd1-014-SD",    T_LIVE_SUCCESS, 1, D_WAIT },
    { "PL!SP-sd2-017-SD2",  T_LIVE_SUCCESS, 1, D_WAIT },
};
#define N_ROWS ((int)(sizeof ROWS / sizeof ROWS[0]))

static void case_draw_discard(int row)
{
    const Row *r = &ROWS[row];
    test_game_new(&tg);

    int me = mid(&tg, r->card_no);
    if (!pin_id(me, r->card_no)) return;
    int filler = mid(&tg, "PL!-sd1-010-SD");
    if (filler < 0) return;

    place_subject(&tg, me);
    fill_decks_append(&tg, filler, 20);
    /* Cards that will be DRAWN: distinguishable only by count, which is what
     * the assertions measure -- except for the deck-bottom variant, where the
     * net deck size cannot change and the card's POSITION is the observable. */
    for (int i = 0; i < r->count; i++) test_add_to_deck(&tg, filler);
    int drawn_id = -1;
    if (r->dest == D_BOTTOM) {
        drawn_id = mid(&tg, "PL!-sd1-019-SD");
        if (drawn_id < 0) return;
        test_insert_deck_top(&tg, 0, drawn_id);
    }
    /* A hand card to discard, so the discard pick has something to take even
     * before the draw resolves. The deck-bottom row seeds NONE: there the only
     * hand card after the draw is the drawn one, which pins its identity
     * (live_success_draw_then_discard_test.rs:8-35). */
    for (int i = 0; i < (r->dest == D_WAIT ? r->count : 0); i++)
        test_add_to_hand(&tg, filler);
    test_recalc(&tg);

    int deck_before  = tg.state.p[0].deck.n;
    int hand_before  = tg.state.p[0].hand.n;
    int wait_before  = tg.state.p[0].discard.n;

    const char *trig = (r->trigger == T_DEBUT) ? TRIG_DEBUT : TRIG_LIVE_SUCCESS;
    int fired = test_fire_trigger_on_card(&tg, me, trig);
    CHECK(fired == 1, "%s: the ability is queued", r->card_no);
    if (!fired) return;
    drain_take(&tg, r->count, 16);

    CHECK_EQ(tg.state.p[0].hand.n, hand_before,
             "%s: drew N and discarded N", r->card_no);
    if (r->dest == D_WAIT) {
        CHECK_EQ(tg.state.p[0].deck.n, deck_before - r->count,
                 "%s: exactly N cards were drawn", r->card_no);
        CHECK_EQ(tg.state.p[0].discard.n, wait_before + r->count,
                 "%s: N cards went to the waitroom", r->card_no);
    } else {
        /* Drawn N then put N on the BOTTOM of the deck: net deck size is back
         * to its start, the drawn card is now the BOTTOM card, and the
         * waitroom does not move. */
        CHECK_EQ(tg.state.p[0].deck.n, deck_before,
                 "%s: the discard went to the deck bottom", r->card_no);
        CHECK_EQ(tg.state.p[0].deck.cards[tg.state.p[0].deck.n - 1], drawn_id,
                 "%s: the drawn card sits at the bottom of the deck", r->card_no);
        CHECK(tg.state.p[0].deck.cards[0] != drawn_id,
              "%s: and is no longer on top", r->card_no);
        CHECK_EQ(tg.state.p[0].discard.n, wait_before,
                 "%s: nothing reached the waitroom", r->card_no);
    }
}

#define ROW_FN(n) \
    static void case_row_##n(void) { case_draw_discard(n); }
ROW_FN(0)  ROW_FN(1)  ROW_FN(2)  ROW_FN(3)  ROW_FN(4)
ROW_FN(5)  ROW_FN(6)  ROW_FN(7)  ROW_FN(8)  ROW_FN(9)
ROW_FN(10) ROW_FN(11) ROW_FN(12) ROW_FN(13) ROW_FN(14)

static void (*const ROW_FNS[])(void) = {
    case_row_0,  case_row_1,  case_row_2,  case_row_3,  case_row_4,
    case_row_5,  case_row_6,  case_row_7,  case_row_8,  case_row_9,
    case_row_10, case_row_11, case_row_12, case_row_13, case_row_14,
};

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
    printf("==== test_ability_coverage_draw_discard (%d rows) ====\n", N_ROWS);

    for (int i = 0; i < N_ROWS; i++) {
        char name[96];
        snprintf(name, sizeof name, "row_%02d", i);
        run(name, ROW_FNS[i]);
    }

    printf("\n==== draw_discard: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
