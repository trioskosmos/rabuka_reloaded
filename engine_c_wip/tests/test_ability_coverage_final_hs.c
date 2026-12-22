/* test_ability_coverage_final_hs.c
 *
 * LAST-WAVE COVERAGE suite for PL!HS cards no other C test names:
 *
 *   H1. PL!HS-bp8-008-P 桂城 泉
 *       ab#0 常時: 自分のステージに「セラス 柳田 リリエンフェルト」がいるかぎり、
 *                  このメンバーは、相手のカードの効果によってはウェイトしない。
 *       ab#1 起動: 手札を1枚控え室に置く：自分のステージにいるこのメンバー以外の
 *                  『Edel Note』のメンバー1人を控え室に置く。そうしたとき、
 *                  自分の控え室から、これによりステージから控え室に置いた
 *                  メンバーカードを1枚、そのメンバーがいたエリアに登場させる。
 *       twin: engine/tests/test_modules/rules/ver109_bp08_sections10_18_test.rs §13/§14
 *
 *   H2. PL!HS-bp8-018-L Holiday∞Holiday 自動/ターン1回:
 *       エールによって公開された自分のカードが、自分のカードの効果によって
 *       いずれかの領域に移動したとき、このカードのスコアを＋１する。
 *       twin: engine/tests/test_modules/rules/ver109_bp08_wave10_test.rs §51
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_final_hs\n"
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

static int stage_has(TestGame *g, int pl, int cid)
{
    for (int a = 0; a < RB_STAGE_SIZE; a++)
        if (g->state.p[pl].stage[a] == cid) return 1;
    return 0;
}

/* ── prompts ───────────────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

static const RbChoice *choice(TestGame *g) { return rb_get_pending_choice(&g->state); }

static void trace_prompt(const char *tag)
{
    if (!getenv("RB_COV_DEBUG")) return;
    const RbChoice *c = rb_get_pending_choice(&tg.state);
    fprintf(stderr, "[%s] kind=%d target='%s' zone='%s' count=%d allow_skip=%d\n",
            tag, c ? (int)c->kind : -1,
            c && c->target[0] ? c->target : "",
            c && c->zone[0] ? c->zone : "",
            test_pending_choice_count(&tg), c ? c->allow_skip : -1);
}

/* SelectCard takes its first `count` entries, SelectTarget option `opt`,
 * everything else option 0. */
static void drain(TestGame *g, int opt)
{
    int guard = 0;
    while (pending(g) && guard++ < 48) {
        const RbChoice *c = choice(g);
        trace_prompt("DRAIN");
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

#define TRIG_DEBUT        "\xE7\x99\xBB\xE5\xA0\xB4"
#define TRIG_LIVE_START   "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE9\x96\x8B\xE5\xA7\x8B\xE6\x99\x82"

/* ══════════════════════════════════════════════════════════════════════════
 * H1. PL!HS-bp8-008-P -- wait immunity with the named partner, and the
 *     sacrifice/redebut activation.
 * ════════════════════════════════════════════════════════════════════════ */
#define H1_CARD   "PL!HS-bp8-008-P"   /* 桂城 泉, cost 9, Edel Note */
#define H1_SERAS  "PL!HS-bp8-007-P"   /* セラス 柳田 リリエンフェルト */
#define H1_WAITER "PL!HS-bp6-004-P"   /* 登場: wait an opponent member cost <= 9 */
#define H1_EDEL   "PL!HS-bp5-008-P"   /* vanilla Edel Note member, cost 4 */

static void h1_wait_immunity(int with_partner)
{
    test_game_new(&tg);
    int izumi = mid(&tg, H1_CARD);
    int seras = mid(&tg, H1_SERAS);
    int waiter = mid(&tg, H1_WAITER);
    int filler = mid(&tg, FILLER);
    if (!pin_id(izumi, H1_CARD) || !pin_id(seras, H1_SERAS) ||
        !pin_id(waiter, H1_WAITER)) return;

    test_fill_decks(&tg, filler);
    /* P2 owns Izumi (cost 9), so P1's debut wait effect can point at her. */
    tg.state.p[1].stage[0] = izumi;
    if (with_partner) tg.state.p[1].stage[1] = seras;
    for (int s = 0; s < RB_STAGE_SIZE; s++) {
        tg.state.p[0].stage_wait[s] = 0;
        tg.state.p[1].stage_wait[s] = 0;
    }
    test_recalc(&tg);

    test_add_to_hand(&tg, waiter);
    test_give_energy(&tg, 15);
    CHECK(test_play_to_stage(&tg, waiter, 1), "%s: the wait card is played", H1_WAITER);
    drain(&tg, 0);

    const char *o = rb_mods_get_orientation(&tg.state.mods, izumi);
    if (with_partner)
        CHECK(!o || strcmp(o, "wait") != 0,
              "%s: with the named partner staged the opponent's wait effect cannot touch her",
              H1_CARD);
    else
        CHECK(o && strcmp(o, "wait") == 0,
              "%s: control -- without the partner the very same effect DOES wait her",
              H1_CARD);
}

static void h1_sacrifice(int with_partner)
{
    test_game_new(&tg);
    int izumi = mid(&tg, H1_CARD);
    int partner = mid(&tg, H1_EDEL);
    int fodder = mid(&tg, FILLER);
    if (!pin_id(izumi, H1_CARD) || !pin_id(partner, H1_EDEL)) return;

    tg.state.p[0].stage[1] = izumi;
    tg.state.p[0].stage_wait[1] = 0;
    if (with_partner) {
        tg.state.p[0].stage[0] = partner;   /* LEFT area */
        tg.state.p[0].stage_wait[0] = 0;
    } else {
        test_add_to_discard(&tg, partner);  /* in the waitroom, not on stage */
    }
    test_add_to_hand(&tg, fodder);
    test_give_energy(&tg, 5);
    test_recalc(&tg);

    int activated = test_activate_ability(&tg, izumi);
    drain(&tg, 0);
    CHECK(activated, "%s: the 起動 ability activates (the hand cost is payable)",
          H1_CARD);

    if (with_partner) {
        CHECK_EQ(tg.state.p[0].stage[0], partner,
                 "%s: the sacrificed member returns to the area it left", H1_CARD);
        CHECK(bag_has(&tg.state.p[0].discard, fodder),
              "%s: the hand card was paid as the cost", H1_CARD);
    } else {
        CHECK(!stage_has(&tg, 0, partner),
              "%s: nothing may be revived out of the waitroom for free", H1_CARD);
        CHECK(bag_has(&tg.state.p[0].discard, partner),
              "%s: the waitroom member stays in the waitroom", H1_CARD);
    }
}

/* ══════════════════════════════════════════════════════════════════════════
 * H2. PL!HS-bp8-018-L -- score +1 when a yell-revealed own card moves by an
 *     own effect.
 * ════════════════════════════════════════════════════════════════════════ */
#define H2_LIVE "PL!HS-bp8-018-L"

static void h2_area_move(int revealed, int own_cause, int area_change)
{
    test_game_new(&tg);
    int live = mid(&tg, H2_LIVE);
    int moved = mid(&tg, FILLER);
    int filler = mid(&tg, FILLER);
    if (!pin_id(live, H2_LIVE)) return;

    test_fill_decks(&tg, filler);
    test_add_to_live(&tg, live);
    if (revealed) {
        rb_gsc_push_revealed_card(&tg.state, moved);
        tg.state.yell_occurred = 1;   /* the reveal came from a yell */
    }
    test_recalc(&tg);

    int base = test_get_score_modifier(&tg, live);
    /* The Rust fixture: push_movement_event(moved, src, dst, Some(live),
     * cause_player, effect_only=true). The C fold takes the CAUSER SEAT and
     * the effect_only flag (modifiers.c:388-421). */
    rb_record_card_movement(&tg.state, moved,
                            area_change ? RB_ZONEID_DECK : RB_ZONEID_STAGE,
                            area_change ? RB_ZONEID_DISCARD : RB_ZONEID_STAGE,
                            own_cause ? 0 : 1, 1);
    int q = rb_trigger_auto_abilities_for_player(&tg.state, 0);
    int qualifying = revealed && own_cause && area_change;
    CHECK(q >= 1 || !qualifying,
          "%s: the watcher is enqueued for the qualifying event (q=%d)", H2_LIVE, q);
    rb_process_pending_auto_abilities(&tg.state);
    drain(&tg, 0);

    int expect = (revealed && own_cause && area_change) ? 1 : 0;
    CHECK_EQ(test_get_score_modifier(&tg, live) - base, expect,
             "%s: %s", H2_LIVE,
             expect ? "a yell-revealed own card moved by an own effect scores +1"
                    : "the printed event is not satisfied");
}

/* ══════════════════════════════════════════════════════════════════════════
 * H3. PL!HS-bp2-009-P -- [登場][optional E] baton-touched from a LOWER-COST
 *     member of its own unit: heart01 x2 until live end.
 *
 * The condition is a movement_condition (movement=baton_touch) carrying
 * group_names=['みらくらぱーく！']. The C decodes it correctly (measured with
 * a decoder probe: group_names = 'みらくらぱーく！', 24 bytes) and
 * rb_card_matches_group_str matches the card's unit despite the full-width vs
 * half-width ！ -- so the only thing missing was a behavioural test.
 * ════════════════════════════════════════════════════════════════════════ */
#define H3_CARD  "PL!HS-bp2-009-P"  /* 安養寺姫芽, cost 13, みらくらぱーく! */
#define H3_LOW   "PL!HS-bp2-014-N"  /* cost 4,  same unit  */
#define H3_HIGH  "PL!HS-bp2-006-P"  /* cost 15, same unit  */
#define H3_OTHER FILLER            /* μ's -- not the unit */

/* Baton-touch H3_CARD over `src_no`, pay the optional E cost, and assert the
   heart01 gain. `want` is 2 when the printed condition holds, 0 otherwise. */
static void h3_baton(const char *src_no, int want)
{
    test_game_new(&tg);
    int hs = mid(&tg, H3_CARD);
    int src = mid(&tg, src_no);
    int filler = mid(&tg, FILLER);
    if (!pin_id(hs, H3_CARD) || !pin_id(src, src_no)) return;

    test_fill_decks(&tg, filler);
    tg.state.p[0].stage[0] = src;      /* the member being replaced */
    tg.state.p[0].stage_wait[0] = 0;
    test_add_to_hand(&tg, hs);
    test_give_energy(&tg, 20);        /* enough for a cost-13 play + the E cost */
    test_recalc(&tg);

    int base = test_get_heart_modifier(&tg, hs, 1);   /* heart01 */
    CHECK(test_play_to_stage_baton(&tg, hs, 0),
          "%s: the baton-touch play over %s is accepted", H3_CARD, src_no);
    /* Answer the prompts. The optional E gate is a SelectTarget whose option
       0 is SKIP and option 1 is PAY (tests/test_ability_coverage_pr_more.c
       :215, the same pay_optional_cost:skip gate); every other prompt takes
       its first option. */
    int guard = 0;
    while (pending(&tg) && guard++ < 16) {
        const RbChoice *c = choice(&tg);
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_CARD) {
            int n = test_pending_choice_count(&tg);
            int idx[8];
            if (n < 1) n = 1;
            if (n > 8) n = 8;
            for (int i = 0; i < n; i++) idx[i] = i;
            test_select_indices(&tg, idx, n);
        } else if (strstr(c->target, "pay_optional_cost")) {
            test_resume_choice(&tg, 1);   /* 0 = skip, 1 = pay */
        } else {
            test_resume_choice(&tg, 0);
        }
    }
    int gained = test_get_heart_modifier(&tg, hs, 1) - base;
    CHECK_EQ(gained, want,
             "%s over %s: %s", H3_CARD, src_no,
             want ? "the printed group+cost condition grants heart01 x2"
                  : "a source that fails group or cost grants nothing");
    if (want) {
        test_expire_effects(&tg);
        CHECK_EQ(test_get_heart_modifier(&tg, hs, 1) - base, 0,
                 "%s: the hearts last only until the end of the live", H3_CARD);
    }
}

/* ── case table ───────────────────────────────────────────────────────── */

static void case_h1_immune(void)   { h1_wait_immunity(1); }
static void case_h1_not_immune(void) { h1_wait_immunity(0); }
static void case_h1_redebut(void)  { h1_sacrifice(1); }
static void case_h1_no_partner(void){ h1_sacrifice(0); }
static void case_h2_pos(void)      { h2_area_move(1, 1, 1); }
static void case_h2_not_revealed(void) { h2_area_move(0, 1, 1); }
static void case_h2_opp_cause(void){ h2_area_move(1, 0, 1); }
static void case_h2_same_zone(void){ h2_area_move(1, 1, 0); }
static void case_h3_group_lower(void) { h3_baton(H3_LOW, 2); }
static void case_h3_other_group(void) { h3_baton(H3_OTHER, 0); }
static void case_h3_higher_cost(void) { h3_baton(H3_HIGH, 0); }

struct Case { const char *name; void (*fn)(void); };
static const struct Case CASES[] = {
    { "h1_bp8_008_immune",      case_h1_immune },
    { "h1_bp8_008_not_immune",   case_h1_not_immune },
    { "h1_bp8_008_redebut",      case_h1_redebut },
    { "h1_bp8_008_no_partner",   case_h1_no_partner },
    { "h2_bp8_018_score",        case_h2_pos },
    { "h2_bp8_018_not_revealed", case_h2_not_revealed },
    { "h2_bp8_018_opp_cause",    case_h2_opp_cause },
    { "h2_bp8_018_same_zone",    case_h2_same_zone },
    { "h3_bp2_009_group_lower",  case_h3_group_lower },
    { "h3_bp2_009_other_group",  case_h3_other_group },
    { "h3_bp2_009_higher_cost",  case_h3_higher_cost },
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
    /* A child that dies before writing its totals must not hang the parent
       on read(): the parent itself keeps the write end open. */
    fcntl(g_pipe[0], F_SETFL, fcntl(g_pipe[0], F_GETFL, 0) | O_NONBLOCK);
    if (load_card_db() != 0) {
        fprintf(stderr, "FAIL: could not load the card database\n");
        return 1;
    }

    only_case = (argc > 1) ? argv[1] : NULL;
    printf("==== test_ability_coverage_final_hs (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) run(CASES[i].name, CASES[i].fn);

    printf("\n==== final_hs: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
