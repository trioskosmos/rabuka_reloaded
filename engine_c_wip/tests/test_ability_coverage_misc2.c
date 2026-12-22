/* test_ability_coverage_misc2.c
 *
 * COVERAGE suite for more small ability families, each ported from its Rust
 * twin. One family per SECTION; each section is a table of cards plus a case
 * that drives the card's own ability.
 *
 *   SECTION 1  live start, optional discard, then:
 *                {{live_start}}手札を1枚控え室に置いてもよい：
 *                ライブ終了時まで、ブレードを得る。
 *                これによりライブカードを控え室に置いた場合、さらにカードを1枚引く。
 *              Cards: PL!SP-PR-009-PR, PL!SP-PR-011-PR.
 *              Rust: .../effects/compound/condition_and_effect/
 *                    live_start_optional_discard_live_draws_extra_pl_sp_pr_009_test.rs
 *              The negative arm is the card TYPE gate; the dirty-waitroom case
 *              separates 「これにより置いたカード」 from "any live in the zone".
 *
 *   SECTION 2  the 起動 self-cost pays the ACTIVATING member, not the first
 *              stage slot: このメンバーをステージから控え室に置く.
 *              Fixture: PL!S-bp6-008-R (revive from waitroom).
 *              Rust: move/mod.rs:1021-1042, cost/handlers.rs:192-196.
 *
 *   SECTION 3  debut watcher: arriving from anywhere but the hand gains heart06.
 *                {{toujyou}}手札以外から登場したとき、ライブ終了時まで、heart06を得る。
 *              Card: PL!HS-PR-038-PR.
 *              Rust: .../jidou/debut_watch/
 *                    non_hand_appearance_gains_heart06_pl_hs_pr_038_pr_test.rs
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_misc2\n"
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

static int bag_index_of(const RbBag *b, int cid)
{
    for (int i = 0; i < b->n; i++) if (b->cards[i] == cid) return i;
    return -1;
}

static void fill_decks_append(TestGame *g, int filler, int n)
{
    for (int pl = 0; pl < 2; pl++) {
        RbPlayer *P = &g->state.p[pl];
        for (int i = 0; i < n && P->deck.n < RB_MAX_ZONE; i++)
            P->deck.cards[P->deck.n++] = filler;
    }
}

/* ── trigger keywords, byte exact ─────────────────────────────────────── */
/* ライブ開始時 */
#define TRIG_LIVE_START \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE9\x96\x8B\xE5\xA7\x8B\xE6\x99\x82"

/* ── prompts ───────────────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

/* Accept the hand SelectCard cost with index 0, proceed with auto abilities,
 * and take the first option of anything else. */
static int drain_accept(TestGame *g, int guard_max)
{
    int guard = 0;
    while (pending(g) && guard++ < guard_max) {
        const RbChoice *c = rb_get_pending_choice(&g->state);
        if (!c) break;
        if (getenv("RB_COV_DEBUG"))
            fprintf(stderr, "[DRAIN] kind=%d target='%s' zone='%s' allow_skip=%d "
                            "count=%d desc='%s'\n",
                    (int)c->kind, c->target[0] ? c->target : "",
                    c->zone[0] ? c->zone : "", c->allow_skip,
                    test_pending_choice_count(g),
                    c->description_en[0] ? c->description_en : c->description);
        if (c->kind == RB_CHOICE_SELECT_CARD) {
            const int zero[1] = { 0 };
            rb_resume_with_choice_indices(&g->state, zero, 1);
        } else {
            rb_resume_with_choice(&g->state, 0);
        }
    }
    return guard;
}

/* ══════════════════════════════════════════════════════════════════════════
 * SECTION 1 -- live start optional discard -> blade; live discard draws extra
 * ════════════════════════════════════════════════════════════════════════ */

static const char *const ROWS_S1[] = {
    "PL!SP-PR-009-PR",
    "PL!SP-PR-011-PR",
};
#define N_ROWS_S1 ((int)(sizeof ROWS_S1 / sizeof ROWS_S1[0]))

#define S1_LIVE   "PL!-sd1-019-SD"   /* a live card: must draw the extra  */
#define S1_MEMBER "PL!-sd1-010-SD"   /* a member: no extra draw          */

/* discard_kind: 0 = live card, 1 = member, 2 = member with a live ALREADY
 * in the waitroom (the dirty-zone control). */
static void case_s1(int row, int discard_kind)
{
    const char *no = ROWS_S1[row];
    test_game_new(&tg);
    int me = mid(&tg, no);
    if (!pin_id(me, no)) return;
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    int filler = mid(&tg, S1_MEMBER);
    if (filler < 0) return;
    fill_decks_append(&tg, filler, 30);
    if (discard_kind == 2) {
        int pre = mid(&tg, S1_LIVE);
        if (pre < 0) return;
        test_add_to_discard(&tg, pre);
    }
    const char *hand_no = (discard_kind == 0) ? S1_LIVE : S1_MEMBER;
    int hand_card = mid(&tg, hand_no);
    if (!pin_id(hand_card, hand_no)) return;
    test_add_to_hand(&tg, hand_card);
    test_recalc(&tg);

    int deck_before = tg.state.p[0].deck.n;
    int hand_before = tg.state.p[0].hand.n;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", no);
    if (!fired) return;
    CHECK(pending(&tg), "%s: the optional discard is offered", no);
    drain_accept(&tg, 16);

    CHECK_EQ(test_get_blade_modifier(&tg, me), 1,
             "%s: one blade once the cost is paid", no);
    CHECK(bag_has(&tg.state.p[0].discard, hand_card),
          "%s: the discarded card reached the waitroom", no);
    int expect_draw = (discard_kind == 0) ? 1 : 0;
    CHECK_EQ(tg.state.p[0].deck.n, deck_before - expect_draw,
             "%s: draw only when the discarded card is a LIVE card%s", no,
             discard_kind == 2 ? " (a live already in the waitroom is not it)" : "");
    CHECK_EQ(tg.state.p[0].hand.n, hand_before - 1 + expect_draw,
             "%s: one left by the cost, one drawn back only for a live", no);
}

static void case_s1_00_live(void)  { case_s1(0, 0); }
static void case_s1_00_mem(void)   { case_s1(0, 1); }
static void case_s1_00_dirty(void) { case_s1(0, 2); }
static void case_s1_01_live(void)  { case_s1(1, 0); }
static void case_s1_01_mem(void)   { case_s1(1, 1); }

/* ══════════════════════════════════════════════════════════════════════════
 * SECTION 2 -- waitroom appearance draws one (turn 1)
 * ════════════════════════════════════════════════════════════════════════ */

#define S2_REVIVED "PL!S-bp2-014-N"   /* abilityless Aqours member, cost 4    */
#define S2_HASU   "PL!HS-PR-038-PR"   /* cost 4 Hasunosora member             */
#define S2_REVIVED_MARI "PL!S-bp6-008-R" /* 起動: self-cost revive from waitroom */
#define S2_BYSTANDER "PL!N-bp1-018-N" /* an uninvolved stage member           */

static void s2_setup(void)
{
    test_game_new(&tg);
    tg.state.p[0].hand.n = 0;
    tg.state.p[0].discard.n = 0;
    tg.state.p[0].deck.n = 0;
    int f = mid(&tg, S1_MEMBER);
    for (int i = 0; i < 40 && f >= 0 && tg.state.p[0].deck.n < RB_MAX_ZONE; i++)
        tg.state.p[0].deck.cards[tg.state.p[0].deck.n++] = f;
    test_give_energy(&tg, 20);
}

/* The 起動 cost 「このメンバーをステージから控え室に置く」 is a self_cost: it must
 * pay the ACTIVATING member, never the first stage slot (cost.c:826
 * execute_move_cards stage arm; Rust move/mod.rs:1021-1042). A second Aqours
 * member sits in the waitroom so the revive prompt has a non-self pick and
 * Mari's departure is observable afterwards. */
static void case_s2_self_cost_identity(void)
{
    s2_setup();
    int bystander = mid(&tg, S2_BYSTANDER);
    int mari = mid(&tg, S2_REVIVED_MARI);
    int other = mid(&tg, S2_REVIVED);
    tg.state.p[0].stage[0] = bystander;
    tg.state.p[0].stage[1] = mari;
    test_add_to_discard(&tg, other);

    CHECK(test_activate_ability(&tg, mari) == 1,
          "%s: the 起動 ability activates", S2_REVIVED_MARI);
    int guard = 0;
    while (pending(&tg) && guard++ < 20) {
        const RbChoice *c = rb_get_pending_choice(&tg.state);
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_CARD &&
            c->zone[0] && !strcmp(c->zone, "discard")) {
            int idx = bag_index_of(&tg.state.p[0].discard, other);
            if (idx < 0) idx = 0;
            rb_resume_with_choice_indices(&tg.state, &idx, 1);
        } else {
            rb_resume_with_choice(&tg.state, 0);
        }
    }
    int bystander_on = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++)
        if (tg.state.p[0].stage[i] == bystander) bystander_on = 1;
    CHECK(bystander_on, "%s: the self-cost left the bystander alone", S2_BYSTANDER);
    CHECK(bag_has(&tg.state.p[0].discard, mari),
          "%s: the activating member paid the self-cost", S2_REVIVED_MARI);
}

/* ══════════════════════════════════════════════════════════════════════════
 * SECTION 3 -- non-hand appearance gains heart06
 * ════════════════════════════════════════════════════════════════════════ */

#define S3_SUBJECT "PL!HS-PR-038-PR"
#define S3_IZUMI   "PL!HS-bp6-016-R"  /* 起動: deploy a cost<=4 Hasunosora member */

#define H06 6

static void case_s3_from_waitroom(void)
{
    test_game_new(&tg);
    tg.state.p[0].hand.n = 0;
    tg.state.p[0].discard.n = 0;
    int f = mid(&tg, S1_MEMBER);
    for (int i = 0; i < 40 && f >= 0 && tg.state.p[0].deck.n < RB_MAX_ZONE; i++)
        tg.state.p[0].deck.cards[tg.state.p[0].deck.n++] = f;
    test_give_energy(&tg, 6);

    int izumi = mid(&tg, S3_IZUMI);
    int subject = mid(&tg, S3_SUBJECT);
    if (!pin_id(subject, S3_SUBJECT)) return;
    tg.state.p[0].stage[0] = izumi;
    test_add_to_discard(&tg, subject);

    CHECK(test_activate_ability(&tg, izumi) == 1,
          "%s: the 起動 ability activates", S3_IZUMI);
    int guard = 0;
    while (pending(&tg) && guard++ < 20) {
        const RbChoice *c = rb_get_pending_choice(&tg.state);
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_CARD) {
            int idx = bag_index_of(&tg.state.p[0].discard, subject);
            if (idx < 0) idx = 0;
            rb_resume_with_choice_indices(&tg.state, &idx, 1);
        } else {
            rb_resume_with_choice(&tg.state, 0);
        }
    }

    int on_stage = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++)
        if (tg.state.p[0].stage[i] == subject) on_stage = 1;
    CHECK(on_stage, "%s: the subject really arrived from the waitroom", S3_SUBJECT);
    CHECK(!bag_has(&tg.state.p[0].discard, subject),
          "%s: the subject left the waitroom", S3_SUBJECT);
    CHECK_EQ(test_get_heart_modifier(&tg, subject, H06), 1,
             "%s: 手札以外から登場したとき heart06", S3_SUBJECT);
}

static void case_s3_from_hand(void)
{
    test_game_new(&tg);
    tg.state.p[0].hand.n = 0;
    int f = mid(&tg, S1_MEMBER);
    for (int i = 0; i < 30 && f >= 0 && tg.state.p[0].deck.n < RB_MAX_ZONE; i++)
        tg.state.p[0].deck.cards[tg.state.p[0].deck.n++] = f;
    test_give_energy(&tg, 10);
    int subject = mid(&tg, S3_SUBJECT);
    if (!pin_id(subject, S3_SUBJECT)) return;
    tg.state.p[0].stage[0] = RB_EMPTY_SLOT;
    tg.state.p[0].stage[1] = RB_EMPTY_SLOT;
    tg.state.p[0].stage[2] = RB_EMPTY_SLOT;
    test_add_to_hand(&tg, subject);

    CHECK(test_play_to_stage(&tg, subject, 0), "%s: played from hand", S3_SUBJECT);
    int guard = 0;
    while (pending(&tg) && guard++ < 20) {
        const RbChoice *c = rb_get_pending_choice(&tg.state);
        if (c && c->kind == RB_CHOICE_SELECT_AUTO_ABILITY)
            rb_resume_with_choice(&tg.state, 0);
        else if (c && c->kind == RB_CHOICE_SELECT_CARD)
            rb_resume_with_choice_indices(&tg.state, NULL, 0);
        else
            rb_resume_with_choice(&tg.state, 0);
    }
    int on_stage = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++)
        if (tg.state.p[0].stage[i] == subject) on_stage = 1;
    CHECK(on_stage, "%s: precondition -- the member is on stage", S3_SUBJECT);
    CHECK_EQ(test_get_heart_modifier(&tg, subject, H06), 0,
             "%s: 手札からの登場 is not 「手札以外」 -- no heart06", S3_SUBJECT);
}

/* ══════════════════════════════════════════════════════════════════════════
 * SECTION 4 -- live start: waitroom <= 9 -> up to 3 LIVES to deck top
 *
 *     {{live_start}}自分の控え室にあるカードが9枚以下の場合、
 *     自分の控え室にあるライブカードを3枚まで選び、
 *     自分のデッキの上に好きな順番で置く。
 *
 * Rust twin: .../jidou/movement/live_start_waitroom_to_deck_top/
 *   live_start_waitroom_nine_or_fewer_lives_to_deck_top_any_order_pl_s_pr_048_pr_test.rs
 * Pins the 9枚以下 gate (10 does not fire), the live-only filter (a member in
 * the same waitroom is not selectable), and the move itself.
 * ════════════════════════════════════════════════════════════════════════ */

static const char *const ROWS_S4[] = {
    "PL!S-PR-048-PR",
    "PL!SP-PR-027-PR",
};
#define N_ROWS_S4 ((int)(sizeof ROWS_S4 / sizeof ROWS_S4[0]))
#define S4_LIVE   "PL!S-bp2-019-L"
#define S4_MEMBER "PL!-sd1-010-SD"

/* scenario: 0 = take all three, 1 = ten cards in the waitroom (gate closed),
 *           2 = take one only. */
static void case_s4(int row, int scenario)
{
    const char *no = ROWS_S4[row];
    test_game_new(&tg);
    int me = mid(&tg, no);
    if (!pin_id(me, no)) return;
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    int filler = mid(&tg, S1_MEMBER);
    if (filler < 0) return;
    fill_decks_append(&tg, filler, 30);

    int lives[3];
    for (int i = 0; i < 3; i++) {
        lives[i] = mid(&tg, S4_LIVE);
        if (lives[i] < 0) return;
        test_add_to_discard(&tg, lives[i]);
    }
    int pads = (scenario == 1) ? 7 : 1;
    for (int i = 0; i < pads; i++) {
        int p = mid(&tg, S4_MEMBER);
        if (p < 0) return;
        test_add_to_discard(&tg, p);
    }
    test_recalc(&tg);
    int deck_before = tg.state.p[0].deck.n;
    int take_n = (scenario == 2) ? 1 : 3;

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", no);
    if (!fired) return;

    if (scenario == 1) {
        CHECK(!pending(&tg),
              "%s: 10 waitroom cards -> the 9枚以下 gate is closed", no);
        CHECK_EQ(tg.state.p[0].deck.n, deck_before,
                 "%s: nothing moved to the deck", no);
        return;
    }

    int saw_select = 0, saw_ct_live = 0, saw_count = -1, took = 0;
    int guard = 0;
    while (pending(&tg) && guard++ < 20) {
        const RbChoice *c = rb_get_pending_choice(&tg.state);
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_CARD &&
            c->zone[0] && !strcmp(c->zone, "discard")) {
            saw_select = 1;
            if (saw_count < 0) {
                saw_count = c->count;
                saw_ct_live = c->card_type[0] && !strcmp(c->card_type, "live_card");
            }
            if (!took) {
                int idx[3] = { 0, 1, 2 };
                rb_resume_with_choice_indices(&tg.state, idx, take_n);
                took = 1;
            } else {
                rb_resume_with_choice_indices(&tg.state, NULL, 0);
            }
        } else if (c->kind == RB_CHOICE_SELECT_CARD) {
            const int zero[1] = { 0 };
            rb_resume_with_choice_indices(&tg.state, zero, 1);
        } else {
            rb_resume_with_choice(&tg.state, 0);
        }
    }
    CHECK(saw_select, "%s: the 9枚以下 select prompt opens", no);
    CHECK(saw_ct_live,
          "%s: the select is filtered to LIVE cards (the member is excluded)", no);
    CHECK_EQ(saw_count, 3, "%s: 3枚まで選び", no);
    CHECK_EQ(tg.state.p[0].deck.n, deck_before + take_n,
             "%s: %d card(s) joined the deck", no, take_n);
    int top_has = 0;
    for (int i = 0; i < take_n && i < tg.state.p[0].deck.n; i++)
        for (int k = 0; k < 3; k++)
            if (tg.state.p[0].deck.cards[i] == lives[k]) top_has++;
    CHECK_EQ(top_has, take_n, "%s: the chosen lives occupy the deck top", no);
    CHECK(!bag_has(&tg.state.p[0].discard, lives[0]) || take_n < 3,
          "%s: a taken live left the waitroom", no);
}

static void case_s4_00_all(void)   { case_s4(0, 0); }
static void case_s4_00_ten(void)   { case_s4(0, 1); }
static void case_s4_01_all(void)   { case_s4(1, 0); }

/* ── registry ──────────────────────────────────────────────────────────── */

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
    printf("==== test_ability_coverage_misc2 ====\n");

    printf("--- SECTION 1: live start optional discard, live draws extra ---\n");
    run("s1_row_00_live",  case_s1_00_live);
    run("s1_row_00_member", case_s1_00_mem);
    run("s1_row_00_dirty", case_s1_00_dirty);
    run("s1_row_01_live",  case_s1_01_live);
    run("s1_row_01_member", case_s1_01_mem);

    printf("--- SECTION 2: waitroom appearance draws one ---\n");
    run("s2_self_cost_identity", case_s2_self_cost_identity);

    printf("--- SECTION 3: non-hand appearance gains heart06 ---\n");
    run("s3_from_waitroom", case_s3_from_waitroom);
    run("s3_from_hand",     case_s3_from_hand);

    printf("--- SECTION 4: live start waitroom <= 9 lives to deck top ---\n");
    run("s4_row_00_all", case_s4_00_all);
    run("s4_row_00_ten", case_s4_00_ten);
    run("s4_row_01_all", case_s4_01_all);

    printf("\n==== misc2: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
