#include "rabuka_internal.h"
#include <stdlib.h>
#include <string.h>
#include <stdio.h>

/* cost.c's "the optional cost resolved as a skip" latch. It mirrors Rust's
   `entry.optional_cost_result == Some(false)` + the `optional_cost_skip_gate`
   POST_COST gate (engine/src/ability/gates.rs:195-213), which stops the
   resolution BEFORE the ability's effect. Declared here rather than in
   include/rabuka.h because the value is only meaningful to the resolver loop
   that just paid the cost. */
int rb_cost_optional_skipped(GameState *g);
/* Tails are parked via rb_queue_park_sequential_tail (declared in rabuka.h)
   into the current entry's owned pending_actions list. */
/* core/zones.c:185 -- zones::check_effect_position (activation_position gate)
   and process_pending_auto_abilities_for_player are declared in
   include/rabuka_internal.h.
   core/zones.c:1051 -- Player::remove_member_from_stage_with_recycling. Not in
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
    peak(&s_peaks.activated, g->cards_activated_this_turn.n);
    int used = 0, per = 0;
    for (int i = 0; i < g->n_gained_slots; i++) {
        if (g->gained_slots[i].card_id == -1) continue;
        used++;
        if (g->gained_slots[i].n > per) per = g->gained_slots[i].n;
    }
    peak(&s_peaks.gained_slots, used);
    peak(&s_peaks.gained_per, per);
    peak(&s_peaks.q_depth, g->queue.n_entries);
    for (int i = 0; i < g->queue.n_entries; i++) {
        const RbQueueEntry *e = &g->queue.entries[i];
        peak(&s_peaks.q_sel_cards, e->sel_cards.n);
        peak(&s_peaks.q_trig_moved, e->trigger_moved_cards.n);
        peak(&s_peaks.q_trig_appeared, e->trigger_appeared_cards.n);
        peak(&s_peaks.q_pending_actions, e->pending_actions_n);
    }
    peak(&s_peaks.pend_filtered, g->queue.pending.filtered_indices.n);
    peak(&s_peaks.pend_characters, g->queue.pending.characters.n);
    peak(&s_peaks.pend_heart_options, g->queue.pending.heart_options.n);
    peak(&s_peaks.pend_auto, g->queue.pending.auto_option_queue_index.n);
    peak(&s_peaks.pend_cost_values, g->queue.pending.cost_values.n);
    peak(&s_peaks.q_uses, g->queue.n_uses);
    {
        int n_def = 0, n_rep = 0;
        for (int i = 0; i < g->queue.n_entries; i++) {
            n_def += g->queue.entries[i].resolver.awaiting.pending_deferred_costs.n;
            n_rep += g->queue.entries[i].resolver.awaiting.pending_repeat_actions.n;
        }
        peak(&s_peaks.q_deferred_costs, n_def);
        peak(&s_peaks.q_choice_options, rb_resolver_choice_options_count(g));
        peak(&s_peaks.q_repeat_actions, n_rep);
    }
    peak(&s_peaks.pend_desc_len, (int)strlen(rb_cstr(g->queue.pending.description)));
    peak(&s_peaks.pend_desc_en_len, (int)strlen(rb_cstr(g->queue.pending.description_en)));
    peak(&s_peaks.pend_desc_ja_len, (int)strlen(rb_cstr(g->queue.pending.description_ja)));
    /* Sparse modifier-map occupancy: the capacity constants (64 slots) were
       sized from these peaks, so keep measuring them. */
    peak(&s_peaks.need_heart_map, g->mods.need_heart.n);
    peak(&s_peaks.mod_trace, g->mods.n_trace);
    peak(&s_peaks.nhm_union, g->perf_need_heart_union.n);
    for (int i = 0; i < g->n_prohibition; i++)
        peak(&s_peaks.prohibition_len, (int)strlen(g->prohibition[i]));
    for (int i = 0; i < g->n_prohibition_effects; i++)
        peak(&s_peaks.prohibition_effects_len, (int)strlen(g->prohibition_effects[i]));
    /* Distinct entries: exact duplicates are semantically redundant (readers
       scan for matches), so distinct-vs-total says whether dedupe can shrink
       the COUNT, which is the dimension measured FULL. O(n^2), only here. */
    {
        int distinct = 0;
        for (int i = 0; i < g->n_prohibition; i++) {
            int dup = 0;
            for (int j = 0; j < i; j++)
                if (!strcmp(g->prohibition[i], g->prohibition[j])) { dup = 1; break; }
            if (!dup) distinct++;
        }
        peak(&s_peaks.prohibition_distinct, distinct);
        distinct = 0;
        for (int i = 0; i < g->n_prohibition_effects; i++) {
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
    peak(&s_peaks.zone_resolution_owners, g->resolution_owners.n);
    peak(&s_peaks.zone_resume_yell, g->performance_resume_yell_cards.n);
    peak(&s_peaks.zone_cannot_active, g->cannot_active_cards.n);
    peak(&s_peaks.zone_revealed_cost, g->revealed_cost_cards.n);
    peak(&s_peaks.zone_paid_cost, g->cards_paid_cost_this_turn.n);
    peak(&s_peaks.zone_appearance, g->card_appearance_source_card.n);
}

__attribute__((destructor)) static void rb_mem_report(void) {
    if (!rb_debug_enabled("RB_MEM_STATS")) return;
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
static void bag_push(RbBag *b, int c) { rb_bag_push(b, c); }
static int  bag_remove_at(RbBag *b, int i) { return rb_bag_remove_at(b, i); }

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
 * rows are now delegated to rb_core_zone_from_source_str (data.c:925), which is the
 * faithful port of Rust's `Zone::from_str` (engine/src/ability/enums.rs:89-122)
 * and is the ONLY table in the tree that knows RB_CORE_ZONE_DECK_BOTTOM and
 * RB_CORE_ZONE_ENERGY_DECK. So the two cannot drift again: if a spelling is added
 * to Rust's Zone, adding it to data.c's table adds it here.
 *
 * The narrowing RbCoreZone -> RbZone is DELIBERATE and is spelled out below
 * rather than inherited from modifiers.c's rb_zone_from_zone_id
 * (modifiers.c:400-420), because THAT one folds
 *
 *     RB_CORE_ZONE_DECK_BOTTOM -> RB_ZONE_DECK      (claims "top" for a bottom insert)
 *     RB_CORE_ZONE_ENERGY_DECK -> RB_ZONE_ENERGY    (moves cards between two bags)
 *
 * and both of those are wrong placements. Here they fall through to the honest
 * `return 0` instead. `RB_CORE_ZONE_ENERGY_DECK` IS the dedicated energy-deck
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
 * are where they can collapse onto rb_core_zone_from_source_str. util.c and draw.c are
 * not this file's, so nothing is re-pointed here.
 *
 * NOT DERIVED from rb_core_zone_from_source_str, kept as a C-only tail below: "live",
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
    switch (rb_core_zone_from_source_str(s)) {
        case RB_CORE_ZONE_HAND:               *out = RB_ZONE_HAND; return 1;
        case RB_CORE_ZONE_DECK:               *out = RB_ZONE_DECK; return 1;
        /* util.rs:2426-2436 — DeckTop inserts at `idx` (default 0 = top) and
           DeckBottom pushes at the end. RB_ZONE_DECK is the caller's top insert
           (draw.c:101-108), which is DeckTop's rule, so folding DeckTop onto it
           is exact. DeckBottom has NO RbZone partner and is refused below. */
        case RB_CORE_ZONE_DECK_TOP:           *out = RB_ZONE_DECK; return 1;
        case RB_CORE_ZONE_DECK_BOTTOM:        return 0;
        case RB_CORE_ZONE_ENERGY_DECK:        return 0;
        case RB_CORE_ZONE_STAGE:
        case RB_CORE_ZONE_UNDER_MEMBER:
        case RB_CORE_ZONE_SAME_AREA:
        case RB_CORE_ZONE_EMPTY_AREA:         *out = RB_ZONE_STAGE; return 1;
        case RB_CORE_ZONE_DISCARD:
        case RB_CORE_ZONE_WAITROOM:           *out = RB_ZONE_DISCARD; return 1;
        case RB_CORE_ZONE_ENERGY:
        case RB_CORE_ZONE_ENERGY_ZONE:        *out = RB_ZONE_ENERGY; return 1;
        case RB_CORE_ZONE_LIVE_CARD_ZONE:     *out = RB_ZONE_LIVE; return 1;
        case RB_CORE_ZONE_SUCCESS_ZONE:
        case RB_CORE_ZONE_SUCCESS_LIVE_ZONE:  *out = RB_ZONE_SUCCESS; return 1;
        case RB_CORE_ZONE_RESOLUTION:         *out = RB_ZONE_RESOLUTION; return 1;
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

/* ───────────────────────────── extra-field lookup ───────────────────────────── */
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
/* R6b: the move/cost distinction is now an explicit `RbMoveCause` threaded by
   move.c from the effect/cost boundary (mc_effect_move_cause), not ambient
   execution-depth statics. `s_exec_depth` stays only for recursion bounding
   and debug logging. */
void rb_execute_effect_ex(GameState *g, int actor, AbilityEffect *e, int host_cid) {
    if (!e) return;
    if (g && !g->selected_cards) rb_selected_cards_reserve(g, RB_MAX_RECENTLY_MOVED);
    if (rb_ability_debug_enabled()) {
        if (g->yell_occurred)
            fprintf(stderr, "[YELL_EXEC_ENTER] host=%d action=%s has_cond=%d pending=%d occurred=%d revealed=%d\n",
                    host_cid, rb_effect_action_str(e) ? rb_effect_action_str(e) : "-", e->has_condition,
                    rb_has_pending_choice(g), g->yell_occurred, g->revealed.n);
        fprintf(stderr, "[EXEC_EFFECT_ENTER] action=%s host=%d pending=%d depth=%d ptr=%p\n",
                rb_effect_action_str(e) ? rb_effect_action_str(e) : "-", host_cid, rb_has_pending_choice(g), s_exec_depth, (void *)e);
    }
    if (rb_debug_enabled("RB_MOVE_DEBUG"))
        fprintf(stderr, "[EXEC_SHAPE] action=%s host=%d nchild=%d nopt=%d opt=%p cond=%p condneg=%d\n",
                rb_effect_action_str(e) ? rb_effect_action_str(e) : "-", host_cid, e->n_child, e->n_options,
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
    if (!rb_has_pending_choice(g)) rb_resolver_set_resume_host(g, host_cid);
    /* Single-runner convergence (2026-12-26): no raw resume_parent park guard. */
    /* Bound recursion: a deeply-nested effect tree (or a chain of ability effects
        that move/activate members) can recurse through this fn and overflow the
        stack. Headless caps the depth; effects past the cap are skipped (the same
        ability would re-resolve on a later drain pass). */
    if (s_exec_depth > 64) return;
    s_exec_depth++;
    if (rb_has_pending_choice(g)) {
        if (rb_ability_debug_enabled() && rb_effect_action_type(e) == RB_ACTION_DRAW_UNTIL_COUNT)
            fprintf(stderr, "[EXEC_EFFECT_STOP] pending action=%s\n", rb_effect_action_str(e));
        s_exec_depth--;
        return;
    }
    if (e->has_condition && e->condition &&
        rb_effect_action_type(e) != RB_ACTION_CONDITIONAL_ALTERNATIVE) {
        /* conditional_alternative is exempt: its `condition` is the PRIMARY
           branch's gate, not the effect's, and compound.rs:684-803 evaluates
           BOTH conditions itself (alternative first). Gating here on the
           primary returned before the alternative could ever run (measured
           PL!S-bp7-023-L: opponent 2 ahead -> primary "== 1" false -> the
           +2 alternative was dropped). */
        int condition_ok = rb_eval_condition_for_host(g, actor, host_cid, e->condition);
        if (rb_debug_enabled("RB_MOVE_DEBUG"))
            fprintf(stderr, "[EXEC_COND] action=%s host=%d ok=%d act=%d bt_cnt=%d bt_arr=%d bt_rep=%d n_recent=%d\n",
                    rb_effect_action_str(e) ? rb_effect_action_str(e) : "-", host_cid, condition_ok, g->activating_card,
                    g->baton_touch_count_p1, g->baton_touch_arriving_card_id,
                    g->baton_touch_replaced_member_id, g->recently_moved.n);
        if (rb_ability_debug_enabled() && g->yell_occurred && rb_effect_action_type(e) == RB_ACTION_GAIN_RESOURCE)
            fprintf(stderr, "[YELL_EXEC_COND] host=%d occurred=%d revealed=%d result=%d\n",
                    host_cid, g->yell_occurred, g->revealed.n, condition_ok);
        if (rb_ability_debug_enabled() && rb_effect_action_type(e) == RB_ACTION_DRAW_UNTIL_COUNT)
            fprintf(stderr, "[EXEC_EFFECT_COND] action=%s ok=%d\n", rb_effect_action_str(e), condition_ok);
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
        if (!rb_executor_is_structural_type(rb_effect_action_type(e))) {
            /* The inline activation wrapper's first child is ALWAYS the ability
               COST (built only by activate_resolved_ability). Route every cost
               through rb_pay_cost_status — Rust resolves all activation costs
               through pay_cost, never through execute_effect. */
            if (!rb_effect_action_str(e) && i == 0 && e->n_child >= 2 &&
                rb_resolver_activation_act(g) == e && e->child[i]) {
                RbResolveStatus cst = rb_pay_cost_status(g, actor, e->child[i]);
                if (cst == RB_RES_ERR || cst == RB_RES_DECLINED) {
                    s_exec_depth--;
                    return;
                }
            } else {
                rb_execute_effect_ex(g, actor, e->child[i], host_cid);
            }
        }
        if (rb_has_pending_choice(g)) {
            /* Single-runner convergence: every stalled non-structural wrapper
               extends the current entry's OWNED pending_actions with its
               unexecuted remaining siblings as deep clones (including the
               actionless inline-activation wrapper's [cost, effect] effect
               half). Unwinding appends inner frames' tails before outer ones,
               yielding Rust's [inner..., outer...] order, and the sole drain
               (rb_queue_resume_pending_actions) executes them. No raw AST
               resume_parent walk and no activation_next_child cursor run them
               a second time. */
            if (e->n_child - i - 1 > 0)
                rb_queue_park_sequential_tail(g, e->child + i + 1,
                                              e->n_child - i - 1);
            if (rb_resolver_resume_host(g) < 0) rb_resolver_set_resume_host(g, host_cid);
            s_exec_depth--;
            return;
        }
    }
    if (!rb_effect_action_str(e)) { s_exec_depth--; return; }
    if (rb_ability_debug_enabled() && rb_effect_action_type(e) == RB_ACTION_DRAW_UNTIL_COUNT)
        fprintf(stderr, "[EXEC_EFFECT_DISPATCH] has=%d action=%s\n", rb_executor_has_executor(rb_effect_action_str(e)), rb_effect_action_str(e));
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
    if (rb_executor_has_executor_type(rb_effect_action_type(e)))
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
    rb_i16vec_clear(&g->recently_moved);
    rb_execute_effect_ex(g, actor, e, -1);
}

/* ───────────────────────────── play / activate ───────────────────────────── */
/* Rule 9.6.2.1.2.1 / core/player.rs:413 is_area_locked: a member deployed
   this turn cannot be baton-touched again. The lock follows the member, not
   the area it was originally deployed into. */
int rb_card_arrived_this_turn(const GameState *g, int pl, int card_id) {
    return rb_deployed_has(g, pl, card_id);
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
    const char *rt = rbe_restriction_type_str(e);
    if (rt && !strcmp(rt, restriction)) {
        /* exclude_group_names: a member of any excluded group is NOT protected. */
        const char *ex = rbe_exclude_group_names_str(e);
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
        const Ability *ab = rb_card_ability_get((uint32_t)card_id, i);
        if (!ab) continue;
        if (effect_has_restriction(ab->effect, restriction, incoming_cid)) return 1;
        if (effect_has_restriction(ab->cost, restriction, incoming_cid)) return 1;
    }
    return 0;
}
/* Rule 5.4.1: a "place in a zone" instruction moves the card to that zone;
   this is the C's waitroom placement helper. */
void rb_send_to_waitroom(GameState *g, int pl, int card_id) {
    RbPlayer *P = &g->p[pl];
    rb_bag_push(&P->discard, card_id);
}

int rb_card_is_cannot_active(const GameState *g, int card_id) {
    if (g->player_cannot_activate[0] || g->player_cannot_activate[1]) {
        /* Per-player lockout: a staged member of a locked player cannot act.
           We can't cheaply know ownership here, so rb_activate_ability checks
           the actor's player flag directly. This helper covers the per-card set. */
    }
    for (int i = 0; i < g->cannot_active_cards.n; i++)
        if (g->cannot_active_cards.v[i] == card_id) return 1;
    return 0;
}

/* Rule 9.6.2.3.3: a baton touch may replace the member in the specified
   area. This auto-detected DOUBLE play does it for two areas, and
   9.6.2.3.3.1 is the resulting baton-touch event. */
int rb_complete_double_baton(GameState *g, int selected_pair) {
    if (!g || selected_pair < 0) return 0;
    int actor = g->queue.has_pending ? g->queue.pending.actor : g->active;
    if (actor < 0 || actor > 1 || !rb_resolver_resume_host(g)) return 0;
    int card = rb_resolver_resume_host(g);
    RbPlayer *P = &g->p[actor];
    int eligible[RB_STAGE_SIZE];
    int n = 0;
    for (int q = 0; q < RB_STAGE_SIZE; q++)
        if (P->stage[q] != RB_EMPTY_SLOT && !rb_deployed_has(g, actor, P->stage[q]))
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
        rb_send_to_waitroom(g, actor, P->under_cards[i1].v[u]);
    for (int u = 0; u < P->under_cards[i2].n; u++)
        rb_send_to_waitroom(g, actor, P->under_cards[i2].v[u]);
    P->under_cards[i1].n = 0;
    P->under_cards[i2].n = 0;
    rb_send_to_waitroom(g, actor, old1);
    rb_send_to_waitroom(g, actor, old2);
    P->stage[i1] = RB_EMPTY_SLOT;
    P->stage[i2] = RB_EMPTY_SLOT;
    P->stage_wait[i1] = 0;
    P->stage_wait[i2] = 0;
    rb_deployed_clear(g, actor, old1);
    rb_deployed_clear(g, actor, old2);
    int hand_idx = -1;
    for (int i = 0; i < P->hand.n; i++) if (P->hand.v[i] == card) { hand_idx = i; break; }
    if (hand_idx < 0) return 0;
    for (int i = hand_idx; i + 1 < P->hand.n; i++) P->hand.v[i] = P->hand.v[i + 1];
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
    rb_deployed_mark(g, actor, card);
    /* phases.rs:1049-1055 + :1722 `last_vacated_stage_area = other_vacated`:
       the vacated area left for the NEXT placement (ab#1's deploy 「メンバーの
       いないエリアに」) is the OTHER baton-passed area, not the one the arriver
       took. The prompt emitter wrote the played-into area here, so the deploy
       saw an occupied slot and prompted instead of placing (full_round B1/B7). */
    g->baton_last_vacated_area[actor] = (i1 != dst) ? i1 : i2;
    g->baton_touch_used[actor] = 1;
    rb_record_baton_touch(g, actor, card);
    rb_record_baton_touch(g, actor, card);
    { int repl[2] = { old1, old2 };
      rb_record_baton_touch_arrival(g, card, repl, 2); }
    g->baton_touch_replaced_member_id = old2;
    g->baton_touch_arriving_card_id = card;
    /* Rust play_double_baton pushes a movement event for EACH replaced member
       (turn/phases.rs:1696-1706), and the per-unit "discard" count reads that
       batch. The arriving card is NOT in it. The old body overwrote ring slot 0
       with old1 and forced n to 1; replace the batch with exactly the two
       replaced members. */
    rb_i16vec_clear(&g->recently_moved);
    rb_i16vec_push(&g->recently_moved, old1);
    rb_i16vec_push(&g->recently_moved, old2);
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
int rb_play_member_ex(GameState *g, int pl, int hand_idx, int stage_pos, int use_baton_touch);
int rb_play_double_baton_ex(GameState *g, int pl, int hand_idx, int a1, int a2, int place);

/* The pause/resume boundary is asynchronous (rb_ptc_answer_target and
 * rb_ptc_answer_select_card in phase.c), so the explicit request lives on
 * GameState.explicit_play instead of in file-scope mutable state. */
void rb_ptc_store_explicit(GameState *g, int area, int use_baton_touch,
                           int pair_a, int pair_b) {
    RbExplicitPlay *e = &g->explicit_play;
    memset(e, 0, sizeof(*e));
    e->active = 1;
    e->hand = g->ptc_hand;
    e->area = area;
    e->pair[0] = (pair_a >= 0) ? pair_a : area;
    e->pair[1] = pair_b;
    e->use_baton_touch = use_baton_touch;
}

/* Re-enter the paused play once the hook has its answer
 * (turn/actions/mod.rs:1099-1205 re-calls handle_play_member_to_stage after
 * complete_current()). The hook runs again in its re-entry phase: it may pause
 * a second time for the WaitStage payment prompt (return 1), refuse (return 0),
 * or let the play continue at the adjusted cost. */
static int rb_ptc_reenter_with_explicit(GameState *g, RbExplicitPlay exp) {
    int pl = g->active;
    int card = g->ptc_card, hand = g->ptc_hand, area = g->ptc_area;
    int use_bt = exp.active ? exp.use_baton_touch : -1;
    int pa = exp.active ? exp.pair[0] : -1;
    int pb = exp.active ? exp.pair[1] : -1;
    int hr = rb_play_time_cost_hook(g, pl, card, hand, area, use_bt, pa, pb);
    if (hr > 0) return 1;   /* paused again: payment SelectCard prompt */
    if (hr < 0) {           /* Err: refused (e.g. unpaid WaitStage) */
        g->ptc_active = 0;
        memset(&g->explicit_play, 0, sizeof(g->explicit_play));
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
    /* phases.rs:2136-2138 — clear the one-time set cost after a play that
       actually landed. Rust reaches the clear at the tail of the successful
       play; a refused play returns Err earlier and keeps the set modifier
       (Q350: 5 energy cannot pay 6, expected M cost 11 stays on the card). */
    if (placed) rb_mods_clear_cost_set(&g->mods, card);
    if (!placed) memset(&g->explicit_play, 0, sizeof(g->explicit_play));
    return placed;
}

int rb_ptc_reenter(GameState *g) {
    if (!g || !g->ptc_active) return 0;
    return rb_ptc_reenter_with_explicit(g, g->explicit_play);
}

int rb_play_member(GameState *g, int pl, int hand_idx, int stage_pos) {
    /* Rust's caller for an ordinary Main-phase play passes
     * use_baton_touch: None (actions/mod.rs:312-318 forwards the action's own
     * Option), which auto-detects an occupied area at core/player.rs:494-498. */
    return rb_play_member_ex(g, pl, hand_idx, stage_pos, -1);
}

/* Rust core/player.rs:488-498 — a TRI-STATE request:
 *   -1 = None        -> auto-detect (occupied area => baton touch)
 *    0 = Some(false) -> explicit NON-baton play (Q336: full cost into an
 *                       occupied area; old occupant leaves by rule action)
 *    1 = Some(true)  -> explicit baton touch (requires an occupied area)
 * Passing a plain bool collapsed Some(false) into baton auto-detection. */
static int rb_member_cannot_play(const GameState *g, int pl, int cid) {
    /* predicates.rs:465-512 is_member_cannot_play: printed 常時 restriction_type=="cannot_play" */
    int n_ab = rb_card_num_abilities((uint32_t)cid);
    for (int ai = 0; ai < n_ab; ai++) {
        const Ability *ab = rb_card_ability_get((uint32_t)cid, ai);
        if (!ab) continue;
        int holds = 0;
        if (ab->effect && ab->triggers && strstr(ab->triggers, "常時")) {
            const char *rt = rbe_restriction_type_str(ab->effect);
            if (rt && !strcmp(rt, "cannot_play")) {
                holds = ab->effect->condition
                    ? rb_eval_condition_for_host(g, pl, cid, ab->effect->condition)
                    : 1;
            }
        }
        if (holds) return 1;
    }
    return 0;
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
        rb_clear_play_scoped_baton_touch(g);
    RbPlayer *P=&g->p[pl];
    if (hand_idx < 0 || hand_idx >= P->hand.n) return 0;
    if (stage_pos < 0 || stage_pos >= RB_STAGE_SIZE) return 0;
    /* Bound re-entrancy: a debut/baton effect that places another member would
        recurse into this fn. Cap the depth so a pathological chain cannot overflow
        the stack (headless: the deepest legitimate chain is shallow). */
    if (g->play_depth > 4) return 0;
    /* NOTE (queue.rs:236-243): the claim set is NOT cleared at play entry.
       Rust retires this_batch_triggered_ability_ids ONLY in the drain's
       post-loop TAS branch (queue.rs:239), which runs when the drained batch
       moved cards / appeared members / placed energy — a pure-push
       appearance/deck batch leaves no markers, so a watcher enqueued and
       resolved (even with a false condition) stays CLAIMED across later
       debut scans (ai_grant: 宮下 愛's draw_until_count must NOT re-arm on
       the 3rd debut after failing at the 2nd). The old C-only clear here
       released such a claim and drew 5 cards Rust never drew. The real
       clear lives in rb_process_player_abilities' post-loop branch. */
    g->play_depth++;
    Card c;
    if (!rb_decode_card_by_index((uint32_t)P->hand.v[hand_idx], &c)) { g->play_depth--; return 0; }
    int cid = P->hand.v[hand_idx];
    if (rb_member_cannot_play(g, pl, cid)) {
        rb_free_card(&c);
        g->play_depth--;
        return 0;
    }
    /* core/player.rs:494-498 — tri-state resolution (see header above). */
    int should_use_baton = (use_baton_touch < 0)
                               ? (P->stage[stage_pos] >= 0)
                               : (use_baton_touch != 0);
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
    /* Rust handle_play_member_to_stage NEVER raises a double_baton_touch prompt:
     * explicit double baton comes only from `card_indices` of length 2
     * (phases.rs:1943-1950 routes to play_double_baton), and the constant
     * `play_baton_touch` ability is presented as separate action buttons and
     * executed via execute_play_baton_touch. The old inline prompt here fired
     * on every ordinary play of a play_baton_touch card, pausing C where Rust
     * completed the play. */
    rb_free_card(&c);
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


    /* Rule 9.6.2.1.2.1: cannot play onto a member that arrived THIS turn (baton
       or non-baton, player.rs:388-389 is_area_locked), and a member with
       cannot_baton_touch restriction cannot be baton-touched. */
    if (P->stage[stage_pos] >= 0) {
        int old = P->stage[stage_pos];
        if (rb_card_arrived_this_turn(g, pl, old) ||
            (is_baton && rb_card_has_restriction(g, cid, old, "cannot_baton_touch"))) {
            g->play_depth--; return 0;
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
    /* Rule 9.6.2.3.3 (audit X-2): a baton touch is a substitute for waiting
       the energy still to be paid, so it is available only while 1 or more [E]
       remains. With the play cost already 0 (a cost-0 member, or one fully
       discounted by a constant) there is nothing to substitute: the old member
       simply leaves by the ordinary placement rule (10.5.1) and the
       「バトンタッチした」 event (9.6.2.3.3.1) must not occur. */
    if (is_baton && cost <= 0) is_baton = 0;
    if (is_baton) {
        /* Rule 9.6.2.3.3: the baton touch reduces the cost to pay by the
           replaced member's cost. */
        /* Baton: pay only the difference vs the replaced member's cost. */
        Card oldc; rb_decode_card_by_index((uint32_t)P->stage[stage_pos], &oldc);
        /* core/player.rs:545 `c.cost.unwrap_or(1)` — a cost-0 member (e.g.
           PL!HS-bp8-005-R) has cost=None in Rust and defaults to 1 on baton. */
        int old_base = (oldc.cost == 0) ? 1 : (int)oldc.cost;
        int old_cost = old_base + rb_mods_get_cost(&g->mods, P->stage[stage_pos])
                     + rb_baton_grant_adjustment(g, P->stage[stage_pos], cid);
        /* floored_cost (core/constants.rs:116): saturate(base + mod).max(1) —
           a baton replacement is never free (CR-3). The old clamp at 0 let a
           cost-1 member with a -1 modifier discount nothing. */
        if (old_cost < 1) old_cost = 1;
        cost = cost - old_cost;
        if (cost < 0) cost = 0;
        rb_free_card(&oldc);
    }
    /* Play-time cost reduction / alternative cost is handled by the hook at
       the top of this function (phases.rs:1931-1939); on re-entry the hook
       has already applied the chosen cost before reaching this point. */
    /* Cost gate: member play cost is never optional, so reject if insufficient. */
    if (rb_debug_enabled("RB_MOVE_DEBUG"))
        fprintf(stderr, "[PLAY_COST] pl=%d card=%d cost=%d is_baton=%d old=%d active=%d\n",
                pl, cid, cost, is_baton, is_baton ? P->stage[stage_pos] : -1,
                P->energy_active);
    if (P->energy_active < cost) {
        rb_free_card(&c); g->play_depth--; return 0;
    }
    /* Rule 5.9.1: paying energy waits active energy cards; the C keeps that
       pool as the active count. */
    P->energy_active -= cost;
    rb_i16vec_clear(&g->recently_moved);
    rb_recalc_constants(g);

    int card = bag_remove_at(&P->hand, hand_idx);
    /* core/player.rs:589-605 — an existing occupant leaves the stage UNCONDITIONALLY
     * (baton or Q336 non-baton play into an occupied area), before the arriver
     * is placed. Rule 10.5.3-10.5.4 recycles its under-cards. */
    if (P->stage[stage_pos] != RB_EMPTY_SLOT) {
        int old = P->stage[stage_pos];
        baton_replaced = old;
        int recycled_member = rb_player_remove_member_from_stage_with_recycling(g, pl, stage_pos);
        if (recycled_member >= 0) {
            rb_send_to_waitroom(g, pl, recycled_member);
            /* modifiers.rs:3226-3236 -- record_card_movement clears a card's
               gained abilities the moment it leaves the stage (left_stage).
               This placement removes the member by hand, so it must do the
               same or the granted 常時 outlives its recipient
               (parity_live_total J7: "the gained ability dies with the
               recipient"). */
                        rb_clear_gained_abilities_for_card(g, recycled_member);
            rb_recalc_constants(g);
        }
        P->stage[stage_pos] = -1;
    }
    if (is_baton) {
        /* phases.rs:2009-2028 — baton-only bookkeeping + Q335 transient window
           (old member gone, arriver not yet on stage) BEFORE record_baton_touch
           so state-based 自動 watchers (e.g. 徒町小鈴) observe the empty slot
           while baton_touch watchers still wait for the post-placement scan. */
        int old = baton_replaced;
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
        if (old >= 0) {
            rb_trigger_auto_abilities_for_player(g, pl);
            rb_process_pending_auto_abilities_for_player(g, pl);
        }
        g->baton_touch_used[pl] = 1;
        rb_record_baton_touch(g, pl, card);
        rb_record_baton_touch_arrival(g, card, &old, old >= 0 ? 1 : 0);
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
    rb_deployed_mark(g, pl, card);
    /* Mirror GameState::debut_count_this_turn — a member debuted (登場) on this
        turn; bump the per-player counter so temporal conditions gate on it. */
    g->debut_count_this_turn[pl]++;
    if (rb_debug_enabled("RB_MOVE_DEBUG"))
        fprintf(stderr, "[DEBUT_COUNT] pl=%d card=%d count=%d\n",
                pl, card, g->debut_count_this_turn[pl]);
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
    rb_i16vec_clear(&g->recently_moved);
    /* phases.rs:2055-2064 (baton, cause=arriver) and :2081-2092 (Q336
       non-baton, cause=None) both push a Stage->Waitroom movement event for
       the replaced occupant. */
    if (baton_replaced >= 0) {
        rb_i16vec_push(&g->recently_moved, baton_replaced);
        rb_moved_this_turn_set(g, baton_replaced);
    }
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

    /* Rust phases.rs:2080-2144 handle_play_member_to_stage: enqueue movement
       autos (baton), then ALL 登場 abilities, then appearance autos, then
       resolve everything once via process_pending_auto_abilities. The old
       inline debut executor duplicated cost/effect/position/selection/prompt
       handling and needed a `take_queue` probe heuristic to fake the ordering
       prompt; deleting it leaves one executor (rb_process_current_ability)
       and one prompt producer (rb_process_player_abilities). */
    g->current_is_baton = is_baton;
    rb_collect_pending_player_events(g);
    if (is_baton)
        rb_queue_trigger_abilities(g, pl, "自動");
    rb_trigger_debut(g, pl, card);
    rb_queue_trigger_abilities(g, pl, "自動");
    /* phases.rs:2122-2124 — the appearance-triggered auto scan runs for BOTH
       seats before process_pending_auto_abilities. */
    rb_queue_trigger_abilities(g, pl ^ 1, "自動");
    rb_process_pending_auto_abilities_for_player(g, pl);
    rb_drain_ability_queue(g);
    g->current_is_baton = 0;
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
    g->ptc_base = 0;
    memset(&g->explicit_play, 0, sizeof(g->explicit_play));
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
    /* queue.rs:236-243 — the claim set is NOT cleared at play entry; see the
       long note at the twin site above (rb_play_member). Rust retires
       this_batch_triggered_ability_ids only in the drain's post-loop TAS
       branch. */
    g->play_depth++;
    int cid = P->hand.v[hand_idx];
    if (rb_member_cannot_play(g, pl, cid)) {
        g->play_depth--;
        return 0;
    }

    /* phases.rs:948 card_cost — the played card's own price is computed below
       with rb_compute_play_cost (phases.rs:1650-1652), not from its printed
       cost minus the hand-rolled reduction. */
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
        int floored = base + rb_mods_get_cost(&g->mods, existing)
                    + rb_baton_grant_adjustment(g, existing, cid);
        if (floored < 0) floored = 0;
        if (floored < 1) floored = 1;   /* floored_cost's .max(1) */
        combined += floored;
    }
    /* phases.rs:1638-1652 — single source of truth for the played card's own
     * cost (conditions + set-override included; the old `card_cost - reduction`
     * missed set-override and the hand-rolled reduction scan), then the
     * combined baton credit. */
    int final_cost = rb_compute_play_cost(g, pl, cid, 0);
    final_cost -= combined;
    if (final_cost < 0) final_cost = 0;
    /* phases.rs:1638-1666 — cannot_baton_touch protection on every named target
     * is checked BEFORE any energy is paid. Rust hoisted this validation above
     * pay_energy so a refused double baton charges nothing and leaves BOTH
     * areas untouched; the old C ordering here paid first and then refused. */
    for (int k = 0; k < 2; k++) {
        int existing = P->stage[pair[k]];
        if (existing == RB_EMPTY_SLOT) continue;
        if (rb_card_has_restriction(g, cid, existing, "cannot_baton_touch")) {
            rb_free_card(&c); g->play_depth--; return 0;
        }
    }
    /* phases.rs:1667-1674 / Rule 9.6.2.3 / 5.9: pay the determined cost by
     * waiting active energy. */
    if (final_cost > 0) {
        if (P->energy_active < final_cost) { rb_free_card(&c); g->play_depth--; return 0; }
        P->energy_active -= final_cost;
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
            rb_send_to_waitroom(g, pl, P->under_cards[pair[k]].v[u]);
        P->under_cards[pair[k]].n = 0;
        rb_send_to_waitroom(g, pl, existing);
        P->stage[pair[k]] = RB_EMPTY_SLOT;
        P->stage_wait[pair[k]] = 0;
        rb_deployed_clear(g, pl, existing);
        replaced[n_replaced++] = existing;
    }
    /* phases.rs:1049-1055 — last_vacated_stage_area is the OTHER (non-placement)
     * vacated area, which is what the empty_area / deployment effects read. */
    g->baton_last_vacated_area[pl] = (pair[0] != place) ? pair[0] : pair[1];
    /* phases.rs:1056-1063 */
    for (int i = hand_idx; i + 1 < P->hand.n; i++) P->hand.v[i] = P->hand.v[i + 1];
    P->hand.n--;
    /* Rule 9.6.2.4.1: place the arriving member in the chosen area. */
    P->stage[place] = cid;
    P->stage_wait[place] = 0;
    rb_deployed_mark(g, pl, cid);
    /* Rule 9.6.2.3.3.1: the two baton touches raise the baton-touch event. */
    /* phases.rs:1064-1067 — TWO baton touches, both naming the arriving card. */
    rb_record_baton_touch(g, pl, cid);
    rb_record_baton_touch(g, pl, cid);
    rb_record_baton_touch_arrival(g, cid, replaced, n_replaced);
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
    /* phases.rs:1697-1707 — push_movement_event_typed once for EACH replaced
     * member (Stage->Waitroom, cause=arriver), so the debut batch's
     * recently_moved / cards_moved_this_turn carries both replaced Liella!.
     * The old C published only replaced[0], halving per-unit 「moved」 blade
     * grants and debut draw counts on double baton (PL!SP-pb2-000-R ab#1). */
    rb_i16vec_clear(&g->recently_moved);
    for (int k = 0; k < n_replaced && g->recently_moved.n < RB_MAX_RECENTLY_MOVED; k++) {
        rb_i16vec_push(&g->recently_moved, replaced[k]);
        rb_moved_this_turn_set(g, replaced[k]);
    }
    /* Rust phases.rs:1750-1765: trigger_debut_abilities, both auto scans,
       then process_pending_auto_abilities(player_id) -- which raises the
       Rule 9.5.3.2 SelectAutoAbility ordering prompt when 2+ entries are
       available for the active seat. rb_fire_debut used to drain the debut
       inline BEFORE the auto scans enqueued, so the ordering prompt never
       saw the combined batch (pb2_double_baton divergences). */
    rb_trigger_debut(g, pl, cid);
    rb_fire_auto(g, pl);
    rb_fire_auto(g, 1 - pl);
    rb_process_pending_auto_abilities_for_player(g, pl);
    /* phases.rs:1082 */
    rb_recalc_constants(g);
    g->current_is_baton = 0;
    rb_free_card(&c);
    g->play_depth--;
    g->ptc_base = 0;
    memset(&g->explicit_play, 0, sizeof(g->explicit_play));
    return 1;
}

/* Activation-tree ownership (DEFECT 4, P2 step 6).
 *
 * RbResolverState.trees (activation_act + activation + activation_valid) is a
 * SINGLE owner carrying one activation's AbilityEffect wrapper tree plus the
 * decoded Ability that owns its cost/effect subtrees, kept alive across the
 * choice round-trip. choice_resume.c releases the pair when the prompt closes,
 * and the inline teardown at the bottom of activate_resolved_ability releases it
 * when no prompt is left; rb_resolver_state_free releases any still-owned tree
 * when the queue entry drops. activation is a shallow copy of an owning type,
 * so the pair must have exactly one owner at all times.
 *
 * rb_activate_card is RE-ENTRANT: an ability effect can activate another card's
 * ability mid-resolution, and there are two entry points (rb_activate_ability
 * below and rb_execute_main_phase_action further down). The old code published
 * into the slot unconditionally, so a nested activation CLOBBERED the outer
 * pair with no free of the prior value: the outer tree leaked in full and
 * choice_resume.c then freed only the newest one, so the outer AbilityEffect tree plus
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
 *     survive and choice_resume.c owns its release. The saved (outer) pair is
 *     deliberately NOT restored in that case: restoring it would make the choice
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
 * the tree detached" contract intact — it tests rb_resolver_activation_valid
 * before publishing, and this guard only ever adds a restore around that. */
/* ONE accepted activation: publish activating_card, wrap cost+effect as a single
   resolution tree, run it, tear the keepalive down (or hand it to choice_resume.c when
   a prompt is still open), and spend the use. `ability_index` is the index the
   resolution is keyed on — a printed slot number, or
   RB_GAINED_ABILITY_INDEX_BASE + gained_idx for a gained activation, which is
   the same encoding every other (card_id, ability_index) pair in the tree uses
   (rabuka.h:2816-2835). Both callers below go through here, so a gained
   activation cannot drift from a printed one.

   `ab` is NOT consumed: the keepalive is a by-value copy of the struct, and on
   the prompt-open path choice_resume.c owns the release of that copy. The caller keeps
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
        if (rb_ability_debug_enabled())
            fprintf(stderr, "[ACT_VALIDATE] card=%d cost_action=%s REFUSED\n", card_id,
                    rb_effect_action_str(ab->cost) ? rb_effect_action_str(ab->cost) : "-");
        g->activating_card = saved_act;
        return 0;
    }
    /* turn/actions/mod.rs:591-599: a mandatory multi-card select whose pool
       cannot supply its count refuses the activation (Q306). */
    if (ab->effect &&
        rb_mandatory_multi_select_shortfall(g, ab->effect, card_id)) {
        if (rb_ability_debug_enabled())
            fprintf(stderr, "[ACT_VALIDATE] card=%d REFUSED (mandatory select shortfall)\n",
                    card_id);
        g->activating_card = saved_act;
        return 0;
    }
    {
        /* handlers.rs check_mandatory_activation_cost -- the energy half of the
           activation gate, absent C-side until now. */
                if (ab->cost && !rb_check_mandatory_activation_cost(g, pl, ab->cost)) {
            if (rb_ability_debug_enabled())
                fprintf(stderr, "[ACT_VALIDATE] card=%d cost_action=%s REFUSED (energy)\n",
                        card_id, rb_effect_action_str(ab->cost) ? rb_effect_action_str(ab->cost) : "-");
            g->activating_card = saved_act;
            return 0;
        }
    }
    if (rb_ability_debug_enabled())
        fprintf(stderr, "[ACT_VALIDATE] card=%d cost_action=%s accepted\n", card_id,
                (ab->cost && rb_effect_action_str(ab->cost)) ? rb_effect_action_str(ab->cost) : "-");
    /* resolver.rs:1105-1112 pay_ability_cost -> adjusted_cost_after_modify
       (resolver.rs:1396-1487): the ability effect's per-unit modify_cost is
       folded into the cost BEFORE the cost handlers read its count. The queue
       path does this in pca_resolve_entry (game_state_abilities.c:3404+) and
       the standalone resolver at resolver.c:1065; THIS inline activation path
       built its tree from the raw cost, so PL!-pb1-007-R's 「成功ライブカード
       1枚につき、控え室に置く手札の数が1枚減る」 still asked for the full 3.
       In place: `ab` is this activation's own decode, kept alive across the
       prompt by RbResolverState.trees.activation, and rb_free_ability releases
       every extra slot (vm.c:455) -- so no clone/inserted-index bookkeeping is
       needed. */
    AbilityEffect *folded_cost = NULL;
    int folded_inserted = -1;
    const AbilityEffect *cost_eff = ab->cost;
    if (ab->cost) {
        folded_cost = (AbilityEffect *)rb_malloc(sizeof(*folded_cost));
        if (!folded_cost) { g->activating_card = saved_act; return 0; }
        memset(folded_cost, 0, sizeof(*folded_cost));
        rb_resolver_clone_adjusted_cost(g, ab, folded_cost, &folded_inserted);
        cost_eff = folded_cost;
    }
    /* rb_cost_optional_skipped() (cost.c:47) is a STICKY latch: a
       decline sets it, the next cost PAYMENT clears it. Sample it before
       the tree runs so only a 0->1 transition can be attributed to THIS
       activation's cost. */
    int pre_skipped = rb_cost_optional_skipped(g);
    /* Mirror Rust resolver::resolve_ability: cost then effect are one
        ability resolution. Wrap them in a single heap effect tree so an
        optional cost that emits a pay/skip choice bridges to the effect via
        the resume_parent/resume_child continuation. The decoded ability is
        owned by the resolver's trees across the choice round-trip. */
    /* The wrapper and the folded cost live in GameState.effect_arena for the
       match lifetime. A synchronous nested queue drain can hand off and then
       release the resolver into which inline_resolver was moved; when that
       entry owned activation_act, the wrapper (and children) were freed while
       this frame was still walking them (soak seed 1353449473 decks=1/0
       first=1: UAF in rb_execute_effect_ex). The arena gives the executing
       frame a stable owner independent of resolver/queue-entry lifetime; the
       resolver slot is a non-owning view.

       P1: neither the wrapper nor the folded cost deep-clones its children.
       The printed ability's cost/effect trees are immutable for the process
       lifetime, so both nodes adopt SHALLOW arena roots: the wrapper borrows
       its two children, and folded_cost owns only its adjusted extra strings
       (class 2). This eliminates two full recursive tree clones per inline
       activation. */
    const AbilityEffect *wrapper_children[2];
    int n_wrapper_children = 0;
    if (cost_eff)   wrapper_children[n_wrapper_children++] = cost_eff;
    if (ab->effect) wrapper_children[n_wrapper_children++] = ab->effect;
    AbilityEffect *act = (AbilityEffect *)rb_malloc(sizeof(*act));
    if (!act) {
        if (folded_cost) rb_effect_release_extra_slot(folded_cost, folded_inserted);
        rb_free(folded_cost);
        g->activating_card = saved_act;
        return 0;
    }
    memset(act, 0, sizeof(*act));
    act->n_child = n_wrapper_children;
    for (int wi = 0; wi < n_wrapper_children; wi++)
        act->child[wi] = (AbilityEffect *)wrapper_children[wi];
    int adopted = 0;
    if (folded_cost && rb_effect_arena_own_shallow(g, folded_cost, 1)) {
        if (rb_effect_arena_own_shallow(g, act, 0)) adopted = 1;
        else g->effect_arena.n--;   /* pop the folded_cost root */
    } else if (!folded_cost) {
        adopted = rb_effect_arena_own_shallow(g, act, 0);
    }
    if (!adopted) {
        rb_free(act);
        if (folded_cost) rb_effect_release_extra_slot(folded_cost, folded_inserted);
        rb_free(folded_cost);
        g->activating_card = saved_act;
        return 0;
    }
    /* DEFECT 4 re-entrancy guard — see the ownership note above. */
    RbResolverState *r0 = rb_cur_resolver(g);
    AbilityEffect *saved_act_slot = r0->trees.activation_act;
    const Ability *saved_keepalive = r0->trees.activation;
    int saved_keepalive_valid = r0->trees.activation_valid;
    r0->trees.activation_act = act;
    r0->trees.activation = ab;
    r0->trees.activation_valid = 1;
    if (rb_debug_enabled("RB_SOAK_DBG"))
        fprintf(stderr, "[ACT_ENTER] card=%d pl=%d r0=%p inline=%p cur=%d n=%d act=%p children=%d,%d\n",
                card_id, pl, (void *)r0, (void *)&g->inline_resolver,
                g->queue.cur, g->queue.n_entries, (void *)act,
                act->n_child > 0 ? 1 : 0, act->n_child);
    rb_i16vec_clear(&g->recently_moved);
    /* Rule 9.5.3.2 freshness window (queue.rs:39-52). Rust enqueues an
       activation as a queue ENTRY processed by the scan, so watchers this
       effect triggers land at indices >= pre_len and are drained depth-first
       WITHOUT ever joining an ordering pool. The C's inline executor runs the
       effect BEFORE the drain sees the queue, so without a marker those
       watchers are indistinguishable from pre-existing standby entries and
       the drain raised a phantom SelectAutoAbility over them (measured:
       hazuki_ren bp5-005 two_copies_both_trigger /
       two_copies_one_pays_one_declines). `depth_first_cutoff` is the ONE
       freshness channel both consumers already read (pca scan start
       game_state_abilities.c:2409 consumes it; the drain's ordering check
       bounds its pool with it): setting it to the pre-effect entry count
       marks everything this effect enqueues as fresh for exactly the drain
       below. Save/restore pairing -- the answer path (choice_misc.c:110)
       sets the same field for a different window and must not be clobbered
       by a nested activation. */
    int saved_order_cutoff = g->depth_first_cutoff;
    /* The window bound is the pre-effect entry count. 0 encodes None in this
       field (memset-safe, real cutoffs are >= 1 by construction at
       choice_misc.c:110), and an empty pre-queue maps to cutoff 1: the pool
       then holds at most the FIRST fresh watcher, and a one-entry pool can
       never form a Rule 9.5.3.2 tie -- the same no-prompt outcome Rust's
       pre_len=1 scan produces (its idx0 is the activation entry itself, never
       available). */
    g->depth_first_cutoff = (uint16_t)(g->queue.n_entries > 0 ? g->queue.n_entries : 1);
    rb_execute_effect_ex(g, pl, act, card_id);
    rb_drain_ability_queue(g);
    g->depth_first_cutoff = saved_order_cutoff;
    if (!g->queue.has_pending && r0->trees.activation_act == act) {
        /* DEFECT 4 — teardown. act is an arena-owned wrapper (its cloned
           children are arena-owned too), so this frame only releases the
           resolver's decoded-ability copy (r0->trees.activation) and clears
           the non-owning wrapper view; the arena frees the wrapper at match
           destruction.

           The pointer-identity guard is load-bearing: rb_resolver_handoff_to_entry
           may have MOVED r0 (inline_resolver) and its trees into a queue entry
           during the drain, or the choice tail may have released them. In either
           case the entry / tail is the sole owner and this frame must not free
           or restore anything. */
        r0->trees.activation_act = saved_act_slot;
        r0->trees.activation = saved_keepalive;
        r0->trees.activation_valid = saved_keepalive_valid;
    }
    /* Prompt still open: THIS pair stays published and choice_resume.c owns its
       release; the saved (outer) pair is NOT restored, or the choice tail
       would free the outer tree while the prompt walks the inner one.
       See the ownership note above. */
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
    int declined = ab->cost && rb_cost_optional_skipped(g) && !pre_skipped;
    if (ab->use_limit > 0 && !declined)
        rb_record_use(&g->queue, card_id, ability_index, g->turn);
    if (rb_debug_enabled("RB_MOVE_DEBUG"))
        fprintf(stderr, "[USE_REC_E] g=%p q=%p turn=%d q_turn=%d n_uses=%d rec=%d\n",
                (void *)g, (void *)&g->queue, g->turn, g->queue.use_turn,
                g->queue.n_uses, rb_use_count(&g->queue, card_id, ability_index, g->turn));
    /* resolver.rs:548-550 / :1161 publishes `activating_card = card_id` before
       ANY cost logic and clears it only in finish_ability_resolution (:1091);
       a cost prompt is a PAUSE of this resolution, not its end. Restoring
       `saved_act` while a choice is still open left the stale PREVIOUS ability's
       card in `activating_card` when the cost answer resumed this effect, so
       `exclude_self` excluded the target instead of the activator (measured:
       Yoshiko declined-discard trace moved herself off stage rather than the
       source member). Same guard as engine.c:1589. */
    if (!rb_has_pending_choice(g)) g->activating_card = saved_act;
    else if (g->queue.n_entries == 0 ||
             (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries &&
              !g->queue.entries[g->queue.cur].effect_started))
        g->n_batch_triggered_keys = 0;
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
        const Ability *ab = rb_card_ability_ref(g, card_id,
                                                RB_GAINED_ABILITY_INDEX_BASE + i);
        if (!ab) continue;
        /* Rust turn/actions/mod.rs:429-441 (find_gained_activation, Q311):
           each gained copy carries its OWN ターン1回 budget keyed by
           (card_id, GAINED_ABILITY_INDEX_BASE + i, turn_number). */
        if (ab->use_limit > 0 &&
            rb_use_count((RbAbilityQueue *)&g->queue, card_id,
                         RB_GAINED_ABILITY_INDEX_BASE + i, g->turn) >= ab->use_limit)
            continue;
        if (rb_ability_has_trigger(ab, RB_TK_ACTIVATION)) return i;
    }
    return -1;
}

/* Rust turn/actions/mod.rs:315-330 activation_location + :352-378
   can_activate_at_location. An 起動 whose printed activation_condition_parsed
   names `hand` or `discard` plays from that zone (and ONLY that zone); every
   other 起動 plays from stage, subject to activation_position. The C offer
   scan (game_setup.c:1221 activates_from_discard) already honoured this, but
   the direct activation path did not: PL!N-bp1-002-P's waitroom self-deploy
   was accepted from hand/stage, paying 2E and opening a SelectCard prompt
   where Rust refused the activation outright. */
static int activation_location_zone(const Ability *ab) {
    const Condition *c = ab && ab->effect ? ab->effect->activation_condition : NULL;
    if (!c) return 2;   /* 2 = stage (default) */
    if (c->variant == RB_COND_LOCATION || c->variant == RB_COND_COMPARISON) {
        const char *loc = rb_cond_get_str(c, "location");
        if (loc && rb_core_zone_is(loc, RB_CORE_ZONE_HAND)) return 0;
        if (loc && (rb_core_zone_is(loc, RB_CORE_ZONE_DISCARD) || rb_core_zone_is(loc, RB_CORE_ZONE_WAITROOM))) return 1;
    }
    return 2;
}

static int can_activate_at_location(GameState *g, int pl, int card_id,
                                    const Ability *ab, int zone) {
    RbPlayer *P = &g->p[pl];
    if (zone == 0) {
        for (int i = 0; i < P->hand.n; i++)
            if (P->hand.v[i] == card_id) return 1;
        return 0;
    }
    if (zone == 1) {
        for (int i = 0; i < P->discard.n; i++)
            if (P->discard.v[i] == card_id) return 1;
        return 0;
    }
    int area = -1;
    for (int s = 0; s < RB_STAGE_SIZE; s++)
        if (P->stage[s] == card_id) { area = s; break; }
    if (area < 0) return 0;
    const char *ap = rbe_activation_position_str(ab->effect);
    return !ap || rb_check_effect_position(ap, area);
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
    /* turn/actions/mod.rs:488-494 — the live cost-bounded manual 起動 lock
       (常時 restriction_type "block_start_abilities", PL!HS-bp8-007-P / Q347).
       Evaluated at execution time as well as offer time so an action queued
       before the lock became live cannot slip through. */
    if (rb_start_ability_activation_suppressed(g, card_id)) {
        RB_DEBUG_LOG("[USE_ABILITY] card=%d refused: block_start_abilities lock active\n",
                     card_id);
        return 0;
    }
    int n = rb_card_num_abilities((uint32_t)card_id);
    for (int a = 0; a < n; a++) {
        if (ability_index >= 0 && a != ability_index) continue;
        uint32_t aidx;
        if (!rb_card_get_ability_idx((uint32_t)card_id, a, &aidx)) continue;
        RbAbilityRef ref = { (uint16_t)aidx };
        const Ability *ab = rb_ability_ref_resolve(&ref);
        if (!ab) continue;
        int is_activate = rb_ability_has_trigger(ab, RB_TK_ACTIVATION);
        if (is_activate) {
            has_activate = 1;
            if (!can_activate_at_location(g, pl, card_id, ab,
                                          activation_location_zone(ab)))
                continue;
            if (ab->use_limit > 0 &&
                rb_use_limit_reached(&g->queue, card_id, a, ab->use_limit, g->turn))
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
            if (!activate_resolved_ability(g, pl, card_id, a, ab)) continue;
            any = 1;
            matched++;
            break;
        }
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
        if (rb_ability_debug_enabled()) {
            const Ability *probe = gidx >= 0
                ? rb_card_ability_ref(g, card_id, RB_GAINED_ABILITY_INDEX_BASE + gidx)
                : NULL;
            fprintf(stderr, "[GAIN_ACT] card=%d req=%d gidx=%d n_gained=%d limit=%d uses=%d\n",
                    card_id, ability_index, gidx, rb_card_num_gained_abilities(g, card_id),
                    probe ? probe->use_limit : -1,
                    probe ? rb_use_count(&g->queue, card_id,
                                         RB_GAINED_ABILITY_INDEX_BASE + gidx, g->turn) : -1);
        }
        if (gidx >= 0) {
            const Ability *gab = rb_card_ability_ref(g, card_id,
                                                     RB_GAINED_ABILITY_INDEX_BASE + gidx);
            if (gab) {
                if (activate_resolved_ability(g, pl, card_id,
                                              RB_GAINED_ABILITY_INDEX_BASE + gidx,
                                              gab)) {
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
                /* Same Rule 9.5.3.2 freshness window as activate_resolved_ability
                   above: everything the fallback's cost/effect enqueue is fresh
                   for its own drain, never ordering-prompt-eligible. cutoff 0
                   encodes None, so an empty pre-queue maps to 1 (a one-entry
                   pool cannot tie). */
                int saved_order_cutoff_f = g->depth_first_cutoff;
                if (c.ability->cost)   {
                    rb_i16vec_clear(&g->recently_moved);
                    g->depth_first_cutoff = (uint16_t)(g->queue.n_entries > 0 ? g->queue.n_entries : 1);
                    rb_execute_effect_ex(g, pl, c.ability->cost, card_id);
                    rb_drain_ability_queue(g);
                }
                if (c.ability->effect)  {
                    rb_i16vec_clear(&g->recently_moved);
                    g->depth_first_cutoff = (uint16_t)(g->queue.n_entries > 0 ? g->queue.n_entries : 1);
                    rb_execute_effect_ex(g, pl, c.ability->effect, card_id);
                    rb_drain_ability_queue(g);
                }
                g->depth_first_cutoff = saved_order_cutoff_f;
                any = 1;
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
            if (n > ch->filtered_indices.n) n = ch->filtered_indices.n;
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
        rb_card_is_cannot_active(g, P->hand.v[hand_idx])) return 0;
    if (hand_idx < 0 || hand_idx >= P->hand.n) return 0;
    return rb_activate_card(g, pl, (int)P->hand.v[hand_idx]);
}

/* ───────────────────────────── phases ─────────────────────────────
 * The single turn machine is rb_advance_phase (src/turn/phase.c), the C twin
 * of Rust's TurnEngine::advance_phase. rb_turn is a thin headless driver over
 * it; turn-scoped state is cleared by phase.c's RB_PHASE_VICTORY rollover,
 * the only place the turn counter moves. */
/* Rule 7.1.2: a turn is the first attacker's normal phase, the second
   attacker's normal phase (7.3), then the live phase (7.8). A normal phase
   runs Active (7.4), Energy (7.5), Draw (7.6) and Main (7.7) in that order
   (7.3.3). This driver advances one such round. */
void rb_turn(GameState *g) {
    if (!g || g->winner != -1) return;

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
        if (g->winner != -1 || g->phase == RB_PHASE_DONE) return;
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
   the ceremony (rb_setup_settle_single_player_state, or three rb_advance_phase calls). The
   ~141 test suites are unaffected: they use test_game.c's test_game_new, not
   rb_game_init. */
int rb_game_init(GameState *g, const uint32_t *deck0, int n0,
                 const uint32_t *deck1, int n1) {
     memset(g, 0, sizeof(*g));
     rb_selected_cards_reserve(g, RB_MAX_RECENTLY_MOVED);
     rb_resolver_state_reset(&g->inline_resolver);
     rb_cost_tx_reset(g);
     rb_look_reset_all(g);
     rb_deck_refresh_pending_reset(g);
     rb_clear_revealed_cards(g);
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
     g->pending_success_replacement_card_id = -1;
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
    rb_set_phase(g, RB_PHASE_RPS);
    for (int pl = 0; pl < 2; pl++) {
        const uint32_t *d = (pl == 0) ? deck0 : deck1;
        int n = (pl == 0) ? n0 : n1;
        if (n > RB_MAX_DECK) n = RB_MAX_DECK;
        for (int i = 0; i < RB_STAGE_SIZE; i++) g->p[pl].stage[i] = -1;
        rb_bag_clear(&g->p[pl].deck);
        for (int i = 0; i < n; i++) rb_bag_push(&g->p[pl].deck, (int)d[i]);
        /* Rule 6.2.1.2: each player shuffles their main deck. */
        if (!s_deterministic_deck_order)
            rb_shuffle(g->p[pl].deck.v, g->p[pl].deck.n);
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
        int stage_hearts[8] = {0};
        rb_stage_hearts_pipeline(g, pl, stage_hearts);
        int onstage = (P->stage[0] >= 0) + (P->stage[1] >= 0) + (P->stage[2] >= 0);
        printf("P%d  energy=%d score=%d hand=%d deck=%d stage=%d live=%d success=%d hearts[pink]=%d\n",
               pl, P->energy_active, P->score, P->hand.n,
               P->deck.n, onstage, P->live.n, P->success.n, stage_hearts[RB_HEART_PINK]);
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
   emits these same strings (src/ability/choice/choice_select.c builds
   "Select up to N ..." and
   ability/types.c:660/663 set "Repeat effect?" bilingually), so the self-check
   has a real counterpart here and is not a placeholder. */
/* describe.rs:1070-1127 translate_choice_prompt_en_to_ja lives in
   ability/describe.c (rb_desc_translate_choice_prompt_en_to_ja); this file
   used to carry a second copy of the same table and parser. */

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
