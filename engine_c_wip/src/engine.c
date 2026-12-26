#include "rabuka.h"
#include <stdlib.h>
#include <string.h>
#include <stdio.h>

/* cost.c's "the optional cost resolved as a skip" latch. It mirrors Rust's
   `entry.optional_cost_result == Some(false)` + the `optional_cost_skip_gate`
   POST_COST gate (engine/src/ability/gates.rs:195-213), which stops the
   resolution BEFORE the ability's effect. Declared here rather than in
   include/rabuka.h because the value is only meaningful to the resolver loop
   that just paid the cost. */
int rb_cost_optional_skipped(void);
/* ability_queue.c:944 -- entry.pending_actions.extend (Rust queue.rs:521).
   Declared here like the latch above; it is consumed by the park block below. */
void rb_queue_extend_pending_actions(GameState *g, AbilityEffect *const *actions, int count);
/* ability_queue.c -- mark the just-extended tail as already run by the
   continuation walk (see the park block below). */
void rb_queue_mark_pending_ran_from(GameState *g, int from);
/* core/zones.c:185 -- zones::check_effect_position, the activation_position gate. */
int rb_check_effect_position(const char *effect_pos, int card_position);
/* core/zones.c:1051 -- Player::remove_member_from_stage_with_recycling. Not in
   include/rabuka.h, so the baton branch below declares it like the latch above. */
int rb_player_remove_member_from_stage_with_recycling(GameState *g, int pl, int index);

/* Deterministic deck order for the parity dump (docs/PARITY_HARNESS_DESIGN.md
   §7). The Rust and C engines do NOT share an RNG, so a dump can only compare
   them by feeding both the same deck order: when this is on, game setup keeps
   the caller's order instead of shuffling. Off by default -- production always
   shuffles. */
static int s_deterministic_deck_order = 0;
void rb_set_deterministic_deck_order(int on) { s_deterministic_deck_order = on ? 1 : 0; }
int rb_deterministic_deck_order(void) { return s_deterministic_deck_order; }

/* ── Detached debut ability trees: match-boundary retirement ──
   When a debut ability's inline cost opens a prompt (rb_play_member_ex), its
   decoded cost/effect trees cannot be released immediately: the queue parks
   raw continuation pointers (g->queue.deferred / resume_eff) into them until
   the answer walks them. Releasing on the next 登場 was measured to SEGFAULT
   tests/test_baton_touch.c, so the trees are detached from the stack Ability
   and parked here instead of being freed mid-match. rb_game_destroy releases
   them AFTER all GameState-owned trees, with the same alias-containment checks
   used for g->queue.deferred, so no continuation is ever dangling and a
   32-match soak no longer grows ~62 KB/match of unreachable effect trees.

   Static (not in GameState) so it costs no GameState bytes: 48 pointers,
   cleared at every rb_game_destroy. Measured 536 detach events over 32
   match_soak matches (~17/match), so 48 slots leaves headroom. */
#define RB_MAX_DETACHED_TREES 48
static AbilityEffect *s_detached_trees[RB_MAX_DETACHED_TREES];
static int s_detached_n = 0;

void rb_detached_trees_track(AbilityEffect *e) {
    if (!e) return;
    for (int i = 0; i < s_detached_n; i++)
        if (s_detached_trees[i] == e) return;
    if (s_detached_n < RB_MAX_DETACHED_TREES)
        s_detached_trees[s_detached_n++] = e;
    /* Ring full: leave this one unreached rather than free a tree that a
       still-open prompt might walk. rb_game_destroy clears the ring. */
}

int rb_detached_trees_snapshot(const AbilityEffect **out, int cap) {
    int n = s_detached_n < cap ? s_detached_n : cap;
    for (int i = 0; i < n; i++) out[i] = s_detached_trees[i];
    return n;
}

void rb_detached_trees_clear(void) {
    s_detached_n = 0;
    memset(s_detached_trees, 0, sizeof(s_detached_trees));
}

/* ───────────────────────────── RNG ───────────────────────────── */
static uint32_t rng_state = 0;
void rb_seed(uint32_t s) { rng_state = s; }
uint32_t rb_rand(void) {
    uint32_t x = rng_state ? rng_state : 1u;
    x ^= x << 13; x ^= x >> 17; x ^= x << 5;
    rng_state = x; return x;
}
uint32_t rb_rng_checkpoint(void) { return rng_state; }
void rb_rng_restore(uint32_t state) { rb_seed(state); }
size_t rb_rand_range(size_t max) { return max ? (size_t)rb_rand() % max : 0; }
static int rng_range(int n) { return n > 0 ? (int)rb_rand_range((size_t)n) : 0; }
RbLcg rb_lcg_new(uint64_t seed) {
    RbLcg rng = { seed };
    return rng;
}
uint64_t rb_lcg_next_u64(RbLcg *rng) {
    rng->state = rng->state * UINT64_C(6364136223846793005) + UINT64_C(1442695040888963407);
    return rng->state;
}
size_t rb_lcg_range(RbLcg *rng, size_t n) {
    return n ? (size_t)((rb_lcg_next_u64(rng) >> 33) % (uint64_t)n) : 0;
}

/* ───────────────────────────── bag helpers ───────────────────────────── */
/* ── RAM capacity peaks (audit facility) ───────────────────────────────────
   rb_mem_note_peaks is called at choke points (the ability-queue drain loop,
   see src/ability/ability_queue.c) and records the largest occupancy each
   fixed-capacity GameState array reached. With RB_MEM_STATS set, one line per
   process is printed at exit; otherwise the only cost is a few compares.
   These numbers are what the capacity constants in rabuka.h are sized from:
   a cap must be a measured peak with headroom, never a guess. */
typedef struct {
    int snapshots, temp_effects, prohibition, prohibition_effects;
    int ability_invalidations, replacement_effects, delayed_gained;
    int batch_triggered_keys, gained_slots, gained_per, activated, need_heart_map;
    int mod_trace, nhm_union;
    int prohibition_len, prohibition_effects_len;
    /* Queue storage: largest per-entry lists and the active choice's lists. */
    int q_depth;
    int q_sel_cards, q_trig_moved, q_trig_appeared, q_pending_actions;
    int pend_filtered, pend_characters, pend_heart_options, pend_auto, pend_cost_values;
    int q_uses, q_deferred_costs, q_choice_options, q_repeat_actions;
    int pend_desc_len, pend_desc_en_len, pend_desc_ja_len;
    int prohibition_distinct, prohibition_effects_distinct;
    /* Per-role RbBag high-water. RB_MAX_ZONE is the shared 512 bound; these
       say what the corpus actually puts in each zone. */
    int bag_hand, bag_deck, bag_under, bag_energy, bag_energy_deck;
    int bag_live, bag_success, bag_discard, bag_resolution, bag_exclusion;
    int bag_last_res;
    /* Other arrays sized by RB_MAX_ZONE. */
    int zone_resolution_owners, zone_resume_yell, zone_cannot_active;
    int zone_revealed_cost, zone_paid_cost, zone_appearance;
} RbMemPeaks;
static RbMemPeaks s_peaks;
static void peak(int *slot, int v) { if (v > *slot) *slot = v; }
static void peak_bag(int *slot, const RbBag *b) { peak(slot, b->n); }

void rb_mem_note_peaks(const GameState *g) {
    if (!g) return;
    peak(&s_peaks.snapshots, g->n_snapshots);
    peak(&s_peaks.temp_effects, g->n_temp_effects);
    peak(&s_peaks.prohibition, g->n_prohibition);
    peak(&s_peaks.prohibition_effects, g->n_prohibition_effects);
    peak(&s_peaks.ability_invalidations, g->n_ability_invalidations);
    peak(&s_peaks.replacement_effects, g->n_replacement_effects);
    peak(&s_peaks.delayed_gained, g->n_delayed_gained_effects);
    peak(&s_peaks.batch_triggered_keys, g->n_batch_triggered_keys);
    peak(&s_peaks.activated, g->n_cards_activated_this_turn);
    int used = 0, per = 0;
    for (size_t i = 0; i < sizeof(g->gained_card_ids) / sizeof(g->gained_card_ids[0]); i++) {
        if (g->gained_card_ids[i] == -1) continue;
        used++;
        if (g->gained_card_n[i] > per) per = g->gained_card_n[i];
    }
    peak(&s_peaks.gained_slots, used);
    peak(&s_peaks.gained_per, per);
    peak(&s_peaks.q_depth, g->queue.n_entries);
    for (int i = 0; i < g->queue.n_entries && i < RB_QUEUE_DEPTH; i++) {
        const RbQueueEntry *e = &g->queue.entries[i];
        peak(&s_peaks.q_sel_cards, e->n_sel_cards);
        peak(&s_peaks.q_trig_moved, e->n_trigger_moved_cards);
        peak(&s_peaks.q_trig_appeared, e->n_trigger_appeared_cards);
        peak(&s_peaks.q_pending_actions, e->pending_actions_n);
    }
    peak(&s_peaks.pend_filtered, g->queue.pending.n_filtered_indices);
    peak(&s_peaks.pend_characters, g->queue.pending.n_characters);
    peak(&s_peaks.pend_heart_options, g->queue.pending.n_heart_options);
    peak(&s_peaks.pend_auto, g->queue.pending.n_auto_options);
    peak(&s_peaks.pend_cost_values, g->queue.pending.n_cost_values);
    peak(&s_peaks.q_uses, g->queue.n_uses);
    peak(&s_peaks.q_deferred_costs, g->queue.n_pending_deferred_costs);
    peak(&s_peaks.q_choice_options, g->queue.choice_options_n);
    peak(&s_peaks.q_repeat_actions, g->queue.pending_repeat_actions_n);
    peak(&s_peaks.pend_desc_len, (int)strlen(g->queue.pending.description));
    peak(&s_peaks.pend_desc_en_len, (int)strlen(g->queue.pending.description_en));
    peak(&s_peaks.pend_desc_ja_len, (int)strlen(g->queue.pending.description_ja));
    /* Sparse modifier-map occupancy: the capacity constants (64 slots) were
       sized from these peaks, so keep measuring them. */
    peak(&s_peaks.need_heart_map, g->mods.need_heart.n);
    peak(&s_peaks.mod_trace, g->mods.n_trace);
    peak(&s_peaks.nhm_union, g->perf_need_heart_union.n);
    for (int i = 0; i < g->n_prohibition && i < 64; i++)
        peak(&s_peaks.prohibition_len, (int)strlen(g->prohibition[i]));
    for (int i = 0; i < g->n_prohibition_effects && i < 64; i++)
        peak(&s_peaks.prohibition_effects_len, (int)strlen(g->prohibition_effects[i]));
    /* Distinct entries: exact duplicates are semantically redundant (readers
       scan for matches), so distinct-vs-total says whether dedupe can shrink
       the COUNT, which is the dimension measured FULL. O(64^2), only here. */
    {
        int distinct = 0;
        for (int i = 0; i < g->n_prohibition && i < 64; i++) {
            int dup = 0;
            for (int j = 0; j < i; j++)
                if (!strcmp(g->prohibition[i], g->prohibition[j])) { dup = 1; break; }
            if (!dup) distinct++;
        }
        peak(&s_peaks.prohibition_distinct, distinct);
        distinct = 0;
        for (int i = 0; i < g->n_prohibition_effects && i < 64; i++) {
            int dup = 0;
            for (int j = 0; j < i; j++)
                if (!strcmp(g->prohibition_effects[i], g->prohibition_effects[j])) { dup = 1; break; }
            if (!dup) distinct++;
        }
        peak(&s_peaks.prohibition_effects_distinct, distinct);
    }
    for (int pl = 0; pl < 2; pl++) {
        const RbPlayer *P = &g->p[pl];
        peak_bag(&s_peaks.bag_hand, &P->hand);
        peak_bag(&s_peaks.bag_deck, &P->deck);
        for (int a = 0; a < RB_STAGE_SIZE; a++) peak_bag(&s_peaks.bag_under, &P->under_cards[a]);
        peak_bag(&s_peaks.bag_energy, &P->energy);
        peak_bag(&s_peaks.bag_energy_deck, &P->energy_deck);
        peak_bag(&s_peaks.bag_live, &P->live);
        peak_bag(&s_peaks.bag_success, &P->success);
        peak_bag(&s_peaks.bag_discard, &P->discard);
    }
    peak_bag(&s_peaks.bag_resolution, &g->resolution);
    peak_bag(&s_peaks.bag_exclusion, &g->exclusion_zone);
    peak_bag(&s_peaks.bag_last_res, &g->last_resolution_cards_p1);
    peak_bag(&s_peaks.bag_last_res, &g->last_resolution_cards_p2);
    peak(&s_peaks.zone_resolution_owners, g->n_resolution_owners);
    peak(&s_peaks.zone_resume_yell, g->performance_resume_n_yell_cards);
    peak(&s_peaks.zone_cannot_active, g->n_cannot_active_cards);
    peak(&s_peaks.zone_revealed_cost, g->n_revealed_cost_cards);
    peak(&s_peaks.zone_paid_cost, g->n_cards_paid_cost_this_turn);
    peak(&s_peaks.zone_appearance, g->n_card_appearance_source);
}

__attribute__((destructor)) static void rb_mem_report(void) {
    if (!getenv("RB_MEM_STATS")) return;
    fprintf(stderr, "[MEM_PEAK] snapshots=%d temp_effects=%d prohibition=%d "
            "prohibition_effects=%d invalidations=%d replacements=%d "
            "delayed=%d batch_keys=%d gained_slots=%d gained_per=%d activated=%d "
            "need_heart_map=%d mod_trace=%d nhm_union=%d "
            "prohibition_len=%d prohibition_effects_len=%d "
            "prohibition_distinct=%d prohibition_effects_distinct=%d\n",
            s_peaks.snapshots, s_peaks.temp_effects, s_peaks.prohibition,
            s_peaks.prohibition_effects, s_peaks.ability_invalidations,
            s_peaks.replacement_effects, s_peaks.delayed_gained,
            s_peaks.batch_triggered_keys, s_peaks.gained_slots,
            s_peaks.gained_per, s_peaks.activated, s_peaks.need_heart_map,
            s_peaks.mod_trace, s_peaks.nhm_union, s_peaks.prohibition_len,
            s_peaks.prohibition_effects_len, s_peaks.prohibition_distinct,
            s_peaks.prohibition_effects_distinct);
    fprintf(stderr, "[MEM_PEAK_ZONE] bag_hand=%d bag_deck=%d bag_under=%d "
            "bag_energy=%d bag_energy_deck=%d bag_live=%d bag_success=%d "
            "bag_discard=%d bag_resolution=%d bag_exclusion=%d bag_last_res=%d "
            "res_owners=%d resume_yell=%d cannot_active=%d revealed_cost=%d "
            "paid_cost=%d appearance=%d\n",
            s_peaks.bag_hand, s_peaks.bag_deck, s_peaks.bag_under,
            s_peaks.bag_energy, s_peaks.bag_energy_deck, s_peaks.bag_live,
            s_peaks.bag_success, s_peaks.bag_discard, s_peaks.bag_resolution,
            s_peaks.bag_exclusion, s_peaks.bag_last_res,
            s_peaks.zone_resolution_owners, s_peaks.zone_resume_yell,
            s_peaks.zone_cannot_active, s_peaks.zone_revealed_cost,
            s_peaks.zone_paid_cost, s_peaks.zone_appearance);
    fprintf(stderr, "[MEM_PEAK_QUEUE] depth=%d sel_cards=%d trig_moved=%d "
            "trig_appeared=%d pending_actions=%d pend_filtered=%d "
            "pend_characters=%d pend_heart_options=%d pend_auto=%d "
            "pend_cost_values=%d uses=%d deferred_costs=%d choice_options=%d "
            "repeat_actions=%d desc_len=%d desc_en_len=%d desc_ja_len=%d\n",
            s_peaks.q_depth, s_peaks.q_sel_cards, s_peaks.q_trig_moved, s_peaks.q_trig_appeared,
            s_peaks.q_pending_actions, s_peaks.pend_filtered,
            s_peaks.pend_characters, s_peaks.pend_heart_options,
            s_peaks.pend_auto, s_peaks.pend_cost_values, s_peaks.q_uses,
            s_peaks.q_deferred_costs, s_peaks.q_choice_options,
            s_peaks.q_repeat_actions, s_peaks.pend_desc_len,
            s_peaks.pend_desc_en_len, s_peaks.pend_desc_ja_len);
}
static void bag_push(RbBag *b, int c) { if (b->n < RB_MAX_ZONE) b->cards[b->n++] = c; }
static int  bag_remove_at(RbBag *b, int i) {
    if (i < 0 || i >= b->n) return -1;
    int c = b->cards[i];
    for (int k = i; k < b->n - 1; k++) b->cards[k] = b->cards[k + 1];
    b->n--; return c;
}

void rb_shuffle(int16_t *a, int n) {
    for (int i = n - 1; i > 0; i--) {
        int j = rng_range(i + 1);
        int16_t t = a[i]; a[i] = a[j]; a[j] = t;
    }
}

/* map a wire zone name to an enum; returns 1 on success.
 *
 * RbZone (include/rabuka.h) has NO top/bottom distinction on the deck and NO
 * energy-deck value at all, so this function CANNOT name two spellings the
 * corpus actually uses:
 *
 *   deck_bottom   util.rs:2433-2436 `Zone::DeckBottom` -> main_deck.cards.push
 *   energy_deck   util.rs:2441-2444 `Zone::EnergyDeck`  -> energy_deck.cards.push
 *
 * Both used to be folded onto a representable value — deck_bottom onto
 * RB_ZONE_DECK, which silently claims "top" for a bottom insert — and that is
 * what draw.c:66-77's comment is about. They now return 0 (unresolvable by
 * this enum) rather than lie, and the two callers that genuinely must tell
 * them apart own a dedicated string-keyed arm each, which is where Rust's own
 * dispatch point lives:
 *
 *   util.c  rb_place_card_in_zone  (util.rs:2394)  — dedicated deck / deck_top /
 *                                            deck_bottom / energy_deck arms
 *   draw.c  draw_place_in_zone_g   (util.rs:2330)  — same, before this is called
 *
 * Rust draws the same distinction from its richer Zone enum (util.rs:2426-2444
 * arms on Deck | DeckTop | DeckBottom | Energy | EnergyDeck separately), so this
 * is a faithful restriction of the same rule set to a narrower enum, not a
 * behaviour change. Rust's remove_card_from_zone agrees that these spellings are
 * NOT the main deck (util.c's copy of that rule is quoted in place above).
 *
 * energy_deck is deliberately NOT mapped to RB_ZONE_ENERGY: the energy deck and
 * the energy zone are different bags, and mapping one onto the other would turn
 * a correct "unresolvable" into a wrong placement. Both corpus spellings are
 * therefore handled by their real handler before this function is consulted.
 *
 * ── The shared vocabulary now comes from ONE table ────────────────────────────
 * This used to be a second, hand-rolled `if` chain listing the spellings. Two
 * wire tables for one enum is how `deck_bottom` ended up silently folded onto
 * RB_ZONE_DECK in one of them and honestly refused in the other. The shared
 * rows are now delegated to rb_zone_id_from_str (data.c:925), which is the
 * faithful port of Rust's `Zone::from_str` (engine/src/ability/enums.rs:89-122)
 * and is the ONLY table in the tree that knows RB_ZONEID_DECK_BOTTOM and
 * RB_ZONEID_ENERGY_DECK. So the two cannot drift again: if a spelling is added
 * to Rust's Zone, adding it to data.c's table adds it here.
 *
 * The narrowing RbZoneId -> RbZone is DELIBERATE and is spelled out below
 * rather than inherited from modifiers.c's rb_zone_from_zone_id
 * (modifiers.c:400-420), because THAT one folds
 *
 *     RB_ZONEID_DECK_BOTTOM -> RB_ZONE_DECK      (claims "top" for a bottom insert)
 *     RB_ZONEID_ENERGY_DECK -> RB_ZONE_ENERGY    (moves cards between two bags)
 *
 * and both of those are wrong placements. Here they fall through to the honest
 * `return 0` instead. `RB_ZONEID_ENERGY_DECK` IS the dedicated energy-deck
 * value the deck-vs-zone distinction needs; it simply has no RbZone partner,
 * and the three callers that must tell the two apart own a dedicated
 * string-keyed arm each, which is where Rust's own dispatch point lives:
 *
 *   util.c  rb_place_card_in_zone  (util.rs:2394)  — deck / deck_top /
 *                                            deck_bottom / energy_deck arms
 *   draw.c  draw_place_in_zone_g   (util.rs:2330)  — same, before this is called
 *   util.c  zone_bag / rb_zone_cards (util.rs:2073) — deck_top/deck_bottom fold
 *                                            onto main_deck there, and
 *                                            energy_deck is `_ => &[]`
 *
 * XREQ for util.c's owner: the three dedicated string arms above are the same
 * rule set written out three times, and util.c:1022 / util.c:898 / util.c:1160
 * are where they can collapse onto rb_zone_id_from_str. util.c and draw.c are
 * not this file's, so nothing is re-pointed here.
 *
 * NOT DERIVED from rb_zone_id_from_str, kept as a C-only tail below: "live",
 * "success", "success_zone", "center", "left" and "right" are spellings the C
 * wire vocabulary carries that Rust's `Zone::from_str` does not list. They are
 * resolvable here today and dropping them would silently re-route those
 * destinations to the caller's hand fallback (draw.c:92-95). Keeping them is
 * the pre-existing behaviour and is NOT a Rust claim.
 *
 * RESIDUE (2026-10-03, checklist I7): the behaviour above is correct and both
 * arms are in place; three COMMENTS in files this task does not own still
 * describe the OLD, lying table and now contradict it:
 *   src/ability/effects/draw.c:65-74  "rb_zone_of_str (engine.c:60) collapses
 *     deck_bottom onto RB_ZONE_DECK and has no energy_deck arm at all"
 *   src/ability/effects/draw.c:66     "engine.c:60" (the table moved to :126)
 *   src/core/modifiers.c:610          "rb_zone_of_str must NOT be used here"
 * The CODE in draw.c is right and needs no change — the dedicated string arms at
 * draw.c:77 and :84 are still load-bearing, and now for the OPPOSITE reason:
 * with rb_zone_of_str returning 0 for both spellings, reaching rb_zone_of_str at
 * all would send them to the hand catch-all. Only the prose is stale.
 *
 * RESIDUE (rb_turn): confirmed a thin headless driver over rb_advance_phase with
 * no second turn machine left. What remains, all deliberate and all documented
 * at :1475-1494: the 256-step guard, the `-1` skip answer drain, and the fact
 * that `rb_game_init` now stops at RB_PHASE_RPS (so the CLI batch mode plays an
 * empty game until a host policy exists over rb_generate_action_candidates).
 * Nothing here reintroduces turn state. */
int rb_zone_of_str(const char *s, RbZone *out) {
    if (!s || !out) return 0;
    /* Shared rows — see the table note above. */
    switch (rb_zone_id_from_str(s)) {
        case RB_ZONEID_HAND:               *out = RB_ZONE_HAND; return 1;
        case RB_ZONEID_DECK:               *out = RB_ZONE_DECK; return 1;
        /* util.rs:2426-2436 — DeckTop inserts at `idx` (default 0 = top) and
           DeckBottom pushes at the end. RB_ZONE_DECK is the caller's top insert
           (draw.c:101-108), which is DeckTop's rule, so folding DeckTop onto it
           is exact. DeckBottom has NO RbZone partner and is refused below. */
        case RB_ZONEID_DECK_TOP:           *out = RB_ZONE_DECK; return 1;
        case RB_ZONEID_DECK_BOTTOM:        return 0;
        case RB_ZONEID_ENERGY_DECK:        return 0;
        case RB_ZONEID_STAGE:
        case RB_ZONEID_UNDER_MEMBER:
        case RB_ZONEID_SAME_AREA:
        case RB_ZONEID_EMPTY_AREA:         *out = RB_ZONE_STAGE; return 1;
        case RB_ZONEID_DISCARD:
        case RB_ZONEID_WAITROOM:           *out = RB_ZONE_DISCARD; return 1;
        case RB_ZONEID_ENERGY:
        case RB_ZONEID_ENERGY_ZONE:        *out = RB_ZONE_ENERGY; return 1;
        case RB_ZONEID_LIVE_CARD_ZONE:     *out = RB_ZONE_LIVE; return 1;
        case RB_ZONEID_SUCCESS_ZONE:
        case RB_ZONEID_SUCCESS_LIVE_ZONE:  *out = RB_ZONE_SUCCESS; return 1;
        case RB_ZONEID_RESOLUTION:         *out = RB_ZONE_RESOLUTION; return 1;
        default: break;
    }
    /* C-only tail — not Rust `Zone::from_str` spellings, pre-existing here. */
    if (!strcmp(s, "center") || !strcmp(s, "left") || !strcmp(s, "right"))
        *out = RB_ZONE_STAGE;
    else if (!strcmp(s, "live"))
        *out = RB_ZONE_LIVE;
    else if (!strcmp(s, "success"))
        *out = RB_ZONE_SUCCESS;
    else
        return 0;
    return 1;
}

/* ───────────────────────────── draw helpers ───────────────────────────── */
/* Rule 5.6.1: drawing moves the top card of the main deck to hand;
   Rule 7.6.2: the turn player draws one card in the draw phase. An empty
   main deck refreshes first (Rule 10.2.2.1). */
int rb_draw(GameState *g, int pl) {
    RbPlayer *P = &g->p[pl];
    if (P->deck.n == 0) rb_player_refresh(g, pl);   /* refresh shuffles waitroom in */
    if (P->deck.n == 0) return 0;
    /* Rust's Hand has no bound (zones.rs:890-892): the only real limit is the
       RbBag backing array, RB_MAX_ZONE. The old RB_MAX_HAND (40) cap refused
       a legal draw into a 40-card hand. */
    if (P->hand.n >= RB_MAX_ZONE) return 0;
    bag_push(&P->hand, bag_remove_at(&P->deck, 0));
    return 1;
}
/* Rule 7.5.2: the turn player moves the top card of the energy deck into
   the energy zone. */
int rb_draw_energy(GameState *g, int pl) {
    RbPlayer *P = &g->p[pl];
    if (P->energy_deck.n == 0) return 0;
    if (P->energy.n >= RB_MAX_ENERGY_CARDS) return 0;
    bag_push(&P->energy, bag_remove_at(&P->energy_deck, 0));
    if (P->energy_active < RB_MAX_ENERGY_CARDS) P->energy_active++;
    return 1;
}

/* ───────────────────────────── card classification ───────────────────────────── */
/* Faithful classification mirrors Card::is_live/is_energy (core/card.c): the low
   2 bits of type_flags encode 0=Member, 1=Live, 2=Energy. The old heuristic
   (n_hearts==0 && cost==0 && blade==0) mis-classified real live/energy cards as
   members and had no energy branch at all.

   Only the MEMBER test survives here. card_is_live / card_is_energy were read
   solely by the deleted live_phase / main_phase pair, and their exported twins
   rb_card_is_live / rb_card_is_energy (src/core/card.c:38/42) apply the same
   type_flags encoding to a card_id for every other caller in the tree, so there
   is one implementation of each test outside this file. */
static int card_is_member(Card *c) {
    return (c->type_flags & 0x03) == 0;
}

/* ───────────────────────────── extra-field lookup ───────────────────────────── */
static const char *extra(AbilityEffect *e, const char *k) {
    for (int i = 0; i < e->n_extra; i++)
        if (e->extra_k[i] && !strcmp(e->extra_k[i], k)) return e->extra_v[i];
    return NULL;
}
/* ── TOMBSTONE (2026-10-04). `heart_color_of` REMOVED.
 *
 * A dead, GLOBAL (no `static`, so it was a real defined symbol in every object
 * and showed up in `nm -g --defined-only`) helper with no Rust twin.
 * Reachability, measured: 0 callers in src/, 0 in tests/, and the only textual
 * mention outside its own definition is a comment at
 * src/ability/effects/state.c:1779. Its Rust counterpart does not exist because
 * Rust parses effect `heart_color` through `HeartColor::from_str`
 * (core/card.rs:4554) rather than through a per-effect lookup helper.
 *
 * WHY IT WAS DEAD-WRONG, and why the wrongness is worth naming in the
 * tombstone rather than just deleting: it mapped the string "b_all" to
 * RB_HEART_ALL, which is index 7. In Rust's `heart_color_table!`
 * (core/card.rs:4460-4476) "b_all" is `HeartColor::BAll`, index 0 --
 * `BAll => "b_all", "b_all", 0` -- and index 7 is `All => "all", "all", 7`.
 * So the C collapsed the BLADE-heart wildcard into the COLOURLESS-everything
 * wildcard. `RB_HEART_PINK` is also a colour name Rust has no counterpart for
 * (Rust's index 0 is Heart00), so the whole table is a C-local dialect.
 *
 * Measured corpus reachability of the wrong arm: "b_all" occurs 0 times as a
 * quoted JSON value in cards/abilities.json (the 28 raw `b_all` occurrences are
 * heart-colour KEYS inside cards.json heart_count maps, which this function
 * never sees, and 3 more are in cards/qa_data.json). So the arm is wrong and
 * unreachable at the same time -- which is exactly the profile that hides a bug
 * until the day someone adds a card.
 *
 * The removed body, for the record (it read `extra(e, "heart_color")`, then
 * `extra(e, "target")`, then fell back to the caller's default, and mapped
 * pink/heart00..orange/heart06, all/heart07/b_all, draw, score, plus a
 * generic "heartNN" arm for NN = 00..07 that was already unreachable because
 * every NN had an explicit arm above it):
 *
 *     int heart_color_of(AbilityEffect *e, int dflt) {
 *         const char *h = extra(e, "heart_color");
 *         if (!h) h = extra(e, "target");
 *         if (!h) return dflt;
 *         if (!strcmp(h, "pink")    || !strcmp(h, "heart00")) return RB_HEART_PINK;
 *         ...
 *         if (!strcmp(h, "all")     || !strcmp(h, "heart07") ||
 *             !strcmp(h, "b_all"))                              return RB_HEART_ALL;
 *         if (!strcmp(h, "draw"))                              return RB_HEART_DRAW;
 *         if (!strcmp(h, "score"))                             return RB_HEART_SCORE;
 *         if (!strncmp(h, "heart", 5) && h[5] >= '0' && h[5] <= '9') {
 *             int idx = atoi(h + 5);
 *             if (idx >= 0 && idx <= 7) return idx;
 *         }
 *         return dflt;
 *     }
 */

/* Move `count` cards from one of actor's zones to another.
   Delegates to rb_card_matches_type (src/ability/util.c) which mirrors
   engine/src/ability/util.rs:card_matches_type. */
int card_matches_card_type_filter(int card_idx, const char *filter){
    return rb_card_matches_type(card_idx, filter);
}

/* ───────────────────────────── effect execution ───────────────────────────── */
/* rb_emit_choice is declared in include/rabuka.h; the local prototype here only
   documents that this file is a producer. rb_effect_deep_clone's local
   prototype went with handle_action, which was its only user here. */
void rb_emit_choice(GameState *g, int actor, RbChoiceKind kind,
                    const char *zone, const char *card_type,
                    int count, int allow_skip, const char *target);

/* Mirror Rust's `activating_card`: the card whose ability is resolving.
   Threaded through so per-card modifiers (blade/heart) attribute correctly. */
static int s_exec_depth = 0;
/* Non-zero while the inline activation wrapper's COST child is executing. The
   wrapper (below) runs child 0 either through rb_pay_cost or -- for shapes the
   effect executor already handles, e.g. move_cards -- through
   rb_execute_effect_ex, so rb_in_cost_payment cannot see the second route.
   Move code needs the distinction because Rust writes deck_emptied_by_effect
   only from the EFFECT move resolver (move/source.rs:800-817), never a cost. */
static int s_activation_cost_depth = 0;
int rb_in_activation_cost(void) { return s_activation_cost_depth > 0; }
/* Is an EFFECT being executed right now? Rust's deck_emptied_by_effect is
   written only by the EFFECT move resolver (move/source.rs:800-817), never by a
   cost, and the C cost path reuses the same move helper -- so the move code
   needs to tell the two apart. rb_in_cost_payment is not enough: a hand-cost
   selection is applied from the ANSWER, outside pay_cost_inner's depth. */
int rb_effect_exec_depth(void) { return s_exec_depth; }
void rb_execute_effect_ex(GameState *g, int actor, AbilityEffect *e, int host_cid) {
    if (!e) return;
    if (g->yell_occurred)
        fprintf(stderr, "[YELL_EXEC_ENTER] host=%d action=%s has_cond=%d pending=%d occurred=%d revealed=%d\n",
                host_cid, e->action ? e->action : "-", e->has_condition,
                rb_has_pending_choice(g), g->yell_occurred, g->n_revealed);
    if (rb_ability_debug_enabled() || (e->action && !strcmp(e->action, "draw_until_count")))
        fprintf(stderr, "[EXEC_EFFECT_ENTER] action=%s host=%d pending=%d depth=%d ptr=%p\n",
                e->action ? e->action : "-", host_cid, rb_has_pending_choice(g), s_exec_depth, (void *)e);
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[EXEC_SHAPE] action=%s host=%d nchild=%d nopt=%d opt=%p cond=%p condneg=%d\n",
                e->action ? e->action : "-", host_cid, e->n_child, e->n_options,
                (void *)e->optional_action, (void *)e->conditional_action,
                e->conditional_negation);
    /* Do not clobber a host that a prompt producer has already parked for the
       OPEN choice. A nested frame returning from a prompt-raising call runs here
       with its own (often -1) host and used to overwrite the producer's value:
       measured h6 (parity_target_player) -- the SelectPosition was emitted with
       resume_host=3008 by rb_move_place_card_with_stage_choice, and by the time
       the answer arrived resume_host was -1, so rb_move_handle_select_position
       got card_id -1 and placed nothing. Rust publishes activating_card once
       per resolution, not per nested effect call. */
    if (!rb_has_pending_choice(g)) g->queue.resume_host = host_cid;
    /* Park guard (see the resume_parent block below). The continuation parked by
        a DEEPER frame of this same effect tree must survive the return path here,
        so remember what resume_parent held when this frame was entered: if a
        descendant changed it, this frame is NOT the innermost one and must not
        claim the park. Comparing against the entry value (rather than testing
        `resume_parent != NULL`) is what makes this safe: rb_clear_pending_choice
        does not clear resume_parent, so a stale pointer from an ALREADY-ANSWERED
        prompt would otherwise suppress a legitimate park forever. */
    const AbilityEffect *entry_park = g->queue.resume_parent;
    /* Bound recursion: a deeply-nested effect tree (or a chain of ability effects
        that move/activate members) can recurse through this fn and overflow the
        stack. Headless caps the depth; effects past the cap are skipped (the same
        ability would re-resolve on a later drain pass). */
    if (s_exec_depth > 64) return;
    s_exec_depth++;
    if (rb_has_pending_choice(g)) {
        if (e->action && !strcmp(e->action, "draw_until_count"))
            fprintf(stderr, "[EXEC_EFFECT_STOP] pending action=%s\n", e->action);
        s_exec_depth--;
        return;
    }
    if (e->has_condition && e->condition &&
        !(e->action && !strcmp(e->action, "conditional_alternative"))) {
        /* conditional_alternative is exempt: its `condition` is the PRIMARY
           branch's gate, not the effect's, and compound.rs:684-803 evaluates
           BOTH conditions itself (alternative first). Gating here on the
           primary returned before the alternative could ever run (measured
           PL!S-bp7-023-L: opponent 2 ahead -> primary "== 1" false -> the
           +2 alternative was dropped). */
        int condition_ok = rb_eval_condition_for_host(g, actor, host_cid, e->condition);
        if (getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[EXEC_COND] action=%s host=%d ok=%d act=%d bt_cnt=%d bt_arr=%d bt_rep=%d n_recent=%d\n",
                    e->action ? e->action : "-", host_cid, condition_ok, g->activating_card,
                    g->baton_touch_count_p1, g->baton_touch_arriving_card_id,
                    g->baton_touch_replaced_member_id, g->n_recently_moved);
        if (g->yell_occurred && e->action && !strcmp(e->action, "gain_resource"))
            fprintf(stderr, "[YELL_EXEC_COND] host=%d occurred=%d revealed=%d result=%d\n",
                    host_cid, g->yell_occurred, g->n_revealed, condition_ok);
        if (e->action && !strcmp(e->action, "draw_until_count"))
            fprintf(stderr, "[EXEC_EFFECT_COND] action=%s ok=%d\n", e->action, condition_ok);
        if (!condition_ok) { s_exec_depth--; return; }
    }
    /* replacement.rs:30-108 run_replacement_effects, then :112-137
       register_replacement_effect (effects/mod.rs:227-247). A replacement that
       fired consumes the original event; a choice-based one stops here until
       its apply_replacement answer. */
    {
        int rep = rb_rules_run_replacement_effects(g, actor, e);
        if (rep != 0) { s_exec_depth--; return; }
        if (rb_rules_register_replacement_effect(g, e)) { s_exec_depth--; return; }
    }
    for (int i = 0; i < e->n_child; i++) {
        if (!(e->action && rb_executor_is_structural(e->action))) {
            /* The inline activation wrapper's first child is the ability COST.
               For a `sequential_cost` the effect table has no executor at all,
               so running it as an effect was a silent no-op: measured
               PL!SP-bp4-010-R, neither the {E} charge nor the self-wait
               happened while the effect half still ran. Route ONLY that shape
               through the cost path: rerouting every cost regressed
               parity_under_member 23 -> 46 (though it fixed two margarete
               cases), so shapes the effect executor already handles keep their
               old route. */
            if (!e->action && i == 0 && e->n_child >= 2 && g->activation_act == e)
                s_activation_cost_depth++;
            if (!e->action && i == 0 && e->n_child >= 2 && g->activation_act == e &&
                e->child[i] && e->child[i]->action &&
                (!strcmp(e->child[i]->action, "sequential_cost") ||
                 !strcmp(e->child[i]->action, "choice_condition") ||
                 /* change_state joined: Rust pays an activation ChangeState
                    through pay_cost_change_state (handlers.rs:2076), whose
                    exact-count guard raises a SelectCard when more members than
                    `count` are active (handlers.rs:1544-1605). As an EFFECT the
                    same node ran change_state.rs's auto-select-this-member arm
                    instead, so 「メンバー1人をウェイトにする」 waited the source
                    and never asked (parity_live_total J3-J8).
                    Q137: only an ACTIVE member can be put to wait.
                    Q144/Q145: an "up to N" cost may be paid short, or with no
                    eligible target when the cost is optional.
                    Q183: a change_state cost always targets your OWN stage.
                    Q257: a mandatory change_state cost is paid even when its
                    target is gone. */
                 !strcmp(e->child[i]->action, "change_state"))) {
                /* choice_condition joined 2026-12-21: as an ordinary effect its
                   children were walked ALL AT ONCE (both cost options paid),
                   which is neither Rust's dispatch (ChoiceCondition is Ok(()))
                   nor a cost. pay_cost_inner raises the option prompt instead. */
                rb_pay_cost(g, actor, e->child[i]);
            } else {
                rb_execute_effect_ex(g, actor, e->child[i], host_cid);
            }
            if (!e->action && i == 0 && e->n_child >= 2 && g->activation_act == e)
                s_activation_cost_depth--;
        }
        if (rb_has_pending_choice(g)) {
                /* A child emitted a pending choice and stalled this effect chain.
                   Stash the parent + child index + host so the resume can run the
                   remaining sibling effects (e.g. the gain_resource that follows a
                   paid optional cost, or the heart grant that follows a
                   choice/select_number/select_cards prompt). Mirrors Rust's
                   pending_actions park + resume_pending_actions. */
                AbilityEffect *ch = e->child[i];
                if (ch && ch->action) {
                    int is_gate = ch->is_optional &&
                        (!strcmp(ch->action, "pay_energy") || !strcmp(ch->action, "pay_cost") ||
                         !strcmp(ch->action, "activation_cost") || !strcmp(ch->action, "pay_optional_cost") ||
                         !strcmp(ch->action, "draw") || !strcmp(ch->action, "draw_card") ||
                         !strcmp(ch->action, "draw_until_count"));
                    int is_choice = (!strcmp(ch->action, "choice") ||
                                      !strcmp(ch->action, "select_number") ||
                                      !strcmp(ch->action, "select_cards") ||
                                      !strcmp(ch->action, "select") ||
                                      !strcmp(ch->action, "look_and_select"));
                    /* The INLINE activation wrapper (engine.c:1241-1255) is an
                       actionless parent holding [cost, effect]. A MANDATORY cost
                       leg that opens a prompt (place_energy_under_member,
                       move_cards, change_state, ...) is neither a "choice" nor
                       an OPTIONAL gate, so nothing parked and the effect after
                       the cost was simply lost once the prompt was answered
                       (measured: parity_under_member energy_under_original_
                       blade_limit_* never waits anyone, and
                       activation_paid_under_energy_recovers_exact_nijigasaki_
                       live never recovers the live). Rust keeps the whole
                       resolution in pending_actions and resumes both halves
                       (resolver.rs:1592-1607 + choice/result_handlers skip
                       arms), so the wrapper's cost child must park here too. */
                    int is_activation_cost = (!e->action && i == 0 &&
                                              e->n_child >= 2 &&
                                              g->activation_act == e);
                    int parked = ((is_choice || is_gate || is_activation_cost) &&
                                  g->queue.resume_parent == entry_park);
                    if (parked) {
                        if (getenv("RB_TRACE_PARK"))
                            fprintf(stderr, "[PARK_SET] site=engine.c:420 p=%p child=%d of=%d action='%s' keep=%p keepv=%d\n",
                                    (void *)e, i, e->n_child,
                                    e->action ? e->action : "-",
                                    (void *)g->activation_keepalive.effect,
                                    g->activation_keepalive_valid);
                        /* Same rule as the entry publish above: an outer
                           frame returning from a prompt-raising call must not
                           overwrite the host the PROMPT's producer parked.
                           Measured h6: the SelectPosition producer set 3008,
                           the outer park rewrote it to -1, and the answer
                           placed nothing. */
                        if (!rb_has_pending_choice(g) || g->queue.resume_host < 0)
                            g->queue.resume_host = host_cid;
                    }
                    /* Inline-activation remainder cursor: armed when the
                       wrapper stalls. When the wrapper owns the single slot the
                       cont walk covers the remainder; when a deeper frame owns
                       it, the answer tail runs it through this cursor
                       (choice.c). MEASURED: letting the wrapper skip the slot
                       entirely regressed parity_under_member 37 -> 42, so the
                       slot is kept and the cursor is the second chance only. */
                    if (is_activation_cost)
                        g->activation_next_child = parked ? e->n_child : i + 1;
                    /* compound/pause.rs `save_remaining_actions` ->
                       queue.rs:521 `entry.pending_actions.extend(remaining)`:
                       EVERY stalled frame extends the entry's OWNED list with
                       its remaining siblings. The recursion appends inner
                       before outer, which is Rust's order (each pause saves as
                       it unwinds), and rb_resolver_continue_siblings consumes
                       this list BEFORE the single-slot `cont` walk. The single
                       slot above is kept for the arms that still read it, but
                       the list is what makes the parked tail complete instead
                       of one frame deep. */
                    int n_park_before = (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                                            ? g->queue.entries[g->queue.cur].pending_actions_n : 0;
                    rb_queue_extend_pending_actions(g, e->child + i + 1,
                                                    e->n_child - i - 1);
                    int tail_owned = (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries &&
                                      g->queue.entries[g->queue.cur].pending_actions_n > n_park_before);
                    if (parked) rb_queue_park_continuation(g, e, i, tail_owned);
                    /* These siblings are executed by the single-slot
                       continuation walk (rb_resolver_continue_siblings), so a
                       flag-aware resume must release them instead of running
                       them again. */
                    rb_queue_mark_pending_ran_from(g, n_park_before);
                }
                s_exec_depth--;
                return;
            }
    }
    if (!e->action) { s_exec_depth--; return; }
    if (e->action && !strcmp(e->action, "draw_until_count"))
        fprintf(stderr, "[EXEC_EFFECT_DISPATCH] has=%d action=%s\n", rb_executor_has_executor(e->action), e->action);
    /* THE single effect-dispatch seam. executor_table (src/ability/effects/
       executor.c:16) is the C twin of Rust's exhaustive `match action` in
       engine/src/ability/effects/dispatch.rs, and rb_executor_execute is that
       match. This file used to carry a SECOND, parallel if/else-if chain —
       handle_action — that routed the same action strings to the same handler
       functions (rb_effect_draw_card, rb_effect_move_cards,
       rb_effect_change_state, rb_execute_misc_effect, rb_compound_*, ...),
       38 of whose 83 action literals name a string the corpus never
       produces. It is gone; the table below is the only routing.

       Why that is not a behaviour change, measured two ways:
         * STATIC. A census of every `action` the decoder can produce from
           cards/abilities.json — 47 distinct effect actions, plus the 7 cost
           `type` values — finds every one of them present in executor_table.
           Zero fall through.
         * DYNAMIC. Across the twelve gating suites the ONLY
           [EXECUTOR_MISS] ever printed is action=totally_unknown_action, a
           synthetic string built by tests/test_parity_executor_dispatch.c:1082
           and handed straight to rb_executor_execute, never through this
           function. No suite, no corpus card, and no src/ caller reached the
           else arm.

       The remaining arm is Rust's own outcome for a string no ActionType
       decoded to: "no state change" (dispatch.rs's match is exhaustive, so this
       is unreachable there; executor.c's final else already reproduces the
       outcome for a direct rb_executor_execute call). */
    if (rb_executor_has_executor(e->action))
        rb_executor_execute(g, actor, e, host_cid);
    s_exec_depth--;
}

/* Rule 9.6.2.4.2: resolving a played ability executes the effect written on
   it. */
void rb_execute_effect(GameState *g, int actor, AbilityEffect *e) {
    /* Batch-scope recently_moved at the start of each ability resolution
       (mirrors Rust GameState::clear_recently_moved_batch between batches so
       `has_moved`/`preceding_moved` refer to THIS ability's moves, not the
       whole game). selected_cards is NOT cleared here — it is set
       asynchronously by a look/select choice resume and must survive across
       ability boundaries until consumed. */
    g->n_recently_moved = 0;
    rb_execute_effect_ex(g, actor, e, -1);
}

/* ───────────────────────────── play / activate ───────────────────────────── */
/* Rule 9.6.2.1.2.1: an area whose member moved from a non-stage area to
   the stage this turn cannot be specified for another member play. */
int rb_card_arrived_this_turn(const GameState *g, int pl, int card_id) {
    if (pl < 0 || pl > 1) return 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++)
        if (g->p[pl].stage[i] == card_id && g->stage_arrived[pl][i]) return 1;
    return 0;
}
/* Mirror engine/src/ability/util.rs::has_cannot_baton_touch_protection — walk a
   card's resolved abilities; if any effect carries `restriction_type == restriction`
   (e.g. "cannot_baton_touch") and the incoming card is NOT in that restriction's
   `exclude_group_names`, the existing member blocks the baton touch. The effect tree
   is walked recursively (child / primary / alternative / followup / optional /
   conditional sub-effects) so nested restriction abilities are honored. */
static int effect_has_restriction(const AbilityEffect *e, const char *restriction, int incoming_cid) {
    if (!e) return 0;
    /* Direct restriction effect on this node. */
    const char *rt = NULL;
    for (int i = 0; i < e->n_extra; i++)
        if (e->extra_k[i] && !strcmp(e->extra_k[i], "restriction_type")) { rt = e->extra_v[i]; break; }
    if (rt && !strcmp(rt, restriction)) {
        /* exclude_group_names: a member of any excluded group is NOT protected. */
        const char *ex = NULL;
        for (int i = 0; i < e->n_extra; i++)
            if (e->extra_k[i] && !strcmp(e->extra_k[i], "exclude_group_names")) { ex = e->extra_v[i]; break; }
        if (ex && *ex) {
            if (ex && *ex && rb_card_matches_group_str(incoming_cid, ex)) return 0;
        }
        return 1;
    }
    /* Recurse into compound / nested effects. */
    for (int i = 0; i < e->n_child; i++)
        if (effect_has_restriction(e->child[i], restriction, incoming_cid)) return 1;
    if (effect_has_restriction(e->primary_effect, restriction, incoming_cid)) return 1;
    if (effect_has_restriction(e->alternative_effect, restriction, incoming_cid)) return 1;
    if (effect_has_restriction(e->look_action, restriction, incoming_cid)) return 1;
    if (effect_has_restriction(e->select_action, restriction, incoming_cid)) return 1;
    if (effect_has_restriction(e->followup_action, restriction, incoming_cid)) return 1;
    if (effect_has_restriction(e->optional_action, restriction, incoming_cid)) return 1;
    if (effect_has_restriction(e->conditional_action, restriction, incoming_cid)) return 1;
    return 0;
}
int rb_card_has_restriction(const GameState *g, int incoming_cid, int card_id, const char *restriction) {
    /* Honor the runtime cannot-activate ban (set_card_active / restriction effect)
        as well as the card-data restriction ability (has_cannot_baton_touch_protection). */
    if (rb_card_is_cannot_active(g, card_id)) return 1;
    int n = rb_card_num_abilities((uint32_t)card_id);
    for (int i = 0; i < n; i++) {
        Ability ab;
        if (!rb_decode_card_ability((uint32_t)card_id, i, &ab)) continue;
        if (effect_has_restriction(ab.effect, restriction, incoming_cid)) { rb_free_ability(&ab); return 1; }
        if (effect_has_restriction(ab.cost, restriction, incoming_cid))   { rb_free_ability(&ab); return 1; }
        rb_free_ability(&ab);
    }
    return 0;
}
/* Rule 5.4.1: a "place in a zone" instruction moves the card to that zone;
   this is the C's waitroom placement helper. */
void rb_send_to_waitroom(GameState *g, int pl, int card_id) {
    RbPlayer *P = &g->p[pl];
    if (P->discard.n < RB_MAX_ZONE) P->discard.cards[P->discard.n++] = card_id;
}

int rb_card_is_cannot_active(const GameState *g, int card_id) {
    if (g->player_cannot_activate[0] || g->player_cannot_activate[1]) {
        /* Per-player lockout: a staged member of a locked player cannot act.
           We can't cheaply know ownership here, so rb_activate_ability checks
           the actor's player flag directly. This helper covers the per-card set. */
    }
    for (int i = 0; i < g->n_cannot_active_cards; i++)
        if (g->cannot_active_cards[i] == card_id) return 1;
    return 0;
}

static int effect_is_double_baton(const AbilityEffect *e) {
    if (!e || !e->action) return 0;
    if (!strcmp(e->action, "double_baton_touch")) return e->count > 1;
    if (!strcmp(e->action, "play_baton_touch") && e->count > 1) return 1;
    for (int i = 0; i < e->n_child; i++)
        if (effect_is_double_baton(e->child[i])) return 1;
    if (effect_is_double_baton(e->primary_effect)) return 1;
    if (effect_is_double_baton(e->alternative_effect)) return 1;
    if (effect_is_double_baton(e->look_action)) return 1;
    if (effect_is_double_baton(e->select_action)) return 1;
    if (effect_is_double_baton(e->followup_action)) return 1;
    if (effect_is_double_baton(e->optional_action)) return 1;
    if (effect_is_double_baton(e->conditional_action)) return 1;
    return 0;
}

/* Rule 9.6.2.3.3: a baton touch may replace the member in the specified
   area. This auto-detected DOUBLE play does it for two areas, and
   9.6.2.3.3.1 is the resulting baton-touch event. */
int rb_complete_double_baton(GameState *g, int selected_pair) {
    if (!g || selected_pair < 0) return 0;
    int actor = g->queue.actor;
    if (actor < 0 || actor > 1 || !g->queue.resume_host) return 0;
    int card = g->queue.resume_host;
    RbPlayer *P = &g->p[actor];
    int eligible[RB_STAGE_SIZE];
    int n = 0;
    for (int q = 0; q < RB_STAGE_SIZE; q++)
        if (P->stage[q] != RB_EMPTY_SLOT && !g->stage_arrived[actor][q])
            eligible[n++] = q;
    int i1, i2;
    if (n == 2) { i1 = eligible[0]; i2 = eligible[1]; }
    else if (selected_pair == 0) { i1 = eligible[0]; i2 = eligible[1]; }
    else if (selected_pair == 1) { i1 = eligible[0]; i2 = eligible[2]; }
    else { i1 = eligible[1]; i2 = eligible[2]; }
    if (i1 >= RB_STAGE_SIZE || i2 >= RB_STAGE_SIZE) return 0;
    int old1 = P->stage[i1], old2 = P->stage[i2];
    /* phases.rs:1602-1636 + :1666-1670 (play_double_baton): the cost is paid
       BEFORE any state change.
           combined_reduction = sum over both replaced areas of
               floored_cost(base + cost_modifier)         // :1602-1631
           final_cost = compute_play_cost(card)
                              .saturating_sub(combined_reduction)  // :1632-1636
           if final_cost > 0 { pay final_cost }                   // :1666-1670
       This completion path never touched energy_active, so an auto-detected
       double baton was free (full_round B7). The floored cost mirrors
       rb_play_double_baton_ex (engine.c) which ports the explicit half.
       Q326: the baton discount also applies when the replaced member is
       waited -- a waited μ's member still grants its bonus. */
    /* Rule 9.6.2.3: determine the total cost and pay it; Rule 9.6.2.3.3
       credits the cost of each replaced member for the baton touches. */
    {
        int combined = 0;
        int replaced[2] = { old1, old2 };
        for (int k = 0; k < 2; k++) {
            if (replaced[k] == RB_EMPTY_SLOT) continue;
            Card ec;
            int base = 0;
            if (rb_decode_card_by_index((uint32_t)replaced[k], &ec)) {
                base = (int)ec.cost;
                rb_free_card(&ec);
            }
            int floored = base + rb_mods_get_cost(&g->mods, replaced[k]);
            if (floored < 0) floored = 0;
            if (floored < 1) floored = 1;   /* floored_cost's .max(1), constants.rs:116 */
            combined += floored;
        }
        int final_cost = rb_compute_play_cost(g, actor, card, 0) - combined;
        if (final_cost < 0) final_cost = 0;
        if (final_cost > 0) {
            if (P->energy_active < final_cost) return 0;   /* :1666-1669 Err */
            P->energy_active -= final_cost;
        }
    }
    /* Rule 10.5.3-10.5.4: recycle both replaced members' under-cards by
       type. */
    for (int u = 0; u < P->under_cards[i1].n; u++)
        rb_send_to_waitroom(g, actor, P->under_cards[i1].cards[u]);
    for (int u = 0; u < P->under_cards[i2].n; u++)
        rb_send_to_waitroom(g, actor, P->under_cards[i2].cards[u]);
    P->under_cards[i1].n = 0;
    P->under_cards[i2].n = 0;
    rb_send_to_waitroom(g, actor, old1);
    rb_send_to_waitroom(g, actor, old2);
    P->stage[i1] = RB_EMPTY_SLOT;
    P->stage[i2] = RB_EMPTY_SLOT;
    P->stage_wait[i1] = 0;
    P->stage_wait[i2] = 0;
    g->stage_arrived[actor][i1] = 0;
    g->stage_arrived[actor][i2] = 0;
    int hand_idx = -1;
    for (int i = 0; i < P->hand.n; i++) if (P->hand.cards[i] == card) { hand_idx = i; break; }
    if (hand_idx < 0) return 0;
    for (int i = hand_idx; i + 1 < P->hand.n; i++) P->hand.cards[i] = P->hand.cards[i + 1];
    P->hand.n--;
    int dst = g->baton_last_vacated_area[actor];
    /* phases.rs:1899-1901 `let area = stage_area.unwrap_or(db_areas[0])` then
       :1727 `player.stage.set_slot(area as usize, card_id)`: the arriving card
       goes to the area the player PLAYED INTO. The old guard also rejected the
       played area whenever it was one of the two replaced areas --
       which it always is by construction -- so every double baton landed in
       the first vacated area instead (full_round B1/B7). */
    if (dst < 0 || dst >= RB_STAGE_SIZE) dst = i1;
    /* Rule 9.6.2.4.1: the arriving member is placed in the area played into. */
    P->stage[dst] = card;
    P->stage_wait[dst] = 0;
    g->stage_arrived[actor][dst] = 1;
    /* phases.rs:1049-1055 + :1722 `last_vacated_stage_area = other_vacated`:
       the vacated area left for the NEXT placement (ab#1's deploy 「メンバーの
       いないエリアに」) is the OTHER baton-passed area, not the one the arriver
       took. The prompt emitter wrote the played-into area here, so the deploy
       saw an occupied slot and prompted instead of placing (full_round B1/B7). */
    g->baton_last_vacated_area[actor] = (i1 != dst) ? i1 : i2;
    g->baton_touch_used[actor] = 1;
    rb_record_baton_touch(g, actor, card);
    rb_record_baton_touch(g, actor, card);
    g->baton_touch_replaced_member_id = old2;
    g->baton_touch_arriving_card_id = card;
    /* Rust play_double_baton pushes a movement event for EACH replaced member
       (turn/phases.rs:1696-1706), and the per-unit "discard" count reads that
       batch. The arriving card is NOT in it. The old body overwrote ring slot 0
       with old1 and forced n to 1; replace the batch with exactly the two
       replaced members. */
    g->n_recently_moved = 0;
    g->recently_moved[g->n_recently_moved++] = old1;
    g->recently_moved[g->n_recently_moved++] = old2;
    /* Mirror phases.rs:1065-1066 (the double-baton completion arm of
        handle_play_member_to_stage):

            game_state.active_player_mut().debut_count_this_turn += 1;
            game_state.record_card_appearance(card_id, "hand");

        This is the SECOND of the two play-path record_card_appearance call
        sites, and it is a distinct placement from the one in rb_play_member (a
        double baton vacates two areas and the arriving card is placed into the
        vacated one), so it needs its own record. Same source token, "hand".

        (Rust's `debut_count_this_turn += 1` on the adjacent line is NOT
        reproduced here: this function never bumped the counter, and adding it is
        a separate defect outside the scope of this fix. Reported, not changed.) */
    rb_record_card_appearance(g, card, RB_ZONE_HAND);
    rb_fire_debut(g, actor, card);
    rb_fire_auto(g, actor);
    rb_drain_ability_queue(g);
    return 1;
}

/* ═══════════════ explicit PlayMemberToStage (phases.rs:1132-1250) ═══════════════
 *
 * Rust's handle_play_member_to_stage takes FOUR request parameters the C's
 * `rb_play_member(g, pl, hand_idx, stage_pos)` cannot name, and three of them
 * change the result:
 *
 *   card_indices       Vec<usize> — the TWO areas an explicit double baton
 *                     replaces (phases.rs:1182-1192). `stage_area` then picks
 *                     which of the two vacated areas the arrival lands in
 *                     (:1196, :1227-1231).
 *   use_baton_touch    Option<bool> — an EXPLICIT demand, read at
 *                     core/player.rs:394-395:
 *                         should_use_baton_touch =
 *                             use_baton_touch || self.stage.get_area(stage_area).is_some();
 *                     It can only ADD a demand, never suppress one: an occupied
 *                     area still batons whether or not the flag is set, and a
 *                     set flag onto an EMPTY area is an Err
 *                     (player.rs:431-437 — the card goes back in hand, the play
 *                     is refused). The C used to evaluate only the right-hand
 *                     side of that `||`, so the whole left-hand side was
 *                     inexpressible and a flag set onto an empty area silently
 *                     became a normal play.
 *   stage_area         Option<MemberArea> — Rust's None default is "first empty
 *                     area, else ALL[0]" (:1198-1208).
 *   card_id            Option<i16> — Rust's None default is "first member in
 *                     hand" (:1170-1177).
 *
 * The two None defaults are resolved by rb_handle_play_member_to_stage
 * (src/turn/phase.c, the file that owns the Rust function); this file owns the
 * three requests they feed.
 *
 * One latch, because Rust has a STACK FRAME and the C does not: the play-time
 * cost prompt (rb_play_time_cost_hook, phase.c, engine/src/turn/phases.rs:
 * 1931-1939) returns out of handle_play_member_to_stage and Rust re-enters it
 * with the SAME arguments (turn/actions/mod.rs:976-982 re-calls
 * handle_play_member_to_stage with Some(play.card_id) / None / Some(play.area)
 * / Some(false)). The C's equivalent re-entry is rb_ptc_reenter, which
 * re-dispatches through the same two entry points the first pass used, so the
 * explicit baton flag and the explicit double-baton pair survive the pause.
 * The request is therefore latched here. */
typedef struct {
    int active;              /* 1 while a paused explicit play is outstanding */
    int hand;                /* hand index of the card being played */
    int area;                /* landing area (== pair[0] for a plain play) */
    int pair[2];             /* the two areas to replace; pair[1] < 0 = single */
    int use_baton_touch;
} RbExplicitPlay;
static RbExplicitPlay s_explicit;

int rb_play_member_ex(GameState *g, int pl, int hand_idx, int stage_pos, int use_baton_touch);
int rb_play_double_baton_ex(GameState *g, int pl, int hand_idx, int a1, int a2, int place);

/* Clear the latch once its play has completed or been refused, so a later
 * rb_play_member cannot inherit a dead request. */
static void explicit_play_clear(void) { memset(&s_explicit, 0, sizeof(s_explicit)); }

/* phases.rs:1931-1939 — the hook pauses with the full play request; the C
 * latches the EXPLICIT part (hand index, landing area, baton flag, pair)
 * because Rust's re-entry from the action layer re-calls
 * handle_play_member_to_stage with the same arguments. */
void rb_ptc_latch_explicit(int hand_idx, int area, int use_baton_touch,
                           int pair_a, int pair_b) {
    s_explicit.active = 1;
    s_explicit.hand = hand_idx;
    s_explicit.area = area;
    s_explicit.pair[0] = (pair_a >= 0) ? pair_a : area;
    s_explicit.pair[1] = pair_b;
    s_explicit.use_baton_touch = use_baton_touch;
}

/* Re-enter the paused play once the hook has its answer
 * (turn/actions/mod.rs:1099-1205 re-calls handle_play_member_to_stage after
 * complete_current()). The hook runs again in its re-entry phase: it may pause
 * a second time for the WaitStage payment prompt (return 1), refuse (return 0),
 * or let the play continue at the adjusted cost. */
int rb_ptc_reenter(GameState *g) {
    if (!g || !g->ptc_active) return 0;
    int pl = g->active;
    int card = g->ptc_card, hand = g->ptc_hand, area = g->ptc_area;
    int use_bt = s_explicit.active ? s_explicit.use_baton_touch : 0;
    int pa = s_explicit.active ? s_explicit.pair[0] : -1;
    int pb = s_explicit.active ? s_explicit.pair[1] : -1;
    int hr = rb_play_time_cost_hook(g, pl, card, hand, area, use_bt, pa, pb);
    if (hr > 0) return 1;   /* paused again: payment SelectCard prompt */
    if (hr < 0) {           /* Err: refused (e.g. unpaid WaitStage) */
        g->ptc_active = 0;
        explicit_play_clear();
        return 0;
    }
    g->ptc_resuming = 1;
    int placed;
    if (pb >= 0)
        placed = rb_play_double_baton_ex(g, pl, hand, pa, pb, area);
    else
        placed = rb_play_member_ex(g, pl, hand, area, use_bt);
    g->ptc_resuming = 0;
    g->ptc_active = 0;
    /* phases.rs:2136-2138 — clear the one-time set cost after use. */
    rb_mods_clear_cost_set(&g->mods, card);
    if (!placed) explicit_play_clear();
    return placed;
}

int rb_play_member(GameState *g, int pl, int hand_idx, int stage_pos) {
    /* Rust's caller for an ordinary Main-phase play passes
     * use_baton_touch: None (actions/mod.rs:312-318 forwards the action's own
     * Option), and None unwraps to false at phases.rs:1139. */
    return rb_play_member_ex(g, pl, hand_idx, stage_pos, 0);
}

int rb_play_member_ex(GameState *g, int pl, int hand_idx, int stage_pos, int use_baton_touch) {
    /* Rule 9.6.2: the member-play procedure -- specify the card and area
       (9.6.2.1.2), choose (9.6.2.2), determine and pay the cost (9.6.2.3),
       then resolve by placing the card (9.6.2.4.1). */
    /* phases.rs:1144 (handle_play_member_to_stage) -- the FIRST statement of every
       member play clears the PLAY-scoped baton fields (modifiers.rs:1442-1447).
       The action-layer caller rb_handle_play_member_to_stage already does it
       (phase.c), but the direct placement entry point used by the test harness
       and by effect-driven re-entrant plays did not, so the second play of a
       turn inherited the first one's replaced/arriving identity. The clear is
       idempotent, so doing it here as well cannot lose the action layer's. */
    extern void rb_clear_play_scoped_baton_touch(GameState *g);
    rb_clear_play_scoped_baton_touch(g);
    RbPlayer *P=&g->p[pl];
    if (hand_idx < 0 || hand_idx >= P->hand.n) return 0;
    if (stage_pos < 0 || stage_pos >= RB_STAGE_SIZE) return 0;
    /* Bound re-entrancy: a debut/baton effect that places another member would
        recurse into this fn. Cap the depth so a pathological chain cannot overflow
        the stack (headless: the deepest legitimate chain is shallow). */
    if (g->play_depth > 4) return 0;
    /* A top-level play is a NEW movement batch. Rust's this_batch_triggered_
       ability_ids (queue.rs:236-243) is cleared when the previous batch
       drained, and the C's drained-batch tail does not run on every play entry
       point, so clear here instead: a key left by the previous event vetoed
       this one (parity_jidou_watch setsuna_turn2_budget). Only at depth 0 --
       an effect-driven nested play is part of the outer batch and must not
       reset its dedupe set. */
    if (g->play_depth == 0) g->n_batch_triggered_keys = 0;
    g->play_depth++;
    Card c;
    if (!rb_decode_card_by_index((uint32_t)P->hand.cards[hand_idx], &c)) { g->play_depth--; return 0; }
    int cid = P->hand.cards[hand_idx];
    /* phases.rs:1931-1939 — play_time_cost_reduction_hook runs after the card
       and area are resolved and BEFORE the double-baton arm. On the first
       entry it raises the Yes/No prompt (or the alternative-cost prompt) and
       pauses; rb_ptc_reenter re-enters here with ptc_resuming = 1 after the
       answer has been taken. */
    if (!g->ptc_resuming) {
        int hr = rb_play_time_cost_hook(g, pl, cid, hand_idx, stage_pos,
                                        use_baton_touch, -1, -1);
        if (hr != 0) {
            rb_free_card(&c);
            g->play_depth--;
            return hr > 0 ? 1 : 0;
        }
    }
    int n = rb_card_num_abilities((uint32_t)cid);
    for (int ai = 0; ai < n; ai++) {
        Ability ab;
        if (!rb_decode_card_ability((uint32_t)cid, ai, &ab)) continue;
        int is_double = effect_is_double_baton(ab.effect);
        rb_free_ability(&ab);
        if (is_double) {
            int ne = 0;
            for (int q = 0; q < RB_STAGE_SIZE; q++)
                if (P->stage[q] != RB_EMPTY_SLOT && !g->stage_arrived[pl][q]) ne++;
            /* A double baton is a baton touch, so it can only be offered when
               the destination area holds a member (or the request demands it):
               core/player.rs:394-395 `use_baton_touch || stage.get_area(area)
               .is_some()`. The old test only counted eligible members, so a
               play into an EMPTY area still raised the double-baton prompt and
               replaced two unrelated members (full_round B2). */
            if (ne >= 2 && (use_baton_touch || P->stage[stage_pos] != RB_EMPTY_SLOT)) {
                int pairs = ne * (ne - 1) / 2;
                g->baton_last_vacated_area[pl] = stage_pos;
                rb_emit_choice(g, pl, RB_CHOICE_SELECT_TARGET, NULL, NULL, pairs, 1, "double_baton_touch");
                rb_queue_pause_for_choice(g, &g->queue.pending);
                g->queue.resume_mode = 0;
                g->queue.resume_host = cid;
                rb_choice_set_route(&g->queue.pending, RB_ROUTE_SELECT_TARGET);
                g->queue.resume_actor = pl;
                g->play_depth--;
                return 1;
            }
        }
        break;
    }
    rb_free_card(&c);
    /* ── core/player.rs:394-437 — the ONE line the C was missing ──────────────
         let should_use_baton_touch =
 *             use_baton_touch || self.stage.get_area(stage_area).is_some();
       `is_some()` is the C's `P->stage[stage_pos] >= 0`; `use_baton_touch` is
       the explicit request. The C evaluated only the right-hand side, so an
       explicit flag could not demand a baton and could not be declined — a
       flag set onto an EMPTY area silently played as an ordinary placement.
       Both halves are here now. */
    int should_use_baton = use_baton_touch || (P->stage[stage_pos] >= 0);
    if (should_use_baton && P->stage[stage_pos] < 0) {
        /* player.rs:431-437 — `should_use_baton_touch` is true but the target
         * area holds no member: Rust re-inserts the card it removed at :360 and
         * returns Err("Cannot baton touch - no member in target area"). The C
         * has not removed the card yet, so the observable result is the same —
         * hand unchanged, play refused. */
        g->play_depth--;
        return 0;
    }
    /* Rule 9.6.2.3.3: when a member is played, a member in the specified area
       may be sent to the waitroom instead of waiting energy; doing so is a
       baton touch (9.6.2.3.3.1). */
    int is_baton = should_use_baton;   /* player.rs:397-440 */
    /* Q206: a wait-state member still occupies the area for baton touch.
       Q219: 常時 cost reduction applies during baton touch, before the baton
       reduction. Q225/Q235: a &-name card is ONE member and counts under any
       of its names (core/player.rs:438). */
    int baton_replaced = RB_EMPTY_SLOT;


    /* Baton-touch legality gates (Rule 9.6.2.1.2.1): cannot replace a member that
       arrived THIS turn, and a member with cannot_baton_touch restriction is
       immovable. Also enforce one baton per play-action. */
    if (is_baton) {
        int old = P->stage[stage_pos];
        /* `g->baton_touch_used` is deliberately NOT consulted: Rust's
           baton_touch_used is a LOCAL computed for ONE play action
           (player.rs:520-565, passed through phases.rs:1979-2126); there is no
           persistent per-turn flag, and the Rust twins perform two baton plays
           in one turn (baton_arrivals_required_hearts_reduction_test.rs:42-44).
           arrived-this-turn and cannot_baton_touch remain the real gates. */
        if (rb_card_arrived_this_turn(g, pl, old) ||
            rb_card_has_restriction(g, cid, old, "cannot_baton_touch")) {
            rb_free_card(&c); g->play_depth--; return 0;
        }
    }

    /* Rule 9.6.2.3 / phases.rs:1968-1972: the play cost is
       util::compute_play_cost (set-override + 常時 hand reduction + constant
       INCREASE), not `printed + mods.get_cost`. The constant cost map keys an
       aura discount on the ability OWNER (modifiers.rs:2777-2786
       `expected.entry(cid)`), so Chisato's -2 (PL!SP-bp5-003) lands on Chisato
       herself and never on the cost-10 Liella! member; payment prices that
       member through calculate_play_cost_reduction (util/cost.rs:334-368),
       which rb_compute_play_cost mirrors. The old expression charged 10 where
       the Rust charges 8.
       Q155: no success-zone cost-increase term -- a 常時 +1 applies only
       while the card is on stage, not while it is played from hand.
       Q305: a cost set-override is applied BEFORE the reductions, so the
       −2 prices the overridden cost, not the printed one. */
    int cost = rb_compute_play_cost(g, pl, cid, 0);
    /* util/cost.rs:358-366 -- the POSITIVE part of the constant cost map is
       added on top (a hand card's 「コストは…1増える」); its NEGATIVE part is
       already priced by the reduction scan above, so re-adding it would
       double-discount. */
    int cost_mod = rb_mods_get_cost(&g->mods, cid);
    if (cost_mod > 0) cost = (int)rb_saturate_u8(cost + cost_mod);
    if (cost < 0) cost = 0;
    /* phases.rs:1970-1992 -- the single-play path pays
       util::compute_play_cost (reductions incl. conditions + set-override),
       computed HERE while the card is still in hand. The old body charged
       base + mods, so rb_compute_play_cost priced the reductions (the UI and
       the C's own price helper read it) and the charge ignored them: measured
       parity_cost_discount f_reduction_applies_to_no_ability_member paid 4 for
       a card priced 3. */
    cost = rb_compute_play_cost(g, pl, cid, 0);
    if (cost < 0) cost = 0;
    if (is_baton) {
        /* Rule 9.6.2.3.3: the baton touch reduces the cost to pay by the
           replaced member's cost. */
        /* Baton: pay only the difference vs the replaced member's cost. */
        Card oldc; rb_decode_card_by_index((uint32_t)P->stage[stage_pos], &oldc);
        int old_cost = (int)oldc.cost + rb_mods_get_cost(&g->mods, P->stage[stage_pos])
                     + rb_baton_grant_adjustment(g, P->stage[stage_pos], cid);
        if (old_cost < 0) old_cost = 0;
        cost = cost - old_cost;
        if (cost < 0) cost = 0;
        rb_free_card(&oldc);
    }
    /* Play-time cost reduction / alternative cost is handled by the hook at
       the top of this function (phases.rs:1931-1939); on re-entry the hook
       has already applied the chosen cost before reaching this point. */
    /* Cost gate: member play cost is never optional, so reject if insufficient. */
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[PLAY_COST] pl=%d card=%d cost=%d is_baton=%d old=%d active=%d\n",
                pl, cid, cost, is_baton, is_baton ? P->stage[stage_pos] : -1,
                P->energy_active);
    if (P->energy_active < cost) {
        rb_free_card(&c); g->play_depth--; return 0;
    }
    /* Rule 5.9.1: paying energy waits active energy cards; the C keeps that
       pool as the active count. */
    P->energy_active -= cost;
    g->n_recently_moved = 0;
    rb_recalc_constants(g);

    int card = bag_remove_at(&P->hand, hand_idx);
    if (is_baton) {
        /* Replace: old member (and its under-cards) → waitroom. */
        int old = P->stage[stage_pos];
        baton_replaced = old;
        Card old_card;
        int old_cost = -1;
        if (rb_decode_card_by_index((uint32_t)old, &old_card)) {
            old_cost = old_card.cost + rb_mods_get_cost(&g->mods, old);
            if (old_cost < 0) old_cost = 0;
            rb_free_card(&old_card);
        }
        g->baton_touch_zero_cost = cost == 0;
        g->baton_touch_replaced_member_cost = old_cost;
        g->baton_touch_replaced_member_id = old;
        /* Rule 10.5.3-10.5.4: when a member leaves the stage, member
           under-cards go to the waitroom and energy under-cards to the
           energy deck. */
        /* player.rs:413-436 remove_member_from_stage_with_recycling: MEMBER
           under-cards go to the waitroom, ENERGY under-cards return to the
           energy deck. The old loop sent every under-card (energy included)
           to the waitroom, so a baton touch lost the owner's under-energy
           (parity_under_member baton_touch_recycles_owner_under_energy:
           got 0 expected 2). */
        int recycled_member = rb_player_remove_member_from_stage_with_recycling(g, pl, stage_pos);
        if (recycled_member >= 0) {
            rb_send_to_waitroom(g, pl, recycled_member);
            /* modifiers.rs:3226-3236 -- record_card_movement clears a card's
               gained abilities the moment it leaves the stage (left_stage).
               This baton path removes the member by hand, so it must do the
               same or the granted 常時 outlives its recipient
               (parity_live_total J7: "the gained ability dies with the
               recipient"). */
            extern int rb_clear_gained_abilities_for_card(GameState *g, int card_id);
            rb_clear_gained_abilities_for_card(g, recycled_member);
            rb_recalc_constants(g);
        }
        P->stage[stage_pos] = -1;
        g->baton_touch_used[pl] = 1;
        rb_record_baton_touch(g, pl, card);
        g->baton_touch_arriving_card_id = card;
    }
    /* Rule 9.6.2.4.1: the played member card is placed in the specified
       member area. */
    P->stage[stage_pos] = card;
    P->stage_wait[stage_pos] = 0;
    /* phases.rs:1281 (both ordinary and baton paths) — replacement
       appearance rules resolve ONCE, here as the card lands, before any
       ability trigger can observe the orientation. */
    /* Rule 5.2: the wait instruction sets the card's orientation, applied
       here as the replacement appearance effect lands. */
    if (rb_mods_replacement_appear_wait_applies(g, card, stage_pos))
        rb_mods_set_orientation(&g->mods, card, "wait");
    g->stage_arrived[pl][stage_pos] = 1;
    /* Mirror GameState::debut_count_this_turn — a member debuted (登場) on this
        turn; bump the per-player counter so temporal conditions gate on it. */
    g->debut_count_this_turn[pl]++;
    /* Mirror phases.rs:1293-1294 (handle_play_member_to_stage, "Phase 2: record
        appearance and debut triggers"):

            game_state.active_player_mut().debut_count_this_turn += 1;
            game_state.record_card_appearance(card_id, "hand");

        rb_record_card_appearance is the ONLY writer of
        cards_appeared_this_turn / recently_appeared / card_appearance_source
        (modifiers.rs:1401-1412) and until this call it had ZERO callers, so
        every reader of the appearance list saw it permanently empty:
        condition.c:838/928/938/989, modifiers.c:327/399, score.c:733,
        misc.c:229 — i.e. the whole 「このターン中に登場した場合」 family could
        never fire. The source token is the literal "hand" Rust passes; the C
        recorder stores the RbZone the caller already has, so RB_ZONE_HAND is
        the same value, and rb_appearance_source_matches resolves it back
        through the same wire spellings.

        Idempotence: rb_record_card_appearance already dedupes BOTH list
        structures (modifiers.c:326-339 mirrors the two `contains` guards), and
        card_appearance_source is pushed UNCONDITIONALLY exactly as Rust does
        (the reader takes the FIRST match), so a card that debuts twice records
        one list entry and two source entries — which is what Rust produces. */
    rb_record_card_appearance(g, card, RB_ZONE_HAND);
    /* Mirror the movement batch Rust has open at the debut:
       phases.rs:2054-2063 pushes ONLY the replaced member's stage->waitroom
       move (a plain play pushes nothing; the arriving card's hand->stage move
       is not a movement event). The old body forced the ARRIVING card into the
       batch for a normal play, so a following per-unit "discard" clause counted
       it (parity_sequential p_discard drew one extra). */
    g->n_recently_moved = 0;
    if (is_baton && baton_replaced >= 0)
        g->recently_moved[g->n_recently_moved++] = baton_replaced;
    if (is_baton && baton_replaced >= 0)
        rb_moved_this_turn_set(g, baton_replaced);
    /* A normal hand->stage play is an APPEARANCE, not a movement event in Rust:
       phases.rs:2093 calls record_card_appearance(card_id, "hand"), and neither
       phases.rs nor player.rs calls record_card_movement for the arriving card.
       cards_moved_this_turn is pushed only by push_movement_event / position
       swaps, so marking the arriving card here made the 常時 not_moved gate
       (PL!N-pb1-004-R ab#0: 「このターンにこのメンバーが移動していないかぎり
       ブレード2を得る」) fail on the very turn it deploys. The per-unit
       appeared_or_moved_this_turn filter reads cards_appeared_this_turn (set by
       rb_record_card_appearance above) OR cards_moved_this_turn, so appearance
       clauses still see the card without the false movement mark. */
    if (is_baton) g->baton_last_vacated_area[pl] = stage_pos;

    /* Fire ALL debut / baton abilities on the played card. Mirrors Rust's
        handle_play_member_to_stage → trigger_debut_abilities, which iterates
        EVERY 登場 (and バトンタッチ) ability and executes each ability's COST
        then its EFFECT. The previous port only ran the single default
        c.ability->effect and silently dropped both the card's additional debut
        abilities and their costs (the DEFERRED(ST-K) stub) — that erased
        kasumi/ayumu/rina/mia debut costs/effects. We execute inline, guarded
        against re-entrant pending choices, and deliberately do NOT also queue
        the abilities (rb_trigger_debut) so a later rb_drain_ability_queue
        cannot double-run them. */
    g->current_is_baton = is_baton;
    /* Rust's resolver::resolve_ability publishes `gs.activating_card` for the
       whole resolution (resolver.rs:1161) and clears it in
       finish_ability_resolution. The 登場 trigger reaches resolve_ability the
       same way (turn/triggers.rs:119-129 → trigger_auto_ability with the
       stage card id), so every debut cost that names `self_cost` /
       `exclude_self` sees the member that was just placed. The inline loop
       below has no queue entry of its own, so publish and restore it here —
       without it `self_cost` resolved against -1 and validate_cost dropped the
       whole bundled 「ウェイトにし、手札を1枚控え室に置いてもよい」 cost. */
    int saved_activating = g->activating_card;
    g->activating_card = card;
    /* Multi-debut cards: Rust enqueues EVERY 登場 ability
       (trigger_scan.rs:210 -> trigger_auto_ability_by_index) and resolves them
       through process_pending_auto_abilities (phases.rs:2121), which raises the
       Rule 9.5.3.2 SelectAutoAbility ordering prompt when 2+ entries are
       available for the active seat. The inline loop below executes abilities
       one-by-one and therefore never produced that ordering prompt, so a card
       with two debut abilities (e.g. PL!S-bp7-003-P＋ 松浦果南) diverged on the
       very first action after play. Route the 2+ case (multi-debut, or baton
       movement-auto + debut) through the real queue; single-entry plays keep
       the inline path that the C suites cover. */
    extern int rb_count_debut_abilities(GameState *g, int pl, int card_id);
    int ndebut = rb_count_debut_abilities(g, pl, card);
    /* phases.rs:2047-2121 — on a BATON play Rust FIRST queues the movement-
       triggered 自動 abilities of this seat (2076 trigger_auto_abilities_for_player,
       which is what picks up a displaced member's バトンタッチ watcher such as
       PL!SP-bp7-001-R's "put this card under the arriving member", and any
       stage member's バトンタッチ watcher), THEN queues the arriving card's
       登場 abilities (2107), scans again (2115), and only then calls
       process_pending_auto_abilities (2121) — which raises the Rule 9.5.3.2
       SelectAutoAbility ordering prompt whenever 2+ entries are available.
       The C ran the debut inline and scanned/drained the autos afterwards, so
       the queue never held both at once and the prompt never appeared (top
       PD SelectAutoAbility divergence cluster). Queue the movement autos here
       WITHOUT draining; the inline path below keeps them queued and the
       post-debut rb_fire_auto drains them (its per-batch key dedupe keeps the
       re-scan from double-enqueueing). */
    int pre_autos = 0;
    if (is_baton)
        pre_autos = rb_queue_trigger_abilities(g, pl, "自動");
    /* phases.rs:2107-2121 runs the post-debut auto scan BEFORE
       process_pending_auto_abilities. C's inline debut path instead resolved
       the debut (and opened its cost prompt) before the tail rb_fire_auto
       scan, so a one-debut + one-auto batch never held both entries at once
       and never raised the Rule 9.5.3.2 SelectAutoAbility prompt (Miyata
       PL!N-sd1-002-SD + 宮下 愛's this_turn Auto is the canonical case:
       expected PD SelectAutoAbility:0, got PD SelectCard:1).
       Probe the post-debut auto scan WITHOUT keeping its entries or claimed
       batch keys, then route through the real queue when the combined batch
       has 2+ entries. rb_build_ability_queue_entry only appends zeroed
       entries and rb_batch_key_record only appends ints, so a tail rollback
       restores the exact pre-probe state. */
    int probe_entries = g->queue.n_entries;
    int probe_keys = g->n_batch_triggered_keys;
    rb_queue_trigger_abilities(g, pl, "自動");
    /* Rust's event_bus prefilter only admits abilities whose condition passed
       at scan time; C deliberately enqueues a `cond_failed_at_enqueue`
       placeholder so the drain can re-check a live condition. Counting those
       placeholders would raise a SelectAutoAbility prompt Rust never raises
       (measured: energy_placed_by_own_effect_gain_blade_test). */
    int post_autos = 0;
    for (int i = probe_entries; i < g->queue.n_entries; i++)
        if (!g->queue.entries[i].cond_failed_at_enqueue) post_autos++;
    int n_probe_entries = g->queue.n_entries - probe_entries;
    int take_queue = (ndebut + pre_autos + post_autos >= 2);
    if (!take_queue) {
        for (int i = probe_entries; i < g->queue.n_entries; i++)
            memset(&g->queue.entries[i], 0, sizeof(g->queue.entries[i]));
        g->queue.n_entries = probe_entries;
        g->n_batch_triggered_keys = probe_keys;
    }
    if (take_queue) {
        g->activating_card = saved_activating;
        g->current_is_baton = 0;
        /* Keep the probe's claimed batch keys: rolling them back let the
           post-debut drain re-scan re-enqueue the same watcher, producing a
           spurious 2-entry SelectAutoAbility prompt (measured:
           play_time_named_discard_many_duplicates_still_finds_assignment). */
        int debut_start = g->queue.n_entries;
        rb_trigger_debut(g, pl, card);
        int n_debut = g->queue.n_entries - debut_start;
        /* phases.rs:2107-2115 enqueues the arriving card's 登場 abilities
           BEFORE the appearance-triggered 自動 scan, so debut entries lead
           the ordering options. Rotate the debut entries ahead of the
           probe's auto entries; no prompt or external index exists yet. */
        for (int k = 0; k < n_debut && n_probe_entries > 0; k++) {
            RbQueueEntry tmp = g->queue.entries[debut_start + k];
            int n_shift = debut_start + k - probe_entries;
            memmove(&g->queue.entries[probe_entries + k + 1],
                    &g->queue.entries[probe_entries + k],
                    (size_t)n_shift * sizeof(RbQueueEntry));
            g->queue.entries[probe_entries + k] = tmp;
        }
        rb_process_pending_auto_abilities(g);
        rb_drain_ability_queue(g);
        rb_recalc_constants(g);
        rb_mods_clear_cost_set(&g->mods, card);
        rb_free_card(&c);
        g->play_depth--;
        explicit_play_clear();
        return 1;
    }
    {
        int n = rb_card_num_abilities((uint32_t)card);
        for (int ai = 0; ai < n; ai++) {
            Ability ab;
            if (!rb_decode_card_ability((uint32_t)card, ai, &ab)) continue;
            int is_debut = ab.triggers && rb_trigger_is(ab.triggers, "登場");
            int is_baton_tr = ab.triggers && strstr(ab.triggers, "バトンタッチ");
            if (is_debut || (is_baton && is_baton_tr)) {
                /* resolver.rs:1182 pays the cost with `?`, so a cost that
                   fails validation aborts the resolution and run_ability_effect
                   is never reached (resolver.rs:1214). The C discarded the
                   return value and ran the effect anyway, so an unpayable
                   debut cost still applied its effect. */
                /* NOTE: no n_recently_moved reset here. Rust's per-resolution
                   list is Selection.moved_cards, NOT the global batch: the
                   global still holds the placement batch at debut time and
                   legitimate abilities read it (member_activation_debut_live_
                   start: Kinako recovers the displaced Liella! member).
                   A reset here regressed that suite while only helping
                   q242_nineteen, whose condition ordering needs the real
                   selection-first rule instead (see PORT_STATUS). */
                /* Selection.moved_cards is the OTHER list, and it IS
                   per-resolution: clear it here, before the cost, exactly as
                   resolver.rs:235 gives each resolution a fresh Selection. The
                   global recently_moved above is deliberately left alone. */
                g->n_resolution_moved = 0;
                /* resolver.rs:235 -- the same fresh Selection covers
                   selection.cards. This inline resolution has no queue entry,
                   so nothing else resets it and the previous debut's self-wait
                   stayed in the pool: A15's second copy then took the FIRST
                   copy as its 「このメンバー」 target (execute_change_state's
                   prior-selection relay matched 3006 on stage). Saved and
                   restored so an OUTER resolution's selection survives a
                   nested play, which is what owning one Selection per
                   resolution means. */
                int saved_n_selected = g->n_selected_cards;
                g->n_selected_cards = 0;
                /* resolver.rs:409-430 / zones::check_effect_position -- the
                   STANDALONE activation_position gate. resolve_ability_body
                   applies it (resolver.c:829-842) and the 起動 path has it
                   (engine.c rb_activate_card), but this inline 登場 loop did
                   not: PL!SP-bp5-015-N prints 「センター…+2ブレード」 and gained
                   it from Left/Right too. */
                if (ab.effect) {
                    int area = -1;
                    for (int s = 0; s < RB_STAGE_SIZE; s++)
                        if (P->stage[s] == card) { area = s; break; }
                    const char *ap = NULL;
                    for (int k = 0; k < ab.effect->n_extra; k++)
                        if (ab.effect->extra_k[k] && ab.effect->extra_v[k] &&
                            !strcmp(ab.effect->extra_k[k], "activation_position"))
                            ap = ab.effect->extra_v[k];
                    if (ap && area >= 0 && !rb_check_effect_position(ap, area)) {
                        rb_free_ability(&ab);
                        continue;
                    }
                }
                /* resolver.rs:695-734 -- the activation condition gates the
                   whole ability (cost AND effect) before anything is paid. */
                extern int rb_activation_condition_ok(GameState *g, int actor,
                                                      const AbilityEffect *e, int host_cid);
                int act_ok = rb_activation_condition_ok(g, pl, ab.effect, card);
                int cost_ok = 1;
                int cost_skipped = 0;
                if (act_ok && ab.cost && !rb_has_pending_choice(g)) {
                    cost_ok = rb_pay_cost(g, pl, ab.cost);
                    cost_skipped = rb_cost_optional_skipped();
                    if (rb_has_pending_choice(g) && ab.effect) {
                        g->queue.deferred = ab.effect;
                        g->queue.resume_host = card;
                        g->queue.resume_eff = ab.effect;
                        /* This inline resolution has NO queue entry, so
                           rb_entry_cost() is NULL when the pay/skip gate is
                           answered and rb_handle_optional_cost_payment would
                           have nothing to pay or run (measured: the H3 debut
                           cost accepted the E and granted no hearts). Park the
                           gated cost the same way the effect-driven move gate
                           does (cost.c:1409-1417, move.c:1232-1241). Only for
                           the gate itself: a child prompt owns its own data. */
                        if (strstr(g->queue.pending.target, "pay_optional")) {
                            extern void rb_park_optional_cost(const AbilityEffect *cost);
                            rb_park_optional_cost(ab.cost);
                        }
                        fprintf(stderr, "[DEBUT_COST_PENDING] card=%d deferred=%p eff=%p cur=%d n=%d state=%d\n",
                                card, (void *)g->queue.deferred, (void *)ab.effect,
                                g->queue.cur, g->queue.n_entries, g->queue.state);
                    }
                }
                rb_drain_ability_queue(g);
                /* gates.rs:195-213 `optional_cost_skip_gate` is a POST_COST_GATE:
                   an optional cost that resolved as a skip
                   (optional_cost_result == Some(false)) stops the resolution
                   before the effect. The C has no gate table here, so the same
                   verdict arrives through rb_cost_optional_skipped(). */
                if (act_ok && cost_ok && !cost_skipped && ab.effect && !rb_has_pending_choice(g))
                    rb_execute_effect_ex(g, pl, ab.effect, card);
                rb_drain_ability_queue(g);
                if (rb_has_pending_choice(g)) {
                    /* A child effect deferred a pending choice; its resume parks
                       a raw pointer (g->queue.resume_parent) into THIS ability's
                       cost/effect tree, so rb_free_ability must not free it out
                       from under the deferred choice. Detach the trees into the
                       match-boundary retirement list (see the top of this file):
                       the prompt can still walk them, and rb_game_destroy frees
                       any that no queue/keepalive owner already released.

                       Releasing on the next 登場 is NOT safe: closing the prompt
                       does not release the tree, because the queue keeps raw
                       pointers into it (g->queue.deferred / resume_eff) and a
                       later rb_drain_ability_queue walks them. A pool that
                       released on the next 登場 was measured to SEGFAULT
                       tests/test_baton_touch.c (use-after-free after the prompt
                       closed). Retiring at match destruction avoids both the
                       UAF and the ~62 KB/match unbounded leak.

                       The rest of the card's debut abilities are enqueued as
                       real entries instead of being dropped: in Rust each one
                       is its own queue entry (trigger_scan.rs ->
                       trigger_auto_ability), so after the answer they resolve
                       in order. Without this the loop below fell through with
                       the prompt still open and its `!rb_has_pending_choice`
                       gate silently skipped every later ability (measured:
                       parity_condition_and_effect, 果南 ab#1 never ran). */
                    rb_detached_trees_track(ab.cost);
                    rb_detached_trees_track(ab.effect);
                    ab.cost = NULL;
                    ab.effect = NULL;
                    extern int rb_queue_debut_remaining(GameState *g, int pl, int card_id,
                                                        int first_idx, int is_baton);
                    rb_queue_debut_remaining(g, pl, card, ai + 1, is_baton);
                    rb_free_ability(&ab);
                    break;
                }
                /* Only restore when this resolution left nothing parked: a
                   pending choice owns the working selection until it is
                   answered (the resume path reads it). */
                if (!rb_has_pending_choice(g)) g->n_selected_cards = saved_n_selected;
            }
            rb_free_ability(&ab);
        }
    }
    /* resolver.rs:1161 publishes activating_card for the WHOLE resolution and
       clears it in finish_ability_resolution -- a prompt is a pause of that
       resolution, not its end. The same rule the selection restore above
       follows (resolver.rs:235, kept while parked) applies here: an open choice
       owns activating_card until it is answered, and the answer path re-reads
       it as the ability's own card. Restoring it here while parked made the
       change_state tail of 近江彼方's debut resolve 「このメンバー」 against the
       DEPLOYED member (the position prompt's resume_host, 3007) instead of
       Kanata (3006). MEASURED: DEBUG [EXEC_CHANGE_STATE] applying card_id=3007.
       Rust deployed_member_blade_heart_wait_test.rs:38-53 waits KANATA. */
    if (!rb_has_pending_choice(g)) g->activating_card = saved_activating;
    g->current_is_baton = 0;
    /* A member placed on stage is an event that triggers that player's 自動
        (Auto) abilities — mirrors engine/src/turn/actions.rs
        handle_play_member_to_stage → trigger_auto_abilities_for_player. */
    rb_fire_auto(g, pl);
    rb_drain_ability_queue(g);
    /* phases.rs:2123 — handle_play_member_to_stage tail:
           game_state.process_pending_auto_abilities(&player_id);
           game_state.recalculate_constants();
           ...
           game_state.mods.remove_cost_modifier_set(card_id);
       The pre-play recalc at the top of this function runs while the card is
       still in hand, so zone-gated 常時 cost modifiers (self_target + source
       stage/hand) only resolve here, after placement and the debut/auto sweep.
       The set-cost clear (:2137) is LL-bp7-001's one-shot play-time override. */
    rb_recalc_constants(g);
    rb_mods_clear_cost_set(&g->mods, card);
    rb_free_card(&c);
    g->play_depth--;
    explicit_play_clear();
    return 1;
}

/* ═══════════════ play_double_baton (phases.rs:936-1087) ═══════════════
 *
 * The EXPLICIT half of the double baton, i.e. the one Rust reaches when the host
 * names the two areas in `card_indices`. rb_complete_double_baton above is the
 * C's stand-in for the half Rust never had to provide: it AUTO-DETECTS that the
 * card carries a play_baton_touch with count > 1, offers every pair as a
 * SelectTarget (engine.c:653-675) and finishes here, so the host is shown the
 * pairs but never chooses one. Rust has no such auto-detect: the UI emits the
 * pair and phases.rs:1182-1192 reads it back.
 *
 * `card_indices` is a pair of AREA INDICES, and MemberArea::ALL is
 * [LeftSide, Center, RightSide] (core/zones.rs:68-72) — the same order as the C's
 * RB_STAGE_SIZE 0..2 slots, so the indices are usable directly.
 *
 * `place` is `stage_area.unwrap_or(db_areas[0])` (phases.rs:1196): which of the
 * two vacated areas the arrival lands in. */
/* Rule 9.6.2: the same member-play procedure as rb_play_member_ex, for the
   explicit two-area double baton -- specify both areas (9.6.2.1.2),
   determine and pay cost (9.6.2.3), place the member (9.6.2.4.1).
   Rule 9.6.2.3.3 reduces the cost by the members replaced by baton touch. */
int rb_play_double_baton_ex(GameState *g, int pl, int hand_idx, int a1, int a2, int place) {
    if (!g) return 0;
    if (hand_idx < 0 || hand_idx >= g->p[pl].hand.n) return 0;
    if (a1 < 0 || a1 >= RB_STAGE_SIZE || a2 < 0 || a2 >= RB_STAGE_SIZE || a1 == a2) return 0;
    /* phases.rs:1196 / :1899-1901 — stage_area.unwrap_or(db_areas[0]):
     * every caller already resolved the None default to pair[0], so `place`
     * is the EXPLICIT landing area and need not be one of the two baton
     * areas (double_baton with Left+Right touched lands in Center). The old
     * `place != a1 && place != a2` guard silently moved that Center landing
     * onto a1 (measured duo_pb2_000_double_aqours_touch_places_one_when_one_-
     * chosen: ST 1 - DUO - became ST 1 DUO - -). Only clamp out-of-range. */
    if (place < 0 || place >= RB_STAGE_SIZE) place = a1;
    RbPlayer *P = &g->p[pl];
    int pair[2];
    pair[0] = a1;
    pair[1] = a2;
    if (g->play_depth > 4) return 0;
    /* A top-level play is a NEW movement batch. Rust's this_batch_triggered_
       ability_ids (queue.rs:236-243) is cleared when the previous batch
       drained, and the C's drained-batch tail does not run on every play entry
       point, so clear here instead: a key left by the previous event vetoed
       this one (parity_jidou_watch setsuna_turn2_budget). Only at depth 0 --
       an effect-driven nested play is part of the outer batch and must not
       reset its dedupe set. */
    if (g->play_depth == 0) g->n_batch_triggered_keys = 0;
    g->play_depth++;
    int cid = P->hand.cards[hand_idx];

    /* phases.rs:948 card_cost — base cost, no play-time reduction yet. */
    Card c;
    if (!rb_decode_card_by_index((uint32_t)cid, &c)) { g->play_depth--; return 0; }
    /* phases.rs:1931-1939 — the hook runs before the double-baton arm too. */
    if (!g->ptc_resuming) {
        int hr = rb_play_time_cost_hook(g, pl, cid, hand_idx, place, 0, a1, a2);
        if (hr != 0) {
            rb_free_card(&c);
            g->play_depth--;
            return hr > 0 ? 1 : 0;
        }
    }
    int card_cost = (int)c.cost;

    /* phases.rs:949-970 — the COMBINED reduction is each replaced member's
     * floored cost, floored_cost = saturate(base + mod).max(1)
     * (core/constants.rs:116), so a net-zero modifier prices at 1, never 0.
     * Q326: the baton discount also applies when the replaced member is
     * waited. */
    /* Rule 9.6.2.3.3: each replaced member's cost reduces the energy to pay
       for the baton touch. */
    int combined = 0;
    for (int k = 0; k < 2; k++) {
        int existing = P->stage[pair[k]];
        if (existing == RB_EMPTY_SLOT) continue;
        Card ec;
        int base = 0;
        if (rb_decode_card_by_index((uint32_t)existing, &ec)) {
            base = (int)ec.cost;
            rb_free_card(&ec);
        }
        int floored = base + rb_mods_get_cost(&g->mods, existing);
        if (floored < 0) floored = 0;
        if (floored < 1) floored = 1;   /* floored_cost's .max(1) */
        combined += floored;
    }
    /* phases.rs:983-993 — play-time reduction, then the combined baton credit. */
    int reduction = rb_calculate_play_cost_reduction(g, pl, P->hand.n, cid);
    int final_cost = card_cost - reduction;
    if (final_cost < 0) final_cost = 0;
    final_cost -= combined;
    if (final_cost < 0) final_cost = 0;
    /* phases.rs:994-1000 */
    /* Rule 9.6.2.3 / 5.9: pay the determined cost by waiting active energy. */
    if (final_cost > 0) {
        if (P->energy_active < final_cost) { rb_free_card(&c); g->play_depth--; return 0; }
        P->energy_active -= final_cost;
    }
    /* phases.rs:1001-1024 — cannot_baton_touch protection on BOTH named areas,
     * checked AFTER the payment (Rust's ordering; the Err leaves the paid
     * energy spent, which is what the C now does too). */
    for (int k = 0; k < 2; k++) {
        int existing = P->stage[pair[k]];
        if (existing == RB_EMPTY_SLOT) continue;
        if (rb_card_has_restriction(g, cid, existing, "cannot_baton_touch")) {
            rb_free_card(&c); g->play_depth--; return 0;
        }
    }
    /* phases.rs:1025-1037 — replace BOTH named members, in `db_areas` order, so
     * the LAST one to land is the last card in the waitroom. */
    int replaced[2];
    int n_replaced = 0;
    /* Rule 10.5.3-10.5.4: recycle the replaced members' under-cards by type. */
    for (int k = 0; k < 2; k++) {
        int existing = P->stage[pair[k]];
        if (existing == RB_EMPTY_SLOT) continue;
        for (int u = 0; u < P->under_cards[pair[k]].n; u++)
            rb_send_to_waitroom(g, pl, P->under_cards[pair[k]].cards[u]);
        P->under_cards[pair[k]].n = 0;
        rb_send_to_waitroom(g, pl, existing);
        P->stage[pair[k]] = RB_EMPTY_SLOT;
        P->stage_wait[pair[k]] = 0;
        g->stage_arrived[pl][pair[k]] = 0;
        replaced[n_replaced++] = existing;
    }
    /* phases.rs:1049-1055 — last_vacated_stage_area is the OTHER (non-placement)
     * vacated area, which is what the empty_area / deployment effects read. */
    g->baton_last_vacated_area[pl] = (pair[0] != place) ? pair[0] : pair[1];
    /* phases.rs:1056-1063 */
    for (int i = hand_idx; i + 1 < P->hand.n; i++) P->hand.cards[i] = P->hand.cards[i + 1];
    P->hand.n--;
    /* Rule 9.6.2.4.1: place the arriving member in the chosen area. */
    P->stage[place] = cid;
    P->stage_wait[place] = 0;
    g->stage_arrived[pl][place] = 1;
    /* Rule 9.6.2.3.3.1: the two baton touches raise the baton-touch event. */
    /* phases.rs:1064-1067 — TWO baton touches, both naming the arriving card. */
    rb_record_baton_touch(g, pl, cid);
    rb_record_baton_touch(g, pl, cid);
    /* phases.rs:1068-1071 — the replaced identity is the LAST waitroom card. */
    g->baton_touch_replaced_member_id = n_replaced > 0 ? replaced[n_replaced - 1] : -1;
    g->baton_touch_replaced_member_cost = combined;
    g->baton_touch_zero_cost = final_cost == 0;
    /* phases.rs:1072-1074 */
    g->debut_count_this_turn[pl]++;
    rb_record_card_appearance(g, cid, RB_ZONE_HAND);
    g->baton_touch_arriving_card_id = cid;
    g->baton_touch_used[pl] = 1;
    g->current_is_baton = 1;
    /* phases.rs:1076-1080 — trigger_debut_abilities(..., baton_touch_used = true, ..)
     * is exactly the state published above for rb_trigger_debut to read
     * (src/turn/triggers.c:223), then both auto sweeps and the pending drain. */
    g->recently_moved[0] = n_replaced > 0 ? replaced[0] : cid;
    g->n_recently_moved = 1;
    rb_fire_debut(g, pl, cid);
    rb_fire_auto(g, pl);
    rb_fire_auto(g, 1 - pl);
    rb_drain_ability_queue(g);
    /* phases.rs:1082 */
    rb_recalc_constants(g);
    g->current_is_baton = 0;
    rb_free_card(&c);
    g->play_depth--;
    explicit_play_clear();
    return 1;
}

/* Activation-tree ownership (DEFECT 4).
 *
 * g->activation_act + g->activation_keepalive + g->activation_keepalive_valid
 * are a SINGLE slot carrying one activation's AbilityEffect wrapper tree plus
 * the decoded Ability that owns its cost/effect subtrees, kept alive across the
 * choice round-trip. choice.c:4696-4703 releases the pair when the prompt
 * closes, and the inline teardown at the bottom of rb_activate_card releases it
 * when no prompt is left. g->activation_keepalive is a shallow copy of an owning
 * type, so the pair must have exactly one owner at all times.
 *
 * rb_activate_card is RE-ENTRANT: an ability effect can activate another card's
 * ability mid-resolution, and there are two entry points (rb_activate_ability
 * below and rb_execute_main_phase_action further down). The old code published
 * into the slot unconditionally, so a nested activation CLOBBERED the outer
 * pair with no free of the prior value: the outer tree leaked in full and
 * choice.c then freed only the newest one, so the outer AbilityEffect tree plus
 * its cost/effect subtrees were never reclaimed. Repeated on every nested
 * activation across a game, that is unbounded growth.
 *
 * The guard is a save/restore of the slot, NOT a free of the outer tree:
 *   - on entry, save whatever the caller had published;
 *   - publish this activation's pair;
 *   - on exit with NO prompt open, release THIS pair and restore the saved slot,
 *     so the outer frame's own teardown still finds its tree and frees it;
 *   - on exit WITH a prompt open, leave THIS pair published. The queue holds raw
 *     pointers into it (g->queue.pending / resume_parent / deferred), so it must
 *     survive and choice.c owns its release. The saved (outer) pair is
 *     deliberately NOT restored in that case: restoring it would make choice.c's
 *     tail free the outer tree while the prompt is still walking the inner one.
 *     That residual is bounded by the nesting depth of ONE activation; it is the
 *     same "known bounded leak" shape ability_queue.c:1286-1291 documents, and
 *     strictly smaller than the pre-guard behaviour, which leaked on every
 *     nested activation whether or not a prompt was involved.
 *
 * The outer's tree is never freed from the inner frame: the outer effect VM is
 * still walking it, so freeing it here would be a use-after-free.
 *
 * OWNERSHIP RULE UNCHANGED: the pair still has exactly one owner, and
 * ability_queue.c's rb_drain_keep_alive keeps its "if the slot is taken, leave
 * the tree detached" contract intact — it tests activation_keepalive_valid
 * before publishing, and this guard only ever adds a restore around that. */
static int rb_activate_act_depth = 0;

/* ONE accepted activation: publish activating_card, wrap cost+effect as a single
   resolution tree, run it, tear the keepalive down (or hand it to choice.c when
   a prompt is still open), and spend the use. `ability_index` is the index the
   resolution is keyed on — a printed slot number, or
   RB_GAINED_ABILITY_INDEX_BASE + gained_idx for a gained activation, which is
   the same encoding every other (card_id, ability_index) pair in the tree uses
   (rabuka.h:2816-2835). Both callers below go through here, so a gained
   activation cannot drift from a printed one.

   `ab` is NOT consumed: the keepalive is a by-value copy of the struct, and on
   the prompt-open path choice.c owns the release of that copy. The caller keeps
   whatever it allocated. */
static int activate_resolved_ability(GameState *g, int pl, int card_id,
                                      int ability_index, const Ability *ab) {
    /* Rule 9.4.2: paying a cost executes the actions written in the cost;
       Rule 9.4.2.2: multiple cost actions run in text order; Rule 9.4.2.3:
       a cost that cannot be paid in full cannot be paid at all. */
    /* turn/actions/mod.rs:548-550 — `game_state.activating_card =
       Some(card_id)` is published BEFORE any cost logic, with the comment
       "so self-referential filters resolve to this card", and stays
       published across the cost's choice round-trip
       (resolver.rs:1161 publishes, resolver.rs:1091 clears at
       finish_ability_resolution). Save/restore rather than clear: the
       queue path publishes the same field with a re-entry depth guard
       (game_state_abilities.c:1919-1928) and a nested resolution inside
       this one will reset it to -1, so the value must be put back on the
       way out — a stale card id here would make a LATER, unrelated
       ability believe it is paying its own self_cost. */
    int saved_act = g->activating_card;
    g->activating_card = card_id;

    /* DEFECT FIX — turn/actions/mod.rs:553-564, the mandatory-cost refusal the
     * C did not have at all. Rust, immediately after publishing
     * activating_card and BEFORE the hand removal:
     *     // Mandatory costs must be fully payable BEFORE anything happens
     *     // (Rule 9.4.2.3 / Q56): a mandatory-unpayable activation is refused
     *     // here, never fizzled at resolution. Optional components skip at pay
     *     // time (wakana bp2-008, umi Q228) and are excluded from this check;
     *     // energy stays owned by check_mandatory_activation_cost above.
     *     if let Some(ref cost) = ability.cost {
     *         AbilityResolver::validate_mandatory_cost(
     *             game_state, &cost.0, Some(card_id))?;
     *     }
     * `?` propagates out of handle_use_ability, so nothing is paid and the
     * effect never runs. The C instead built the cost+effect tree and ran it
     * (engine.c:1149 onward), so `rb_pay_cost` paid whatever leg it could and
     * the EFFECT STILL RAN on a partially-paid mandatory cost, and the hand
     * removal at mod.rs:570-573 had already happened.
     *
     * REACHABILITY: 100 of the 985 corpus abilities are 起動 carrying a
     * mandatory non-energy cost (measured over cards/abilities.json; the leaves
     * are move_cards / change_state / reveal, not pay_energy). 100 of 985.
     *
     * Two concrete differences, both live on real cards:
     *   - card_id is passed EXPLICITLY (handlers.rs:192-196), because
     *     gs.activating_card is not set when the offer is generated. The pay-time
     *     twin rb_validate_cost passes RB_ACTIVATING_DERIVED instead, so every
     *     `self_cost` filter resolved against a derived card rather than the
     *     activating one — e.g. PL!-bp4-003-P's "put THIS member from the stage
     *     to the waitroom" and PL!SP-bp7-008-{P,R}'s "put THIS member to WAIT".
     *   - a whole optional / any_number / max cost resolves to pay-zero-or-skip
     *     (handlers.rs:286-291) and a ChoiceCondition leg passes (handlers.rs
     *     :302), so a 「…してもよい」 leg can never withhold the activation.
     *     rb_validate_cost walks both, so it refuses activations Rust offers.
     *
     * NOTE for the offer-side twin (game_setup.c:1199 — cluster C's file, and
     * NOT landed, see engine_c_wip/AUDIT_actions_setup.md 5-2): it is the same
     * gate Rust calls at game_setup.rs:2188 and :2295. One of the 100 —
     * ability 325, PL!-pb2-012-P+(ab#1) — is a `sequential_cost` whose second
     * leg IS a `choice_condition`, and 325 is also one of the two abilities K7
     * flagged as decoding from a different byte slice in Rust than in C. That
     * landing needs a 325-specific A/B before it lands. */
    if (ab->cost && !rb_validate_mandatory_cost(g, pl, ab->cost, card_id)) {
        fprintf(stderr, "[ACT_VALIDATE] card=%d cost_action=%s REFUSED\n", card_id,
                ab->cost->action ? ab->cost->action : "-");
        g->activating_card = saved_act;
        return 0;
    }
    {
        /* handlers.rs check_mandatory_activation_cost -- the energy half of the
           activation gate, absent C-side until now. */
        extern int rb_check_mandatory_activation_cost(const GameState *g, int actor,
                                                      const AbilityEffect *cost);
        if (ab->cost && !rb_check_mandatory_activation_cost(g, pl, ab->cost)) {
            fprintf(stderr, "[ACT_VALIDATE] card=%d cost_action=%s REFUSED (energy)\n",
                    card_id, ab->cost->action ? ab->cost->action : "-");
            g->activating_card = saved_act;
            return 0;
        }
    }
    fprintf(stderr, "[ACT_VALIDATE] card=%d cost_action=%s accepted\n", card_id,
            (ab->cost && ab->cost->action) ? ab->cost->action : "-");
    /* resolver.rs:1105-1112 pay_ability_cost -> adjusted_cost_after_modify
       (resolver.rs:1396-1487): the ability effect's per-unit modify_cost is
       folded into the cost BEFORE the cost handlers read its count. The queue
       path does this in pca_resolve_entry (game_state_abilities.c:3404+) and
       the standalone resolver at resolver.c:1065; THIS inline activation path
       built its tree from the raw cost, so PL!-pb1-007-R's 「成功ライブカード
       1枚につき、控え室に置く手札の数が1枚減る」 still asked for the full 3.
       In place: `ab` is this activation's own decode, kept alive across the
       prompt by activation_keepalive, and rb_free_ability releases every extra
       slot (vm.c:455) -- so no clone/inserted-index bookkeeping is needed. */
    if (ab->cost) {
        extern void rb_resolver_fold_cost_reduction(GameState *g,
                                                    AbilityEffect *cost,
                                                    const Ability *ability);
        rb_resolver_fold_cost_reduction(g, ab->cost, ab);
    }
    /* rb_cost_optional_skipped() (cost.c:47) is a STICKY latch: a
       decline sets it, the next cost PAYMENT clears it. Sample it before
       the tree runs so only a 0->1 transition can be attributed to THIS
       activation's cost. */
    int pre_skipped = rb_cost_optional_skipped();
    /* Mirror Rust resolver::resolve_ability: cost then effect are one
        ability resolution. Wrap them in a single heap effect tree so an
        optional cost that emits a pay/skip choice bridges to the effect via
        the resume_parent/resume_child continuation. The decoded ability is
        kept alive in g->activation_keepalive across the choice round-trip. */
    AbilityEffect *act = (AbilityEffect *)malloc(sizeof(AbilityEffect));
    memset(act, 0, sizeof(*act));
    act->n_child = 0;
    {
        extern void rb_ledger_effect_alloc(const AbilityEffect *e);
        rb_ledger_effect_alloc(act);
    }
    if (ab->cost)   act->child[act->n_child++] = ab->cost;
    if (ab->effect) act->child[act->n_child++] = ab->effect;
    /* DEFECT 4 re-entrancy guard — see the ownership note above. */
    AbilityEffect *saved_act_slot = g->activation_act;
    Ability saved_keepalive = g->activation_keepalive;
    int saved_keepalive_valid = g->activation_keepalive_valid;
    int saved_next_child = g->activation_next_child;
    rb_activate_act_depth++;
    g->activation_act = act;
    g->activation_next_child = -1;
    g->activation_keepalive = *ab;
    g->activation_keepalive_valid = 1;
    g->n_recently_moved = 0;
    rb_execute_effect_ex(g, pl, act, card_id);
    rb_drain_ability_queue(g);
    if (!g->queue.has_pending) {
        /* DEFECT 4 — teardown. The old body was:
             act->n_child = 0;
             g->activation_keepalive.cost = NULL;
             g->activation_keepalive.effect = NULL;
             rb_free_ability(&g->activation_keepalive);
             free(g->activation_act);
         Nulling cost/effect before rb_free_ability means rb_free_ability
         (vm.c:1180-1185, which is what actually walks
         effect_free(a->cost) / effect_free(a->effect)) never sees them:
         BOTH AbilityEffect subtrees leaked on every activation that did
         NOT leave a prompt open — the majority path, so this alone was
         unbounded growth over a game. choice.c:4696-4703 does NOT null
         them, which is why the interactive path reclaimed them and made
         the inline path look correct by comparison.

         act is a plain wrapper that is released with free(), so it never
         owned its children; ab (the keepalive) owns them. Clearing
         n_child and letting rb_free_ability walk the keepalive is the
         total, single-owner release: each of cost, effect and act is
         freed exactly once. */
        /* Retire a continuation parked into the trees released below before
         * they are freed -- the same dangling-slot hazard the answer tail
         * documents (choice.c rb_retire_dangling_continuation). */
        extern void rb_retire_dangling_continuation(GameState *g);
        rb_retire_dangling_continuation(g);
        act->n_child = 0;
        rb_free_ability(&g->activation_keepalive);
        g->activation_keepalive_valid = 0;
        {
            extern void rb_ledger_effect_freed(const AbilityEffect *e, const void *ra);
            rb_ledger_effect_freed(act, __builtin_return_address(0));
        }
        free(act);
        g->activation_act = NULL;
        /* Restore the slot the caller had published so an enclosing
           activation's teardown still finds its own tree. */
        g->activation_act = saved_act_slot;
        g->activation_keepalive = saved_keepalive;
        g->activation_keepalive_valid = saved_keepalive_valid;
        g->activation_next_child = saved_next_child;
    }
    /* Prompt still open: THIS pair stays published and choice.c owns its
       release; the saved (outer) pair is NOT restored, or choice.c's tail
       would free the outer tree while the prompt walks the inner one.
       See the ownership note above. */
    rb_activate_act_depth--;
    /* ── USE LIMIT RECORD ── ability/gates.rs:279-335
       (record_use_limit) / turn/actions/mod.rs:1488-1500
       (finish_paid_ability). One accepted activation spends exactly one
       use. The C spends it at RESOLUTION time, not at enqueue
       (game_state_abilities.c:2001-2032, whose `use_limit_recorded` flag
       is what stops the resolution-time gate from rejecting the entry
       that just consumed it), and this inline path owns no queue entry at
       all, so it has to record for itself.

       A DECLINED optional cost must not spend the activation —
       finish_paid_ability:1492 guards on
       `snap.cost_entry_opt_result != Some(false)`. The verdict is only
       knowable once the prompt is closed, and that is guaranteed here:
       cost.c's decline path (rb_handle_optional_cost_payment,
       cost.c:1195-1218) clears has_pending and settles the latch
       synchronously, so a still-open prompt always means the cost has NOT
       been declined yet — recording then matches Rust recording at
       Final/finish_paid_ability once the round-trip completes. */
    int declined = ab->cost && rb_cost_optional_skipped() && !pre_skipped;
    if (ab->use_limit > 0 && !declined)
        rb_record_use(&g->queue, card_id, ability_index, g->turn);
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[USE_REC_E] g=%p q=%p turn=%d q_turn=%d n_uses=%d rec=%d\n",
                (void *)g, (void *)&g->queue, g->turn, g->queue.use_turn,
                g->queue.n_uses, rb_use_count(&g->queue, card_id, ability_index, g->turn));
    g->activating_card = saved_act;
    /* 1 = the activation ran. 0 = refused by the mandatory-cost gate above,
     * which is Rust's `?` at actions/mod.rs:559-563: the caller must then NOT
     * count the ability as matched, so rb_activate_card neither reports success
     * nor lets the default-ability fallback claim a card whose 起動 was
     * refused. */
    return 1;
}

/* turn/actions/mod.rs:430-454 find_gained_activation.
 *
 * Rust falls back to a RUNTIME-GAINED 起動 when no printed 起動 on the card is
 * an activation candidate (actions/mod.rs:544-547). The gained list lives in
 * `game_state.gained_card_abilities` — the C twin is the gained store behind
 * rb_card_num_gained_abilities / rb_resolve_card_ability_at
 * (src/core/game_state_abilities.c:322-345), addressed as
 * RB_GAINED_ABILITY_INDEX_BASE + gained_idx.
 *
 * Two rules are ported verbatim and both matter:
 *   - the card must be ON STAGE (mod.rs:445-446 `player.stage.stage.contains`),
 *     so a gained ability cannot be activated from hand or discard;
 *   - the FIRST gained 起動 wins (mod.rs:434-440 `iter().find(...)`), and the
 *     returned index is the ENCODED one, which is what the use-limit key and
 *     the activation queue id are keyed on (mod.rs:451 activation_ability_id).
 *
 * What Rust deliberately does NOT do here, and this port therefore does not
 * either: find_gained_activation applies no use-limit gate and no
 * mandatory-cost payability check. Those run AFTER the AbilityActivation is
 * chosen (mod.rs:549-566), which is where activate_resolved_ability's
 * rb_record_use sits.
 *
 * Returns the gained slot number, or -1 for "no gained activation". */
static int find_gained_activation_index(const GameState *g, int pl, int card_id) {
    if (!g || pl < 0 || pl > 1 || card_id < 0) return -1;
    int on_stage = 0;
    for (int q = 0; q < RB_STAGE_SIZE; q++)
        if (g->p[pl].stage[q] == card_id) { on_stage = 1; break; }
    if (!on_stage) return -1;
    int n = rb_card_num_gained_abilities(g, card_id);
    for (int i = 0; i < n; i++) {
        Ability ab;
        if (!rb_resolve_card_ability_at(g, card_id,
                                        RB_GAINED_ABILITY_INDEX_BASE + i, &ab))
            continue;
        int is_activate = ab.triggers && strstr(ab.triggers, "起動");
        rb_free_ability(&ab);   /* the deep copy is ours; this probe does not keep it */
        if (is_activate) return i;
    }
    return -1;
}

/* Activate a card's ability by card id. Mirrors Rust's `GameState::activate_ability`:
    the card may expose several abilities (RAKA_CARD_ABILITY_PAIRS); the manual
    "activate" action runs the one(s) whose trigger is 起動 (Activate). Apply each
    matched ability's cost BEFORE its effect. Falls back to the card's single
    default `ability_idx` when no 起動 ability exists (e.g. debut-only members),
    and — since this port — to a runtime-GAINED 起動 when no printed 起動 is a
    candidate (turn/actions/mod.rs:544-547 find_gained_activation). */
/* Rule 7.7.2.1: in the main phase's play timing the turn player may choose
   one 起動 ability and play it; Rule 9.6.2 gives the play procedure.
   `ability_index < 0` = legacy "first activatable 起動" (Rust
   execute_main_phase_action with ability_index=None); `>= 0` = Rust
   handle_use_ability with requested_ability_index=Some(idx): only that printed
   index (or that gained slot past RB_GAINED_ABILITY_INDEX_BASE) is eligible,
   and the default-ability fallback never runs (turn/actions/mod.rs:510-558). */
int rb_activate_card_ex(GameState *g, int pl, int card_id, int ability_index) {
    int any = 0, matched = 0, has_activate = 0;
    int n = rb_card_num_abilities((uint32_t)card_id);
    for (int a = 0; a < n; a++) {
        if (ability_index >= 0 && a != ability_index) continue;
        uint32_t aidx;
        if (!rb_card_get_ability_idx((uint32_t)card_id, a, &aidx)) continue;
        Ability ab;
        if (!rb_decode_card_ability((uint32_t)card_id, a, &ab)) continue;
        int is_activate = ab.triggers && strstr(ab.triggers, "起動");
        if (is_activate) {
            has_activate = 1;
            /* activation_position gate (zones::check_effect_position -- the
               same helper the offer sites use at game_setup.c:1258 and
               triggers.c:279). The DIRECT activation path had no such check,
               so a center-only 起動 was accepted from another area. Rust never
               offers it there in the first place. */
            {
                int area = -1;
                for (int s = 0; s < RB_STAGE_SIZE; s++)
                    if (g->p[pl].stage[s] == card_id) { area = s; break; }
                const char *ap = NULL;
                for (int k = 0; ab.effect && k < ab.effect->n_extra; k++)
                    if (ab.effect->extra_k[k] && ab.effect->extra_v[k] &&
                        !strcmp(ab.effect->extra_k[k], "activation_position"))
                        ap = ab.effect->extra_v[k];
                if (ap && area >= 0 && !rb_check_effect_position(ap, area)) continue;
            }
            /* USE LIMIT — turn/actions/mod.rs:519-528 (handle_use_ability) with
               ability/util.rs:78-89 (ability_under_use_limit). A 起動 that
               carries 「{{ターン1回}}」 whose use is already spent THIS turn is
               not a candidate: Rust `continue`s to the next ability, so no cost
               is paid and no effect runs. Without this the C accepted a second
               起動 every turn — PL!SP-bp1-003-P and PL!S-bp3-001-R＋ both
               granted their live-total-score +1 twice, and rb_use_count stayed 0
               after the first activation. */
            if (ab.use_limit > 0 &&
                rb_use_limit_reached(&g->queue, card_id, a, ab.use_limit, g->turn))
                continue;
            /* Rust actions/mod.rs:559-563 `?` -- a mandatory-unpayable 起動 is
             * REFUSED, so it is not a match and contributes nothing. The
             * activation-CONDITION gate is deliberately NOT checked here:
             * handle_use_ability (turn/actions/mod.rs:466-560) never consults
             * it -- gates.rs:42-65 ability_activation_gate_holds is an
             * OFFER-side predicate (game_setup.rs) only. Adding it to this path
             * refused activations Rust accepts (parity_deploy_multi D16/D17,
             * parity_ability_mod). */
            /* Rust actions/mod.rs:549-551 -- ONE ability per activation:
               `ability_to_activate = Some(..); break;`. The C loop used to
               run EVERY activatable 起動 on the card in one call, so a card
               with two kidou abilities paid (and resolved) both: measured
               parity_state_per_card N, where 近江彼方's 2E-draw AND the
               discard->activate leg both fired and the second leg's prompt
               hijacked the first leg's outcome. */
            if (!activate_resolved_ability(g, pl, card_id, a, &ab)) continue;
            any = 1;
            matched++;
            break;
        }
        /* Don't free ab.cost/ab.effect here - the keepalive inside
           activate_resolved_ability owns them, not this decode. */
    }
    /* turn/actions/mod.rs:544-547 — no printed 起動 was accepted, so try the
       gained store before the default-ability fallback below. The gained scan
       runs on EVERY card, not only one that printed 起動 abilities: a gained
       起動 is exactly the case where the printed list has none, which is why
       this arm used to be unreachable. */
    if (matched == 0 && (ability_index < 0 ||
                         ability_index >= RB_GAINED_ABILITY_INDEX_BASE)) {
        int gidx = find_gained_activation_index(g, pl, card_id);
        /* Rust find_gained_activation (turn/actions/mod.rs:400-440): requested
           index past GAINED_ABILITY_INDEX_BASE selects exactly that gained slot. */
        if (ability_index >= RB_GAINED_ABILITY_INDEX_BASE &&
            gidx != ability_index - RB_GAINED_ABILITY_INDEX_BASE) gidx = -1;
        if (gidx >= 0) {
            Ability gab;
            if (rb_resolve_card_ability_at(g, card_id,
                                           RB_GAINED_ABILITY_INDEX_BASE + gidx, &gab)) {
                /* Deliberately NOT rb_free_ability'd: on the prompt-open path
                   choice.c has already released the keepalive copy, and on the
                   closed path the copy is released and this probe's own deep
                   clone is the same shape the printed loop above leaves. */
                /* Same refusal rule as the printed arm (actions/mod.rs:559-563).
                 * `continue` is unavailable here because this is not a loop, so a
                 * refusal simply leaves any = 0 / matched = 0, which is exactly
                 * what the printed arm's `continue` achieves. */
                if (activate_resolved_ability(g, pl, card_id,
                                               RB_GAINED_ABILITY_INDEX_BASE + gidx,
                                               &gab)) {
                    any = 1;
                    matched++;
                }
            }
        }
    }
    /* Rust reports "No activatable ability found for this card at its current
       location" (turn/actions/mod.rs:545-546) when every 起動 candidate was
       refused. The default-ability fallback below must therefore NOT run for a
       card that HAS 起動 abilities which the use-limit gate turned down —
       otherwise a refused second 起動 silently re-runs the card's default
       ability and grants its effect all over again. */
    if (matched == 0 && !has_activate && ability_index < 0) {
        /* Fallback: single default ability (debut/auto-only members). */
        Card c;
        if (rb_decode_card_by_index((uint32_t)card_id, &c)) {
            if (c.ability) {
                if (c.ability->cost)   { g->n_recently_moved = 0; rb_execute_effect_ex(g, pl, c.ability->cost, card_id); rb_drain_ability_queue(g); any = 1; }
                if (c.ability->effect)  { g->n_recently_moved = 0; rb_execute_effect_ex(g, pl, c.ability->effect, card_id); rb_drain_ability_queue(g); any = 1; }
            }
            rb_free_card(&c);
        }
    }
    return any;
}

int rb_activate_card(GameState *g, int pl, int card_id) {
    return rb_activate_card_ex(g, pl, card_id, -1);
}

/* Answer a play paused by the play-time cost hook. Kept as a thin compatibility
 * wrapper over the prompt resume routes (rb_ptc_answer_target /
 * rb_ptc_answer_select_card): accept answers Yes to the Yes/No prompt (and, for
 * the WaitStage payment prompt, picks the first `count` filtered candidates);
 * decline answers No. Returns the placement result (0 if nothing was pending /
 * placement failed). */
/* Rule 9.6.2.3.2: cost-modifying effects are applied to determine the total
   play cost. An alternative play cost is one such modifier; once chosen, the
   play resumes and pays it. */
int rb_complete_play_with_cost(GameState *g, int pl, int accept) {
    (void)pl;
    if (!g || !g->ptc_active) return 0;
    if (rb_has_pending_choice(g)) {
        RbChoice *ch = &g->queue.pending;
        if (ch->kind == RB_CHOICE_SELECT_TARGET)
            return rb_ptc_answer_target(g, accept ? 1 : 0);
        if (ch->kind == RB_CHOICE_SELECT_CARD) {
            int sel[8];
            int n = ch->count;
            if (n > ch->n_filtered_indices) n = ch->n_filtered_indices;
            if (n > 8) n = 8;
            if (!accept) n = 0;
            for (int i = 0; i < n; i++) sel[i] = i;
            return rb_ptc_answer_select_card(g, sel, n);
        }
    }
    return 0;
}

int rb_activate_ability(GameState *g, int pl, int hand_idx) {
    RbPlayer *P = &g->p[pl];
    /* Restriction gate: a player (or specific card) under a cannot-activate
        lockout may not activate abilities. */
    if (g->player_cannot_activate[pl]) return 0;
    if (hand_idx >= 0 && hand_idx < P->hand.n &&
        rb_card_is_cannot_active(g, P->hand.cards[hand_idx])) return 0;
    if (hand_idx < 0 || hand_idx >= P->hand.n) return 0;
    return rb_activate_card(g, pl, (int)P->hand.cards[hand_idx]);
}

/* ── TOMBSTONE (2026-10-04). `rb_play_card` REMOVED.
 *
 * A dead global with NO Rust twin and a body that cannot be made faithful
 * against the signature it has. It is removed rather than kept as a stub
 * because it is a trap with a plausible name: it is the only function in the
 * tree that takes (game, player, hand index) and "plays a card", which is
 * exactly the call shape somebody would reach for.
 *
 * WHY IT WAS DEAD-WRONG, in the three ways that matter:
 *
 *  1. ENERGY CARDS WERE PLAYED INTO THE LIVE ZONE. The branch is
 *     `card_is_member(c) ? play member : move to live`, so any non-member went
 *     into `P->live`. An energy card is a non-member. Rule 7.2 sends energy to
 *     the energy zone; there is no energy branch here at all.
 *  2. THE LIVE-CARD PATH SKIPS EVERY LIVE-CARD RULE. `bag_remove_at` +
 *     `bag_push(&P->live, card)` and nothing else: no need-heart check, no
 *     `LiveCardZone::add_card` validation (zones.rs:523), no face-up flag, no
 *     auto-ability registration, no capacity check, and no phase check — the
 *     comment says "during live set" but nothing verifies the phase.
 *  3. IT PICKED THE FIRST FREE STAGE SLOT. Rust's member placement is
 *     `move_card_from_hand_to_stage(idx, area, use_baton_touch, ...)` with an
 *     explicit `area` (phases.rs:1260-1271); "first empty slot" is a policy the
 *     engine does not have.
 *
 * The live C route for a hand play is
 * rb_handle_play / rb_execute_play -> rb_play_member_ex
 * (src/turn/phase.c:1739-1746, which decodes the card first and refuses an
 * undecodable one before the request is latched). Do not reintroduce a
 * convenience wrapper in its place.
 */

/* ───────────────────────────── phases ─────────────────────────────
 *
 * THE TURN MACHINE IS rb_advance_phase (src/turn/phase.c:66), the C twin of
 * engine/src/turn/phases.rs:75 `TurnEngine::advance_phase`. Every test in the
 * tree drives it; rb_advance_phase is the only path a test reaches.
 *
 * This file used to carry a SECOND, parallel turn machine —
 * activate_wait_members / main_phase / live_phase / check_victory / rollover,
 * reachable only from rb_turn and therefore only from src/main.c:134's default
 * 200-turn batch loop. It is deleted. The five statics were not a second
 * implementation of the same rules; they were a different, much weaker set of
 * rules, and the CLI batch mode was the only thing that ever played by them:
 *
 *   activate_wait_members  4 lines, clearing stage_wait only. phase.c:45 is
 *                          the faithful twenty-line port: it also flips the
 *                          ORIENTATION modifier wait->active, honours
 *                          constant cannot_activate, respects
 *                          rb_mods_is_delayed_cannot_active, ticks the delayed
 *                          flags for this player's own cards, and recomputes
 *                          P->energy_active excluding delayed-cannot-active
 *                          energy (phases.rs:109-175). The 4-line copy did none
 *                          of that, so under the CLI a ウェイト member never
 *                          became アクティブ through the modifier and energy
 *                          activation never happened at all.
 *   main_phase             A greedy auto-player: play every affordable hand
 *                          card into the first free area, then run every staged
 *                          member's DEFAULT ability effect unconditionally
 *                          (the old lines 1513-1525). Rust has no such
 *                          sweep — the Main phase is host-driven
 *                          (game_setup.rs generate_main_phase_actions), and
 *                          firing a 登場 effect every single turn is not what
 *                          登場 means.
 *   live_phase             Auto-set live cards for BOTH seats from hand and
 *                          draw replacements, bypassing the
 *                          LiveCardSetFirstAttacker/SecondAttacker windows
 *                          (phases.rs:224-254) and rb_handle_set_live_card.
 *   check_victory          A deck-out rule with no Rust counterpart, racing the
 *                          real check. phase.c:244-249 is the faithful one and
 *                          is the branch the tests reach.
 *   rollover               Duplicates phase.c's VICTORY rollover — which
 *                          phase.c:277-279 already says in as many words
 *                          ("the other one lives in rb_end_turn ... the tests
 *                          reach THIS one"). Rust has exactly one rollover:
 *                          phases.rs:265-311.
 *
 * So rb_turn is now a THIN HEADLESS DRIVER over the tested machine, not a
 * second one: it advances rb_advance_phase until the turn counter moves, which
 * is exactly Rust's one round (first attacker's Active/Energy/Draw/Main, second
 * attacker's, then the live — phases.rs:90-314). The public name and signature
 * declared in include/rabuka.h:1709 are unchanged, so src/main.c:134 keeps
 * compiling and the CLI still plays whole rounds.
 *
 * PER-TURN RESETS, and why none of them stay here any more.
 * Rust clears its turn-scoped state in the rollover arm (phases.rs:277-311) and
 * phase.c's RB_PHASE_VICTORY arm is the C fold of that. The fields that used to
 * be re-zeroed here have ALL moved into that rollover, which is the only place
 * the turn counter moves and therefore the only place a rollover can be missed:
 *
 *   stage_arrived          Rust's deployed_this_turn (phases.rs:286-287); already
 *                          cleared by the rollover.
 *   baton_touch_used       Rust passes this per PLAY ACTION as an argument
 *                          (phases.rs:1076 -> trigger_scan.rs:73-83), so the C's
 *                          per-player latch is C-local. The rollover clears it.
 *   player_cannot_activate C twin of Rust's cannot_activate_members, which
 *   n_cannot_active_cards  phases.rs:279 DOES clear; the rollover does too.
 *   CORRECTION to the earlier claim here that tests/test_parity_restriction.c
 *   :947-948 "no longer has to zero the field by hand": it still zeroes it, at
 *   test_parity_restriction.c:465-466 / :923-924 / :1006-1007, and :947-948 is a
 *   `board_begin` call. Those are per-sub-test isolation on a fresh board, not
 *   the rollover, so the rollover clear at src/turn/phase.c:427-429 is still
 *   needed and still correct. RESIDUE: tests/ is not this task's to edit.
 *   n_prohibition          C-local prohibition notes (state.c/rules.c/misc.c
 *                          writers), no Rust analogue. Cleared by the rollover.
 *   n_selected_cards       C-local cross-effect selection buffer; choice.c clears
 *                          it on consume and the rollover now clears it too, so a
 *                          stale selection cannot leak into the next round on the
 *                          interactive or web path either.
 *
 * One round == until the turn counter moves (the rollover is the only writer, in
 * the VICTORY branch). RPS + mulligan + both attackers' normal phases + both
 * performance windows is ~16 advance steps; the cap is a runaway guard only.
 *
 * KNOWN AND DELIBERATE: this host PASSES the Main phase and the live-card-set
 * windows, so `rb_engine.exe <deck-dir>` in its default 200-turn mode now plays
 * an empty game (stage=0 live=0 score=0 at turn 201). That is not a regression:
 * the deleted main_phase/live_phase pair was ALSO reaching an empty board at the
 * same sample point (stage=0 live=0 score=0), it just got there through rules
 * that did not exist in Rust. Neither mode is a meaningful game, because neither
 * has a host with a policy — Rust's engine core has no auto-player either
 * (engine/src/bin/bot_p1.rs is where a policy lives, and it has no C twin).
 *
 * The correct follow-up is a host policy over rb_generate_action_candidates
 * (src/turn/phase.c:1351) plus a real answer for every prompt it opens; that is
 * NEW work on a surface no test covers, and an attempted first cut of it here
 * faulted inside the live-performance choice chain when it drained a mandatory
 * SelectCard with the skip answer. So it is deliberately NOT shipped here: the
 * ask was to remove the second turn machine and make the tested path the only
 * path, and that is done without adding an untested auto-player. */
/* Rule 7.1.2: a turn is the first attacker's normal phase, the second
   attacker's normal phase (7.3), then the live phase (7.8). A normal phase
   runs Active (7.4), Energy (7.5), Draw (7.6) and Main (7.7) in that order
   (7.3.3). This driver advances one such round. */
void rb_turn(GameState *g) {
    if (!g || g->winner != -1) return;

    /* See the table above: C-local turn-scoped state with no Rust clear site.
     *
     * These five clears are now REDUNDANT and are gone. rb_advance_phase's
     * turn rollover (src/turn/phase.c, the RB_PHASE_VICTORY arm) clears
     * player_cannot_activate, n_cannot_active_cards, baton_touch_used,
     * n_turn_state_changes and — since the n_prohibition / n_selected_cards fix —
     * n_prohibition and n_selected_cards, and it is the only place the turn
     * counter moves. Every exit from the loop below is therefore downstream of
     * that rollover having already run (`g->turn != start_turn`), or a finished
     * game (`g->winner != -1` / `g->phase == RB_PHASE_DONE`), so re-zeroing the
     * same fields at the top of the NEXT round is a no-op.
     *
     * Verified against the one caller: src/main.c:132-138 loops rb_turn, so
     * round N+1's prologue ran immediately after round N's rollover with nothing
     * in between to write those fields. The interactive path
     * (src/main.c:29-105) never calls rb_turn at all and reaches the rollover
     * through rb_advance_phase directly, which is the path that needed the
     * clear in the first place.
     *
     * NOT removed: explicit_play_clear(). That latch is per PLAY ACTION, not per
     * turn, so a round boundary is not its lifetime — rb_play_member_ex clears
     * it on every completed or refused play. */

    const int start_turn = g->turn;
    for (int step = 0; step < 256; step++) {
        if (g->winner != -1) return;
        /* Advance, then drain. rb_advance_phase refuses to move while a choice is
           open, so the drain has to be inside the loop or a round cannot progress
           past its first prompt. -1 is the skip answer, which is exactly what
           src/main.c:135 passed to the same call after this function returned. */
        if (!rb_has_pending_choice(g)) rb_advance_phase(g);
        if (g->winner != -1) return;
        int drain = 0;
        while (rb_has_pending_choice(g) && drain++ < 32)
            rb_resume_with_choice(g, -1);
        if (g->turn != start_turn) return;   /* the round is complete */
        if (g->phase == RB_PHASE_DONE) return;
    }
}

/* Main phase action execution (mirrors TurnEngine::execute_main_phase_action).
   action_type: 0=UseAbility, 1=Pass, 2=PlayMember, 3=Rock/Paper/Scissors, etc.
   Returns 0 on success, -1 on error. */
/* Rule 7.7.2: the main phase play timing offers either one 起動 ability
   (7.7.2.1) or one member card from hand (7.7.2.2). */
int rb_execute_main_phase_action(GameState *g, int action_type, int card_id,
                                 int target_player, int target_idx, int target_zone) {
    switch (action_type) {
        case 0: /* UseAbility */
            if (card_id >= 0) {
                return rb_activate_card(g, g->active, card_id);
            }
            break;
        case 1: /* Pass */
            rb_advance_phase(g);
            return 0;
        default:
            break;
    }
    return -1;
}

/* ───────────────────────────── setup ───────────────────────────── */
/* CROSS-FILE REQUEST: rb_setup_game lives in src/game/game_setup.c and has no
   declaration in include/rabuka.h yet (that file is not this file's
   ownership). */
void rb_setup_game(GameState *g);

/* rb_game_init now mirrors Rust's GameState::new + setup_game and NOTHING more.

   DEFECT: the previous body collapsed the whole pre-game ceremony into the
   constructor —
     :1610-1612  drew 6 cards per seat  (Rust does NOT draw here)
     :1613-1619  decided RPS from the seeded RNG and elected the seats
     :1620-1623  jumped straight to RB_PHASE_ACTIVE
   — while :1596 had already set g->phase = RB_PHASE_RPS. RB_PHASE_RPS was set
   and immediately overwritten, so it was dead, and so were RB_PHASE_OPENING
   (Rust's ChooseFirstAttacker) and both RB_PHASE_MULLIGAN_* values. Rust's
   ordering is:
     game_setup.rs:555-561  GameState::new(p1 first-attacker, p2 not) — decks
                            shuffled, phase = Active, NO cards drawn
     game_setup.rs:562      setup_game → setup_initial_energy (Rule 6.2.1.7)
                            then current_phase = Phase::RockPaperScissors
     actions/mod.rs:291-301 the HOST then drives RockChoice/ScissorsChoice →
                            ChooseFirstAttacker (draw 6 each, mulligan) → Active
   Rust's engine core NEVER decides RPS itself; the host does. So this
   constructor now stops at RB_PHASE_RPS with the seat defaults Rust's
   Player::new uses (P1 is the first attacker until RPS says otherwise) and
   leaves the ceremony to the host — via rb_setup_execute_action, or via
   rb_advance_phase's headless auto-pass for the C harnesses.

   Consequence, called out loudly: a caller that used rb_game_init as "give me
   a playable game" no longer gets hands. tests/replay.c (rb_engine_replay,
   rb_engine_scenario_generated) is the known such caller and must now drive
   the ceremony (rb_setup_settle_auto, or three rb_advance_phase calls). The
   ~141 test suites are unaffected: they use test_game.c's test_game_new, not
   rb_game_init. */
int rb_game_init(GameState *g, const uint32_t *deck0, int n0,
                 const uint32_t *deck1, int n1) {
     memset(g, 0, sizeof(*g));
     rb_look_reset_all();
     rb_deck_refresh_pending_reset();
     rb_mods_init(&g->mods);
     g->winner = -1; g->turn = 1;
     g->cheer_check_base = -1;
     g->baton_touch_replaced_member_cost = -1;
     g->baton_touch_replaced_member_id = -1;
     g->baton_touch_arriving_card_id = -1;
     /* Rust's last_vacated_stage_area is Option<u8>, None on a new game
        (core/game_state/mod.rs:889); the C's int pair needs the explicit -1
        because memset's 0 is a legal area index. */
     for (int pl = 0; pl < 2; pl++) g->baton_last_vacated_area[pl] = -1;
     /* Rust: `pending_success_replacement_card_id: Option<i16>` is None on a new
      * game. memset leaves 0, and 0 is a LEGAL card index, so the -1 sentinel
      * has to be written explicitly or every fresh game claims card 0. */
     g->queue.pending_success_replacement_card_id = -1;
     for (int i = 0; i < RB_GAINED_SLOTS; i++) g->gained_card_ids[i] = -1;
    /* game_setup.rs:555-558 — Player::new("p1", …, true) / Player::new("p2",
       …, false), i.e. P1 is the first attacker until RPS elects otherwise.
       Rust's mulligan_owner_index (game_state/mod.rs:790-791) keys off exactly
       these flags, and Phase::ActivePlayer / active_player_index() read them,
       so they must hold a coherent pair from the moment the struct exists. */
    g->first_attacker = 0;
    g->second_attacker = 1;
    g->active = g->first_attacker;
    /* Rust's Option<u8> RPS choices start as None and rps_winner starts as
       None. memset leaves all three at 0, and 0 is a VALID RPS gesture (rock)
       and a VALID winner index, so every one of them is initialised to -1
       explicitly. Without this the very first rb_resolve_rps_if_both_chosen
       would see "both players already chose rock" and resolve a tie nobody
       played. */
    g->player1_rps_choice = -1;
    g->player2_rps_choice = -1;
    g->rps_winner = -1;
    g->phase = RB_PHASE_RPS;
    for (int pl = 0; pl < 2; pl++) {
        const uint32_t *d = (pl == 0) ? deck0 : deck1;
        int n = (pl == 0) ? n0 : n1;
        if (n > RB_MAX_DECK) n = RB_MAX_DECK;
        for (int i = 0; i < RB_STAGE_SIZE; i++) g->p[pl].stage[i] = -1;
        for (int i = 0; i < n; i++) g->p[pl].deck.cards[i] = (int)d[i];
        g->p[pl].deck.n = n;
        /* Rule 6.2.1.2: each player shuffles their main deck. */
        if (!s_deterministic_deck_order)
            rb_shuffle(g->p[pl].deck.cards, g->p[pl].deck.n);
    }
    /* game_setup.rs:358-364 setup_game — Rule 6.2.1.7 initial energy (3 cards
       from EACH player's energy deck into their energy zone) then
       current_phase = Phase::RockPaperScissors.

       The energy draw is a no-op when the caller has not populated the energy
       decks yet, which is the normal shape here: rb_init_game_from_built_decks
       (src/game/deck_builder.c) calls rb_game_init FIRST and only then calls
       rb_player_set_energy_deck + rb_setup_initial_energy, so the cards land
       exactly once, in Rust's order. */
    rb_setup_game(g);
    return 0;
}

void rb_print_state(const GameState *g) {
    for (int pl = 0; pl < 2; pl++) {
        const RbPlayer *P = &g->p[pl];
        int onstage = (P->stage[0] >= 0) + (P->stage[1] >= 0) + (P->stage[2] >= 0);
        printf("P%d  energy=%d score=%d hand=%d deck=%d stage=%d live=%d success=%d hearts[pink]=%d\n",
               pl, P->energy_active, P->score, P->hand.n,
               P->deck.n, onstage, P->live.n, P->success.n, P->hearts[RB_HEART_PINK]);
    }
    printf("turn=%d active=%d first=%d winner=%d\n",
           g->turn, g->active, g->first_attacker, g->winner);
}

/* ── deck choice (main.rs::choose_deck) — REMOVED ────────────────────────────
 * Rust main.rs:287-293 choose_deck is a two-line "pick the first deck list"
 * placeholder called twice from main.rs:118-119, over the value
 * deck_parser::DeckParser::parse_all_decks() returns.
 *
 * The C cannot reach it, and the reason is structural rather than a missing
 * call: RbDeckList / RbDeckEntry below were C-local types that NOTHING in the
 * tree produces. src/main.c:115-122 does not parse deck lists at all — it
 * synthesises both decks straight from the card database
 * (rb_card_ability_idx / rb_num_cards) and never sees a deck-list file. So
 * there was no way to hand this function a non-empty list, and it held no
 * engine state, applied no rule, and touched no card: keeping it would have
 * been a callable that provably cannot do anything. Its caller chain in Rust
 * (deck_parser::parse_all_decks -> choose_deck -> deck_list_to_card_numbers)
 * has no C counterpart because src/game/deck_parser.c is reached through
 * rb_build_deck_from_card_numbers instead. */

/* ───────────────────────────── i18n self-check (main.rs:295-316) ───────────────────────────── */
/* Canonical English choice-prompt templates — describe.rs:1053-1064. The C port
   emits these same strings (choice.c:1420/1449 build "Select up to N ..." and
   ability/types.c:660/663 set "Repeat effect?" bilingually), so the self-check
   has a real counterpart here and is not a placeholder. */
static const char *const s_choice_prompt_templates_en[] = {
    "Select up to 3 card(s) to keep",
    "Select up to 3 more card(s) from hand to keep",
    "Select up to 1 member(s) to change state",
    "Select up to 3 card(s) from the 5 looked-at cards (or skip)",
    "Select up to 2 more card(s) from the 4 remaining looked-at cards",
    "Repeat effect?",
    "Pay optional cost or skip",
};

/* describe.rs:1070-1127 translate_choice_prompt_en_to_ja. The parameterized
   templates ("Select up to N ...", N varying) cannot come from an exact-match
   table, so the number is parsed out of the string exactly as Rust does. Returns
   1 and fills `out` for a recognised prompt, 0 for an unrecognised one. */
static int translate_choice_prompt_en_to_ja(const char *en, char *out, size_t cap) {
    if (!en || !out || cap == 0) return 0;
    while (*en == ' ' || *en == '\t') en++;

    /* Which prefix was matched, so the family-specific tails can be told apart. */
    enum { PFX_NONE, PFX_SELECT, PFX_PLACE, PFX_ADD, PFX_DISCARD } pfx = PFX_NONE;
    const char *rest = NULL;
    if (!strncmp(en, "Select up to ",  13)) { pfx = PFX_SELECT;  rest = en + 13; }
    else if (!strncmp(en, "Place up to ",  12)) { pfx = PFX_PLACE;   rest = en + 12; }
    else if (!strncmp(en, "Add up to ",    10)) { pfx = PFX_ADD;     rest = en + 10; }
    else if (!strncmp(en, "Discard up to ", 14)) { pfx = PFX_DISCARD; rest = en + 14; }

    if (pfx != PFX_NONE) {
        const char *p = rest;
        while (*p >= '0' && *p <= '9') p++;
        size_t n = (size_t)(p - rest);
        char num[16];
        if (n == 0 || n >= sizeof(num)) return 0;
        memcpy(num, rest, n);
        num[n] = '\0';
        const char *after = p;

        switch (pfx) {
        case PFX_SELECT:
            if (strstr(after, "to keep"))
                snprintf(out, cap, "最大%s枚まで手札に残すカードを選択", num);
            else if (strstr(after, "member(s) to change state"))
                snprintf(out, cap, "状態を変更するメンバーを最大%s体選択", num);
            else if (strstr(after, "looked-at cards"))
                snprintf(out, cap, "見たカードから最大%s枚を選択（スキップ可）", num);
            else
                return 0;
            return 1;
        case PFX_PLACE:
            if (strstr(en, "bottom of deck")) {
                if (!strcmp(num, "1"))
                    snprintf(out, cap, "見たカードをデッキの下に置きますか？");
                else
                    snprintf(out, cap, "見たカードを最大%s枚までデッキの下に置きますか？", num);
            } else if (strstr(en, "top of deck")) {
                if (!strcmp(num, "1"))
                    snprintf(out, cap, "見たカードをデッキの上に置きますか？");
                else
                    snprintf(out, cap, "見たカードを最大%s枚までデッキの上に置きますか？", num);
            } else {
                return 0;
            }
            return 1;
        case PFX_ADD:
            if (!strstr(en, "to hand")) return 0;
            if (!strcmp(num, "1"))
                snprintf(out, cap, "見たカードを手札に加えますか？");
            else
                snprintf(out, cap, "見たカードを最大%s枚まで手札に加えますか？", num);
            return 1;
        case PFX_DISCARD:
            if (!strstr(en, "looked-at")) return 0;
            if (!strcmp(num, "1"))
                snprintf(out, cap, "見たカードを控え室に置きますか？");
            else
                snprintf(out, cap, "見たカードを最大%s枚まで控え室に置きますか？", num);
            return 1;
        default:
            return 0;
        }
    }

    if (!strcmp(en, "Repeat effect?")) {
        snprintf(out, cap, "効果を繰り返しますか？");
        return 1;
    }
    if (!strcmp(en, "Pay optional cost or skip")) {
        snprintf(out, cap, "オプションコストを支払うかスキップ");
        return 1;
    }
    return 0;   /* describe.rs:1125 — unrecognised prompt */
}

/* main.rs:294-316, guarded by #[cfg(feature = "server")] and called ONCE at
   boot from main.rs:65, immediately before run_web_server.
 *
   KEPT, and this is a missing CALL rather than dead code. Rust's cfg(server)
   block is the SERVER binary, and the C's server binary is
   src/web_server.c (the Makefile's rb_web_server target, web_server.c linked
   over the same objects). So the Rust caller has a C counterpart binary that
   simply does not make the call yet.
   ACTION FOR web_server.c's OWNER: invoke i18n_self_check() once at startup,
   before the request loop starts, to reproduce main.rs:65. Everything the
   function needs is already here — the canonical template table
   (describe.rs:1053-1064) and the faithful
   translate_choice_prompt_en_to_ja (describe.rs:1070-1127) directly above — so
   the port is complete and only the boot call is missing. */
void i18n_self_check(void) {
    size_t n = sizeof(s_choice_prompt_templates_en) / sizeof(s_choice_prompt_templates_en[0]);
    int missing = 0;
    char ja[128];
    for (size_t i = 0; i < n; i++) {
        const char *tpl = s_choice_prompt_templates_en[i];
        if (!translate_choice_prompt_en_to_ja(tpl, ja, sizeof(ja))) {
            fprintf(stderr, "[i18n] missing Japanese translation for choice prompt template: %s\n", tpl);
            missing++;
        }
    }
    if (missing > 0)
        fprintf(stderr, "[i18n] %d choice-prompt template(s) lack Japanese — "
                        "JA mode will show English for these\n", missing);
    else
        fprintf(stderr, "[i18n] all canonical choice-prompt templates have Japanese translations\n");
}

/* ── web server (main.rs::run_web_server) — REMOVED ────────────────────────────
 * Rust main.rs:318-330, #[cfg(feature = "server")], called once from
 * main.rs:66. Its body is NOT a placeholder: it builds an actix_web::rt::System
 * and blocks on web_server::run_web_server_with_ngrok(ngrok_authtoken) — the
 * real server.
 *
 * The C twin of that real server already exists and is the whole of
 * src/web_server.c (the Makefile's rb_web_server target). This function was a
 * second entry point to a server that already had one, and its body was a
 * STUB by this project's own definition (PROGRESS.md anti-pattern 1): two
 * printfs and a return, with no server, no ngrok, and no request handling. It
 * had zero callers. Deleting it removes the stub rather than leaving a callable
 * that cannot serve anything; src/web_server.c remains the single server. */
