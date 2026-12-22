/* test_ability_coverage_look_take.c
 *
 * COVERAGE suite for the 「自分のデッキの上からカードを見る」 family on cards
 * the C corpus did not name yet. Each case drives the card's OWN printed
 * ability and asserts identity-level outcomes: WHICH looked card reached the
 * hand, and where the rest went -- never "some prompt happened".
 *
 *   A. PL!N-pb1-035-N   登場 任意:手札を1枚控え室に置く：上から2枚見て1枚手札、残り控え室。
 *   B. PL!SP-sd1-017-SD 登場 E支払ってもよい：上から3枚見て1枚手札に加え、残りを控え室に置く。
 *   C. PL!-bp3-010-N   登場 任意:手札を1枚控え室に置く：上から5枚見てライブカード1枚を公開して
 *                      手札に加えてもよい。残りを控え室に置く。
 *   D. PL!HS-bp8-007-P 登場：上から5枚見て必要ハートにheart06を含むライブカード1枚を公開して
 *                      手札に加えてもよい。残りを控え室に置く。
 *   E. PL!-pb2-032-N   登場 手札を1枚控え室に置く：上から5枚見てブレードハートを持たない
 *                      『μ's』のメンバーカード1枚を公開して手札に加えてもよい。残りを控え室に置く。
 *
 * Every positive pins the TOP card of the looked window at index 0 and then
 * takes index 0, so the "which one" question is real: the engine must have
 * filtered the window down to the eligible card. The negative control on the
 * SAME board shape stages only ineligible cards and proves nothing is added
 * (or, for an optional ability cost, that declining pays nothing and looks
 * at nothing).
 *
 * RUST TWINS (the assertions above were read off these):
 *   engine/tests/test_modules/effects/look_select/pb2_debut_look_four_take_mus_live_need_hearts_eight_pl_pb2_008_pp_test.rs
 *   engine/tests/test_modules/effects/look_select/debut_look_five_take_blade_heart_less_mus_member_pl_pb2_032_n_test.rs
 *   engine/tests/test_modules/effects/look_select/heart_colors_discard_remaining_no_strand_test.rs
 *   engine/tests/test_modules/effects/look_select/per_card/look_two_take_one_pl_bp8_003_test.rs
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_look_take\n"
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

/* ── trigger keywords, byte exact ─────────────────────────────────────── */
/* 登場 */
#define TRIG_DEBUT \
    "\xE7\x99\xBB\xE5\xA0\xB4"

/* ── fixtures ──────────────────────────────────────────────────────────── */

#define FILLER          "PL!-sd1-010-SD"  /* μ's member, abilityless setup card */
#define FODDER          "PL!-sd1-012-SD"  /* μ's member, discarded for costs   */
#define MUS_MEMBER_NB   "PL!-sd1-001-SD"  /* μ's member, NO blade heart        */
#define MUS_MEMBER_BH   "PL!-sd1-010-SD"  /* μ's member, HAS blade heart       */
#define NONMUS_MEMBER   "PL!N-sd1-011-SD" /* not μ's                          */
#define MUS_LIVE        "PL!-sd1-019-SD"  /* μ's live, no heart06             */
#define LIVE_H06        "PL!-bp3-019-L"   /* live whose need_heart has heart06 */
#define LIVE_NO_H06     "PL!-bp4-020-L"   /* live whose need_heart lacks it   */

/* ── prompt plumbing ───────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

/* Answer prompts: a looked-at window takes the first `take_looked` cards
 * (0 = decline); every other SelectCard (a hand/cost pick) takes index 0;
 * other prompt kinds take option 0. */
static int drain_look(TestGame *g, int take_looked, int pay_optional, int guard_max)
{
    int guard = 0;
    while (pending(g) && guard++ < guard_max) {
        const RbChoice *c = rb_get_pending_choice(&g->state);
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_CARD) {
            if (c->zone[0] && !strcmp(c->zone, "looked_at")) {
                int idx[8];
                int n = take_looked;
                if (n > 8) n = 8;
                for (int i = 0; i < n; i++) idx[i] = i;
                test_select_indices(g, idx, n);
            } else {
                int idx[1] = { 0 };
                test_select_indices(g, idx, 1);
            }
        } else if (c->kind == RB_CHOICE_SELECT_TARGET &&
                   strstr(c->target, "pay_optional_cost")) {
            /* Option 0 is SKIP, option 1 is PAY: test_parity_recover_hand_a.c:595,
             * test_parity_small_clusters.c:27. */
            test_resume_choice(g, pay_optional ? 1 : 0);
        } else {
            test_resume_choice(g, 0);
        }
    }
    return guard;
}

/* Stage `no` at center, fill the deck, and push [top..., bottom] onto the
 * deck top so index 0 of the looked window is the LAST argument. */
static int stage_and_stack(const char *no, const char *const *top, int n_top,
                           int *ids_out)
{
    test_game_new(&tg);
    int me = mid(&tg, no);
    if (!pin_id(me, no)) return -1;
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    int filler = mid(&tg, FILLER);
    if (filler < 0) return -1;
    for (int i = 0; i < 10; i++) test_add_to_deck(&tg, filler);
    for (int i = 0; i < n_top; i++) {
        ids_out[i] = mid(&tg, top[i]);
        if (ids_out[i] < 0) return -1;
        test_insert_deck_top(&tg, 0, ids_out[i]);
    }
    test_recalc(&tg);
    return me;
}

/* ── A. PL!N-pb1-035-N: optional discard, look 2 take 1 ───────────────── */

#define A_CARD "PL!N-pb1-035-N"

static void case_A_takes_one_of_two(void)
{
    int top[2];
    const char *stack[2] = { FODDER, MUS_LIVE };  /* MUS_LIVE is index 0 */
    int me = stage_and_stack(A_CARD, stack, 2, top);
    if (me < 0) return;
    int fodder = mid(&tg, FODDER);
    if (fodder < 0) return;
    test_add_to_hand(&tg, fodder);

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", A_CARD);
    if (!fired) return;
    drain_look(&tg, 1, 1, 10);

    CHECK(bag_has(&tg.state.p[0].hand, top[1]),
          "%s: the top looked card reaches the hand", A_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, fodder),
          "%s: the optional discard cost was paid", A_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, top[0]),
          "%s: the unpicked looked card goes to the waitroom", A_CARD);
    CHECK_EQ(tg.state.p[0].deck.n, 10, "%s: both looked cards left the deck", A_CARD);
}

static void case_A_unpayable_cost_does_nothing(void)
{
    int top[2];
    const char *stack[2] = { FODDER, MUS_LIVE };
    int me = stage_and_stack(A_CARD, stack, 2, top);
    if (me < 0) return;
    int deck_before = tg.state.p[0].deck.n;
    int hand_before = tg.state.p[0].hand.n;
    int discard_before = tg.state.p[0].discard.n;

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", A_CARD);
    if (!fired) return;
    drain_look(&tg, 1, 0, 10);

    CHECK_EQ(tg.state.p[0].deck.n, deck_before,
             "%s: no hand card -> the optional cost cannot be paid", A_CARD);
    CHECK_EQ(tg.state.p[0].hand.n, hand_before,
             "%s: nothing is added to hand", A_CARD);
    CHECK_EQ(tg.state.p[0].discard.n, discard_before,
             "%s: nothing is discarded", A_CARD);
    CHECK(!pending(&tg), "%s: the declined ability leaves no prompt", A_CARD);
}

/* ── B. PL!SP-sd1-017-SD: optional energy, look 3 take 1 ──────────────── */

#define B_CARD "PL!SP-sd1-017-SD"

static void case_B_paid_look_takes_one(void)
{
    int top[3];
    const char *stack[3] = { FILLER, FODDER, MUS_LIVE };  /* MUS_LIVE index 0 */
    int me = stage_and_stack(B_CARD, stack, 3, top);
    if (me < 0) return;
    test_give_energy(&tg, 2);

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", B_CARD);
    if (!fired) return;
    drain_look(&tg, 1, 1, 10);

    CHECK(bag_has(&tg.state.p[0].hand, top[2]),
          "%s: the top looked card reaches the hand", B_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, top[0]) &&
          bag_has(&tg.state.p[0].discard, top[1]),
          "%s: the other two looked cards go to the waitroom", B_CARD);
    CHECK_EQ(tg.state.p[0].energy_active, 1,
             "%s: exactly one energy was paid", B_CARD);
    CHECK_EQ(tg.state.p[0].deck.n, 10, "%s: three looked cards left the deck", B_CARD);
}

static void case_B_no_energy_does_nothing(void)
{
    int top[3];
    const char *stack[3] = { FILLER, FODDER, MUS_LIVE };
    int me = stage_and_stack(B_CARD, stack, 3, top);
    if (me < 0) return;
    int deck_before = tg.state.p[0].deck.n;
    int hand_before = tg.state.p[0].hand.n;

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", B_CARD);
    if (!fired) return;
    drain_look(&tg, 1, 0, 10);

    CHECK_EQ(tg.state.p[0].deck.n, deck_before,
             "%s: no energy -> the optional cost cannot be paid", B_CARD);
    CHECK_EQ(tg.state.p[0].hand.n, hand_before,
             "%s: nothing is added to hand", B_CARD);
    CHECK(!pending(&tg), "%s: the declined ability leaves no prompt", B_CARD);
}

/* ── C. PL!-bp3-010-N: look 5, take one LIVE ───────────────────────────── */

#define C_CARD "PL!-bp3-010-N"

static void case_C_takes_the_live(void)
{
    int top[3];
    const char *stack[3] = { MUS_MEMBER_NB, NONMUS_MEMBER, MUS_LIVE };
    int me = stage_and_stack(C_CARD, stack, 3, top);
    if (me < 0) return;
    int fodder = mid(&tg, FODDER);
    if (fodder < 0) return;
    test_add_to_hand(&tg, fodder);

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", C_CARD);
    if (!fired) return;
    drain_look(&tg, 1, 1, 10);

    CHECK(bag_has(&tg.state.p[0].hand, top[2]),
          "%s: the live card is the one taken", C_CARD);
    CHECK(!bag_has(&tg.state.p[0].hand, top[0]) &&
          !bag_has(&tg.state.p[0].hand, top[1]),
          "%s: member cards are not eligible picks", C_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, fodder),
          "%s: the optional discard cost was paid", C_CARD);
}

static void case_C_no_live_takes_nothing(void)
{
    int top[3];
    const char *stack[3] = { MUS_MEMBER_NB, NONMUS_MEMBER, FILLER };
    int me = stage_and_stack(C_CARD, stack, 3, top);
    if (me < 0) return;
    int fodder = mid(&tg, FODDER);
    if (fodder < 0) return;
    test_add_to_hand(&tg, fodder);
    int hand_before = tg.state.p[0].hand.n;

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", C_CARD);
    if (!fired) return;
    drain_look(&tg, 0, 1, 10);   /* decline the optional take */

    CHECK_EQ(tg.state.p[0].hand.n, hand_before - 1,
             "%s: no live -> only the cost card leaves the hand", C_CARD);
    for (int i = 0; i < 3; i++)
        CHECK(bag_has(&tg.state.p[0].discard, top[i]),
              "%s: every looked card goes to the waitroom", C_CARD);
}

/* ── D. PL!HS-bp8-007-P: look 5, take live needing heart06 ────────────── */

#define D_CARD "PL!HS-bp8-007-P"

static void case_D_takes_heart06_live(void)
{
    int top[2];
    const char *stack[2] = { LIVE_NO_H06, LIVE_H06 };  /* LIVE_H06 index 0 */
    int me = stage_and_stack(D_CARD, stack, 2, top);
    if (me < 0) return;

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", D_CARD);
    if (!fired) return;
    drain_look(&tg, 1, 1, 10);

    CHECK(bag_has(&tg.state.p[0].hand, top[1]),
          "%s: the live whose need_heart includes heart06 is taken", D_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, top[0]),
          "%s: the heart06-less live is discarded", D_CARD);
}

static void case_D_no_heart06_live_takes_nothing(void)
{
    int top[2];
    const char *stack[2] = { FILLER, LIVE_NO_H06 };
    int me = stage_and_stack(D_CARD, stack, 2, top);
    if (me < 0) return;
    int hand_before = tg.state.p[0].hand.n;

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", D_CARD);
    if (!fired) return;
    drain_look(&tg, 0, 1, 10);   /* decline the optional take */

    CHECK_EQ(tg.state.p[0].hand.n, hand_before,
             "%s: a live without heart06 is not taken", D_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, top[1]),
          "%s: the ineligible live is discarded", D_CARD);
}

/* ── E. PL!-pb2-032-N: mandatory discard, look 5, take blade-less μ's ── */

#define E_CARD "PL!-pb2-032-N"

static void case_E_takes_blade_less_mus_member(void)
{
    int top[3];
    const char *stack[3] = { MUS_MEMBER_BH, NONMUS_MEMBER, MUS_MEMBER_NB };
    int me = stage_and_stack(E_CARD, stack, 3, top);
    if (me < 0) return;
    int fodder = mid(&tg, FODDER);
    if (fodder < 0) return;
    test_add_to_hand(&tg, fodder);

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", E_CARD);
    if (!fired) return;
    drain_look(&tg, 1, 1, 10);

    CHECK(bag_has(&tg.state.p[0].hand, top[2]),
          "%s: the blade-heart-less μ's member is taken", E_CARD);
    CHECK(!bag_has(&tg.state.p[0].hand, top[0]) &&
          !bag_has(&tg.state.p[0].hand, top[1]),
          "%s: blade-heart member / non-μ's member are not eligible", E_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, fodder),
          "%s: the mandatory discard cost was paid", E_CARD);
}

static void case_E_no_eligible_takes_nothing(void)
{
    int top[2];
    const char *stack[2] = { MUS_MEMBER_BH, NONMUS_MEMBER };
    int me = stage_and_stack(E_CARD, stack, 2, top);
    if (me < 0) return;
    int fodder = mid(&tg, FODDER);
    if (fodder < 0) return;
    test_add_to_hand(&tg, fodder);
    int hand_before = tg.state.p[0].hand.n;

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", E_CARD);
    if (!fired) return;
    drain_look(&tg, 0, 1, 10);   /* decline the optional take */

    CHECK_EQ(tg.state.p[0].hand.n, hand_before - 1,
             "%s: no eligible card -> only the cost card leaves the hand", E_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, top[0]) &&
          bag_has(&tg.state.p[0].discard, top[1]),
          "%s: both ineligible looked cards go to the waitroom", E_CARD);
}

/* ── F. PL!-bp8-017-N: reveal blade-less member, look 5 take a μ's card ─ */

#define F_CARD "PL!-bp8-017-N"

static void case_F_takes_mus_after_reveal(void)
{
    int top[2];
    const char *stack[2] = { NONMUS_MEMBER, MUS_MEMBER_NB };  /* μ's index 0 */
    int me = stage_and_stack(F_CARD, stack, 2, top);
    if (me < 0) return;
    int revealed = mid(&tg, MUS_MEMBER_NB);
    if (revealed < 0) return;
    test_add_to_hand(&tg, revealed);
    int deck_before = tg.state.p[0].deck.n;

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", F_CARD);
    if (!fired) return;
    drain_look(&tg, 1, 1, 10);

    CHECK(bag_has(&tg.state.p[0].hand, top[1]),
          "%s: the μ's card from the looked window is taken", F_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, top[0]),
          "%s: the non-μ's looked card goes to the waitroom", F_CARD);
    CHECK(bag_has(&tg.state.p[0].deck, revealed),
          "%s: the revealed blade-less member was put on the deck bottom",
          F_CARD);
    CHECK_EQ(tg.state.p[0].deck.n, deck_before - 4,
             "%s: one card to the bottom, five looked and four discarded",
             F_CARD);
}

/* ── G. PL!-pb2-008-PP: optional self wait, look 4, take μ's live sum>=8 ─ */

#define G_CARD "PL!-pb2-008-PP"
#define MUS_LIVE_HI "PL!-bp3-021-L"  /* need-heart sum 14 >= 8 */
#define MUS_LIVE_LO "PL!-sd1-020-SD" /* need-heart sum  5 <  8 */

static int is_waited(int cid)
{
    const char *o = rb_mods_get_orientation(&tg.state.mods, cid);
    return o && !strcmp(o, "wait");
}

static void case_G_takes_high_need_live(void)
{
    int top[2];
    const char *stack[2] = { MUS_LIVE_LO, MUS_LIVE_HI };  /* HI is index 0 */
    int me = stage_and_stack(G_CARD, stack, 2, top);
    if (me < 0) return;

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", G_CARD);
    if (!fired) return;
    drain_look(&tg, 1, 1, 10);

    CHECK(bag_has(&tg.state.p[0].hand, top[1]),
          "%s: the μ's live with need-heart sum >= 8 is taken", G_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, top[0]),
          "%s: the μ's live below the sum is discarded", G_CARD);
    CHECK(is_waited(me), "%s: the optional self-wait cost was paid", G_CARD);
}

static void case_G_low_need_live_takes_nothing(void)
{
    int top[2];
    const char *stack[2] = { FILLER, MUS_LIVE_LO };
    int me = stage_and_stack(G_CARD, stack, 2, top);
    if (me < 0) return;
    int hand_before = tg.state.p[0].hand.n;

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", G_CARD);
    if (!fired) return;
    drain_look(&tg, 0, 1, 10);   /* decline the optional take */

    CHECK_EQ(tg.state.p[0].hand.n, hand_before,
             "%s: a live below the need-heart sum is not taken", G_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, top[1]),
          "%s: the ineligible live is discarded", G_CARD);
}

/* ── H. PL!N-PR-010-PR: 起動 reveal hand; if another member and no live in
 * hand, look 5 take a live ─────────────────────────────────────────────── */

#define H2_CARD "PL!N-PR-010-PR"

static int setup_H2(int hand_has_live, int *top)
{
    test_game_new(&tg);
    int me = mid(&tg, H2_CARD);
    if (!pin_id(me, H2_CARD)) return -1;
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    int buddy = mid(&tg, FILLER);
    if (buddy < 0) return -1;
    tg.state.p[0].stage[0] = buddy;
    tg.state.p[0].stage_wait[0] = 0;
    int filler = mid(&tg, FILLER);
    if (filler < 0) return -1;
    for (int i = 0; i < 10; i++) test_add_to_deck(&tg, filler);
    int in_hand = mid(&tg, hand_has_live ? MUS_LIVE : FODDER);
    if (in_hand < 0) return -1;
    test_add_to_hand(&tg, in_hand);
    top[0] = mid(&tg, FILLER);
    top[1] = mid(&tg, MUS_LIVE);
    if (top[0] < 0 || top[1] < 0) return -1;
    test_insert_deck_top(&tg, 0, top[0]);
    test_insert_deck_top(&tg, 0, top[1]);   /* live is index 0 */
    test_recalc(&tg);
    return me;
}

static void case_H2_no_live_in_hand_takes_live(void)
{
    int top[2];
    int me = setup_H2(0, top);
    if (me < 0) return;
    int rc = test_activate_ability(&tg, me);
    CHECK_EQ(rc, 1, "%s: the 起動 ability is accepted", H2_CARD);
    if (!rc) return;
    drain_look(&tg, 1, 1, 15);

    CHECK(bag_has(&tg.state.p[0].hand, top[1]),
          "%s: the live from the looked window is taken", H2_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, top[0]),
          "%s: the other looked card is discarded", H2_CARD);
}

static void case_H2_live_in_hand_blocks_look(void)
{
    int top[2];
    int me = setup_H2(1, top);
    if (me < 0) return;
    int deck_before = tg.state.p[0].deck.n;
    int rc = test_activate_ability(&tg, me);
    CHECK_EQ(rc, 1, "%s: the 起動 ability is accepted", H2_CARD);
    if (!rc) return;
    drain_look(&tg, 1, 1, 15);

    CHECK_EQ(tg.state.p[0].deck.n, deck_before,
             "%s: a live already in hand blocks the look", H2_CARD);
    CHECK(!bag_has(&tg.state.p[0].hand, top[1]),
          "%s: nothing is taken", H2_CARD);
}

/* ── registry ──────────────────────────────────────────────────────────── */

static void (*const CASE_FNS[])(void) = {
    case_A_takes_one_of_two,
    case_A_unpayable_cost_does_nothing,
    case_B_paid_look_takes_one,
    case_B_no_energy_does_nothing,
    case_C_takes_the_live,
    case_C_no_live_takes_nothing,
    case_D_takes_heart06_live,
    case_D_no_heart06_live_takes_nothing,
    case_E_takes_blade_less_mus_member,
    case_E_no_eligible_takes_nothing,
    case_F_takes_mus_after_reveal,
    case_G_takes_high_need_live,
    case_G_low_need_live_takes_nothing,
    case_H2_no_live_in_hand_takes_live,
    case_H2_live_in_hand_blocks_look,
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
    printf("==== test_ability_coverage_look_take (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) {
        char name[96];
        snprintf(name, sizeof name, "case_%02d", i);
        run(name, CASE_FNS[i]);
    }

    printf("\n==== look_take: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
