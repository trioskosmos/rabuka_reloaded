/* test_ability_coverage_n_bp8_more.c
 *
 * COVERAGE suite for PL!N-bp8 members and lives that no other C test names.
 * Every case drives the card's own printed ability and asserts an observable
 * outcome; negatives keep the board and break ONE gate, with a positive
 * control on the same fixture.
 *
 * RUST TWINS are cited per section; the fixture idioms come from
 *   engine/tests/test_modules/rules/bp08_sections/maki_test.rs
 *   engine/tests/test_modules/rules/bp08_sections/nijiiro_test.rs
 *   engine/tests/test_modules/effects/energy/under_member/
 *       debut_energy_under_self_and_other_niji_pl_n_bp8_001_p_test.rs
 *   engine/tests/test_modules/effects/choice/per_card/
 *       live_success_choice_niji_topdeck_or_energy_under_pl_n_bp8_027_test.rs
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_n_bp8_more\n"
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

/* ── prompts ───────────────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

static const RbChoice *choice(TestGame *g) { return rb_get_pending_choice(&g->state); }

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

static void drain_auto(TestGame *g)
{
    int guard = 0;
    while (pending(g) && guard++ < 64) {
        const char *t = test_pending_choice_type(g);
        if (t && !strcmp(t, "SelectAutoAbility")) pick(g, 0);
        else skip(g);
    }
}

static void tas(TestGame *g, int pl)
{
    rb_queue_trigger_abilities(&g->state, pl, RB_TSTR_AUTO);
    rb_process_pending_auto_abilities(&g->state);
    rb_drain_ability_queue(&g->state);
}

/* Answer every prompt: SelectCard takes its first `count` entries (or is
 * declined when card_pick < 0), SelectTarget/SelectHeartColor take option 1
 * (the Rust select_option(1) idiom for an optional cost), everything else
 * takes option 0. */
static void drain(TestGame *g, int card_pick)
{
    int guard = 0;
    while (pending(g) && guard++ < 48) {
        const RbChoice *c = choice(g);
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_CARD) {
            if (card_pick < 0) { test_select_indices(g, NULL, 0); continue; }
            int n = test_pending_choice_count(g);
            int idx[8];
            if (n < 1) n = 1;
            if (n > 8) n = 8;
            for (int i = 0; i < n; i++) idx[i] = i;
            test_select_indices(g, idx, n);
        } else if (c->kind == RB_CHOICE_SELECT_TARGET) {
            test_resume_choice(g, 1);
        } else {
            test_resume_choice(g, 0);
        }
    }
}

static int heart_option(TestGame *g, const char *color)
{
    const RbChoice *c = choice(g);
    if (!c || c->kind != RB_CHOICE_SELECT_HEART_COLOR) return -1;
    for (int i = 0; i < c->n_heart_options; i++)
        if (!strcmp(c->heart_options[i], color)) return i;
    return -1;
}

/* ── fixtures ─────────────────────────────────────────────────────────── */

#define FILLER   "PL!-sd1-010-SD"   /* μ's member, abilityless setup card */
#define FODDER   "PL!-sd1-012-SD"   /* μ's member, discarded for costs   */
#define ENERGY   "LL-E-001-SD"
#define NIJI_A   "PL!N-sd1-021-PR"  /* 虹ヶ咲, heart06 x2, no blade heart */
#define NIJI_B   "PL!N-sd1-022-PR"  /* 虹ヶ咲, heart04 x2, no blade heart */
#define NIJI_BL  "PL!N-sd1-020-SD"  /* 虹ヶ咲, heart04+06, b_heart04    */

/* ── trigger names (UTF-8) ─────────────────────────────────────────────── */

#define TRIG_DEBUT        "\xE7\x99\xBB\xE5\xA0\xB4"                              /* 登場 */
#define TRIG_LIVE_START   "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE9\x96\x8B\xE5\xA7\x8B\xE6\x99\x82" /* ライブ開始時 */
#define TRIG_LIVE_SUCCESS "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE6\x88\x90\xE5\x8A\x9F\xE6\x99\x82" /* ライブ成功時 */
#define TRIG_AUTO         "\xE8\x87\xAA\xE5\x8B\x95"                              /* 自動 */

static int under_n(int area) { return tg.state.p[0].under_cards[area].n; }

/* ── C1. PL!N-bp8-001-P ab#0 登場: 1 energy under self + 1 under another ── */

#define C1_CARD "PL!N-bp8-001-P"

static void c1_debut(int partner)
{
    test_game_new(&tg);
    int me = mid(&tg, C1_CARD);
    int host = mid(&tg, NIJI_A);
    if (!pin_id(me, C1_CARD) || !pin_id(host, NIJI_A)) return;

    if (partner) {
        tg.state.p[0].stage[2] = host;
        tg.state.p[0].stage_wait[2] = 0;
    }
    test_give_energy_distinct(&tg, 0, 6);
    test_add_to_hand(&tg, me);
    int ez0 = tg.state.p[0].energy.n;
    int ed0 = tg.state.p[0].energy_deck.n;

    int r = test_play_to_stage(&tg, me, 1);
    CHECK_EQ(r, 1, "%s: the debut play succeeds", C1_CARD);

    int guard = 0;
    while (pending(&tg) && guard++ < 8) {
        const RbChoice *c = choice(&tg);
        if (c && c->kind == RB_CHOICE_SELECT_CARD) {
            const int two[2] = { 0, 1 };
            test_select_indices(&tg, two, 2);
        } else {
            test_resume_choice(&tg, 0);
        }
    }

    if (partner) {
        CHECK_EQ(under_n(1), 1, "%s: one energy under the debut member", C1_CARD);
        CHECK_EQ(under_n(2), 1, "%s: one energy under the other 虹ヶ咲 member", C1_CARD);
        CHECK_EQ(tg.state.p[0].energy.n, ez0 - 2,
                 "%s: both placed energy left the energy zone", C1_CARD);
        CHECK(tg.state.p[0].under_cards[1].cards[0] !=
              tg.state.p[0].under_cards[2].cards[0],
              "%s: the two hosts received DISTINCT energy cards", C1_CARD);
        CHECK_EQ(tg.state.p[0].energy_deck.n, ed0,
                 "%s: with two hosts nothing returns to the energy deck", C1_CARD);
    } else {
        /* 「それぞれ1枚まで」: no second host -> the surplus returns to the
         * energy deck instead of stacking under one member. */
        CHECK_EQ(under_n(1), 1, "%s: at most one energy under one host", C1_CARD);
        CHECK_EQ(tg.state.p[0].energy_deck.n, ed0 + 1,
                 "%s: the surplus energy returns to the energy deck", C1_CARD);
    }
}

/* ── C3. PL!N-bp8-002-P 起動: E + self discard -> deck bottom, heart03 ──── */

#define C3_CARD "PL!N-bp8-002-P"

static void c3_kidou(void)
{
    test_game_new(&tg);
    int fill = mid(&tg, FILLER);
    if (!pin_id(fill, FILLER)) return;
    test_fill_decks(&tg, fill);
    int me = mid(&tg, C3_CARD);
    int niji = mid(&tg, NIJI_A);
    int outsider = mid(&tg, FILLER);
    if (!pin_id(me, C3_CARD) || !pin_id(niji, NIJI_A) ||
        !pin_id(outsider, FILLER)) return;

    test_add_to_discard(&tg, me);
    test_give_energy(&tg, 1);
    tg.state.p[0].stage[0] = niji;
    tg.state.p[0].stage[1] = outsider;
    test_recalc(&tg);
    int deck0 = tg.state.p[0].deck.n;

    int rc = test_activate_ability(&tg, me);
    CHECK_EQ(rc, 1, "%s: the 起動 is accepted from the waitroom", C3_CARD);
    if (!rc) return;
    drain(&tg, 0);

    CHECK_EQ(tg.state.p[0].deck.cards[deck0], me,
             "%s: the self cost lands on the deck BOTTOM", C3_CARD);
    CHECK(!bag_has(&tg.state.p[0].discard, me), "%s: it left the waitroom", C3_CARD);
    CHECK_EQ(tg.state.p[0].energy_active, 0, "%s: the single E was paid", C3_CARD);
    CHECK_EQ(test_get_heart_modifier(&tg, niji, 3), 1,
             "%s: the 虹ヶ咲 member gains heart03", C3_CARD);
    CHECK_EQ(test_get_heart_modifier(&tg, outsider, 3), 0,
             "%s: a non-虹ヶ咲 member gains nothing", C3_CARD);
}

/* ── C4. PL!N-bp8-004-P 起動: EE + self hand->discard, recover blade member ── */

#define C4_CARD "PL!N-bp8-004-P"

static void c4_kidou(void)
{
    test_game_new(&tg);
    int me = mid(&tg, C4_CARD);
    int blade = mid(&tg, NIJI_BL);
    int plain = mid(&tg, NIJI_A);
    if (!pin_id(me, C4_CARD) || !pin_id(blade, NIJI_BL) ||
        !pin_id(plain, NIJI_A)) return;

    test_add_to_hand(&tg, me);
    test_give_energy(&tg, 3);
    test_add_to_discard(&tg, plain);   /* decoy FIRST */
    test_add_to_discard(&tg, blade);

    int rc = test_activate_ability(&tg, me);
    CHECK_EQ(rc, 1, "%s: the 起動 is accepted from the hand", C4_CARD);
    if (!rc) return;
    drain(&tg, 0);

    CHECK(bag_has(&tg.state.p[0].hand, blade),
          "%s: the blade-heart member is recovered", C4_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, plain),
          "%s: the plain member decoy stays in the waitroom", C4_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, me),
          "%s: the self cost put the activating card in the waitroom", C4_CARD);
    CHECK_EQ(tg.state.p[0].energy_active, 1, "%s: exactly two E were paid", C4_CARD);
}

/* ── C6. PL!N-bp8-007-P ライブ開始時: per member with energy under ──────── */

#define C6_CARD "PL!N-bp8-007-P"

static void c6_live_start(int both)
{
    test_game_new(&tg);
    int me = mid(&tg, C6_CARD);
    int a = mid(&tg, NIJI_A);
    int b = mid(&tg, NIJI_B);
    int en = mid(&tg, ENERGY);
    if (!pin_id(me, C6_CARD) || !pin_id(a, NIJI_A) ||
        !pin_id(b, NIJI_B) || !pin_id(en, ENERGY)) return;

    tg.state.p[0].stage[0] = a;
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage[2] = b;
    tg.state.p[0].stage_wait[1] = 0;
    int en2 = mid(&tg, ENERGY);
    if (!pin_id(en2, ENERGY)) return;
    test_place_under(&tg, 0, 0, en);
    if (both) test_place_under(&tg, 0, 2, en2);
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START),
          "%s: the ライブ開始時 ability is queued", C6_CARD);
    rb_process_pending_auto_abilities(&tg.state);

    int opt = -1;
    int guard = 0;
    while (pending(&tg) && guard++ < 12) {
        const RbChoice *c = choice(&tg);
        if (c && c->kind == RB_CHOICE_SELECT_HEART_COLOR) {
            opt = 0;                       /* first offered colour */
            test_resume_choice(&tg, 0);
        } else if (c && c->kind == RB_CHOICE_SELECT_CARD) {
            const int one[1] = { 0 };
            test_select_indices(&tg, one, 1);
        } else {
            test_resume_choice(&tg, 0);
        }
    }
    CHECK(opt >= 0, "%s: a heart colour is chosen", C6_CARD);
    /* ver109_bp08_wave11_test.rs:196-209 -- the unit is a member WITH an
       energy card under it; the heart lands on that member, not on the
       activating card. */
    CHECK_EQ(test_get_heart_modifier(&tg, a, 1), 1,
             "%s: the energy-holding member gains the chosen heart", C6_CARD);
    CHECK_EQ(test_get_heart_modifier(&tg, b, 1), both ? 1 : 0,
             "%s: the second host %s", C6_CARD, both ? "gains one too" : "has no stack and gains nothing");
    CHECK_EQ(test_get_heart_modifier(&tg, me, 1), 0,
             "%s: the activating card itself gains nothing", C6_CARD);
}

/* ── C7. PL!N-bp8-008-P 起動: reveal self, deck bottom, wait opp cost<=2 ── */

#define C7_CARD "PL!N-bp8-008-P"
#define C7_OPP  "PL!N-bp8-001-P"   /* cost 2 */

static void c7_kidou(int with_niji)
{
    test_game_new(&tg);
    int fill = mid(&tg, FILLER);
    if (!pin_id(fill, FILLER)) return;
    test_fill_decks(&tg, fill);
    int me = mid(&tg, C7_CARD);
    int niji = mid(&tg, NIJI_A);
    int opp = mid(&tg, C7_OPP);
    if (!pin_id(me, C7_CARD) || !pin_id(niji, NIJI_A) || !pin_id(opp, C7_OPP)) return;

    test_add_to_hand(&tg, me);
    if (with_niji) { tg.state.p[0].stage[0] = niji; tg.state.p[0].stage_wait[0] = 0; }
    test_set_opp_stage(&tg, 0, opp);
    int deck0 = tg.state.p[0].deck.n;

    int rc = test_activate_ability(&tg, me);
    CHECK_EQ(rc, 1, "%s: the 起動 is accepted from the hand", C7_CARD);
    if (!rc) return;
    drain(&tg, 0);

    CHECK_EQ(tg.state.p[0].deck.cards[deck0], me,
             "%s: the card itself goes to the deck bottom", C7_CARD);
    const char *o = rb_mods_get_orientation(&tg.state.mods, opp);
    if (with_niji)
        CHECK(o && !strcmp(o, "wait"),
              "%s: a cost-2 opponent member is waited", C7_CARD);
    else
        CHECK(!(o && !strcmp(o, "wait")),
              "%s: without a 虹ヶ咲 member the opponent stays active", C7_CARD);
}

/* ── C8. PL!N-bp8-010-P ライブ成功時: 3+ revealed niji members no blade ── */

#define C8_CARD "PL!N-bp8-010-P"

static void c8_live_success(int n)
{
    test_game_new(&tg);
    int me = mid(&tg, C8_CARD);
    int a = mid(&tg, NIJI_A);
    int b = mid(&tg, NIJI_B);
    int c = mid(&tg, NIJI_A);
    if (!pin_id(me, C8_CARD) || !pin_id(a, NIJI_A) ||
        !pin_id(b, NIJI_B) || !pin_id(c, NIJI_A)) return;

    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    for (int i = 0; i < n; i++)
        rb_gsc_push_revealed_card(&tg.state, i == 1 ? b : (i == 0 ? a : c));
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS),
          "%s: the ライブ成功時 ability is queued", C8_CARD);
    rb_process_pending_auto_abilities(&tg.state);
    drain_auto(&tg);

    CHECK_EQ(tg.state.mods.p1_constant_total_score_bonus, n >= 3 ? 1 : 0,
             "%s: %d revealed 虹ヶ咲 members without a blade heart", C8_CARD, n);
}

/* ── C10. PL!N-bp8-019-N ライブ開始時: 3+ niji, chosen colour absent ───── */

#define C10_CARD "PL!N-bp8-019-N"

static void c10_live_start(const char *color)
{
    test_game_new(&tg);
    int me = mid(&tg, C10_CARD);
    int a = mid(&tg, NIJI_A);   /* heart06 */
    int b = mid(&tg, NIJI_B);   /* heart04 */
    int c = mid(&tg, NIJI_BL);  /* heart04 + heart06 */
    if (!pin_id(me, C10_CARD) || !pin_id(a, NIJI_A) ||
        !pin_id(b, NIJI_B) || !pin_id(c, NIJI_BL)) return;

    tg.state.p[0].stage[0] = a;
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage[2] = c;
    tg.state.p[0].stage_wait[1] = 0;
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START),
          "%s: the ライブ開始時 ability is queued", C10_CARD);
    rb_process_pending_auto_abilities(&tg.state);

    int opt = heart_option(&tg, color);
    CHECK(opt >= 0, "%s: %s is an offered colour", C10_CARD, color);
    if (opt >= 0) test_resume_choice(&tg, opt);
    drain_auto(&tg);

    int col = rb_parse_heart_color(color);
    int expect = strcmp(color, "heart06") == 0 || strcmp(color, "heart04") == 0 ? 0 : 1;
    CHECK_EQ(test_get_heart_modifier(&tg, me, col), expect,
             "%s: choosing %s -> %d heart", C10_CARD, color, expect);
}

/* ── C11. PL!N-bp8-021-N 起動: discard 2, live from waitroom to live zone ── */

#define C11_CARD "PL!N-bp8-021-N"
#define C11_LIVE "PL!N-bp8-025-L"

static void c11_kidou(void)
{
    test_game_new(&tg);
    int me = mid(&tg, C11_CARD);
    int live = mid(&tg, C11_LIVE);
    int f1 = mid(&tg, FODDER);
    int f2 = mid(&tg, FODDER);
    if (!pin_id(me, C11_CARD) || !pin_id(live, C11_LIVE) ||
        !pin_id(f1, FODDER) || !pin_id(f2, FODDER)) return;

    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    test_add_to_hand(&tg, f1);
    test_add_to_hand(&tg, f2);
    test_add_to_discard(&tg, live);
    test_recalc(&tg);

    int rc = test_activate_ability(&tg, me);
    CHECK_EQ(rc, 1, "%s: the 起動 is accepted", C11_CARD);
    if (!rc) return;

    int guard = 0;
    while (pending(&tg) && guard++ < 12) {
        const RbChoice *c = choice(&tg);
        if (c && c->kind == RB_CHOICE_SELECT_CARD) {
            int n = test_pending_choice_count(&tg);
            int idx[8];
            if (n < 1) n = 1;
            if (n > 8) n = 8;
            for (int i = 0; i < n; i++) idx[i] = i;
            test_select_indices(&tg, idx, n);
        } else {
            test_resume_choice(&tg, 0);
        }
    }

    CHECK(test_zone_has_id(&tg, 0, "live", live),
          "%s: the 虹ヶ咲 live is placed face-up in the live zone", C11_CARD);
    CHECK(!bag_has(&tg.state.p[0].discard, live),
          "%s: it left the waitroom", C11_CARD);
    CHECK_EQ(tg.state.live_set_limit_reduction[0], 1,
             "%s: the next set-phase limit is reduced by one", C11_CARD);
    CHECK_EQ(tg.state.p[0].hand.n, 0, "%s: the two-card hand cost was paid", C11_CARD);
}

/* ── C12. PL!N-bp8-024-N 自動: baton touch energy from the energy deck ──── */

#define C12_CARD "PL!N-bp8-024-N"

static void c12_baton(int niji)
{
    test_game_new(&tg);
    int me = mid(&tg, C12_CARD);
    int partner = mid(&tg, niji ? NIJI_A : FILLER);
    int en = mid(&tg, ENERGY);
    if (!pin_id(me, C12_CARD) || !pin_id(partner, niji ? NIJI_A : FILLER) ||
        !pin_id(en, ENERGY)) return;

    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    test_add_to_hand(&tg, partner);
    test_give_energy(&tg, 20);
    test_add_to_energy_deck(&tg, 0, en);
    test_recalc(&tg);

    int r = test_play_to_stage_baton(&tg, partner, 1);
    CHECK_EQ(r, 1, "%s: the baton play succeeds", C12_CARD);
    tas(&tg, 0);
    drain_auto(&tg);

    if (niji) {
        CHECK_EQ(tg.state.p[0].under_cards[1].n, 1,
                 "%s: one energy from the energy deck goes under the arriver", C12_CARD);
        CHECK_EQ(tg.state.p[0].energy_deck.n, 0,
                 "%s: the energy deck is drained by that one", C12_CARD);
    } else {
        CHECK_EQ(tg.state.p[0].under_cards[1].n, 0,
                 "%s: a non-虹ヶ咲 baton places nothing", C12_CARD);
        CHECK_EQ(tg.state.p[0].energy_deck.n, 1,
                 "%s: the energy deck is untouched", C12_CARD);
    }
}

/* ── C13. PL!N-bp8-025-L ライブ成功時: draw per member holding energy ──── */
/* Ported from rules/bp08_sections/nijiiro_test.rs:28-108. */
#define C13_LIVE "PL!N-bp8-025-L"

static void c13_live_success(int with_energy)
{
    test_game_new(&tg);
    int live = mid(&tg, C13_LIVE);
    int a = mid(&tg, NIJI_A);
    int en = mid(&tg, ENERGY);
    int fill = mid(&tg, FILLER);
    if (!pin_id(live, C13_LIVE) || !pin_id(a, NIJI_A) ||
        !pin_id(en, ENERGY) || !pin_id(fill, FILLER)) return;

    test_fill_decks(&tg, fill);
    test_add_to_live(&tg, live);
    tg.state.p[0].stage[0] = a;
    if (with_energy) test_place_under(&tg, 0, 0, en);
    test_recalc(&tg);

    int hand0 = tg.state.p[0].hand.n;
    CHECK(test_fire_trigger_on_card(&tg, live, TRIG_LIVE_SUCCESS),
          "%s: the ライブ成功時 ability is queued", C13_LIVE);
    rb_process_pending_auto_abilities(&tg.state);
    drain_auto(&tg);

    CHECK_EQ(tg.state.p[0].hand.n, hand0 + (with_energy ? 1 : 0),
             "%s: one draw per member with an energy card under it", C13_LIVE);
}

/* ── C14. PL!N-bp8-026-L ライブ開始時: recolour heart02/05 -> heart06 ───── */

#define C14_LIVE "PL!N-bp8-026-L"
#define C14_SHIZUKU "PL!N-PR-005-PR"   /* heart02 x2 + heart05 x2 */
#define C14_SETSUNA "PL!N-bp7-007-R\xEF\xBC\x8B" /* heart02+03+05, constant heart02 per energy under */

static void c14_live_start(int setsuna)
{
    test_game_new(&tg);
    int live = mid(&tg, C14_LIVE);
    int member = mid(&tg, setsuna ? C14_SETSUNA : C14_SHIZUKU);
    int en = mid(&tg, ENERGY);
    if (!pin_id(live, C14_LIVE) ||
        !pin_id(member, setsuna ? C14_SETSUNA : C14_SHIZUKU) ||
        !pin_id(en, ENERGY)) return;

    test_add_to_live(&tg, live);
    tg.state.p[0].stage[1] = member;
    tg.state.p[0].stage_wait[1] = 0;
    if (setsuna) {
        for (int i = 0; i < 4; i++) {
            int e = mid(&tg, ENERGY);
            if (e >= 0) test_place_under(&tg, 0, 1, e);
        }
        test_recalc(&tg);
        CHECK_EQ(test_get_heart_modifier(&tg, member, 2), 4,
                 "premise: 4 energy under Setsuna give constant heart02 x4");
    }

    CHECK(test_fire_trigger_on_card(&tg, live, TRIG_LIVE_START),
          "%s: the ライブ開始時 ability is queued", C14_LIVE);
    rb_process_pending_auto_abilities(&tg.state);

    int guard = 0;
    while (pending(&tg) && guard++ < 12) {
        const RbChoice *c = choice(&tg);
        if (c && c->kind == RB_CHOICE_SELECT_CARD) {
            const int one[1] = { 0 };
            test_select_indices(&tg, one, 1);
        } else {
            skip(&tg);   /* SelectAutoAbility */
        }
    }

    if (setsuna) {
        CHECK_EQ(test_get_heart_modifier(&tg, member, 6), 6,
                 "%s: 5 heart02 (1 base + 4 constant) + 1 heart05 -> heart06 x6", C14_LIVE);
        CHECK_EQ(test_get_score_modifier(&tg, live), 1,
                 "%s: 5+ recoloured hearts open the printed score gate", C14_LIVE);
    } else {
        CHECK_EQ(test_get_heart_modifier(&tg, member, 6), 4,
                 "%s: heart02 x2 + heart05 x2 all become heart06", C14_LIVE);
        CHECK_EQ(test_get_heart_modifier(&tg, member, 2), -2,
                 "%s: the heart02 bucket is emptied", C14_LIVE);
        CHECK_EQ(test_get_heart_modifier(&tg, member, 5), -2,
                 "%s: the heart05 bucket is emptied", C14_LIVE);
        CHECK_EQ(test_get_score_modifier(&tg, live), 0,
                 "%s: four changed hearts do not open the score gate", C14_LIVE);
    }
}

/* ── C15. PL!N-bp8-027-L ライブ成功時 choice ────────────────────────────── */

#define C15_LIVE "PL!N-bp8-027-L"

static void c15_choice(int option)
{
    test_game_new(&tg);
    int live = mid(&tg, C15_LIVE);
    int niji = mid(&tg, NIJI_A);
    int non  = mid(&tg, FILLER);
    int host = mid(&tg, NIJI_B);
    int en   = mid(&tg, ENERGY);
    if (!pin_id(live, C15_LIVE) || !pin_id(niji, NIJI_A) ||
        !pin_id(non, FILLER) || !pin_id(host, NIJI_B) ||
        !pin_id(en, ENERGY)) return;

    test_add_to_live(&tg, live);
    tg.state.p[0].stage[0] = host;
    test_add_to_discard(&tg, non);    /* decoy FIRST */
    test_add_to_discard(&tg, niji);
    test_add_to_energy_deck(&tg, 0, en);
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, live, TRIG_LIVE_SUCCESS),
          "%s: the ライブ成功時 ability is queued", C15_LIVE);
    rb_process_pending_auto_abilities(&tg.state);

    /* The choice itself. */
    CHECK(pending(&tg), "%s: the choice is offered", C15_LIVE);
    test_resume_choice(&tg, option);

    int guard = 0;
    while (pending(&tg) && guard++ < 12) {
        const RbChoice *c = choice(&tg);
        if (c && c->kind == RB_CHOICE_SELECT_CARD) {
            const int one[1] = { 0 };
            test_select_indices(&tg, one, 1);
        } else {
            test_resume_choice(&tg, 0);
        }
    }

    if (option == 0) {
        CHECK(tg.state.p[0].deck.n > 0 && tg.state.p[0].deck.cards[0] == niji,
              "%s: the 虹ヶ咲 waitroom card is on top of the deck", C15_LIVE);
        CHECK(bag_has(&tg.state.p[0].discard, non),
              "%s: the non-虹ヶ咲 decoy stays in the waitroom", C15_LIVE);
    } else {
        CHECK_EQ(tg.state.p[0].under_cards[0].n, 1,
                 "%s: one energy from the energy deck goes under the member", C15_LIVE);
        CHECK_EQ(tg.state.p[0].energy_deck.n, 0,
                 "%s: the energy deck is drained by that one", C15_LIVE);
    }
}

/* ── C16. PL!N-bp8-028-L ライブ開始時: mill, matching colours reduce need ─ */

#define C16_LIVE "PL!N-bp8-028-L"

static void c16_live_start(int match)
{
    test_game_new(&tg);
    int live = mid(&tg, C16_LIVE);
    int host = mid(&tg, NIJI_B);                       /* heart04 x2 */
    int top  = mid(&tg, match ? NIJI_B : NIJI_A);      /* heart04 vs heart06 */
    if (!pin_id(live, C16_LIVE) || !pin_id(host, NIJI_B) ||
        !pin_id(top, match ? NIJI_B : NIJI_A)) return;

    test_add_to_live(&tg, live);
    tg.state.p[0].stage[0] = host;
    test_insert_deck_top(&tg, 0, top);
    test_recalc(&tg);
    int deck0 = tg.state.p[0].deck.n;

    CHECK(test_fire_trigger_on_card(&tg, live, TRIG_LIVE_START),
          "%s: the ライブ開始時 ability is queued", C16_LIVE);
    rb_process_pending_auto_abilities(&tg.state);
    drain_auto(&tg);

    CHECK_EQ(tg.state.p[0].deck.n, deck0 - 1,
             "%s: the top card was milled", C16_LIVE);
    CHECK_EQ(rb_mods_get_need_heart(&tg.state.mods, live, 0),
             match ? -1 : 0,
             "%s: %s", C16_LIVE,
             match ? "an included heart colour reduces the required hearts"
                   : "a colour the stage does not hold reduces nothing");
}

/* ── case table ───────────────────────────────────────────────────────── */

static void case_c1_pair(void)          { c1_debut(1); }
static void case_c1_alone(void)         { c1_debut(0); }
static void case_c3(void)               { c3_kidou(); }
static void case_c4(void)               { c4_kidou(); }
static void case_c6_one(void)           { c6_live_start(0); }
static void case_c7_with(void)          { c7_kidou(1); }
static void case_c7_without(void)       { c7_kidou(0); }
static void case_c8_three(void)         { c8_live_success(3); }
static void case_c8_two(void)           { c8_live_success(2); }
static void case_c10_absent(void)       { c10_live_start("heart01"); }
static void case_c11(void)              { c11_kidou(); }
static void case_c12_niji(void)         { c12_baton(1); }
static void case_c12_other(void)        { c12_baton(0); }
static void case_c13_with(void)         { c13_live_success(1); }
static void case_c14_shizuku(void)      { c14_live_start(0); }
static void case_c15_opt0(void)         { c15_choice(0); }
static void case_c15_opt1(void)         { c15_choice(1); }
static void case_c16_match(void)        { c16_live_start(1); }

struct Case { const char *name; void (*fn)(void); };
static const struct Case CASES[] = {
    { "c1_001_debut_pair",      case_c1_pair },
    { "c1_001_debut_alone",     case_c1_alone },
    { "c3_002_kidou",           case_c3 },
    { "c4_004_kidou",           case_c4 },
    { "c6_007_one_host",        case_c6_one },
    { "c7_008_with_niji",       case_c7_with },
    { "c7_008_without_niji",    case_c7_without },
    { "c8_010_three",           case_c8_three },
    { "c8_010_two",             case_c8_two },
    { "c10_019_absent_color",   case_c10_absent },
    { "c11_021_kidou",          case_c11 },
    { "c12_024_baton_niji",     case_c12_niji },
    { "c12_024_baton_other",    case_c12_other },
    { "c13_025_with_energy",    case_c13_with },
    { "c14_026_shizuku",        case_c14_shizuku },
    { "c15_027_option0",        case_c15_opt0 },
    { "c15_027_option1",        case_c15_opt1 },
    { "c16_028_match",          case_c16_match },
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
    printf("==== test_ability_coverage_n_bp8_more (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) run(CASES[i].name, CASES[i].fn);

    printf("\n==== n_bp8_more: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
