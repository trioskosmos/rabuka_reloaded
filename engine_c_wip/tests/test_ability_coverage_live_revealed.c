/* test_ability_coverage_live_revealed.c
 *
 * COVERAGE suite for four ライブ成功時 abilities that read the YELL REVEAL
 * buffer, none of which any C test named:
 *
 *   A. PL!-pb1-031-L  optional discard 1 -> take a 『μ's』 MEMBER from the reveal.
 *   B. PL!-pb2-037-L  if every revealed member is Printemps, or every one lily
 *                     white, or every one BiBi -> take one member from the reveal.
 *   C. PL!S-cl1-002-CL  put up to 3 『Aqours』 cards from the reveal on the deck
 *                     bottom, in any order.
 *   D. PL!S-cl1-011-CL  if >= 3 『Aqours』 stage members SHARE a heart colour ->
 *                     take an 『Aqours』 member carrying that colour from the reveal.
 *
 * RUST TWINS (each ported with its discriminating negatives)
 *   effects/recover/to_hand/
 *     live_success_optional_discard_takes_mus_member_from_yell_reveal_pl_pb1_031_l_test.rs
 *     pb2_live_success_take_member_when_reveal_is_all_one_group_pl_pb2_037_l_test.rs
 *   effects/recover/per_card/
 *     s_cl1_002_riko_live_success_revealed_aqours_to_deck_bottom_test.rs
 *     s_cl1_011_omoi_hitotsu_compound_gate_test.rs
 *
 * IDIOM: instead of walking the whole live phase, the ability is fired directly
 * on its card (test_fire_trigger_on_card, Rust helpers/mod.rs fire_trigger) and
 * the reveal buffer is seeded with test_add_to_revealed -- the same state the
 * yell writes. Consequences of that choice, stated rather than hidden: an
 * unselected revealed card stays in the reveal buffer (in a real live the yell
 * would have put it in the waitroom), so the negatives assert "not in hand"
 * plus "still revealed" instead of "in waitroom".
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_live_revealed\n"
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

static int revealed_has(int cid)
{
    for (int i = 0; i < tg.state.n_revealed; i++)
        if (tg.state.revealed_cards[i] == cid) return 1;
    return 0;
}

/* ── trigger keyword, byte exact ───────────────────────────────────────── */
/* ライブ成功時 */
#define TRIG_LIVE_SUCCESS \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE6\x88\x90\xE5\x8A\x9F\xE6\x99\x82"

#define FILLER "PL!-sd1-010-SD"   /* μ's member (Rust twins' FILLER) */

/* ── prompt plumbing ───────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

static const RbChoice *choice(TestGame *g) { return rb_get_pending_choice(&g->state); }

static void pick(TestGame *g, int idx)
{
    if (!pending(g)) return;
    const int one[1] = { idx };
    rb_resume_with_choice_indices(&g->state, one, 1);
}

static void pick_many(TestGame *g, const int *idx, int n)
{
    if (!pending(g)) return;
    rb_resume_with_choice_indices(&g->state, idx, n);
}

static void skip(TestGame *g)
{
    if (!pending(g)) return;
    rb_resume_with_choice_indices(&g->state, NULL, 0);
}

/* Seat the card where its trigger can see it: members on stage, lives in the
 * live zone (the shape test_ability_coverage_draw_discard.c:213-229 uses). */
static void place_subject(TestGame *g, int cid)
{
    Card c;
    int is_member = 0;
    if (rb_decode_card_by_index((uint32_t)cid, &c)) {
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

/* Keep a revealed card in a real zone as well: the Rust twins do the same
 * (resolution_zone) because the engine only moves cards that exist in a zone. */
static void reveal(TestGame *g, int cid)
{
    RbBag *res = &g->state.resolution;
    if (res->n < RB_MAX_ZONE) res->cards[res->n++] = cid;
    test_add_to_revealed(g, cid);
}

static void fill_deck(TestGame *g, const char *no, int n)
{
    int filler = mid(g, no);
    if (filler < 0) return;
    for (int i = 0; i < n; i++) test_add_to_deck(g, filler);
}

/* ── A. PL!-pb1-031-L: optional discard -> μ's member from the reveal ──── */

#define A_CARD    "PL!-pb1-031-L"
#define A_DISCARD "PL!-sd1-013-SD"
#define A_MUS_MEM "PL!-sd1-010-SD"    /* μ's member      */
#define A_MUS_M2  "PL!-sd1-001-SD"    /* μ's member, second copy */
#define A_NON_MUS "PL!HS-sd1-010-SD"  /* Hasunosora member */
#define A_MUS_LIV "PL!-sd1-019-SD"    /* μ's LIVE, not a member */

static void a_pb1_031(int pay)
{
    test_game_new(&tg);
    int me = mid(&tg, A_CARD);
    int disc = mid(&tg, A_DISCARD);
    int mem = mid(&tg, A_MUS_MEM);
    int mem2 = mid(&tg, A_MUS_M2);
    int nonmem = mid(&tg, A_NON_MUS);
    int liv = mid(&tg, A_MUS_LIV);
    if (!pin_id(me, A_CARD) || !pin_id(mem, A_MUS_MEM) ||
        !pin_id(mem2, A_MUS_M2) ||
        !pin_id(nonmem, A_NON_MUS) || !pin_id(liv, A_MUS_LIV)) return;

    place_subject(&tg, me);
    test_add_to_hand(&tg, disc);
    reveal(&tg, nonmem);
    reveal(&tg, liv);
    reveal(&tg, mem);
    reveal(&tg, mem2);
    fill_deck(&tg, FILLER, 10);

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS);
    CHECK_EQ(fired, 1, "%s: the ライブ成功時 ability is queued", A_CARD);
    if (!fired) return;

    CHECK(pending(&tg), "%s: the optional cost is offered", A_CARD);
    if (pay) pick(&tg, 0); else skip(&tg);

    if (!pay) {
        CHECK(bag_has(&tg.state.p[0].hand, disc),
              "%s: declining keeps the cost card in hand", A_CARD);
        CHECK(!bag_has(&tg.state.p[0].hand, mem),
              "%s: declining adds nothing", A_CARD);
        CHECK(revealed_has(mem), "%s: the μ's member stays revealed", A_CARD);
        return;
    }

    CHECK(bag_has(&tg.state.p[0].discard, disc),
          "%s: the paid cost card really was discarded", A_CARD);
    CHECK(pending(&tg), "%s: the reveal pick is offered", A_CARD);
    if (pending(&tg)) {
        const RbChoice *c = choice(&tg);
        CHECK(c && c->kind == RB_CHOICE_SELECT_CARD &&
              c->zone[0] && !strcmp(c->zone, "revealed_cards"),
              "%s: the pick is a SelectCard over the reveal", A_CARD);
        CHECK_EQ(c->n_filtered_indices, 2,
                 "%s: only the μ's MEMBERS are candidates", A_CARD);
        pick(&tg, 0);
    }
    CHECK(bag_has(&tg.state.p[0].hand, mem) ||
          bag_has(&tg.state.p[0].hand, mem2),
          "%s: a μ's member reaches hand", A_CARD);
    CHECK(!bag_has(&tg.state.p[0].hand, nonmem),
          "%s: a non-μ's member is not a legal pick", A_CARD);
    CHECK(!bag_has(&tg.state.p[0].hand, liv),
          "%s: a μ's LIVE card is not a member", A_CARD);
    CHECK(!revealed_has(mem) || !revealed_has(mem2),
          "%s: the taken card left the reveal", A_CARD);
}

/* ── B. PL!-pb2-037-L: all revealed members one group -> take one ──────── */

#define B_CARD "PL!-pb2-037-L"
#define B_P    "PL!-bp6-017-N"    /* Printemps member */
#define B_LW   "PL!-pb2-034-N"    /* lily white member */
#define B_BB   "PL!-pb2-002-PP"   /* BiBi member       */
#define B_NON  "PL!S-bp5-012-N"   /* AZALEA member     */

static int hand_member(TestGame *g)
{
    for (int i = 0; i < g->state.p[0].hand.n; i++) {
        Card c;
        if (!rb_decode_card_by_index((uint32_t)g->state.p[0].hand.cards[i], &c))
            continue;
        int m = ((c.type_flags & 3u) == 0u);
        rb_free_card(&c);
        if (m) return g->state.p[0].hand.cards[i];
    }
    return -1;
}

static void b_pb2_037(int mode)
{
    /* mode: 0 all Printemps, 1 all lily white, 2 all BiBi,
     *       3 mixed Printemps+BiBi, 4 non-μ's, 5 empty */
    test_game_new(&tg);
    int me = mid(&tg, B_CARD);
    int p = mid(&tg, B_P), lw = mid(&tg, B_LW), bb = mid(&tg, B_BB),
        non = mid(&tg, B_NON);
    if (!pin_id(me, B_CARD) || !pin_id(p, B_P) || !pin_id(lw, B_LW) ||
        !pin_id(bb, B_BB) || !pin_id(non, B_NON)) return;

    place_subject(&tg, me);
    int expect_take = 0;
    switch (mode) {
    case 0: reveal(&tg, p);  reveal(&tg, p);  expect_take = 1; break;
    case 1: reveal(&tg, lw); reveal(&tg, lw); expect_take = 1; break;
    case 2: reveal(&tg, bb); reveal(&tg, bb); expect_take = 1; break;
    case 3: reveal(&tg, p);  reveal(&tg, bb); break;
    case 4: reveal(&tg, non); reveal(&tg, non); break;
    case 5: break;
    }
    fill_deck(&tg, FILLER, 10);

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS);
    CHECK_EQ(fired, 1, "%s: the ライブ成功時 ability is queued", B_CARD);
    if (!fired) return;

    if (expect_take) {
        CHECK(pending(&tg),
              "%s: two qualifying members raise a real 「1枚」 choice", B_CARD);
        if (pending(&tg)) pick(&tg, 0);
    } else {
        CHECK(!pending(&tg) || choice(&tg)->n_filtered_indices == 0,
              "%s: the all-of-one-group gate rejects this reveal", B_CARD);
        if (pending(&tg)) skip(&tg);
    }
    int taken = hand_member(&tg);
    if (expect_take) {
        CHECK(taken >= 0, "%s: one member reaches hand", B_CARD);
        CHECK(taken == p || taken == lw || taken == bb,
              "%s: the taken card is the revealed member", B_CARD);
    } else {
        CHECK(taken < 0, "%s: nothing is taken", B_CARD);
    }
}

/* ── C. PL!S-cl1-002-CL: up to 3 Aqours revealed -> deck bottom ────────── */

#define C_CARD "PL!S-cl1-002-CL"
#define C_AQ1  "PL!S-sd1-019-SD"
#define C_AQ2  "PL!S-sd1-020-SD"

static void c_cl1_002(int move)
{
    test_game_new(&tg);
    int me = mid(&tg, C_CARD);
    int a = mid(&tg, C_AQ1);
    int b = mid(&tg, C_AQ2);
    int non1 = mid(&tg, FILLER);
    int non2 = mid(&tg, FILLER);
    if (!pin_id(me, C_CARD) || !pin_id(a, C_AQ1) || !pin_id(b, C_AQ2)) return;

    place_subject(&tg, me);
    /* The non-Aqours card is revealed FIRST: a dropped filter would make it
     * candidate index 0 (Rust twin's ordering). */
    reveal(&tg, non1);
    reveal(&tg, a);
    reveal(&tg, b);
    reveal(&tg, non2);
    fill_deck(&tg, FILLER, 12);

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS);
    CHECK_EQ(fired, 1, "%s: the ライブ成功時 ability is queued", C_CARD);
    if (!fired) return;
    CHECK(pending(&tg), "%s: the up-to-3 selection is offered", C_CARD);
    if (!pending(&tg)) return;

    const RbChoice *c = choice(&tg);
    CHECK(c->kind == RB_CHOICE_SELECT_CARD,
          "%s: the selection is a SelectCard", C_CARD);
    CHECK_EQ(c->n_filtered_indices, 2,
             "%s: only the 2 Aqours cards are candidates", C_CARD);
    CHECK_EQ(c->count, 3, "%s: 「3枚まで」 is the prompt's max_select", C_CARD);

    if (!move) {
        int n_before = tg.state.p[0].deck.n;
        skip(&tg);
        CHECK_EQ(tg.state.p[0].deck.n, n_before,
                 "%s: skipping moves nothing", C_CARD);
    } else {
        /* Choose b first, then a: 「好きな順番で」 means the chosen order is
         * the placement order, so the deck bottom reads b, a. */
        const int order[2] = { 1, 0 };
        pick_many(&tg, order, 2);
        RbPlayer *P = &tg.state.p[0];
        CHECK(P->deck.n >= 2, "%s: the deck still has its body", C_CARD);
        CHECK_EQ(P->deck.cards[P->deck.n - 2], b,
                 "%s: first chosen card is second-from-bottom", C_CARD);
        CHECK_EQ(P->deck.cards[P->deck.n - 1], a,
                 "%s: second chosen card is the bottom card", C_CARD);
    }
    CHECK(!bag_has(&tg.state.p[0].discard, a) &&
          !bag_has(&tg.state.p[0].discard, b),
          "%s: selected cards did not go to the 控え室", C_CARD);
    CHECK(revealed_has(non1) && revealed_has(non2),
          "%s: non-Aqours cards stay revealed", C_CARD);
}

/* ── D. PL!S-cl1-011-CL: 3 Aqours sharing a colour -> take matching ────── */

#define D_CARD "PL!S-cl1-011-CL"
#define D_SA   "PL!S-bp2-011-N"   /* heart02:1 heart04:2 heart05:2 */
#define D_SB   "PL!S-PR-015-PR"   /* heart02:1 heart04:1           */
#define D_SC   "PL!S-PR-017-PR"   /* heart02:1 heart05:1           */
#define D_DA   "PL!S-pb1-010-N"   /* heart02:3 */
#define D_DB   "PL!S-pb1-011-N"   /* heart05:3 */
#define D_DC   "PL!S-pb1-012-N"   /* heart04:3 */
#define D_REV  "PL!S-PR-016-PR"   /* Aqours member, heart02:1 heart04:2 */

static void stage_member(TestGame *g, int area, int cid)
{
    g->state.p[0].stage[area] = cid;
    g->state.p[0].stage_wait[area] = 0;
}

static void d_cl1_011(int mode)
{
    /* mode: 0 three sharing heart02; 1 only two; 2 three disjoint colours */
    test_game_new(&tg);
    int me = mid(&tg, D_CARD);
    int rev = mid(&tg, D_REV);
    if (!pin_id(me, D_CARD) || !pin_id(rev, D_REV)) return;

    place_subject(&tg, me);
    if (mode == 0) {
        stage_member(&tg, 0, mid(&tg, D_SA));
        stage_member(&tg, 1, mid(&tg, D_SB));
        stage_member(&tg, 2, mid(&tg, D_SC));
    } else if (mode == 1) {
        stage_member(&tg, 0, mid(&tg, D_SA));
        stage_member(&tg, 1, mid(&tg, D_SB));
    } else {
        stage_member(&tg, 0, mid(&tg, D_DA));
        stage_member(&tg, 1, mid(&tg, D_DB));
        stage_member(&tg, 2, mid(&tg, D_DC));
    }
    reveal(&tg, rev);
    fill_deck(&tg, FILLER, 10);

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS);
    CHECK_EQ(fired, 1, "%s: the ライブ成功時 ability is queued", D_CARD);
    if (!fired) return;

    if (mode == 0) {
        if (pending(&tg)) pick(&tg, 0);
        CHECK(bag_has(&tg.state.p[0].hand, rev),
              "%s: the shared-colour Aqours member reaches hand", D_CARD);
    } else {
        CHECK(!pending(&tg) || choice(&tg)->n_filtered_indices == 0,
              "%s: the compound gate blocks this board", D_CARD);
        if (pending(&tg)) skip(&tg);
        CHECK(!bag_has(&tg.state.p[0].hand, rev),
              "%s: nothing is retrieved", D_CARD);
    }
}

/* ── case table ───────────────────────────────────────────────────────── */

static void case_a_pay(void)      { a_pb1_031(1); }
static void case_a_decline(void)  { a_pb1_031(0); }
static void case_b_printemps(void){ b_pb2_037(0); }
static void case_b_lily(void)     { b_pb2_037(1); }
static void case_b_bibi(void)     { b_pb2_037(2); }
static void case_b_mixed(void)    { b_pb2_037(3); }
static void case_b_non_mus(void)  { b_pb2_037(4); }
static void case_b_empty(void)    { b_pb2_037(5); }
static void case_c_move(void)     { c_cl1_002(1); }
static void case_c_skip(void)     { c_cl1_002(0); }
static void case_d_shared(void)   { d_cl1_011(0); }
static void case_d_two(void)      { d_cl1_011(1); }
static void case_d_disjoint(void){ d_cl1_011(2); }

struct Case { const char *name; void (*fn)(void); };
static const struct Case CASES[] = {
    { "a_pb1_031_pay",       case_a_pay },
    { "a_pb1_031_decline",   case_a_decline },
    { "b_pb2_037_printemps", case_b_printemps },
    { "b_pb2_037_lily",      case_b_lily },
    { "b_pb2_037_bibi",      case_b_bibi },
    { "b_pb2_037_mixed",     case_b_mixed },
    { "b_pb2_037_non_mus",   case_b_non_mus },
    { "b_pb2_037_empty",     case_b_empty },
    { "c_cl1_002_move",      case_c_move },
    { "c_cl1_002_skip",      case_c_skip },
    { "d_cl1_011_shared",    case_d_shared },
    { "d_cl1_011_two",       case_d_two },
    { "d_cl1_011_disjoint",  case_d_disjoint },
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
    printf("==== test_ability_coverage_live_revealed (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) run(CASES[i].name, CASES[i].fn);

    printf("\n==== live_revealed: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
