/* game_state_queries.c — card search, activation cost, master/target seat
 * resolution, replacement-effect registry, change-flag reset, choice seat
 * context and queue entry accessors. Split out of
 * src/core/game_state_abilities.c (mega-file split, R3).
 */

#include "rabuka_internal.h"
#include <string.h>
#include <stdlib.h>
#include <stdio.h>

/* ── Card search ────────────────────────────────────────────────────── */

int rb_search_player_zones_for_card(const GameState *g, int pl, int card_no, int *found_cid) {
    if (!g || !found_cid) return -1;
    const RbPlayer *P = &g->p[pl];
    for (int i = 0; i < P->hand.n; i++) {
        Card c;
        if (rb_decode_card_by_index((uint32_t)P->hand.v[i], &c)) {
            if (c.card_no_idx == card_no) { *found_cid = P->hand.v[i]; rb_free_card(&c); return 1; }
            rb_free_card(&c);
        }
    }
    for (int i = 0; i < RB_STAGE_SIZE; i++) {
        int cid = P->stage[i];
        if (cid < 0) continue;
        Card c;
        if (rb_decode_card_by_index((uint32_t)cid, &c)) {
            if (c.card_no_idx == card_no) { *found_cid = cid; rb_free_card(&c); return 1; }
            rb_free_card(&c);
        }
    }
    for (int i = 0; i < P->discard.n; i++) {
        Card c;
        if (rb_decode_card_by_index((uint32_t)P->discard.v[i], &c)) {
            if (c.card_no_idx == card_no) { *found_cid = P->discard.v[i]; rb_free_card(&c); return 1; }
            rb_free_card(&c);
        }
    }
    for (int i = 0; i < P->live.n; i++) {
        Card c;
        if (rb_decode_card_by_index((uint32_t)P->live.v[i], &c)) {
            if (c.card_no_idx == card_no) { *found_cid = P->live.v[i]; rb_free_card(&c); return 1; }
            rb_free_card(&c);
        }
    }
    for (int i = 0; i < P->success.n; i++) {
        Card c;
        if (rb_decode_card_by_index((uint32_t)P->success.v[i], &c)) {
            if (c.card_no_idx == card_no) { *found_cid = P->success.v[i]; rb_free_card(&c); return 1; }
            rb_free_card(&c);
        }
    }
    return 0;
}

int rb_find_card_by_number_for_player(const GameState *g, int pl, int card_no, int *found_cid) {
    if (!g || !found_cid) return -1;
    if (rb_search_player_zones_for_card(g, pl, card_no, found_cid) > 0) return 1;
    int other = pl ^ 1;
    if (rb_search_player_zones_for_card(g, other, card_no, found_cid) > 0) return 1;
    return 0;
}

/* ── Group counting ─────────────────────────────────────────────────── */

int rb_distinct_stage_groups(const GameState *g, int pl) {
    static const char *CANON[5] = {"μ's", "Aqours", "虹ヶ咲", "Liella!", "蓮ノ空"};
    const RbPlayer *P = &g->p[pl];
    int count = 0;
    for (int gi = 0; gi < 5; gi++) {
        int matched = 0;
        for (int s = 0; s < RB_STAGE_SIZE; s++) {
            int cid = P->stage[s];
            if (cid != RB_EMPTY_SLOT && rb_card_matches_group_str(cid, CANON[gi])) {
                matched = 1; break;
            }
        }
        if (matched) count++;
    }
    return count;
}

/* ── Effective activation cost ──────────────────────────────────────── */

/* cost.c: energy_count_any() — the PayEnergy amount actually charged, folded
   from BOTH wire spellings ("energy_count" and "energy"). Defined in
   src/ability/cost.c and absent from include/rabuka.h, so it is declared with
   the same extern pattern resolver.c:47 already uses. */

/* card.rs:1467 AbilityEffect::effective_energy_cost_total — the SINGLE source
   of truth for affordability AND display (abilities.rs:2842-2854 routes
   effective_activation_cost_for straight into it, and game_setup.c:1007
   gates the Main-phase offer on the result).

       if action == PayEnergy {
           let printed  = self.energy_count_any().or(self.count).unwrap_or(0);
           let reduction = self.cost_reduction_per_group
                               .unwrap_or(0).saturating_mul(groups_on_stage);
           return printed.saturating_sub(reduction);
       }
       self.compound.actions.iter().fold(0u8, |acc, s|
           acc.saturating_add(s.effective_energy_cost_total(groups_on_stage)))

   The previous body was `cost->count - groups_on_stage`, which diverged from
   that in four ways, each of them load-bearing:

     1. IT NEVER READ energy_count_any(). A PayEnergy cost states its amount in
        the energy_count/energy field, and `count` on a cost step is a TARGET
        quantity (card.rs:1427-1429), so a cost that carried a real
        energy_count and no count priced at 0.
     2. IT SUBTRACTED THE RAW GROUP COUNT instead of
        cost_reduction_per_group x groups. 園田海未 PL!-bp5-004-R＋ (Q228)
        prints 「グループ名1種類につきE減る」 with cost_reduction_per_group = 1
        and a printed 4E over four distinct groups: Rust yields 4 - 1x4 = 0,
        the old body yielded 4 - 4 = 0 by coincidence, but a card whose
        per-group figure is not 1 (or whose printed cost is under the group
        count) diverged immediately.
     3. IT IGNORED COMPOUND CHILDREN. A sequential cost such as 村野さやか
        PL!-bp1-002-R ([PayEnergy 2, MoveCards self->waitroom]) is not itself
        a PayEnergy step, so the old body read `count` off the SEQUENTIAL
        node and returned a single number for the whole block. Rust sums the
        pay_energy sub-steps.
     4. `groups_on_stage` is the caller's group count, already distinct over
        the five canonical groups (rb_distinct_stage_groups, abilities.rs:
        2816-2836). It is a multiplier here, never the reduction itself. */
static int effective_energy_cost_total(const AbilityEffect *cost, int groups_on_stage) {
    if (!cost) return 0;
    if (rb_effect_action_type(cost) == RB_ACTION_PAY_ENERGY) {
        /* energy_count_any().or(count).unwrap_or(0): the decoded energy amount
           wins, `count` is the fallback, absent is 0. */
        int printed = rb_cost_energy_count_any(cost);
        if (printed < 0) printed = (cost->count >= 0) ? cost->count : 0;
        if (printed < 0) printed = 0;
        /* saturating_mul on the reduction, saturating_sub on the result. */
        int per_group = cost->cost_reduction_per_group > 0
                            ? cost->cost_reduction_per_group : 0;
        int64_t reduction = (int64_t)per_group * (int64_t)groups_on_stage;
        if (reduction > 255) reduction = 255;
        int64_t effective = (int64_t)printed - reduction;
        if (effective < 0) effective = 0;
        if (effective > 255) effective = 255;
        return (int)effective;
    }
    /* compound.actions fold. The C spells `compound.actions` as child[] (the
       same recursion game_setup.c:944-947 uses for the unreduced
       energy_cost_total twin), so this is deliberately the identical walk. */
    int total = 0;
    for (int i = 0; i < cost->n_child; i++)
        total = rb_saturate_u8(total + effective_energy_cost_total(cost->child[i],
                                                                   groups_on_stage));
    return total;
}

int rb_effective_activation_cost_for(const GameState *g, int actor,
                                     const AbilityEffect *cost, int groups_on_stage) {
    (void)g; (void)actor;  /* card.rs:1467 is a pure function of (cost, groups). */
    return effective_energy_cost_total(cost, groups_on_stage);
}

/* ── Target resolution ──────────────────────────────────────────────── */

/* Mirror GameState::resolve_master_id (engine/src/core/game_state/
 * abilities.rs:2910-2916). The master is NOT the turn's active player:
 *
 *     fn resolve_master_id(&self) -> Option<&str> {
 *         self.ability_master_id().or_else(|| {
 *             self.activating_card
 *                 .and_then(|cid| self.owner_of_card(cid))
 *                 .map(|p| p.id.as_str())
 *         })
 *     }
 *
 * `ability_master_id()` (abilities.rs:2900-2904) is the CURRENT QUEUE ENTRY's
 * `player_id`. `g->active` is the turn player, which is a different seat
 * whenever an ability driven by the opponent resolves on this player's turn.
 *
 * This was the whole of 「自分と相手はそれぞれ、自身の控え室から…�� for
 * PL!N-bp4-007-R＋ (Setsuna, 双方のプレイヤー retrieval): the effect carries
 * target="both", so rb_misc_handle_both_targets (misc.c:2209, Rust
 * target.rs:81-154) splits it into a "self" arm and an "opponent" arm and each
 * arm re-resolves its target through here. With master = g->active = 0, BOTH
 * arms resolved "self" to seat 0 and "opponent" to seat 1 — so the arm that was
 * supposed to be the MASTER's retrieved the OPPONENT's waitroom card, and the
 * arm that was supposed to be the OPPONENT's retrieved nothing (its arm found
 * the wrong zone, and after the first answer the parked arm's prompt was
 * already gone).
 *
 * Rust's line for the order that matters:
 *   abilities.rs:2900-2904  ability_master_id  -> entry.player_id  (FIRST)
 *   abilities.rs:2911-2914  owner_of_card(activating_card)       (fallback)
 */
static int rb_master_seat(const GameState *g) {
    if (!g) return -1;
    int cur = g->queue.cur;
    /* Rust's current_entry() during a prompt IS the WaitingForChoice entry
       (queue.rs QueueState::WaitingForChoice { entry_index }), which the C
       keeps as choice_entry. `cur` is the drain's scan position and can name
       a different entry while an answer resolves; parity_cce_gaps a8 measured
       exactly that (cur named the p2 watcher, choice_entry the p1 prompt
       owner). Prefer the prompt's own entry whenever one is pending. */
    if (g->queue.has_pending && g->queue.choice_entry >= 0 &&
        g->queue.choice_entry < g->queue.n_entries)
        cur = g->queue.choice_entry;
    if (cur >= 0 && cur < g->queue.n_entries) {
        const char *pid = g->queue.entries[cur].player_id;
        int seat = rb_seat_from_label(pid);
        if (seat >= 0) return seat;
    }
    return rb_owner_of_card(g, g->activating_card);
}

int rb_resolve_master_id(const GameState *g) {
    return rb_master_seat(g);
}

int rb_resolve_target_player(const GameState *g, const char *target) {
    /* Mirror resolve_target_player (abilities.rs:2962-2981), which takes the
     * same master as the mut twin. The old body passed NULL for the master,
     * which is the "master is never p2" case — true for a p1-driven ability and
     * false for every p2-driven one. */
    return rb_target_player_index(target,
                                 (g && rb_master_seat(g) == 1) ? "p2" : NULL);
}

RbPlayer *rb_resolve_target_player_mut(GameState *g, const char *target) {
    if (!g) return NULL;
    /* Audit X-4: fail closed, mirroring Rust's try_resolve_target_player_mut
       (abilities/mod.rs:661-678) — "self"/"opponent" through the ability master,
       an explicit "p1"/"p2" label directly, and EVERYTHING else is NULL. There
       is deliberately no default seat: the old `return &g->p[0]` silently
       gave an unrecognised target (a typo, or "both") to player 1. */
    int seat = rb_target_player_index(target,
                                      (rb_master_seat(g) == 1) ? "p2" : NULL);
    if (seat < 0 || seat > 1) return NULL;
    return &g->p[seat];
}

/* ── Loop detection ─────────────────────────────────────────────────────
 * Moved to src/core/game_state_loop.c (R3 mega-file split): state hashing,
 * rb_check_permanent_loop / rb_is_loop_detected, rb_record_action_boundary
 * and rb_resolve_loop_protocol now live there. */

/* ── Replacement effects ────────────────────────────────────────────── */

void rb_add_replacement_effect(GameState *g, int card_id, int player_id,
                               const char *original_event,
                               const AbilityEffect *replacement_effects,
                               int n_replacement, int is_choice_based) {
    if (!g || !original_event) return;
    if (g->n_replacement_effects >= g->cap_replacement_effects) {
        int nc = g->cap_replacement_effects > 0
                     ? g->cap_replacement_effects * 2 : 8;
        RbReplacementEffect *p = (RbReplacementEffect *)realloc(
            g->replacement_effects, (size_t)nc * sizeof(*p));
        if (!p) return;
        g->replacement_effects = p;
        g->cap_replacement_effects = nc;
    }
    int re_idx = g->n_replacement_effects;
    RbReplacementEffect *re = &g->replacement_effects[re_idx];
    re->card_id = card_id;
    re->player_id = player_id;
    snprintf(re->original_event, sizeof(re->original_event), "%s", original_event);
    re->is_choice_based = is_choice_based ? 1 : 0;
    re->applied_this_event = 0;
    /* Rust keeps the alternate bodies on the registration itself
       (replacement_effects: Vec<AbilityEffect>, replacement.rs:125-131). The C
       parks ONE body per registration in rules.c's table, in registration
       order, so registration index == body index. A registration that cannot
       park its body is REFUSED rather than stored body-less: a stored one
       would shift every later index onto the wrong body. Only the FIRST body is
       parked because every corpus registration carries one. */
    if (replacement_effects && n_replacement > 0 &&
        rb_rules_park_replacement_body(g, replacement_effects) < 0)
        return;
    (void)re_idx;
    g->n_replacement_effects++;
}

void rb_replacement_effects_free(GameState *g) {
    if (!g) return;
    if (g->replacement_effects) free(g->replacement_effects);
    g->replacement_effects = NULL;
    g->n_replacement_effects = 0;
    g->cap_replacement_effects = 0;
}

void rb_reset_replacement_effect_flags(GameState *g) {
    if (!g) return;
    for (int i = 0; i < g->n_replacement_effects; i++)
        g->replacement_effects[i].applied_this_event = 0;
}

/* ── Turn/live state reset ──────────────────────────────────────────── */

/* Mirror GameState::reset_change_flags (core/game_state/abilities/loop_detect.rs:16-40).
   The three live-surplus fields are deliberately NOT cleared here: Rust clears
   none of them in reset_change_flags (nor anywhere else after GameState::new) —
   live_surplus_ready_this_turn is sticky once compute_snapshot_surplus or
   compute_surplus_and_flags has run, and the per-seat surplus counts are only
   overwritten by those two live-success passes or by surplus-consuming effects. */
void rb_reset_change_flags(GameState *g) {
    if (!g) return;
    g->position_change_occurred_this_turn = 0;
    g->formation_change_occurred_this_turn = 0;
    g->opponent_live_success_this_turn = 0;
    g->p1_live_success_no_excess = 0;
    g->p2_live_success_no_excess = 0;
    g->last_wait_to_active_count = 0;
    rb_state_change_clear(&g->recently_state_changed);
    /* loop_detect.rs:25-32: live-success window flags reset with the change flags. */
    g->live_success_triggered_this_turn = 0;
    g->live_success_p1_fired = 0;
    g->live_success_p2_fired = 0;
    g->live_success_p1_extra = 0;
    g->live_success_p2_extra = 0;
}

/* ── Choice context injection ────────────────────────────────────────── */

/* Rust core/game_state/abilities.rs:2560-2564 --
     let normalized = match raw_pid.as_str() {
         "player1" => "p1",
         "player2" => "p2",
         _ => raw_pid.as_str(),
     };
   The `_` arm passes the empty string through UNCHANGED, which matters: the
   dummy entry queue.rs:367-409 pushes has an empty player_id on purpose, and the
   old C body substituted a hard "p1" there, which would have satisfied the leak
   filter at engine/src/game/web_server.rs:1243 for the WRONG seat. */
static const char *choice_seat_wire(const char *pid, char *buf, size_t n)
{
    if (n == 0) return "";
    const char *norm = rb_seat_normalize_wire_id(pid);
    snprintf(buf, n, "%s", norm ? norm : "");
    return buf;
}

/* The SECOND `choice_player_id` producer — Rust
 * core/game_state/abilities.rs:2828-2846, the `else` arm of
 * `inject_choice_ability_context`:
 *
 *     } else if let Some(choice) = self.ability_queue.is_waiting_for_choice() {
 *         if let Choice::SelectAutoAbility { ref player_id, .. }
 *         | Choice::SelectLiveSuccess { ref player_id, .. } = choice {
 *             let normalized = match player_id.as_str() {
 *                 "player1" => "p1", "player2" => "p2", _ => player_id.as_str(),
 *             };
 *             obj.insert("choice_player_id".into(), ...normalized...);
 *         }
 *     }
 *
 * It is reached when `entry_ref` is None, i.e. `current_entry()` yielded no
 * entry — which in Rust is Idle and WaitingForAutoAbilityChoice
 * (ability/queue.rs:234-242). Both C states exist and both were mapped to
 * `return` with an EMPTY string, so the seat that owns an auto-ability-ordering
 * or live-success prompt was never named. web_server.rs:1243 DROPS the whole
 * `pending_choice` object when `choice_player_id` is missing, so on that path
 * the prompt is invisible to BOTH seats and the game waits for an answer that
 * can never arrive. The C's "" was the safe direction and the wrong answer.
 *
 * THE CHOICE'S OWN OWNER. Rust reads `Choice::SelectAutoAbility::player_id`, an
 * `Option<String>`. The C has no dedicated player_id member on RbChoice
 * (include/rabuka.h:1493), whose seat field is `actor` (rabuka.h:1544,
 * "0=p1, 1=p2 - which player made the choice"). That IS the same datum: the
 * Choice names the seat that must answer it, and the emitter stamps it on
 * `pending.actor` (and `pending.target_player_id`). So the faithful C reading
 * is those choice-owned fields; there is no queue.actor fallback.
 * `rb_choice_variant` (types.c:238-261) separates the SelectLiveSuccess and
 * SelectAutoAbility Rust variants via `RbChoice.variant`, while the single kind
 * test below covers the pending SelectAutoAbility choice.
 *
 * Returns "" when Rust would have inserted nothing: no current entry AND no
 * waiting choice, or a waiting choice that is neither SelectAutoAbility nor
 * SelectLiveSuccess. */
static const char *rb_choice_owning_seat(const GameState *g, char *buf, size_t n) {
    if (n == 0) return "";
    buf[0] = '\0';
    if (!g) return buf;
    /* Rust: `else if let Some(entry) = entry_ref { .. }` must have FAILED for this
       arm to run. A live current entry is handled by the 2679-2717 producer. */
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) return buf;
    /* Rust: `self.ability_queue.is_waiting_for_choice()` (queue.rs:208-214). */
    if (!g->queue.has_pending || g->queue.state != RB_QUEUE_AWAITING_CHOICE)
        return buf;
    /* Rust reads Choice::SelectAutoAbility::player_id directly
       (abilities.rs:2828-2846). The C choice carries that same seat on its
       own fields: `pending.actor` (the choice's answer seat) and
       `pending.target_player_id` (the emitted Seat label). There is no
       queue.actor relay to fall back to. */
    if (g->queue.pending.kind != RB_CHOICE_SELECT_AUTO_ABILITY) return buf;
    int seat = -1;
    if (g->queue.pending.actor == 0 || g->queue.pending.actor == 1) {
        seat = g->queue.pending.actor;
    } else {
        const char *pid = g->queue.pending.target_player_id;
        if (pid && pid[0] == 'p' && (pid[1] == '1' || pid[1] == '2'))
            seat = pid[1] - '1';
    }
    if (seat != 0 && seat != 1) return buf;
    snprintf(buf, n, "p%d", seat + 1);
    return buf;
}

void rb_inject_choice_ability_context(GameState *g, char *json_buf, size_t buf_sz) {
    if (!json_buf || buf_sz == 0) return;
    json_buf[0] = '\0';
    if (!g) return;
    /* The `else` arm runs FIRST and yields "" whenever the entry arm applies, so
       the two producers cannot both fire. */
    char owner[16];
    rb_choice_owning_seat(g, owner, sizeof owner);
    if (g->queue.cur < 0 || g->queue.cur >= g->queue.n_entries) {
        /* Rust abilities.rs:2828-2846 — the else arm. The only key it inserts is
           choice_player_id; everything else belongs to the entry arm below. */
        if (owner[0]) snprintf(json_buf, buf_sz,
                               "{\"choice_player_id\":\"%s\"}", owner);
        return;
    }
    const RbQueueEntry *e = &g->queue.entries[g->queue.cur];
    int cid = e->card_id;
    const char *card_no = "";
    const char *ability_text = "";
    const char *card_name = "";
    if (cid >= 0) {
        Card c;
        if (rb_decode_card_by_index((uint32_t)cid, &c)) {
            card_no = "";
            ability_text = c.ability && c.ability->full_text ? c.ability->full_text : "";
            card_name = c.name ? c.name : "";
            rb_free_card(&c);
        }
    }
    /* Rust core/game_state/abilities.rs:2559-2568 --
         let raw_pid = entry.choice_player_id.as_ref().unwrap_or(&entry.player_id);
         let normalized = match raw_pid.as_str() {
             "player1" => "p1",
             "player2" => "p2",
             _ => raw_pid.as_str(),
         };
         obj.insert("choice_player_id".into(), serde_json::Value::String(normalized.to_string()));

       The C read `e->player_id` and NEVER `e->choice_player_id`, so every
       ROUTED choice was reported to the client as the ABILITY OWNER: the G1/G3
       opponent routing (ability_queue.c:569-573, queue.rs:340-352), the
       `choice_maker` arm (queue.rs:340-352 / choice.rs:142-152) and the
       live-success zone arm (live.rs:1577) all stamp the field, and none of
       them changed what this function emitted. The `"p1"` fallback for an empty
       id was a second, separate fabrication -- Rust's `match` normalises `""`
       to `""`, and the dummy entry queue.rs:367-409 pushes has an empty
       player_id on purpose. */
    const char *pid = e->choice_player_id[0] ? e->choice_player_id : e->player_id;
    char norm[16];
    choice_seat_wire(pid, norm, sizeof norm);
    snprintf(json_buf, buf_sz,
        "{\"card_no\":\"%s\",\"ability_text\":\"%s\",\"card_name\":\"%s\","
        "\"choice_player_id\":\"%s\",\"card_id\":%d}",
        card_no, ability_text, card_name, norm, cid);
}

/* The SAME value, as the single accessor every caller should use.
 *
 * Rust has no second copy of this expression: `inject_choice_ability_context`
 * (abilities.rs:2483-...) builds the object and
 * `get_pending_choice_json` (abilities.rs:2475-2480) merges it, so the key and
 * its value have exactly one producer. The C needed a second one because
 * src/web_server.c's `append_pending_choice` — the actual wire — never called
 * `rb_inject_choice_ability_context` and emitted no such key at all; see
 * PARITY_CHECKLIST.md for the full finding.
 *
 * IT LIVES HERE, NOT IN web_server.c, ON PURPOSE: the Makefile links
 * src/web_server.o ONLY into $(WEB_TARGET) (Makefile:100-102) and not into
 * OBJ_LIB, so no tests/test_*.c binary can reach a symbol defined there —
 * linking one fails with an undefined reference. game_state_abilities.c IS in
 * OBJ_LIB, so this is the placement that makes the routing observable from a
 * suite at all. web_server.c declares it file-scope, exactly as
 * src/turn/triggers.c:6-16 does for rb_check_effect_position. */
const char *rb_wire_pending_choice_player_id(const GameState *g)
{
    static char norm[16];
    static char owner[16];
    const char *pid = "";
    if (g) {
        /* The `else` arm (Rust abilities.rs:2828-2846) first: it yields "" when a
           current entry exists, so it can never shadow the entry producer. */
        rb_choice_owning_seat(g, owner, sizeof owner);
        if (owner[0])
            return choice_seat_wire(owner, norm, sizeof norm);
        if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
            const RbQueueEntry *e = &g->queue.entries[g->queue.cur];
            pid = e->choice_player_id[0] ? e->choice_player_id : e->player_id;
        }
    }
    return choice_seat_wire(pid, norm, sizeof norm);
}

/* ── Ability Queue Entry Accessors ──────────────────────────────────── */

/* NOTE: rb_get_pending_choice lives in src/ability/choice.c (single owner;
   deleted duplicate here 2026-09-14). */

/* ── Entry ability accessors: memory safety (was: use-after-free) ──────
 *
 * These three accessors used to decode the current entry's Ability, stash
 * `ab.cost` / `ab->effect` (or a `->destination` string), call rb_free_ability()
 * on the whole tree and then RETURN A POINTER INTO THE FREED TREE. Every
 * dereference by the callers was undefined behaviour on freed heap, not a
 * cosmetic bug.
 *
 * Two shapes fix it:
 *
 *  1. Copy-out (preferred, no shared state at all) -- `rb_entry_ability_copy`
 *     and `rb_entry_destination_copy` below. The caller owns the result and
 *     releases it with the existing rb_free_ability() cleanup. New code should
 *     use these.
 *
 *  2. The legacy `const AbilityEffect *` accessors keep their signatures, but
 *     are now backed by the current resolution's resolver (P2 step 8):
 *     RbResolverTrees.entry on `g->queue.entries[cur].resolver`. The entry's
 *     (card_id, ability_idx) is decoded ONCE per resolution and cached there,
 *     so every accessor call in that resolution returns pointers into the same
 *     tree and they stay valid for the whole resolution, dying with the
 *     resolver (reset/free/move) exactly like Rust's resolver-owned effect
 *     steps. The former GameState-wide 4-slot keep-alive ring is deleted. */

/* Resolve (card_id, ability_idx) of the current queue entry. Returns 0 when
   there is no current entry or it has no card. */
static int rb_entry_current_target(const GameState *g, int *out_cid, int *out_aidx) {
    if (!g || g->queue.cur < 0 || g->queue.cur >= g->queue.n_entries) return 0;
    int cid = g->queue.entries[g->queue.cur].card_id;
    if (cid < 0) return 0;
    if (out_cid) *out_cid = cid;
    if (out_aidx) *out_aidx = g->queue.entries[g->queue.cur].ability_idx;
    return 1;
}

/* Borrow the current entry's decoded ability (P1): printed abilities come from
   the immutable store, gained abilities from the gained store. Stable for the
   resolution; never freed by callers. */
static const Ability *rb_entry_resolver_decode(const GameState *g, int cid, int aidx) {
    if (!g || cid < 0 || aidx < 0) return NULL;
    return rb_card_ability_ref(g, cid, aidx);
}

const AbilityEffect *rb_entry_cost(const GameState *g) {
    int cid, aidx;
    if (!rb_entry_current_target(g, &cid, &aidx)) return NULL;
    const Ability *ab = rb_entry_resolver_decode(g, cid, aidx);
    return ab ? ab->cost : NULL;
}

const AbilityEffect *rb_entry_effect(const GameState *g) {
    int cid, aidx;
    if (!rb_entry_current_target(g, &cid, &aidx)) return NULL;
    const Ability *ab = rb_entry_resolver_decode(g, cid, aidx);
    return ab ? ab->effect : NULL;
}

/* Cost destination while the effect has not started, else the effect
   destination (unchanged semantics; now a single decode of a resolver-owned tree). */
const char *rb_entry_destination(const GameState *g) {
    int cid, aidx;
    if (!rb_entry_current_target(g, &cid, &aidx)) return NULL;
    const RbQueueEntry *e = &g->queue.entries[g->queue.cur];
    const Ability *ab = rb_entry_resolver_decode(g, cid, aidx);
    if (!ab) return NULL;
    if (!e->effect_started && ab->cost && rb_effect_dest_str(ab->cost))
        return rb_effect_dest_str(ab->cost);
    return ab->effect ? rb_effect_dest_str(ab->effect) : NULL;
}



/* Mirror abilities.rs:2377-2384 (GameState::entry_trigger_moved_cards):

        self.ability_queue
            .current_entry()
            .and_then(|e| e.trigger_moved_cards.clone())

   That is the ENQUEUE-TIME snapshot carried on the entry — NOT the live
   `recently_moved_cards` ring. The distinction is the whole point of the
   snapshot and every Rust consumer depends on it:

     * condition/card.rs:1703-1711, :1780-1790, :3884-3893 (moved_card_pool)
       and :4375-4381 (preceding_moved) all resolve the event set as
       "this ability's own `moved_cards` -> the enqueue snapshot -> the live
       global", and the snapshot is preferred over the global specifically
       because cross-seat resolutions and the post-`clear_effect_tracking`
       drains have already emptied the global by the time the effect runs.
     * effects/deck.rs:226-234 (`resolve_discard_per_unit_count`) is handed
       `recently_moved_cards.or(entry_trigger_moved_cards)`, i.e. "only cards
       moved by the current cost/effect batch, not the full waitroom".
     * effects/resource.rs:908-927 chains snapshot -> recently_moved ->
       last_cost_moved for `preceding_moved`.
     * condition/state.rs:863-869, :938-942 reads the snapshot as the only
       surviving evidence that THIS card's move caused the trigger.

   The C body ignored `e->trigger_moved_cards` entirely and returned a copy of
   the live `g->recently_moved` ring, so the snapshot the builder writes at
   :1601-1610 was write-only in the whole port: no C reader consumed it. It
   also served the result out of a file-static buffer, which made the accessor
   non-reentrant and aliased across GameStates.

   The snapshot now comes straight off the entry, so the pointer is valid for
   as long as the entry is and no copy is needed. `n_trigger_moved_cards == 0`
   is reported as NULL/0 by this accessor; callers that need Rust's
   `Option`-distinction (`Some(&[])` terminal vs `None`) use
   rb_entry_has_trigger_moved_snapshot (R3f-2). */
const int16_t *rb_entry_trigger_moved_cards(const GameState *g, int *out_count) {
    if (out_count) *out_count = 0;
    if (!g || g->queue.cur < 0 || g->queue.cur >= g->queue.n_entries) return NULL;
    const RbQueueEntry *e = &g->queue.entries[g->queue.cur];
    int n = e->trigger_moved_cards.n;
    if (rb_debug_enabled("RB_TRACE_PENDING"))
        fprintf(stderr, "[SNAP_READ] cur=%d cid=%d n=%d started=%d\n", g->queue.cur,
                e->card_id, n, e->effect_started);
    if (n <= 0) return NULL;
    if (out_count) *out_count = n;
    return e->trigger_moved_cards.v;
}

/* R3f-2: Rust's `game_state.entry_trigger_moved_cards().is_some()`, including
   Some(&[]) -- an empty recorded trigger batch is terminal evidence. */
int rb_entry_has_trigger_moved_snapshot(const GameState *g) {
    if (!g || g->queue.cur < 0 || g->queue.cur >= g->queue.n_entries) return 0;
    return g->queue.entries[g->queue.cur].has_trigger_moved_snapshot ? 1 : 0;
}

int rb_entry_snapshot_last_area_move_card_id(const GameState *g) {
    if (!g || g->last_area_move_card_id < 0) return -1;
    return g->last_area_move_card_id;
}

/* ── Build ability queue entry ──────────────────────────────────────── */
