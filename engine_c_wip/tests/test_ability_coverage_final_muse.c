/* test_ability_coverage_final_muse.c
 *
 * LAST-WAVE COVERAGE suite for PL!- (μ's) cards no other C test names:
 *
 *   M1. PL!-bp8-013-N 園田海未 常時:
 *       自分のカードの効果によって成功ライブカード置き場にあるライブカードの
 *       スコアの合計を参照するとき、自分の成功ライブカード置き場にカードが
 *       あるかぎり、その合計の値を＋２する。
 *       twin: engine/tests/test_modules/rules/ver109_bp08_sections2_4_test.rs
 *             §4 (success_zone_reference_bonus_*)
 *
 *   M2. PL!-pb2-010-P＋ 高坂穂乃果 ライブ開始時:
 *       ライブ終了時まで、自分のステージにいる、このターン中に自分の
 *       『Printemps』のカードの効果によってウェイト状態からアクティブに
 *       していたメンバー1人につき、ブレードを得る。
 *       twin: engine/tests/test_modules/effects/gain/blades/live_start/
 *             pb2_blade_per_member_activated_from_wait_this_turn_pl_pb2_010_p_plus_test.rs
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_final_muse\n"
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

/* SelectCard takes its first `count` entries, SelectTarget option `opt`,
 * everything else option 0. */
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

/* ── trigger names (UTF-8) ─────────────────────────────────────────────── */

#define TRIG_LIVE_START \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE9\x96\x8B\xE5\xA7\x8B\xE6\x99\x82"
#define TRIG_AUTO "\xE8\x87\xAA\xE5\x8B\x95"

/* ══════════════════════════════════════════════════════════════════════════
 * M1. PL!-bp8-013-N -- 常時 success-zone score REFERENCE bonus
 * ════════════════════════════════════════════════════════════════════════ */
#define M1_CARD   "PL!-bp8-013-N"   /* 園田海未 */
#define M1_HANAYO "PL!-bp4-008-R"   /* cost +3 while success-zone score >= 6 */
#define M1_SCORE3 "PL!-sd1-021-SD"  /* a 3-score live */
#define M1_SCORE1 "PL!-bp8-019-L"   /* a 1-score live */

static void m1_ref_bonus(int with_umihare, int with_lives)
{
    test_game_new(&tg);
    int uma  = mid(&tg, M1_CARD);
    int hana = mid(&tg, M1_HANAYO);
    int l3   = mid(&tg, M1_SCORE3);
    int l1   = mid(&tg, M1_SCORE1);
    if (!pin_id(uma, M1_CARD) || !pin_id(hana, M1_HANAYO) ||
        !pin_id(l3, M1_SCORE3) || !pin_id(l1, M1_SCORE1)) return;

    tg.state.p[0].stage[1] = hana;
    tg.state.p[0].stage_wait[1] = 0;
    if (with_umihare) {
        tg.state.p[0].stage[0] = uma;
        tg.state.p[0].stage_wait[0] = 0;
    }
    if (with_lives) {
        test_add_to_success(&tg, l3);
        test_add_to_success(&tg, l1);
    }
    test_recalc(&tg);

    CHECK_EQ(tg.state.mods.p1_success_zone_score_ref_bonus, with_umihare ? 2 : 0,
             "%s: %s (modifiers.rs:1304-1316)",
             M1_CARD, with_umihare ? "the staged 常時 stages a +2 reference bonus"
                                  : "no reference bonus without the member");
    CHECK_EQ(tg.state.mods.p2_success_zone_score_ref_bonus, 0,
             "%s: the opponent receives no reference bonus", M1_CARD);

    /* PL!-bp4-008-R (小泉花陽) prints 「成功ライブカード置き場にあるカードの
     * スコアの合計が６以上であるかぎり、このメンバーのコストを＋３する」.
     * score 3 + 1 = 4, so ONLY the +2 reference moves it across 6. */
    int expect = (with_umihare && with_lives) ? 3 : 0;
    CHECK_EQ(test_get_cost_modifier(&tg, hana), expect,
             "%s: success-zone total %d -> 花陽 cost %+d",
             M1_CARD, with_lives ? (with_umihare ? 6 : 4) : 0, expect);
}

/* ══════════════════════════════════════════════════════════════════════════
 * M2. PL!-pb2-010-P＋ -- ライブ開始時 blade per member activated this turn
 *     by a Printemps card's effect.
 * ════════════════════════════════════════════════════════════════════════ */
#define M2_CARD    "PL!-pb2-010-P\xEF\xBC\x8B"  /* 高坂穂乃果, Printemps */
#define M2_VICTIM  "PL!-bp6-017-N"              /* 小泉花陽, Printemps */
#define M2_NONP    "PL!S-bp5-012-N"             /* 松浦果南, AZALEA */

/* Seed the per-turn activation history the way Rust's fixture does
 * (pb2_blade..._test.rs:56-60 / :98-99) and return the blade DELTA across the
 * trigger in the SAME game. */
static int m2_blade_with_history(int seed_victim, int seed_non_p)
{
    test_game_new(&tg);
    int honoka = mid(&tg, M2_CARD);
    int victim = mid(&tg, M2_VICTIM);
    int nonp   = mid(&tg, M2_NONP);
    int filler = mid(&tg, FILLER);
    if (!pin_id(honoka, M2_CARD) || !pin_id(victim, M2_VICTIM) ||
        !pin_id(nonp, M2_NONP)) return -999;

    CHECK(strcmp(rb_card_unit_name(victim), "Printemps") == 0,
          "fixture: %s is a Printemps member (unit '%s')",
          M2_VICTIM, rb_card_unit_name(victim));
    CHECK(strcmp(rb_card_unit_name(nonp), "Printemps") != 0,
          "fixture: %s is NOT a Printemps member (unit '%s')",
          M2_NONP, rb_card_unit_name(nonp));

    test_fill_decks(&tg, filler);
    tg.state.n_cards_activated_this_turn = 0;
    if (seed_victim)
        tg.state.cards_activated_this_turn[tg.state.n_cards_activated_this_turn++] = victim;
    if (seed_non_p)
        tg.state.cards_activated_this_turn[tg.state.n_cards_activated_this_turn++] = nonp;

    int base = test_get_blade_modifier(&tg, honoka);
    CHECK(test_fire_trigger_on_card(&tg, honoka, TRIG_LIVE_START),
          "%s: the ライブ開始時 ability is queued", M2_CARD);
    drain(&tg, 0);
    return test_get_blade_modifier(&tg, honoka) - base;
}

/* ══════════════════════════════════════════════════════════════════════════
 * M3. PL!-pb2-015-P＋ -- 自動/ターン1回: when a BiBi card's effect waits an
 *     opponent member, choose: activate a BiBi member OR activate 2 energy.
 * ════════════════════════════════════════════════════════════════════════ */
#define M3_CARD "PL!-pb2-015-P\xEF\xBC\x8B"
#define M3_BIBI "PL!-pb2-002-PP"   /* 絢瀬絵里, BiBi */
#define M3_OPP  "PL!S-bp5-012-N"

static void m3_bibi_wait(int bibi_cause, int option)
{
    test_game_new(&tg);
    int eri  = mid(&tg, M3_CARD);
    int bibi = mid(&tg, M3_BIBI);
    int opp  = mid(&tg, M3_OPP);
    int fill = mid(&tg, FILLER);
    int energy = mid(&tg, "LL-E-001-SD");
    if (!pin_id(eri, M3_CARD) || !pin_id(bibi, M3_BIBI) || !pin_id(opp, M3_OPP)) return;

    test_fill_decks(&tg, fill);
    tg.state.p[0].stage[0] = eri;
    tg.state.p[0].stage[1] = bibi;
    tg.state.p[0].stage[2] = fill;   /* a real own non-BiBi card, for the negative */
    tg.state.p[1].stage[0] = opp;
    for (int s = 0; s < RB_STAGE_SIZE; s++) {
        tg.state.p[0].stage_wait[s] = 0;
        tg.state.p[1].stage_wait[s] = 0;
    }
    /* A REAL recorded transition caused by a own card: the C fold of
     * push_member_state_change (modifiers.c / turn_state_changes). The cause is
     * a BiBi card or a non-BiBi one; the target is the opponent's member. */
    tg.state.n_turn_state_changes = 0;
    tg.state.turn_state_changes[0][0] = bibi_cause ? bibi : fill;
    tg.state.turn_state_changes[0][1] = opp;
    tg.state.turn_state_changes[0][2] = 'a';
    tg.state.turn_state_changes[0][3] = 'w';
    tg.state.n_turn_state_changes = 1;
    rb_mods_set_orientation(&tg.state.mods, opp, "wait");

    /* Three energy cards, none active: 「エネルギーを2枚アクティブにする」
     * is observable as active 0 -> 2. */
    for (int i = 0; i < 3; i++) test_add_to_energy(&tg, 0, energy);
    rb_energy_set_active_count(&tg.state.p[0], 0);
    test_recalc(&tg);

    int fired = test_fire_trigger_on_card(&tg, eri, TRIG_AUTO);
    CHECK(fired == 1, "%s: the 自動 ability is queued", M3_CARD);
    if (!fired) return;

    int saw_choice = 0;
    int guard = 0;
    while (pending(&tg) && guard++ < 16) {
        const RbChoice *c = choice(&tg);
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_TARGET) {
            saw_choice = 1;
            rb_resume_with_choice(&tg.state, option);
        } else if (c->kind == RB_CHOICE_SELECT_CARD) {
            int n = test_pending_choice_count(&tg);
            int idx[4] = { 0, 1, 2, 3 };
            if (n < 1) n = 1;
            if (n > 4) n = 4;
            test_select_indices(&tg, idx, n);
        } else {
            rb_resume_with_choice(&tg.state, 0);
        }
    }

    if (!bibi_cause) {
        CHECK(!saw_choice,
              "%s: a non-BiBi cause must not open the choice", M3_CARD);
        return;
    }
    CHECK(saw_choice, "%s: a BiBi-caused wait opens the choice", M3_CARD);
    if (option == 1) {
        CHECK_EQ(rb_energy_active_count(&tg.state.p[0]), 2,
                 "%s: option 2 activates exactly two energy", M3_CARD);
    } else {
        CHECK_EQ(rb_energy_active_count(&tg.state.p[0]), 0,
                 "%s: option 1 does not touch the energy", M3_CARD);
    }
}

/* ══════════════════════════════════════════════════════════════════════════
 * M4. PL!-pb2-016-P＋ -- ライブ開始時: per lily white success card, choose one
 *     of three options; the same option may be chosen again.
 * ════════════════════════════════════════════════════════════════════════ */
#define M4_CARD "PL!-pb2-016-P\xEF\xBC\x8B"
#define M4_LILY "PL!-pb1-029-SRL"   /* a lily white live */

/* Take the per-card choice ONCE (option 2 = draw 1, discard 1), answer the
 * hand discard it spawns, and report whether the choice came back. */
static int m4_take_choice_once(void)
{
    int guard = 0;
    int saw_option = 0;
    while (pending(&tg) && guard++ < 12) {
        const RbChoice *c = choice(&tg);
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_TARGET && !saw_option) {
            saw_option = 1;
            rb_resume_with_choice(&tg.state, 2);   /* draw 1, discard 1 */
        } else if (c->kind == RB_CHOICE_SELECT_CARD) {
            const int one[1] = { 0 };
            test_select_indices(&tg, one, 1);
        } else if (c->kind == RB_CHOICE_SELECT_TARGET) {
            /* the repeated per-card choice, or any follow-up option */
            return 1;
        } else {
            rb_resume_with_choice(&tg.state, 0);
        }
    }
    return pending(&tg) && choice(&tg)->kind == RB_CHOICE_SELECT_TARGET;
}

static void m4_per_lily(void)
{
    test_game_new(&tg);
    int me   = mid(&tg, M4_CARD);
    int lily = mid(&tg, M4_LILY);
    int fill = mid(&tg, FILLER);
    if (!pin_id(me, M4_CARD) || !pin_id(lily, M4_LILY)) return;
    CHECK(strcmp(rb_card_unit_name(lily), "lily white") == 0,
          "fixture: %s is a lily white card (unit '%s')",
          M4_LILY, rb_card_unit_name(lily));

    test_fill_decks(&tg, fill);
    test_add_to_live(&tg, me);
    test_add_to_success(&tg, lily);
    test_recalc(&tg);
    int hand0 = tg.state.p[0].hand.n;

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START),
          "%s: the ライブ開始時 ability is queued", M4_CARD);
    if (getenv("RB_COV_DEBUG"))
        fprintf(stderr, "[M4] after fire: pending=%d type='%s' count=%d\n",
                pending(&tg),
                test_pending_choice_type(&tg) ? test_pending_choice_type(&tg) : "-",
                test_pending_choice_count(&tg));
    CHECK(pending(&tg), "%s: the per-card choice is offered", M4_CARD);
    int repeat = m4_take_choice_once();
    CHECK(repeat == 0,
          "%s: ONE lily white card means exactly one choice", M4_CARD);
    /* Option 2 is draw 1 then discard 1: the run is hand-net-zero. */
    CHECK_EQ(tg.state.p[0].hand.n, hand0,
             "%s: the taken option drew one and discarded one", M4_CARD);
}

/* ══════════════════════════════════════════════════════════════════════════
 * M5. PL!-pb2-042-L PSYCHIC FIRE -- 自動/ターン1回: when the yell reveals
 *     にこ/真姫/絵里 AND a cost>=11 BiBi member is in the centre, wait an
 *     opponent member with <=4 printed hearts.
 * ════════════════════════════════════════════════════════════════════════ */
#define M5_LIVE   "PL!-pb2-042-L"
#define M5_NICO   "PL!-PR-017-PR"
#define M5_MAKI   "PL!-pb2-006-PP"
#define M5_ERI    "PL!-pb2-002-PP"
#define M5_DEAR   "PL!-PR-015-PR"   /* cost 17 BiBi */
#define M5_CHEAP  "PL!-pb2-006-PP"  /* cost 2 BiBi */
#define M5_NONB   "PL!-pb1-026-N"   /* 11+ cost, not BiBi */
#define M5_OPP2   "PL!-bp6-017-N"   /* 2 printed hearts */
#define M5_OPP5   "PL!N-bp4-019-N"  /* 5 printed hearts */

/* variant: 0 all clauses; 1 one name missing; 2 cheap centre; 3 non-BiBi
 * centre; 4 five-heart foe */
static void m5_psychic(int variant)
{
    test_game_new(&tg);
    int live = mid(&tg, M5_LIVE);
    int nico = mid(&tg, M5_NICO);
    int maki = mid(&tg, M5_MAKI);
    int eri  = mid(&tg, M5_ERI);
    int centre = mid(&tg, variant == 2 ? M5_CHEAP : (variant == 3 ? M5_NONB : M5_DEAR));
    int foe = mid(&tg, variant == 4 ? M5_OPP5 : M5_OPP2);
    int fill = mid(&tg, FILLER);
    if (!pin_id(live, M5_LIVE) || !pin_id(nico, M5_NICO) ||
        !pin_id(maki, M5_MAKI) || !pin_id(eri, M5_ERI)) return;

    CHECK_EQ(printed_heart_total(foe), variant == 4 ? 5 : 2,
             "fixture: the foe prints the expected heart total");
    test_fill_decks(&tg, fill);
    test_add_to_live(&tg, live);
    tg.state.p[0].stage[1] = centre;   /* CENTRE */
    tg.state.p[0].stage_wait[1] = 0;
    tg.state.p[1].stage[0] = foe;
    tg.state.p[1].stage_wait[0] = 0;
    test_recalc(&tg);

    rb_gsc_push_revealed_card(&tg.state, nico);
    rb_gsc_push_revealed_card(&tg.state, maki);
    if (variant != 1) rb_gsc_push_revealed_card(&tg.state, eri);
    tg.state.yell_occurred = 1;

    CHECK(test_fire_trigger_on_card(&tg, live, TRIG_AUTO),
          "%s: the 自動 ability is queued", M5_LIVE);
    int guard = 0;
    while (pending(&tg) && guard++ < 12) rb_resume_with_choice(&tg.state, 0);

    const char *o = rb_mods_get_orientation(&tg.state.mods, foe);
    int waited = o && !strcmp(o, "wait");
    if (variant == 0)
        CHECK(waited, "%s: all four clauses met -> the foe is waited", M5_LIVE);
    else
        CHECK(!waited, "%s: no wait (variant %d breaks one clause)", M5_LIVE, variant);
}

/* ── case table ───────────────────────────────────────────────────────── */

static void case_m1_bonus(void)   { m1_ref_bonus(1, 1); }
static void case_m1_no_card(void) { m1_ref_bonus(0, 1); }
static void case_m1_no_lives(void){ m1_ref_bonus(1, 0); }
static void case_m2_one(void)     { CHECK_EQ(m2_blade_with_history(1, 0), 1,
                                             "one activated Printemps member -> +1 blade"); }
static void case_m2_two(void)     { CHECK_EQ(m2_blade_with_history(1, 1), 1,
                                             "a non-Printemps member in the history does not count"); }
static void case_m2_none(void)    { CHECK_EQ(m2_blade_with_history(0, 0), 0,
                                             "empty history -> no blade"); }
static void case_m3_choice1(void) { m3_bibi_wait(1, 0); }
static void case_m3_choice2(void) { m3_bibi_wait(1, 1); }
static void case_m3_noncause(void){ m3_bibi_wait(0, 0); }
static void case_m4_one(void)     { m4_per_lily(); }
static void case_m5_all(void)     { m5_psychic(0); }
static void case_m5_missing(void) { m5_psychic(1); }
static void case_m5_cheap(void)   { m5_psychic(2); }
static void case_m5_nonbibi(void){ m5_psychic(3); }
static void case_m5_5hearts(void) { m5_psychic(4); }

struct Case { const char *name; void (*fn)(void); };
static const struct Case CASES[] = {
    { "m1_bp8_013_bonus",    case_m1_bonus },
    { "m1_bp8_013_no_card",  case_m1_no_card },
    { "m1_bp8_013_no_lives", case_m1_no_lives },
    { "m2_pb2_010_one",      case_m2_one },
    { "m2_pb2_010_nonp",     case_m2_two },
    { "m2_pb2_010_none",     case_m2_none },
    { "m3_pb2_015_choice1",  case_m3_choice1 },
    { "m3_pb2_015_choice2",  case_m3_choice2 },
    { "m3_pb2_015_noncause", case_m3_noncause },
    { "m4_pb2_016_one",      case_m4_one },
    { "m5_pb2_042_all",      case_m5_all },
    { "m5_pb2_042_missing",  case_m5_missing },
    { "m5_pb2_042_cheap",    case_m5_cheap },
    { "m5_pb2_042_nonbibi",  case_m5_nonbibi },
    { "m5_pb2_042_5hearts",  case_m5_5hearts },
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
    printf("==== test_ability_coverage_final_muse (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) run(CASES[i].name, CASES[i].fn);

    printf("\n==== final_muse: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
