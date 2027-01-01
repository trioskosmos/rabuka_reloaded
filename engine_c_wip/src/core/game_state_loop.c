/* game_state_loop.c — state fingerprinting, loop detection and the Rule 12-1
 * Stop/Continue protocol. Split out of src/core/game_state_abilities.c
 * (mega-file split, R3); mirrors engine/src/core/game_state/abilities/
 * loop_detect.rs. Self-contained: only uses GameState/RbBag and choice emit. */

#include "rabuka_internal.h"
#include <stdint.h>

/* ── Loop detection ─────────────────────────────────────────────────── */

/* FNV-1a fold of one value into the running fingerprint. */
static uint64_t rb_hash_mix(uint64_t h, uint64_t v) {
    h ^= v;
    h *= 1099511628211ULL;
    return h;
}

/* Fold a whole card collection: its LENGTH then the ORDERED card ids, the
 * same shape as Rust's `Vec<i16>::hash` (length first, then each element). */
static uint64_t rb_hash_bag(uint64_t h, const RbBag *b) {
    h = rb_hash_mix(h, (uint64_t)b->n);
    for (int i = 0; i < b->n; i++)
        h = rb_hash_mix(h, (uint64_t)(b->v[i] & 0xFFFFFFFFu));
    return h;
}

/* Mirror GameState::generate_state_hash (engine/src/core/game_state/
 * abilities/loop_detect.rs:104): turn_number, current_phase,
 * current_turn_phase, then the ordered card-id vectors of every zone for both
 * players (hand, main deck, energy deck, energy zone, waitroom, live, success,
 * stage, under-cards), then the modifier/effect lengths, mulligan + live
 * selections and rps_winner.
 *
 * This used to push only zone LENGTHS (P->hand.n, ...) and stage ids, never
 * the card ids and never g->phase. With the history slot widened to 64 bits
 * that became a live false positive: swapping one card for another in a
 * same-length hand, or advancing a phase with an unchanged board, read as a
 * repetition. (parity_rules_extra b_latent_fingerprint_omits_card_ids/_phase.)
 *
 * Rust hashes `mods.orientation_modifiers.len()`; the C orientation ledger is
 * a fixed array with no length, so its per-card values are folded instead --
 * same information, and equality-only semantics make the exact values
 * irrelevant. `current_turn_phase` is stored on GameState (RbGscTurnPhase),
 * so the hash mixes it directly.
 */
static uint64_t rb_generate_state_hash(const GameState *g) {
    uint64_t h = 1469598103934665603ULL;
    h = rb_hash_mix(h, (uint64_t)g->turn);
    h = rb_hash_mix(h, (uint64_t)g->phase);
    h = rb_hash_mix(h, (uint64_t)g->current_turn_phase);
    for (int pl = 0; pl < 2; pl++) {
        const RbPlayer *P = &g->p[pl];
        h = rb_hash_bag(h, &P->hand);
        h = rb_hash_bag(h, &P->deck);
        h = rb_hash_bag(h, &P->energy_deck);
        h = rb_hash_bag(h, &P->energy);
        h = rb_hash_mix(h, (uint64_t)P->energy_active);
        h = rb_hash_bag(h, &P->discard);
        h = rb_hash_bag(h, &P->live);
        h = rb_hash_bag(h, &P->success);
        for (int s = 0; s < RB_STAGE_SIZE; s++) {
            h = rb_hash_mix(h, (uint64_t)(P->stage[s] & 0xFFFFFFFFu));
            h = rb_hash_bag(h, &P->under_cards[s]);
        }
    }
    /* Rust: mods.orientation_modifiers.len(). Fold the C ledger's values.
       Skip zero bytes (4 cards per byte) to avoid 4,096 per-card probes. */
    for (int bi = 0; bi < (RB_MAX_CARD_IDS + 3) / 4; bi++) {
        uint8_t byte = g->mods.orientation[bi];
        if (!byte) continue;
        int base = bi << 2;
        for (int k = 0; k < 4 && base + k < RB_MAX_CARD_IDS; k++) {
            int o = (byte >> (k * 2)) & 3;
            if (o) h = rb_hash_mix(h, (uint64_t)(base + k) * 3u + (uint64_t)o);
        }
    }
    h = rb_hash_mix(h, (uint64_t)g->n_prohibition_effects);
    h = rb_hash_mix(h, (uint64_t)g->n_temp_effects);
    h = rb_hash_mix(h, (uint64_t)g->mulligan_selecting[0]);
    h = rb_hash_mix(h, (uint64_t)g->mulligan_selecting[1]);
    h = rb_hash_mix(h, (uint64_t)g->rps_winner);
    return h;
}

int rb_check_permanent_loop(GameState *g) {
    if (!g) return 0;
    uint64_t h = rb_generate_state_hash(g);
    for (int i = 0; i < g->n_game_state_history; i++)
        if ((uint64_t)g->game_state_history[i] == h) { g->loop_detected = 1; return 1; }
    int cap = (int)(sizeof(g->game_state_history)/sizeof(g->game_state_history[0]));
    if (g->n_game_state_history < cap)
        /* Store the FULL 64-bit fingerprint. This was `= (int)h` -- a 32-bit
           truncation into the (already corrected) uint64_t array -- so the
           comparison above, which casts the stored value back to uint64_t,
           could only match when the hash happened to fit in 31 bits. Measured:
           an immediately repeated, otherwise identical state failed to be
           recognised as a repetition (parity_rules_extra b_loop_*). */
        g->game_state_history[g->n_game_state_history++] = h;
    return 0;
}



int rb_is_loop_detected(const GameState *g) {
    return g ? g->loop_detected : 0;
}

/* Rule 12-1 (loop_detect.rs:52-102): three identical states at the same action
 * boundary open a Stop/Continue protocol offered to the non-active seat. */
void rb_record_action_boundary(GameState *g, int action_type) {
    if (!g) return;
    if (g->loop_last_action != action_type) {
        g->n_game_state_history = 0;
        g->pending_loop_protocol = 0;
        g->loop_detected = 0;
        g->loop_last_action = action_type;
    }
    if (g->pending_loop_protocol) return;
    uint64_t h = rb_generate_state_hash(g);
    int rep = 0;
    for (int i = 0; i < g->n_game_state_history; i++)
        if (g->game_state_history[i] == h) rep++;
    int cap = (int)(sizeof(g->game_state_history) / sizeof(g->game_state_history[0]));
    if (g->n_game_state_history < cap)
        g->game_state_history[g->n_game_state_history++] = h;
    /* Rust counts occurrences AFTER pushing the new hash (>= 3). */
    if (rb_debug_enabled("RB_MOVE_DEBUG"))
        RB_DEBUG_LOG("[LOOP_BOUNDARY] action=%d hash=%016llx rep=%d hist=%d\n",
                     action_type, (unsigned long long)h, rep + 1,
                     g->n_game_state_history);
    if (rep + 1 < 3) return;
    g->pending_loop_protocol = 1;
    g->loop_detected = 1;
    rb_emit_choice(g, g->active ^ 1, RB_CHOICE_SELECT_TARGET, NULL, NULL, 0, 0, "rule_12_1");
    g->queue.state = RB_QUEUE_AWAITING_CHOICE;
}

void rb_resolve_loop_protocol(GameState *g, int continue_loop) {
    if (!g || !g->pending_loop_protocol) return;
    g->pending_loop_protocol = 0;
    rb_clear_pending_choice(g);
    if (!continue_loop) {
        g->winner = 2;   /* GameResult::Draw */
        return;
    }
    g->n_game_state_history = 0;
    g->loop_detected = 0;
}
