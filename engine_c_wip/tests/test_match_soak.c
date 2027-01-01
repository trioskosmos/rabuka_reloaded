/* ============================================================================
 * tests/test_match_soak.c -- soak the whole match runner over the decks the
 * Dreamcast build can actually pick.
 *
 * WHAT THIS IS FOR
 * test_match_runner.c proves ONE match plays well. This suite plays MANY
 * complete AI-vs-AI matches and fails on the states a single sampled match
 * would never reach: a match that stops finishing, a state that repeats
 * without progress, a crash, or a structurally impossible state after any
 * step (a card in two zones, an invalid card id in a zone, energy_active out
 * of range, a negative/overflowing bag count, ...).
 *
 * DECKS. platforms/dreamcast/dc_decks.h is the generated table of the four
 * baked decks the Dreamcast build offers (tools/gen_dc_decks.py from
 * platforms/psp/baked/decks.json). The Dreamcast shell (platforms/dreamcast/
 * dreamcast_main.c build_deck) resolves each number and DROPS the energy
 * entries -- the deck builder supplies the energy deck itself -- so that is
 * exactly what this harness does too: same numbers, same resolution
 * (rb_find_card_by_no), same drop. Every ordered deck pair is played (all 16),
 * so deck-vs-deck is covered, not just deck N vs N+1.
 *
 * BOTH SEATS AS FIRST ATTACKER. The RPS gesture and the first-attacker pick are
 * driven deterministically before the AI takes over: P1 plays Rock, P2 plays
 * Scissors, then the RPS winner chooses "Go first" or "Go second" so the
 * requested seat is the first attacker. From there the AI plays both seats.
 *
 * BUDGET. One seed is one full pass over the 16 ordered pairs in both
 * first-attacker modes (32 matches). RB_SOAK_SEEDS scales it; the default is
 * sized to keep the suite in the seconds range. RB_SOAK_SEED sets the base
 * seed and RB_SOAK_STEP_CAP the per-match decision cap.
 *
 * NAMED CASES. Every match that once failed is pinned in k_regression_cases
 * below with its seed, deck pair and first attacker, so a fix cannot rot.
 * ==========================================================================*/

#include "match_runner.h"
#include "test_game.h"
#include "ability/choice/choice_internal.h" /* choice_discard_pick_legal */
#include "../platforms/dreamcast/dc_decks.h"

#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failures;

#define CHECK(condition, message) do { \
    if (!(condition)) { \
        fprintf(stderr, "FAIL: %s\n", message); \
        failures++; \
    } else { \
        printf("ok: %s\n", message); \
    } \
} while (0)

#define SOAK_DECK_CAP 96
static uint32_t s_deck_ids[DC_NUM_DECKS][SOAK_DECK_CAP];
static int      s_deck_n[DC_NUM_DECKS];

#define SOAK_STEP_CAP      20000
#define SOAK_HASH_RING     4096
#define SOAK_HASH_WINDOW   2048
#define SOAK_REPEAT_LIMIT  8
#define SOAK_MAX_ZONES     32

/* -- Deck loading: the Dreamcast shell's build_deck, verbatim in behaviour -- */
static int soak_build_dc_deck(int deck_idx, uint32_t *out, int max) {
    if (deck_idx < 0 || deck_idx >= DC_NUM_DECKS) return -1;
    int n = 0;
    for (int i = 0; i < k_dc_deck_sizes[deck_idx]; i++) {
        int id = rb_find_card_by_no(k_dc_decks[deck_idx][i]);
        if (id < 0) return -1;
        if (rb_card_is_energy(id)) continue;
        if (n >= max) return -1;
        out[n++] = (uint32_t)id;
    }
    return n;
}

/* ── Zone census ────────────────────────────────────────────────────────────
 * Every real card-holding zone of a match, with a printable name. Deliberately
 * NOT included: the reference lists (selected_cards, revealed_cards,
 * last_resolution_cards_*, performance_resume_yell_cards, keep_shuffle
 * snapshots...). Those hold ids of cards that are still in their zones, so
 * counting them as zones would report a phantom duplicate. */
typedef struct {
    const char *name;
    const RbBag *bag;
} SoakZone;

static int soak_collect_zones(const GameState *g, SoakZone *z, int max) {
    int n = 0;
#define ADD_ZONE(nm, bg) do { if (n < max) { z[n].name = (nm); z[n].bag = &(bg); n++; } } while (0)
    for (int pl = 0; pl < 2; pl++) {
        const RbPlayer *P = &g->p[pl];
        ADD_ZONE(pl ? "p2.hand" : "p1.hand", P->hand);
        ADD_ZONE(pl ? "p2.deck" : "p1.deck", P->deck);
        ADD_ZONE(pl ? "p2.energy" : "p1.energy", P->energy);
        ADD_ZONE(pl ? "p2.energy_deck" : "p1.energy_deck", P->energy_deck);
        ADD_ZONE(pl ? "p2.live" : "p1.live", P->live);
        ADD_ZONE(pl ? "p2.success" : "p1.success", P->success);
        ADD_ZONE(pl ? "p2.discard" : "p1.discard", P->discard);
        for (int s = 0; s < RB_STAGE_SIZE; s++) {
            static const char *const under_names[2][RB_STAGE_SIZE] = {
                { "p1.under0", "p1.under1", "p1.under2" },
                { "p2.under0", "p2.under1", "p2.under2" },
            };
            ADD_ZONE(under_names[pl][s], P->under_cards[s]);
        }
    }
    ADD_ZONE("resolution", g->resolution);
    ADD_ZONE("exclusion", g->exclusion_zone);
#undef ADD_ZONE
    return n;
}

/* Everything a single soaked match needs to describe itself in a failure. */
typedef struct {
    unsigned seed;
    int d0, d1, want_first;
    int step;
    int expect_total;
    int start_counts[SOAK_MAX_ZONES];
    /* The exact card ids present at match start, so a census failure can name
     * the cards that vanished instead of only a count. */
    int n_start_ids;
    int start_ids[256];
} SoakCtx;

static int soak_total_cards(const GameState *g) {
    SoakZone z[SOAK_MAX_ZONES];
    int nz = soak_collect_zones(g, z, SOAK_MAX_ZONES);
    int total = 0;
    for (int i = 0; i < nz; i++) total += z[i].bag->n;
    for (int pl = 0; pl < 2; pl++)
        for (int s = 0; s < RB_STAGE_SIZE; s++)
            if (g->p[pl].stage[s] != RB_EMPTY_SLOT) total++;
    return total;
}

static void soak_snapshot_counts(const GameState *g, int *out) {
    SoakZone z[SOAK_MAX_ZONES];
    int nz = soak_collect_zones(g, z, SOAK_MAX_ZONES);
    for (int i = 0; i < nz; i++) out[i] = z[i].bag->n;
}

/* Record every card id present at match start (zones + stage). */
static void soak_snapshot_ids(const GameState *g, SoakCtx *ctx) {
    SoakZone z[SOAK_MAX_ZONES];
    int nz = soak_collect_zones(g, z, SOAK_MAX_ZONES);
    ctx->n_start_ids = 0;
    for (int i = 0; i < nz; i++)
        for (int k = 0; k < z[i].bag->n && ctx->n_start_ids < 256; k++)
            ctx->start_ids[ctx->n_start_ids++] = z[i].bag->v[k];
    for (int pl = 0; pl < 2; pl++)
        for (int s = 0; s < RB_STAGE_SIZE; s++)
            if (g->p[pl].stage[s] != RB_EMPTY_SLOT && ctx->n_start_ids < 256)
                ctx->start_ids[ctx->n_start_ids++] = g->p[pl].stage[s];
}

/* A full per-zone diff against the counts captured at match start, printed on
 * any structural failure. This is what turns "the census moved" into "p1.live
 * lost 1 and p1.hand gained 1". */
static void soak_dump_census(const GameState *g, const SoakCtx *ctx) {
    SoakZone z[SOAK_MAX_ZONES];
    int nz = soak_collect_zones(g, z, SOAK_MAX_ZONES);
    fprintf(stderr,
            "[SOAK_CENSUS] seed=%u decks=%d/%d first=%d step=%d turn=%d phase=%s winner=%d active=%d\n",
            ctx->seed, ctx->d0, ctx->d1, ctx->want_first, ctx->step, g->turn,
            rb_phase_name(g->phase), g->winner, g->active);
    for (int i = 0; i < nz; i++) {
        if (z[i].bag->n != ctx->start_counts[i])
            fprintf(stderr, "[SOAK_CENSUS]   %-12s %d -> %d\n",
                    z[i].name, ctx->start_counts[i], z[i].bag->n);
    }
    fprintf(stderr, "[SOAK_CENSUS]   stage       p1=[%d %d %d] p2=[%d %d %d]\n",
            g->p[0].stage[0], g->p[0].stage[1], g->p[0].stage[2],
            g->p[1].stage[0], g->p[1].stage[1], g->p[1].stage[2]);
    fprintf(stderr, "[SOAK_CENSUS]   energy_active p1=%d/%d p2=%d/%d hand p1=%d p2=%d\n",
            g->p[0].energy_active, g->p[0].energy.n,
            g->p[1].energy_active, g->p[1].energy.n,
            g->p[0].hand.n, g->p[1].hand.n);
    /* Name the cards that vanished: an id present at match start and absent
     * now was dropped by some move (or parked in an area outside the census). */
    static int now_ids[RB_MAX_CARD_IDS];
    memset(now_ids, 0, sizeof(now_ids));
    int nz2 = soak_collect_zones(g, z, SOAK_MAX_ZONES);
    for (int i = 0; i < nz2; i++)
        for (int k = 0; k < z[i].bag->n; k++)
            if (z[i].bag->v[k] >= 0 && z[i].bag->v[k] < RB_MAX_CARD_IDS)
                now_ids[z[i].bag->v[k]] = 1;
    for (int pl = 0; pl < 2; pl++)
        for (int s = 0; s < RB_STAGE_SIZE; s++)
            if (g->p[pl].stage[s] >= 0 && g->p[pl].stage[s] < RB_MAX_CARD_IDS)
                now_ids[g->p[pl].stage[s]] = 1;
    fprintf(stderr, "[SOAK_CENSUS]   missing ids:");
    for (int i = 0; i < ctx->n_start_ids; i++)
        if (!now_ids[ctx->start_ids[i]]) fprintf(stderr, " %d", ctx->start_ids[i]);
    fprintf(stderr, "\n");
    /* Holding lists that are not zones but can legitimately own a card
     * between two steps (the C keeps yell cards in the reveal buffer where
     * Rust drains a resolution_zone copy). Dumped so "missing" can be
     * distinguished from "parked". */
    fprintf(stderr, "[SOAK_CENSUS]   n_revealed=%d revealed:", g->revealed.n);
    for (int i = 0; i < g->revealed.n && i < RB_MAX_REVEALED_CARDS; i++)
        fprintf(stderr, " %d", g->revealed.v[i].card);
    fprintf(stderr, "\n");
    fprintf(stderr, "[SOAK_CENSUS]   perf_resume pending=%d n_yell=%d cards:",
            g->performance_resume_pending, g->performance_resume_yell_cards.n);
    for (int i = 0; i < g->performance_resume_yell_cards.n && i < RB_MAX_ZONE; i++)
        fprintf(stderr, " %d", (int)g->performance_resume_yell_cards.v[i]);
    fprintf(stderr, "\n");
    for (int pl = 0; pl < 2; pl++) {
        int ids[RB_MAX_ZONE];
        int n = rb_looked_at_pool(g, pl, ids, RB_MAX_ZONE);
        fprintf(stderr, "[SOAK_CENSUS]   p%d.looked_at n=%d cards:", pl + 1, n);
        for (int i = 0; i < n; i++) fprintf(stderr, " %d", ids[i]);
        fprintf(stderr, "\n");
    }
}

/* soak_fail: build the standard case prefix + a formatted reason. */
static void soak_fail(char *why, size_t whycap, const SoakCtx *ctx,
                      const GameState *g, const char *fmt, ...) {
    int n = snprintf(why, whycap,
                     "seed=%u decks=%d/%d first=%d step=%d turn=%d phase=%s: ",
                     ctx->seed, ctx->d0, ctx->d1, ctx->want_first, ctx->step,
                     g ? g->turn : -1, g ? rb_phase_name(g->phase) : "?");
    if (n < 0 || (size_t)n >= whycap) return;
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(why + n, whycap - (size_t)n, fmt, ap);
    va_end(ap);
}

/* ── Structural invariants ────────────────────────────────────────────────
 * Every check here is something Rust's types make impossible, not a taste:
 *   - CardId is a unique handle (core/player.rs zones are Vec<i16>), so one id
 *     appears in exactly one zone;
 *   - counts are usize, so a bag can never be negative or longer than its C
 *     buffer (RB_MAX_ZONE);
 *   - energy_active is a count of active energy within energy_zone
 *     (test_game.c:331 states the same invariant);
 *   - a stage slot is Option<CardId>;
 *   - winner is Option<GameResult>;
 *   - every card that started the match is always SOMEWHERE. The holding
 *     lists below are not zones (a reveal can list a card that is still in its
 *     zone), but the C keeps cards there across steps where Rust drains a
 *     resolution_zone copy -- live.c:891-906 says so at the drain. So the
 *     census is the UNION of zones and holding lists, and a card that drops
 *     out of the union is what "lost" means. Zone-to-zone uniqueness is still
 *     checked strictly on the zones alone.
 * On violation the first offence is written to `why` and 0 is returned. */
static int soak_check_holding(const char *name, const int *ids, int n,
                              int *present, const SoakCtx *ctx,
                              const GameState *g, char *why, size_t whycap) {
    for (int i = 0; i < n; i++) {
        int id = ids[i];
        if (id < 0 || id >= RB_MAX_CARD_IDS || !rb_card_record((uint32_t)id)) {
            soak_fail(why, whycap, ctx, g, "%s[%d] holds invalid card id %d", name, i, id);
            return 0;
        }
        present[id] = 1;
    }
    return 1;
}

static int soak_check_state(const GameState *g, const SoakCtx *ctx,
                            char *why, size_t whycap) {
    static int seen[RB_MAX_CARD_IDS];
    static int first_loc[RB_MAX_CARD_IDS];
    static int present[RB_MAX_CARD_IDS];
    memset(seen, 0, sizeof(seen));
    memset(first_loc, 0, sizeof(first_loc));
    memset(present, 0, sizeof(present));
    SoakZone z[SOAK_MAX_ZONES];
    int nz = soak_collect_zones(g, z, SOAK_MAX_ZONES);
    int total = 0;

#define SOAK_REFUSE(...) do { soak_fail(why, whycap, ctx, g, __VA_ARGS__); return 0; } while (0)

    for (int i = 0; i < nz; i++) {
        const RbBag *b = z[i].bag;
        if (b->n < 0 || b->n > RB_MAX_ZONE)
            SOAK_REFUSE("%s count %d out of [0,%d]", z[i].name, b->n, RB_MAX_ZONE);
        for (int k = 0; k < b->n; k++) {
            int id = b->v[k];
            if (id < 0 || id >= RB_MAX_CARD_IDS || !rb_card_record((uint32_t)id))
                SOAK_REFUSE("%s[%d] holds invalid card id %d", z[i].name, k, id);
            if (seen[id]++) {
                int fl = first_loc[id];
                SOAK_REFUSE("card %d appears in two zone slots (%s and %s[%d])",
                            id, fl == -1 ? "stage"
                               : (fl > 0 ? z[fl - 1].name : "?"), z[i].name, k);
            }
            first_loc[id] = i + 1;
            present[id] = 1;
        }
        total += b->n;
    }
    for (int pl = 0; pl < 2; pl++) {
        const RbPlayer *P = &g->p[pl];
        for (int s = 0; s < RB_STAGE_SIZE; s++) {
            int id = P->stage[s];
            if (id == RB_EMPTY_SLOT) {
                if (P->stage_wait[s])
                    SOAK_REFUSE("p%d.stage[%d] is empty but stage_wait=%d",
                                pl + 1, s, P->stage_wait[s]);
                continue;
            }
            if (id < 0 || id >= RB_MAX_CARD_IDS || !rb_card_record((uint32_t)id))
                SOAK_REFUSE("p%d.stage[%d] holds invalid card id %d", pl + 1, s, id);
            if (seen[id]++) {
                int fl = first_loc[id];
                SOAK_REFUSE("card %d appears in two zone slots (%s and p%d.stage[%d])",
                            id, fl == -1 ? "stage"
                               : (fl > 0 ? z[fl - 1].name : "?"), pl + 1, s);
            }
            first_loc[id] = -1;
            present[id] = 1;
            if (P->stage_wait[s] != 0 && P->stage_wait[s] != 1)
                SOAK_REFUSE("p%d.stage_wait[%d]=%d is not a flag", pl + 1, s, P->stage_wait[s]);
            total++;
        }
        if (P->energy_active < 0 || P->energy_active > P->energy.n)
            SOAK_REFUSE("p%d.energy_active=%d out of [0, energy.n=%d]",
                        pl + 1, P->energy_active, P->energy.n);
    }
    /* Holding lists -- see the comment above. NONE of these OWNS its cards
     * exclusively: the look pool both takes deck cards (look.c look_take_top)
     * and views hand/discard/stage cards (look.c:530-536), revealed_cards is a
     * UI list (Rust phases.rs:801-816: "not the cards that were yelled"), and
     * the resume list is a parallel copy of the yell. So they are checked for
     * validity and presence only, never against zone uniqueness. */
    for (int pl = 0; pl < 2; pl++) {
        int ids[RB_MAX_ZONE];
        int n = rb_looked_at_pool(g, pl, ids, RB_MAX_ZONE);
        if (!soak_check_holding(pl ? "p2.looked_at" : "p1.looked_at", ids, n,
                                present, ctx, g, why, whycap)) return 0;
    }
    {
        int rev_buf[RB_MAX_REVEALED_CARDS];
        if (g->revealed.n < 0 || g->revealed.n > RB_MAX_REVEALED_CARDS)
            SOAK_REFUSE("n_revealed=%d out of [0,%d]", g->revealed.n, RB_MAX_REVEALED_CARDS);
        for (int i = 0; i < g->revealed.n; i++) rev_buf[i] = g->revealed.v[i].card;
        if (!soak_check_holding("revealed_cards", rev_buf, g->revealed.n,
                                present, ctx, g, why, whycap)) return 0;
    }
    {
        int yell_buf[RB_MAX_ZONE];
        int ny = g->performance_resume_yell_cards.n;
        if (ny < 0 || ny > RB_MAX_ZONE)
            SOAK_REFUSE("performance_resume_yell_cards.n=%d out of range", ny);
        for (int i = 0; i < ny; i++) yell_buf[i] = (int)g->performance_resume_yell_cards.v[i];
        if (!soak_check_holding("performance_resume_yell_cards",
                                yell_buf, ny,
                                present, ctx, g, why, whycap)) return 0;
    }
    for (int i = 0; i < ctx->n_start_ids; i++)
        if (!present[ctx->start_ids[i]])
            SOAK_REFUSE("card id %d is in no zone and no holding list (lost)",
                        ctx->start_ids[i]);
    if (g->winner < -1 || g->winner > 2)
        SOAK_REFUSE("winner=%d is not -1/0/1/2", g->winner);
    if (g->active < 0 || g->active > 1)
        SOAK_REFUSE("active seat=%d", g->active);
    if (g->first_attacker < 0 || g->first_attacker > 1 ||
        g->second_attacker < 0 || g->second_attacker > 1 ||
        g->first_attacker == g->second_attacker)
        SOAK_REFUSE("attacker seats are not a coherent pair (first=%d second=%d)",
                    g->first_attacker, g->second_attacker);
    if (g->phase < 0 || g->phase > RB_PHASE_PERFORMANCE_SECOND)
        SOAK_REFUSE("phase=%d out of range", (int)g->phase);
    if (g->queue.n_entries < 0 || g->queue.n_entries > g->queue.cap_entries)
        SOAK_REFUSE("queue.n_entries=%d out of [0,%d]", g->queue.n_entries, g->queue.cap_entries);
    /* A mandatory SelectCard that asks for nothing AND names nothing legal in
       its zone is unanswerable: there is no skip row and no card the answer
       path can name, so the runner can only re-raise it forever. Rust's
       SelectCard always has either options or a skip, so that state is
       impossible there. Measured: pair 0/3 seed 0x0aa17625 and friends stall
       in Performance with exactly this shape (count=0, target='', zone='hand').
       count==0 with no skip is ALSO the C encoding of a mandatory any-number
       cost (cost.c: is_optional=(optional||is_any_number)&&!is_activation
       strips the skip verb only; Rust handlers.rs:1030 same, and Rust's answer
       path accepts both picks and the empty "keep 0" for count==0 --
       select_card.rs:317/442). Seed 1353449473 decks=2/0 parks a LEGAL,
       answerable pending of this shape in Performance, so refusing on shape
       alone was over-strict: test answerability instead -- the pending is
       unanswerable only when NOTHING in its zone is legal to name. */
    if (g->queue.has_pending) {
        const RbChoice *pc = &g->queue.pending;
        if (pc->kind == RB_CHOICE_SELECT_CARD && pc->count == 0 &&
            !pc->allow_skip && !(pc->target && pc->target[0])) {
            int zseat = -1;
            if (pc->target_player_id && pc->target_player_id[0])
                zseat = rb_resolve_target_player(g, pc->target_player_id);
            if (zseat < 0 && pc->actor >= 0 && pc->actor <= 1)
                zseat = pc->actor;
            if (zseat < 0)
                zseat = g->active;
            RB_ZONE_IDS(pcz, g, zseat, rb_cstr(pc->zone));
            int selectable = 0;
            for (int zi = 0; zi < pcz_n && !selectable; zi++)
                if (choice_discard_pick_legal(pc, pcz[zi]))
                    selectable = 1;
            if (!selectable)
                SOAK_REFUSE("pending mandatory SelectCard with count=0, no target/skip, and no legal pick in zone='%s' (desc='%s' actor=%d)",
                            rb_cstr(pc->zone), rb_cstr(pc->description), pc->actor);
        }
    }
#undef SOAK_REFUSE
    (void)total;
    return 1;
}

/* ── Full visible-state hash (loop detection) ─────────────────────────────
 * A state that comes back unchanged is a cycle: if it repeats often inside a
 * window, the match is not progressing. It deliberately includes the zone
 * CONTENTS in order, not just their sizes -- a loop that shuffles one card
 * between zones without changing any count still moves the hash only if the
 * contents are hashed, and a loop that changes nothing at all is caught by
 * the counts alone. */
static uint64_t soak_state_hash(const GameState *g) {
    uint64_t h = 1469598103934665603ull;
#define SOAK_MIX(v) do { h ^= (uint64_t)(v); h *= 1099511628211ull; } while (0)
    SOAK_MIX(g->turn); SOAK_MIX(g->phase); SOAK_MIX(g->active);
    SOAK_MIX(g->first_attacker); SOAK_MIX(g->second_attacker);
    SOAK_MIX(g->winner);
    SOAK_MIX(g->player1_rps_choice); SOAK_MIX(g->player2_rps_choice);
    SOAK_MIX(g->rps_winner);
    SOAK_MIX(g->queue.n_entries); SOAK_MIX(g->queue.has_pending);
    SOAK_MIX(g->queue.pending.kind); SOAK_MIX(g->queue.pending.count);
    SoakZone z[SOAK_MAX_ZONES];
    int nz = soak_collect_zones(g, z, SOAK_MAX_ZONES);
    for (int i = 0; i < nz; i++) {
        SOAK_MIX(z[i].bag->n);
        for (int k = 0; k < z[i].bag->n; k++) SOAK_MIX(z[i].bag->v[k]);
    }
    for (int pl = 0; pl < 2; pl++) {
        const RbPlayer *P = &g->p[pl];
        SOAK_MIX(P->energy_active); SOAK_MIX(P->score); SOAK_MIX(P->life);
        for (int s = 0; s < RB_STAGE_SIZE; s++) {
            SOAK_MIX(P->stage[s] + 2);
            SOAK_MIX(P->stage_wait[s]);
        }
    }
#undef SOAK_MIX
    return h;
}

/* ── Deterministic pre-game: make `want_first` the first attacker ──────────
 * P1 plays Rock and P2 Scissors, so P1 wins RPS; the winner then picks
 * "Go first" when it IS the wanted seat and "Go second" otherwise. Returns 1
 * once g->first_attacker == want_first. */
static int soak_find_row(const RbMatchOption *rows, int n, int action_type) {
    for (int i = 0; i < n; i++)
        if (rows[i].kind == 0 && rows[i].action_type == action_type) return i;
    return -1;
}

static int soak_force_first_attacker(GameState *g, int want_first) {
    for (int guard = 0; guard < 32; guard++) {
        if (rb_match_finished(g)) return 0;
        RbMatchOption rows[RB_MATCH_MAX_OPTIONS];
        int n = rb_match_options(g, rows, RB_MATCH_MAX_OPTIONS);
        if (n <= 0) return 0;
        if (g->phase == RB_PHASE_RPS) {
            int seat = rb_match_decision_seat(g);
            int type = seat == 0 ? RB_SETUP_ACT_ROCK_CHOICE : RB_SETUP_ACT_SCISSORS_CHOICE;
            int idx = soak_find_row(rows, n, type);
            if (idx < 0 || !rb_match_choose(g, idx)) return 0;
        } else if (g->phase == RB_PHASE_OPENING) {
            int rps_winner = g->rps_winner == 2 ? 1 : 0;
            int type = rps_winner == want_first ? RB_SETUP_ACT_CHOOSE_FIRST_ATTACKER
                                                : RB_SETUP_ACT_CHOOSE_SECOND_ATTACKER;
            int idx = soak_find_row(rows, n, type);
            if (idx < 0 || !rb_match_choose(g, idx)) return 0;
            return g->first_attacker == want_first;
        } else {
            return g->first_attacker == want_first;
        }
    }
    return 0;
}

/* ── One soaked match ───────────────────────────────────────────────────── */
typedef struct {
    int steps;
    int turn;
    int winner;
    int phase;
    int max_hand;
    int max_queue;
} SoakStats;

static int soak_play_match(GameState *g, unsigned seed, int d0, int d1,
                           int want_first, int step_cap,
                           char *why, size_t whycap, SoakStats *st) {
    memset(st, 0, sizeof(*st));
    SoakCtx ctx;
    memset(&ctx, 0, sizeof(ctx));
    ctx.seed = seed;
    ctx.d0 = d0;
    ctx.d1 = d1;
    ctx.want_first = want_first;

    rb_seed(seed);
    /* stderr is unbuffered, so this line survives a crash and names the case
     * that was running; the ok: lines on stdout are flushed per match below
     * for the same reason. */
    fprintf(stderr, "[SOAK_CASE] seed=%u decks=%d/%d first=%d step_cap=%d\n",
            seed, d0, d1, want_first, step_cap);
    if (rb_match_start(g, s_deck_ids[d0], s_deck_n[d0],
                       s_deck_ids[d1], s_deck_n[d1]) != 0) {
        soak_fail(why, whycap, &ctx, g, "rb_match_start refused the deck pair");
        return 0;
    }
    ctx.expect_total = soak_total_cards(g);
    soak_snapshot_counts(g, ctx.start_counts);
    soak_snapshot_ids(g, &ctx);
    if (!soak_force_first_attacker(g, want_first)) {
        soak_fail(why, whycap, &ctx, g, "could not make seat %d the first attacker",
                  want_first);
        return 0;
    }

    uint64_t ring[SOAK_HASH_RING];
    int ring_n = 0;
    int steps = 0;
    while (!rb_match_finished(g)) {
        ctx.step = steps;
        if (steps >= step_cap) {
            soak_fail(why, whycap, &ctx, g, "no result within the step cap");
            soak_dump_census(g, &ctx);
            return 0;
        }
        if (!soak_check_state(g, &ctx, why, whycap)) {
            soak_dump_census(g, &ctx);
            return 0;
        }
        uint64_t h = soak_state_hash(g);
        int repeats = 0;
        int window = ring_n < SOAK_HASH_WINDOW ? ring_n : SOAK_HASH_WINDOW;
        for (int k = 0; k < window; k++) {
            int pos = (ring_n - 1 - k) % SOAK_HASH_RING;
            if (ring[pos] == h) repeats++;
        }
        if (repeats >= SOAK_REPEAT_LIMIT) {
            soak_fail(why, whycap, &ctx, g,
                      "state repeated %d times without progress", repeats);
            soak_dump_census(g, &ctx);
            return 0;
        }
        ring[ring_n % SOAK_HASH_RING] = h;
        ring_n++;
        if (g->p[0].hand.n > st->max_hand) st->max_hand = g->p[0].hand.n;
        if (g->p[1].hand.n > st->max_hand) st->max_hand = g->p[1].hand.n;
        if (g->queue.n_entries > st->max_queue) st->max_queue = g->queue.n_entries;
        if (!rb_match_ai_step(g)) {
            /* A step that just decided the match returns 0 by design
             * (rb_match_ai_step returns 0 once rb_match_finished), so only a
             * 0 while the match is still running is a stall. */
            if (rb_match_finished(g)) { steps++; break; }
            soak_fail(why, whycap, &ctx, g, "AI step made no progress");
            soak_dump_census(g, &ctx);
            return 0;
        }
        steps++;
#ifdef RB_HEAP_METER
        /* Is the heap growing WITHIN a match (per-action leak) or only between
           matches (retained per-match state, no GameState destructor)? */
        if (steps % 50 == 0)
            fprintf(stderr, "[HEAP_STEP] step=%d live=%zu peak=%zu\n",
                    steps, rb_heap_live_bytes(), rb_heap_peak_bytes());
#endif
        /* Optional (RB_SOAK_TRACK) card-history probe: keep the last few zone
         * memberships of every starting card id and dump the history of any id
         * that leaves every counted area. A card may legitimately sit in a
         * holding area (look pool) for a while, so the history -- not the single
         * transition -- is what says where it came from and whether it ever
         * was in two places at once. */
        if (getenv("RB_SOAK_TRACK")) {
            static unsigned prev_mask[RB_MAX_CARD_IDS];
            static unsigned hist_mask[RB_MAX_CARD_IDS][8];
            static int hist_step[RB_MAX_CARD_IDS][8];
            static int hist_n[RB_MAX_CARD_IDS];
            static int hist_pos[RB_MAX_CARD_IDS];
            SoakZone zt[SOAK_MAX_ZONES];
            int nzt = soak_collect_zones(g, zt, SOAK_MAX_ZONES);
            for (int i = 0; i < ctx.n_start_ids; i++) {
                int id = ctx.start_ids[i];
                unsigned mask = 0;
                for (int zi = 0; zi < nzt && zi < 31; zi++)
                    for (int k = 0; k < zt[zi].bag->n; k++)
                        if (zt[zi].bag->v[k] == id) mask |= 1u << zi;
                for (int pl = 0; pl < 2; pl++)
                    for (int s = 0; s < RB_STAGE_SIZE; s++)
                        if (g->p[pl].stage[s] == id) mask |= 1u << 31;
                if (mask == prev_mask[id]) continue;
                int slot = hist_pos[id] % 8;
                hist_mask[id][slot] = mask;
                hist_step[id][slot] = steps;
                hist_pos[id]++;
                if (hist_n[id] < 8) hist_n[id]++;
                prev_mask[id] = mask;
                if (mask == 0) {
                    fprintf(stderr, "[SOAK_TRACK] id=%d LEFT ALL ZONES at step=%d turn=%d phase=%s history:",
                            id, steps, g->turn, rb_phase_name(g->phase));
                    for (int h = hist_n[id] - 1; h >= 0; h--) {
                        int hs = (hist_pos[id] - 1 - h) % 8;
                        unsigned hm = hist_mask[id][hs];
                        fprintf(stderr, " s%d[", hist_step[id][hs]);
                        for (int zi = 0; zi < nzt && zi < 31; zi++)
                            if (hm & (1u << zi)) fprintf(stderr, "%s ", zt[zi].name);
                        if (hm & (1u << 31)) fprintf(stderr, "stage ");
                        fprintf(stderr, "]");
                    }
                    fprintf(stderr, "\n");
                }
            }
        }
        /* RB_SOAK_WATCH="id,id,..." prints every zone-mask transition of the
         * named card ids -- the per-card history when a specific id is under
         * suspicion (a duplicate, a vanish). */
        if (getenv("RB_SOAK_WATCH")) {
            static int watch_ids[64];
            static int n_watch = -1;
            static unsigned watch_prev[64];
            if (n_watch < 0) {
                const char *p = getenv("RB_SOAK_WATCH");
                n_watch = 0;
                while (p && *p && n_watch < 64) {
                    char *end = NULL;
                    long v = strtol(p, &end, 10);
                    if (end == p) break;
                    watch_ids[n_watch] = (int)v;
                    watch_prev[n_watch] = 0;
                    n_watch++;
                    p = end;
                    while (*p == ',' || *p == ' ') p++;
                }
            }
            SoakZone zw[SOAK_MAX_ZONES];
            int nzw = soak_collect_zones(g, zw, SOAK_MAX_ZONES);
            for (int w = 0; w < n_watch; w++) {
                int id = watch_ids[w];
                unsigned mask = 0;
                for (int zi = 0; zi < nzw && zi < 31; zi++)
                    for (int k = 0; k < zw[zi].bag->n; k++)
                        if (zw[zi].bag->v[k] == id) mask |= 1u << zi;
                for (int pl = 0; pl < 2; pl++)
                    for (int s = 0; s < RB_STAGE_SIZE; s++)
                        if (g->p[pl].stage[s] == id) mask |= 1u << 31;
                if (mask == watch_prev[w]) continue;
                watch_prev[w] = mask;
                fprintf(stderr, "[SOAK_WATCH] id=%d step=%d turn=%d phase=%s zones:",
                        id, steps, g->turn, rb_phase_name(g->phase));
                for (int zi = 0; zi < nzw && zi < 31; zi++)
                    if (mask & (1u << zi)) fprintf(stderr, " %s", zw[zi].name);
                if (mask & (1u << 31)) fprintf(stderr, " stage");
                if (mask == 0) fprintf(stderr, " (none)");
                fprintf(stderr, "\n");
            }
        }
    }
    ctx.step = steps;
    if (!soak_check_state(g, &ctx, why, whycap)) {
        soak_dump_census(g, &ctx);
        return 0;
    }
    if (g->phase == RB_PHASE_DONE && g->winner == -1) {
        soak_fail(why, whycap, &ctx, g, "phase DONE with no winner");
        return 0;
    }
    st->steps = steps;
    st->turn = g->turn;
    st->winner = g->winner;
    st->phase = g->phase;
    return 1;
}

/* ── Test cases ─────────────────────────────────────────────────────────── */

/* Case 1 (premise) -- every baked Dreamcast deck resolves and yields a legal
 * main deck. A failure here means the Dreamcast build cannot start a match at
 * all with that deck, which is what "the deck-select build could not start a
 * match" looked like before. */
static void test_dc_decks_resolve(void) {
    for (int d = 0; d < DC_NUM_DECKS; d++) {
        int n = soak_build_dc_deck(d, s_deck_ids[d], SOAK_DECK_CAP);
        char msg[160];
        snprintf(msg, sizeof(msg),
                 "Dreamcast deck %d resolves and builds (%d main cards)", d, n);
        CHECK(n > 0, msg);
        s_deck_n[d] = n > 0 ? n : 0;
        /* The 72-entry list is 60 main + 12 energy; the shell drops the energy
         * entries, and the game's main deck limit is RB_MAX_DECK. */
        snprintf(msg, sizeof(msg), "Dreamcast deck %d has %d main cards", d, RB_MAX_DECK);
        CHECK(n == RB_MAX_DECK, msg);
    }
}

/* One planned case, executed by soak_run_case. */
typedef struct {
    int d0, d1, first;
} SoakCase;

static int soak_run_case(TestGame *tg, unsigned seed, const SoakCase *c,
                         int step_cap, long *total_steps, int *max_steps) {
    test_game_new(tg);
    rb_card_copy_pool_reset();
    char why[768];
    SoakStats st;
    int ok = soak_play_match(&tg->state, seed, c->d0, c->d1, c->first, step_cap,
                             why, sizeof(why), &st);
    /* Release this match's heap trees before the next test_game_new memsets
       tg->state (Task 1A: flat heap across all 32 matches). */
    rb_game_destroy(&tg->state);
    if (!ok) {
        fprintf(stderr, "FAIL: soak match %s\n", why);
        failures++;
        return 0;
    }
    *total_steps += st.steps;
    if (st.steps > *max_steps) *max_steps = st.steps;
    printf("ok: soak seed=%u decks=%d/%d first=%d steps=%d turn=%d winner=%d phase=%s\n",
           seed, c->d0, c->d1, c->first, st.steps, st.turn, st.winner,
           rb_phase_name(st.phase));
#ifdef RB_HEAP_METER
    /* Growth attribution (RB_HEAP_METER only): heap live/peak next to the
       once-only ability cache's populated slot count. Linear heap growth with
       a SATURATED cache would be a leak; growing together is the cache. */
    fprintf(stderr, "[HEAP_MATCH] seed=%u decks=%d/%d first=%d live=%zu peak=%zu cache_slots=%d\n",
            seed, c->d0, c->d1, c->first, rb_heap_live_bytes(), rb_heap_peak_bytes(),
            rb_ability_ref_cache_size());
#endif
    fflush(stdout);
    return 1;
}

/* Case 2 -- the soak proper: every ordered deck pair, both first-attacker
 * seats, over RB_SOAK_SEEDS seeds.
 *
 * RB_SOAK_PLAN="d0:d1:first,d0:d1:first,..." runs exactly those cases in that
 * order instead of the matrix: the minimiser for a failure that depends on
 * what earlier matches left behind (the case alone passes, the sequence
 * crashes). RB_SOAK_ONLY="d0:d1:first" is the one-case form. */
static void test_match_soak(void) {
    unsigned base_seed = 0x50AC0001u;
    const char *env;
    if ((env = getenv("RB_SOAK_SEED")) != NULL) base_seed = (unsigned)strtoul(env, NULL, 0);
    int n_seeds = 1;
    if ((env = getenv("RB_SOAK_SEEDS")) != NULL) n_seeds = atoi(env);
    int step_cap = SOAK_STEP_CAP;
    if ((env = getenv("RB_SOAK_STEP_CAP")) != NULL) step_cap = atoi(env);
    if (n_seeds < 0) n_seeds = 0;

    int only_d0 = -1, only_d1 = -1, only_first = -1;
    if ((env = getenv("RB_SOAK_ONLY")) != NULL)
        sscanf(env, "%d:%d:%d", &only_d0, &only_d1, &only_first);

    static SoakCase plan[256];
    int n_plan = 0;
    if ((env = getenv("RB_SOAK_PLAN")) != NULL) {
        const char *p = env;
        while (*p && n_plan < 256) {
            int d0, d1, first, used = 0;
            if (sscanf(p, "%d:%d:%d%n", &d0, &d1, &first, &used) != 3) break;
            plan[n_plan].d0 = d0; plan[n_plan].d1 = d1; plan[n_plan].first = first;
            n_plan++;
            p += used;
            if (*p == ',') p++;
        }
    }

    static TestGame tg;
    test_game_new(&tg); /* N1/N3b: initialiser visible in THIS function, not only in soak_run_case */
    int matches = 0, failed = 0;
    long total_steps = 0;
    int max_steps = 0;
    for (int s = 0; s < n_seeds; s++) {
        unsigned seed = base_seed + (unsigned)s * 2654435761u;
        if (n_plan > 0) {
            for (int i = 0; i < n_plan; i++) {
                matches++;
                if (!soak_run_case(&tg, seed, &plan[i], step_cap, &total_steps, &max_steps))
                    failed++;
            }
            continue;
        }
        for (int d0 = 0; d0 < DC_NUM_DECKS; d0++) {
            if (only_d0 >= 0 && d0 != only_d0) continue;
            for (int d1 = 0; d1 < DC_NUM_DECKS; d1++) {
                if (only_d1 >= 0 && d1 != only_d1) continue;
                for (int first = 0; first < 2; first++) {
                    if (only_first >= 0 && first != only_first) continue;
                    SoakCase c = { d0, d1, first };
                    matches++;
                    if (!soak_run_case(&tg, seed, &c, step_cap, &total_steps, &max_steps))
                        failed++;
                }
            }
        }
    }
    printf("soak: %d matches, %d failed, avg steps %.1f, max steps %d\n",
           matches, failed, matches ? (double)total_steps / (double)matches : 0.0,
           max_steps);
    CHECK(failed == 0, "every soaked match finished cleanly");
}

/* Named regression cases: a match that once failed is pinned here exactly
 * (seed, deck pair, first attacker) so the fix cannot silently rot.
 * Filled in as soak failures are minimised and fixed. */
typedef struct {
    unsigned seed;
    int d0, d1, first;
    const char *what;
} SoakRegressionCase;

static const SoakRegressionCase k_regression_cases[] = {
    { 3816270608u, 1, 0, 1,
      "stage_wait follows its member across a formation change (empty slot keeps wait=1)" },
};

static void test_named_regressions(void) {
    static TestGame tg;
    size_t n = sizeof(k_regression_cases) / sizeof(k_regression_cases[0]);
    for (size_t i = 0; i < n; i++) {
        const SoakRegressionCase *c = &k_regression_cases[i];
        test_game_new(&tg);
        rb_card_copy_pool_reset();
        char why[768];
        SoakStats st;
        int ok = soak_play_match(&tg.state, c->seed, c->d0, c->d1, c->first,
                                 SOAK_STEP_CAP, why, sizeof(why), &st);
        rb_game_destroy(&tg.state);
        char msg[256];
        snprintf(msg, sizeof(msg), "regression: %s", c->what);
        if (!ok) fprintf(stderr, "FAIL: %s -- %s\n", msg, why);
        CHECK(ok, msg);
    }
}

int main(void) {
#ifdef RB_HEAP_METER
    rb_heap_meter_reset();
#endif
    if (rb_load("src") != 0) {
        fprintf(stderr, "FAIL: database load\n");
        return 1;
    }
    rb_card_copy_pool_reset();
    test_output_utf8_init();
    test_dc_decks_resolve();
    rb_card_copy_pool_reset();
    test_match_soak();
    rb_card_copy_pool_reset();
    test_named_regressions();
#ifdef RB_HEAP_METER
    /* RB_HEAP_METER only (see src/core/alloc.c): the rb_malloc high-water of
       load + 32 soaked matches + the named regressions. Lower bound -- direct
       libc allocations are not counted. */
    fprintf(stderr, "[HEAP_PEAK] live=%zu peak=%zu\n",
            rb_heap_live_bytes(), rb_heap_peak_bytes());
#endif
    rb_unload();
    if (failures) {
        fprintf(stderr, "FAILED: %d soak check(s)\n", failures);
        return 1;
    }
    printf("ALL MATCH SOAK CHECKS PASSED\n");
    return 0;
}

/* ── Crash reporter ───────────────────────────────────────────────────────
 * This toolchain has no gdb, no ASan/UBSan and no valgrind (checked: -lasan
 * and -lubsan are absent, execinfo.h is absent, valgrind is not installed).
 * A soak that dies on a signal would therefore emit no verdict and no site.
 * A vectored exception handler is the one mechanism that IS available: it
 * runs before the runtime tears the process down, and it can print the
 * faulting module offset plus the stack's return addresses. Feed an offset
 * (plus the image's preferred base, 0x100400000 here) to:
 *     addr2line -e rb_engine_t_match_soak.exe -f -C 0x<base+off>
 * The handler only reports and lets the exception continue, so it changes
 * no behaviour.
 *
 * Included at the END of the file on purpose: windows.h defines macros
 * (min/max, interface, small...) that would corrupt the engine headers above
 * if it were included first. */
#if defined(_WIN32) || defined(__CYGWIN__)
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>

static LONG WINAPI soak_crash_filter(EXCEPTION_POINTERS *ep) {
    DWORD code = ep->ExceptionRecord->ExceptionCode;
    int always = getenv("RB_SOAK_CRASH") != NULL;
    if (!always &&
        code != EXCEPTION_ACCESS_VIOLATION && code != EXCEPTION_STACK_OVERFLOW &&
        code != EXCEPTION_ILLEGAL_INSTRUCTION && code != EXCEPTION_INT_DIVIDE_BY_ZERO &&
        code != EXCEPTION_PRIV_INSTRUCTION && code != (DWORD)0x80000001 /* guard */ &&
        code != (DWORD)0xC0000409 /* stack buffer overrun */)
        return EXCEPTION_CONTINUE_SEARCH;
    uintptr_t base = (uintptr_t)GetModuleHandleA(NULL);
    uintptr_t addr = (uintptr_t)ep->ExceptionRecord->ExceptionAddress;
    CONTEXT *c = ep->ContextRecord;
    fprintf(stderr, "[SOAK_CRASH] code=0x%08lx module_off=0x%lx rip_off=0x%lx rsp=%p\n",
            (unsigned long)code, (unsigned long)(addr - base),
            (unsigned long)((uintptr_t)c->Rip - base), (void *)c->Rsp);
    if (!always && code != EXCEPTION_ACCESS_VIOLATION && code != (DWORD)0xC0000409)
        return EXCEPTION_CONTINUE_SEARCH;
    /* Walk the stack for words pointing into this module (return addresses).
     * Only pages that VirtualQuery says are committed and readable are read,
     * so a stack overflow cannot turn the report into a second fault. */
    const uintptr_t *sp = (const uintptr_t *)c->Rsp;
    for (int i = 0; i < 256; i++) {
        const uintptr_t *slot = sp + i;
        MEMORY_BASIC_INFORMATION mbi;
        if (!VirtualQuery(slot, &mbi, sizeof(mbi)) || mbi.State != MEM_COMMIT ||
            (mbi.Protect & (PAGE_NOACCESS | PAGE_GUARD)))
            break;
        uintptr_t v = *slot;
        if (v >= base && v < base + 0x800000)
            fprintf(stderr, "[SOAK_CRASH]   stack[%d]_off=0x%lx\n",
                    i, (unsigned long)(v - base));
    }
    fflush(stderr);
    return EXCEPTION_CONTINUE_SEARCH;
}

__attribute__((constructor))
static void soak_install_crash_filter(void) {
    AddVectoredExceptionHandler(1, soak_crash_filter);
}
#endif
