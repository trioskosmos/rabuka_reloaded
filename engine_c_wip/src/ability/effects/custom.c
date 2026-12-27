/* effects/custom.c — faithful C translation of
 * engine/src/ability/effects/dispatch.rs:238-287
 *     AbilityResolver::execute_custom(gs, effect, action_str)
 *
 * Reached from engine/src/ability/effects/dispatch.rs:175
 *     ActionType::Custom => resolver.execute_custom(gs, effect, effect.action.to_str())
 *
 * STATUS AS OF 2026-10-03: THIS FUNCTION IS NOW THE LIVE ROUTE.
 * src/ability/effects/executor.c's `custom` arm used to fall through to
 * execute_misc, and execute_misc's table (src/ability/effects/misc.c:2073)
 * called misc.c's h_custom — a second copy of the same Rust function. That arm
 * now calls rb_execute_custom_effect directly (executor.c:379-392), so this is
 * the one copy that runs. misc.c's h_custom is dead; the exact lines to delete
 * are recorded in PARITY_CHECKLIST.md F1 (misc.c is another agent's file).
 *
 * THE CLONE LIFETIME (why this file was previously refused a promotion, and how
 * it is fixed). `let mut routed = effect.clone()` (dispatch.rs:240) is a Rust
 * LOCAL that outlives the nested execute_move_cards call, and the borrow checker
 * then guarantees that anything the mover parks for later has been CLONED by
 * the mover itself. The C has no such guarantee: rb_effect_move_cards parks the
 * pointer it was handed in `queue.resume_eff`
 * (move.c:rb_move_prompt_carry_resume_context, move.c:687) and choice.c reads
 * it back after this frame is gone. So a heap clone freed on return (what this
 * file used to do) is a use-after-free, and misc.c's live copy was worse still:
 * it hands the mover the address of a STACK struct.
 *
 * The fix is the same keep-alive discipline src/ability/compound.c already uses
 * for its sequential-step copies (`rb_effect_keep_push` / `rb_effect_keep_gc`,
 * compound.c): the routed clone lives in g->custom_keep, is PINNED while this C
 * frame holds it as an argument, and is reclaimed only once NO live pointer in
 * the owning GameState refers to it. The pool is a DEEP clone, so releasing a
 * slot is rb_effect_free and nothing here aliases the decoded ability tree.
 * Where compound.c keeps SHALLOW copies (it must: its slots are `action.clone()`
 * of a node whose children are shared), this file deep-clones because it also
 * REWRITES action/source/destination on the copy and must not write through to
 * the decoded tree.
 *
 * Making it live exposed a SECOND defect in this copy, fixed here by
 * custom_set_owned() below: a deep clone OWNS text/action/source/destination/
 * target (alloc.c:224-228) and rb_effect_free frees those five with rb_free
 * (alloc.c:69-70), so the old
 * `routed->action = (char *)"move_cards"; ... rb_effect_free(routed);` handed
 * free() a string literal and killed the process (SIGABRT, no diagnostic) on
 * the first custom effect that parked a continuation.
 * tests/test_parity_custom_misc.c's test_custom_placement_order_any_routes_move
 * reproduces it; h_custom did not hit it because it never freed its struct.
 *
 * The two remaining copies differed, and the difference was not cosmetic:
 *   arm 1  Rust: `let mut routed = effect.clone();` — a FULL clone, so `count`
 *             and every selection filter reach the routed move_cards. This file
 *             uses rb_effect_deep_clone. h_custom hand-builds a struct and copies
 *             count/target/optional/distinct/per_unit/card_type/self_target/extras,
 *             which drops `text`, `gained_effect` and the child effects.
 *   arm 2  Rust passes `text` and `target` EXPLICITLY (dispatch.rs:260-268):
 *             text = effect.text when non-empty else action_str, and
 *             target = effect.target_any().unwrap_or("self"). This file puts
 *             both on the clone. h_custom calls rb_gain_ability with neither.
 *   arm 3  identical in both copies.
 *
 * The `action_by` short-circuit lives ABOVE the dispatch, in mod.rs:131-134
 * ("Empty action (default) with action_by means it was entirely handled by
 * opponent"), and executor.c:338-339 mirrors it, so this function only ever
 * sees a Custom effect with NO action_by.
 *
 * The three arms below are Rust's three arms, in Rust's order:
 *   1. placement_order_any() == Some(PlacementOrder::AnyOrder)
 *        -> `let mut routed = effect.clone();` (a FULL clone: count, target,
 *           optional, distinct, per_unit, card_type, self_target and the whole
 *           extras array all survive), rewrite action/source/destination, then
 *           execute_move_cards. A hand-built near-empty struct instead loses
 *           `count`, and the routed move_cards then moves nothing.
 *   2. duration_any().is_some()
 *        -> execute_gain_ability. `text` is effect.text when non-empty, else
 *           the action_str (dispatch.rs:260-264); `target` defaults to "self".
 *   3. otherwise: the parser could not type this effect. Nothing to run; push
 *      "<pp> <act_name>: [[log_custom_effect]]" to the rule log.
 */
#include "rabuka.h"

#include <string.h>
#include <stdio.h>

/* alloc.c owns the clone/free pair; forward-declared rather than added to
   include/rabuka.h because include/rabuka.h belongs to another file. */
AbilityEffect *rb_effect_deep_clone(const AbilityEffect *src);
void rb_effect_free(AbilityEffect *e);

/* Value of extra key `k`, or NULL (mirrors the private helpers of misc.rs that
   the other two copies of this function each carry their own of). */

/* dispatch.rs:278-284 — "<player_prefix> <activating card name>: [[log_custom_effect]]"
   util.rs:490-502 player_prefix: the activating card's owner (searched across
   both players' stage / live / hand), else the active player. */
static const char *custom_player_prefix(const GameState *g, int card_id) {
    if (card_id >= 0) {
        for (int pl = 0; pl < 2; pl++) {
            const RbPlayer *P = &g->p[pl];
            for (int q = 0; q < RB_STAGE_SIZE; q++) if (P->stage[q] == card_id) return pl == 0 ? "P1" : "P2";
            for (int i = 0; i < P->live.n; i++)      if (P->live.cards[i] == card_id) return pl == 0 ? "P1" : "P2";
            for (int i = 0; i < P->hand.n; i++)      if (P->hand.cards[i] == card_id) return pl == 0 ? "P1" : "P2";
        }
    }
    return g->active == 0 ? "P1" : "P2";
}

/* ─────────────────────── routed-effect keep-alive ──────────────────────────────
 *
 * Rust's `let mut routed = effect.clone()` is a local that OUTLIVES the nested
 * execute_move_cards call, so the borrow checker forces the mover to clone
 * anything it wants to keep. C has no such guarantee: rb_effect_move_cards
 * parks the pointer it was handed in `queue.resume_eff` (move.c:687) and the
 * answer handler reads it back long after this frame returns. The GameState's
 * `custom_keep` pool (implemented beside `seq_keep` in compound.c) gives the
 * routed clone exactly the lifetime Rust's borrow checker gives the local:
 * deep-cloned, pinned while this frame holds it, settled on return, reclaimed
 * by rb_game_destroy when the match ends. */

/* Replace one of a pooled clone's heap-owned string fields.
 *
 * A clone produced by rb_effect_deep_clone OWNS text/action/source/destination/
 * target (each is rb_strdup_heap'd, alloc.c:224-228) and rb_effect_free releases
 * exactly those five with rb_free (alloc.c:69-70). Assigning a string LITERAL or
 * a pointer borrowed from the decoded ability tree straight into one of them
 * therefore hands rb_free a pointer it did not get from the allocator: the pool
 * frees the slot later and the process dies in free() with no diagnostic.
 * That is exactly what this file used to do
 * (`routed->action = (char *)"move_cards"`, then `rb_effect_free(routed)`), and
 * it is why the copy could not simply be promoted — the crash was real, not
 * theoretical, and tests/test_parity_custom_misc.c's
 * test_custom_placement_order_any_routes_move reproduces it.
 *
 * rb_strdup2 is the matching pair with rb_free (both are rb_malloc/free behind
 * the RB_NO_MALLOC switch, alloc.c:12-33), and it is declared in rabuka.h:164;
 * alloc.c's own rb_strdup_heap is file-static, so this is the exported spelling
 * of the same allocation. */
static void custom_set_owned(char **slot, const char *value)
{
    if (!slot) return;
    rb_free(*slot);
    *slot = rb_strdup2(value);
}

static void custom_log_parser_gap(GameState *g) {
    char act_name[96];
    act_name[0] = '\0';
    if (g->activating_card >= 0) {
        Card c;
        if (rb_decode_card_by_index((uint32_t)g->activating_card, &c)) {
            if (c.name) strncpy(act_name, c.name, sizeof(act_name) - 1);
            act_name[sizeof(act_name) - 1] = '\0';
            rb_free_card(&c);
        }
    }
    const char *pp = custom_player_prefix(g, g->activating_card);
    char line[224];
    snprintf(line, sizeof(line), "%s %s: [[log_custom_effect]]", pp, act_name);
    rb_log_push_verdict(line, "rule_log", 1);
}

int rb_execute_custom_effect(GameState *g, int actor, AbilityEffect *effect,
                             const char *action_str)
{
    (void)action_str;  /* used only for the gain_ability text fallback below */
    if (!g || !effect) return 0;

    /* 1) Deck reordering: placement_order=any_order -> move_cards
     *    looked_at -> deck_top (dispatch.rs:245-256). */
    /* Rule 9.2.1.1: the routed move_cards is a 単発効果, which executes its
       indicated instruction once (9.8.1). */
    const char *order = rb_effect_extra(effect, "placement_order");
    if (order && !strcmp(order, "any_order")) {
        /* `let mut routed = effect.clone();` -- the FULL effect, so the routed
           move_cards keeps count and every selection filter. Held in the
           keep-alive pool for the duration of the call: the mover parks this
           very pointer in queue.resume_eff when it has to ask a question, and
           the answer is read back after this frame is gone. */
        AbilityEffect *routed = rb_effect_keep_push(g, &g->custom_keep, effect, 1);
        if (!routed) return 0;
        rb_effect_set_action_str(routed, "move_cards");
        if (!rb_effect_source_str(routed)) rb_effect_set_source_str(routed, "looked_at");
        if (!rb_effect_dest_str(routed)) rb_effect_set_dest_str(routed, "deck_top");
        rb_effect_move_cards(g, actor, routed);
        rb_effect_keep_settle(g, &g->custom_keep, routed);
        return 1;
    }

    /* 2) Complex conditional scoring / gain_ability: has duration
     *    (dispatch.rs:259-274). */
    /* Rule 9.2.1.2 / 9.9.1.2: a duration marks this as a 継続効果; the gained
       ability is applied in the ability-grant layer of 9.9.1. */
    const char *duration = rb_effect_extra(effect, "duration");
    if (duration && *duration) {
        /* Rust passes `text` explicitly; rb_gain_ability reads it off the effect,
           so put the resolved text on the clone rather than duplicating the
           whole gain_ability signature here. */
        const char *text = (effect->text && *effect->text) ? effect->text
                        : (action_str ? action_str : "");
        AbilityEffect *ge = rb_effect_keep_push(g, &g->custom_keep, effect, 1);
        if (!ge) return 0;
        custom_set_owned(&ge->text, text);
        if (!ge->target) custom_set_owned(&ge->target, "self");
        rb_gain_ability(g, actor, ge);
        rb_effect_keep_settle(g, &g->custom_keep, ge);
        return 1;
    }

    /* 3) Parse gap: the parser could not type this effect. Nothing to run. */
    custom_log_parser_gap(g);
    return 1;
}
