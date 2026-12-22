/* test_ability_coverage_look_group.c
 *
 * COVERAGE suite for the optional-discard look-and-take family:
 *
 *     {{toujyou.png|登場}}手札を1枚控え室に置いてもよい：
 *     自分のデッキの上からカードをN枚見る。その中から<X>を1枚公開して
 *     手札に加えてもよい。残りを控え室に置く。
 *
 * RUST CLUSTER
 *   engine/tests/test_modules/effects/look_select/per_card/
 *     pay_discard_look_take_group_test.rs:153-283
 *
 * Each row drives its own card's 登場 ability with the matching card at deck
 * top index 1 and look_n-1 non-matching fillers. Three scenarios per row:
 *   A. pay the cost and TAKE: the seed cost card is discarded, exactly ONE
 *      card is offered (the match), it reaches hand, every other looked card
 *      reaches the waitroom;
 *   B. pay the cost and DECLINE the take (てもよい): nothing reaches hand and
 *      the whole looked window is discarded;
 *   C. DECLINE the cost: the look never happens -- the deck is untouched and
 *      the seed stays in hand.
 * A row-level control that a non-qualifying window raises NO take prompt is
 * carried separately for the heart04-need row (the Rust twin's
 * dia_pb2_031_live_without_heart04_need_not_offered).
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_look_group\n"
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

/* ── trigger keyword, byte exact ───────────────────────────────────────── */
/* 登場 */
#define TRIG_DEBUT \
    "\xE7\x99\xBB\xE5\xA0\xB4"

/* ── prompt plumbing ───────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

/* One drain for every scenario. `pay` answers the optional hand-discard cost
 * (1 = discard hand index 0, 0 = decline); `take` answers a looked_at pick
 * (1 = take offered index 0, 0 = decline). Records what was seen so the case
 * can assert the PROMPT SHAPE, not just the final board. */
typedef struct { int saw_cost; int saw_take; int take_options; int cost_skippable; } Seen;

static Seen drain_look(TestGame *g, int pay, int take)
{
    Seen s = { 0, 0, -1, -1 };
    int guard = 0;
    while (pending(g) && guard++ < 30) {
        const RbChoice *c = rb_get_pending_choice(&g->state);
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_CARD &&
            c->zone[0] && !strcmp(c->zone, "hand")) {
            s.saw_cost = 1;
            s.cost_skippable = c->allow_skip;
            if (pay) rb_resume_with_choice_indices(&g->state, (const int[]){0}, 1);
            else     rb_resume_with_choice_indices(&g->state, NULL, 0);
        } else if (c->kind == RB_CHOICE_SELECT_CARD &&
                   c->zone[0] && !strcmp(c->zone, "looked_at")) {
            s.saw_take = 1;
            if (s.take_options < 0) s.take_options = test_pending_choice_count(g);
            if (take) rb_resume_with_choice_indices(&g->state, (const int[]){0}, 1);
            else      rb_resume_with_choice_indices(&g->state, NULL, 0);
        } else {
            /* any other prompt (e.g. a reorder): accept its first option */
            rb_resume_with_choice(&g->state, 0);
        }
    }
    if (guard >= 30) {
        checks++; failures++;
        fprintf(stderr, "FAIL: look chain did not terminate (30 prompts)\n");
    }
    return s;
}

/* ── the family ─────────────────────────────────────────────────────────── */

typedef struct {
    const char *card_no;
    int look_n;
    const char *match_no;   /* the one card the filter accepts          */
    const char *other_no;   /* the rest of the looked window            */
} Row;

static const Row ROWS[] = {
    { "PL!S-pb2-024-N", 4, "PL!S-PR-014-PR", "PL!-sd1-013-SD" }, /* Guilty Kiss */
    { "PL!S-pb2-025-N", 5, "PL!S-PR-019-PR", "PL!-sd1-013-SD" }, /* AZALEA      */
    { "PL!S-pb2-027-N", 3, "PL!S-PR-021-PR", "PL!-sd1-013-SD" }, /* CYaRon!     */
    { "PL!S-pb2-031-N", 5, "LL-PR-004-PR",  "PL!-bp3-019-L"  }, /* heart04 live*/
    { "PL!N-sd2-014-SD2", 3, "PL!N-bp1-018-N", "PL!-sd1-013-SD" }, /* 虹ヶ咲 card */
    { "PL!HS-bp6-022-N",  5, "PL!-sd1-019-SD", "PL!-sd1-013-SD" }, /* live card   */
    { "PL!SP-pb2-017-P\xEF\xBC\x8B", 5, "PL!SP-bp1-001-R",
      "PL!-sd1-013-SD" },                                         /* Liella! member */
};
#define N_ROWS ((int)(sizeof ROWS / sizeof ROWS[0]))

#define SEED "PL!-sd1-013-SD"

/* Build the board: `card` staged, seed in hand, looked window on top of the
 * deck with the match at index 1. Returns 0 on a setup bug. */
static int setup_row(const Row *r, int *card_out, int *seed_out,
                     int *match_out, int *looked_out)
{
    test_game_new(&tg);
    int card = mid(&tg, r->card_no);
    if (!pin_id(card, r->card_no)) return 0;
    tg.state.p[0].stage[1] = card;
    tg.state.p[0].stage_wait[1] = 0;

    int filler = mid(&tg, SEED);
    if (filler < 0) return 0;
    fill_decks_append(&tg, filler, 10);

    int seed = mid(&tg, SEED);
    if (seed < 0) return 0;
    test_add_to_hand(&tg, seed);

    for (int i = 0; i < r->look_n; i++) {
        const char *no = (i == 1) ? r->match_no : r->other_no;
        int id = mid(&tg, no);
        if (id < 0) return 0;
        if (!pin_id(id, no)) return 0;
        tg.state.p[0].deck.cards[i] = id;   /* Rust main_deck.cards[i] = id */
        looked_out[i] = id;
    }
    *card_out = card;
    *seed_out = seed;
    *match_out = looked_out[1];
    test_recalc(&tg);
    return 1;
}

/* Scenario A: pay + take. */
static void case_take(int row)
{
    const Row *r = &ROWS[row];
    int card, seed, match, looked[8] = { 0 };
    if (!setup_row(r, &card, &seed, &match, looked)) return;

    int deck0 = tg.state.p[0].deck.n;
    int fired = test_fire_trigger_on_card(&tg, card, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", r->card_no);
    if (!fired) return;
    Seen s = drain_look(&tg, 1, 1);

    CHECK(s.saw_cost, "%s: the optional discard cost is offered", r->card_no);
    CHECK_EQ(s.cost_skippable, 1,
             "%s: 手札を1枚控え室に置いてもよい is skippable", r->card_no);
    CHECK(s.saw_take, "%s: the take prompt appears after paying", r->card_no);
    CHECK_EQ(s.take_options, 1,
             "%s: only the matching card is offered", r->card_no);
    CHECK(bag_has(&tg.state.p[0].discard, seed),
          "%s: the cost seed was discarded", r->card_no);
    CHECK(bag_has(&tg.state.p[0].hand, match),
          "%s: the matching card was taken to hand", r->card_no);
    CHECK_EQ(tg.state.p[0].deck.n, deck0 - r->look_n,
             "%s: exactly the looked window left the deck", r->card_no);
    for (int i = 0; i < r->look_n; i++) {
        if (i == 1) continue;
        CHECK(bag_has(&tg.state.p[0].discard, looked[i]),
              "%s: unselected looked card %d discarded", r->card_no, i);
    }
}

/* Scenario B: pay + decline the take. */
static void case_skip_take(int row)
{
    const Row *r = &ROWS[row];
    int card, seed, match, looked[8] = { 0 };
    if (!setup_row(r, &card, &seed, &match, looked)) return;

    int fired = test_fire_trigger_on_card(&tg, card, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", r->card_no);
    if (!fired) return;
    Seen s = drain_look(&tg, 1, 0);

    CHECK(s.saw_take, "%s: the take prompt is offered before declining", r->card_no);
    CHECK(bag_has(&tg.state.p[0].discard, seed), "%s: the cost was still paid", r->card_no);
    CHECK(!bag_has(&tg.state.p[0].hand, match),
          "%s: a declined take puts the match nowhere near the hand", r->card_no);
    CHECK(bag_has(&tg.state.p[0].discard, match),
          "%s: the declined match is discarded with the rest", r->card_no);
    CHECK_EQ(tg.state.p[0].hand.n, 0, "%s: hand empty after the skip", r->card_no);
}

/* Scenario C: decline the cost -- the look never happens. */
static void case_decline_cost(int row)
{
    const Row *r = &ROWS[row];
    int card, seed, match, looked[8] = { 0 };
    if (!setup_row(r, &card, &seed, &match, looked)) return;

    int fired = test_fire_trigger_on_card(&tg, card, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", r->card_no);
    if (!fired) return;
    Seen s = drain_look(&tg, 0, 1);

    CHECK(s.saw_cost, "%s: the cost prompt is offered before declining", r->card_no);
    CHECK(!s.saw_take, "%s: declining the cost forfeits the look", r->card_no);
    CHECK(bag_has(&tg.state.p[0].hand, seed), "%s: the seed stays in hand", r->card_no);
    CHECK(!bag_has(&tg.state.p[0].hand, match), "%s: the match was never taken", r->card_no);
    CHECK_EQ(tg.state.p[0].deck.cards[1], match,
             "%s: the deck is untouched -- the match is still at index 1",
             r->card_no);
    CHECK_EQ(tg.state.p[0].discard.n, 0, "%s: nothing was discarded", r->card_no);
}

/* Dedicated control: a window with NO qualifying card offers no take prompt.
 * Rust: dia_pb2_031_live_without_heart04_need_not_offered. */
static void case_no_match(void)
{
    const Row *r = &ROWS[3];
    test_game_new(&tg);
    int card = mid(&tg, r->card_no);
    if (!pin_id(card, r->card_no)) return;
    tg.state.p[0].stage[1] = card;
    tg.state.p[0].stage_wait[1] = 0;
    int filler = mid(&tg, SEED);
    if (filler < 0) return;
    fill_decks_append(&tg, filler, 10);
    int seed = mid(&tg, SEED);
    if (seed < 0) return;
    test_add_to_hand(&tg, seed);
    for (int i = 0; i < r->look_n; i++) {
        int id = mid(&tg, "PL!-bp3-019-L");  /* live, but needs no heart04 */
        if (id < 0) return;
        tg.state.p[0].deck.cards[i] = id;
    }
    test_recalc(&tg);

    int fired = test_fire_trigger_on_card(&tg, card, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", r->card_no);
    if (!fired) return;
    Seen s = drain_look(&tg, 1, 1);
    CHECK(s.saw_cost, "%s: the cost prompt appeared", r->card_no);
    CHECK(!s.saw_take,
          "%s: no heart04-need live in the window -> no take offer",
          r->card_no);
    CHECK_EQ(tg.state.p[0].hand.n, 0, "%s: nothing taken", r->card_no);
}

#define ROW_FN(n) \
    static void case_row_##n##_take(void) { case_take(n); } \
    static void case_row_##n##_skip(void) { case_skip_take(n); } \
    static void case_row_##n##_decl(void) { case_decline_cost(n); }
ROW_FN(0) ROW_FN(1) ROW_FN(2) ROW_FN(3) ROW_FN(4) ROW_FN(5) ROW_FN(6)

static void (*const CASE_FNS[])(void) = {
    case_row_0_take, case_row_0_skip, case_row_0_decl,
    case_row_1_take, case_row_1_skip, case_row_1_decl,
    case_row_2_take, case_row_2_skip, case_row_2_decl,
    case_row_3_take, case_row_3_skip, case_row_3_decl,
    case_row_4_take, case_row_5_take, case_row_6_take,
    case_no_match,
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
    printf("==== test_ability_coverage_look_group (%d rows, %d cases) ====\n",
           N_ROWS, N_CASES);

    for (int i = 0; i < N_CASES; i++) {
        char name[96];
        snprintf(name, sizeof name, "case_%02d", i);
        run(name, CASE_FNS[i]);
    }

    printf("\n==== look_group: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
