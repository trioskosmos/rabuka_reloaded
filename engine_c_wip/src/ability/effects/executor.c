#include "rabuka_internal.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* The executor's action vocabulary is the typed RbActionType enum. The
 * dispatcher switch in rb_executor_execute is exhaustive over it, and the
 * predicates below read the same enum through rb_action_type_from_str. The
 * parallel string table (ExecutorEntry / find_executor) that used to live here
 * had to be kept in sync with the enum and the switch by hand; it is gone. */

int rb_executor_is_structural_type(int at)
{
    /* Rule 9.2.1: an effect is 単発効果, 継続効果 or 置換効果. This predicate
       reports the "structural" actions: those that own their children, so the
       generic pre-order child walk in rb_execute_effect_ex must not pre-walk
       them. Mirrors Rust dispatch.rs:30-38. */
    switch (at) {
        case RB_ACTION_CHOOSE_TARGET_PLAYER:
        case RB_ACTION_REPEAT_PROCEDURE:
        case RB_ACTION_SEQUENTIAL:
        case RB_ACTION_CONDITIONAL_ALTERNATIVE:
        case RB_ACTION_LOOK_AND_SELECT:
        case RB_ACTION_CONDITIONAL_ON_RESULT:
        case RB_ACTION_CONDITIONAL_ON_OPTIONAL:
        case RB_ACTION_CONDITIONAL_OPTIONAL:
        case RB_ACTION_COMPOUND_ACTION:
        case RB_ACTION_OPPONENT_ACTION:
        case RB_ACTION_ACTION_BY:
        case RB_ACTION_SEQUENTIAL_COST:
        case RB_ACTION_CHOICE_CONDITION:
        case RB_ACTION_ENERGY_CONDITION:
            return 1;
        default:
            return 0;
    }
}

int rb_executor_has_executor_type(int at)
{
    /* Exhaustive over RbActionType: -Werror=switch on this file keeps a new
       action from silently having no executor. Every enumerated action has an
       arm in rb_executor_execute below (the two `=> Ok(())` actions
       replacement_appear_wait / count_as_multiple included). */
    switch (at) {
    case RB_ACTION_DRAW_CARD:
    case RB_ACTION_DRAW_UNTIL_COUNT:
    case RB_ACTION_MOVE_CARDS:
    case RB_ACTION_DISCARD_CARD:
    case RB_ACTION_SELECT:
    case RB_ACTION_SELECT_NUMBER:
    case RB_ACTION_SELECT_CARDS:
    case RB_ACTION_LOOK_AND_SELECT:
    case RB_ACTION_LOOK_AT:
    case RB_ACTION_REVEAL:
    case RB_ACTION_REVEAL_PER_GROUP:
    case RB_ACTION_REVEAL_UNTIL_LIVE_CARD:
    case RB_ACTION_REVEAL_UNTIL_CHOSEN_CARD:
    case RB_ACTION_CHANGE_STATE:
    case RB_ACTION_POSITION_CHANGE:
    case RB_ACTION_ROTATION:
    case RB_ACTION_PLACE_ENERGY_UNDER_MEMBER:
    case RB_ACTION_MODIFY_REQUIRED_HEARTS_SUCCESS:
    case RB_ACTION_GAIN_RESOURCE:
    case RB_ACTION_PAY_ENERGY:
    case RB_ACTION_GAIN_ABILITY:
    case RB_ACTION_GAIN_ABILITY_FROM_SOURCE:
    case RB_ACTION_INVALIDATE_ABILITY:
    case RB_ACTION_SUPPRESS_ABILITY_TRIGGER:
    case RB_ACTION_ACTIVATE_ABILITY:
    case RB_ACTION_MODIFY_COST:
    case RB_ACTION_MODIFY_YELL_SOURCE:
    case RB_ACTION_SET_COST:
    case RB_ACTION_SET_CARD_IDENTITY:
    case RB_ACTION_SET_COST_TO_USE:
    case RB_ACTION_MODIFY_SCORE:
    case RB_ACTION_MODIFY_REQUIRED_HEARTS:
    case RB_ACTION_SET_BLADE_TYPE:
    case RB_ACTION_SET_BLADE_COUNT:
    case RB_ACTION_SET_HEART_TYPE:
    case RB_ACTION_SPECIFY_HEART_COLOR:
    case RB_ACTION_CHOOSE_REQUIRED_HEARTS:
    case RB_ACTION_SEQUENTIAL:
    case RB_ACTION_CONDITIONAL_ALTERNATIVE:
    case RB_ACTION_CONDITIONAL_ON_RESULT:
    case RB_ACTION_CONDITIONAL_ON_OPTIONAL:
    case RB_ACTION_RESTRICTION:
    case RB_ACTION_ACTIVATION_RESTRICTION:
    case RB_ACTION_MODIFY_LIMIT:
    case RB_ACTION_SHUFFLE:
    case RB_ACTION_RE_YELL:
    case RB_ACTION_CUSTOM:
    case RB_ACTION_DO_NOTHING:
    case RB_ACTION_CHOICE:
    case RB_ACTION_REPEAT_PROCEDURE:
    case RB_ACTION_DISCARD_UNTIL_COUNT:
    case RB_ACTION_ALL_BLADE_TIMING:
    case RB_ACTION_REDUCE_LIVE_CARD_SET_LIMIT:
    case RB_ACTION_CHOOSE_TARGET_PLAYER:
    case RB_ACTION_PLAY_BATON_TOUCH:
    case RB_ACTION_MODIFY_REQUIRED_HEARTS_GLOBAL:
    case RB_ACTION_MODIFY_YELL_COUNT:
    case RB_ACTION_ACTIVATION_COST:
    case RB_ACTION_PERFORM_YELL:
    case RB_ACTION_CONDITIONAL_OPTIONAL:
    case RB_ACTION_COMPOUND_ACTION:
    case RB_ACTION_OPPONENT_ACTION:
    case RB_ACTION_ACTION_BY:
    case RB_ACTION_SEQUENTIAL_COST:
    case RB_ACTION_CHOICE_CONDITION:
    case RB_ACTION_ENERGY_CONDITION:
    case RB_ACTION_REPLACEMENT_APPEAR_WAIT:
    case RB_ACTION_COUNT_AS_MULTIPLE:
    case RB_ACTION_GRANT_BLADE_HEART:
    case RB_ACTION_TRANSFORM_HEART_COLORS:
    case RB_ACTION_ENERGY_PLACEMENT:
    case RB_ACTION_ENERGY_STATE_CHANGE:
        return 1;
    }
    return 0;
}

int rb_executor_has_executor(const char *action)
{
    int at = rb_action_type_from_str(action);
    return at >= 0 && rb_executor_has_executor_type(at);
}

int rb_executor_is_structural(const char *action)
{
    int at = rb_action_type_from_str(action);
    return at >= 0 && rb_executor_is_structural_type(at);
}

/* R5: O(1) typed verdict-structural check (engine/src/ability/effects/executor.rs:10-18).
   Only these six suppress the verdict log entry; zero strcmp in hot dispatch. */
static int verdict_is_structural_type(int at)
{
    switch (at) {
        case RB_ACTION_COMPOUND_ACTION:
        case RB_ACTION_SEQUENTIAL:
        case RB_ACTION_CHOICE:
        case RB_ACTION_CONDITIONAL_ALTERNATIVE:
        case RB_ACTION_CONDITIONAL_ON_RESULT:
        case RB_ACTION_CONDITIONAL_ON_OPTIONAL:
            return 1;
        default:
            return 0;
    }
}

/* engine/src/ability/effects/executor.rs:9-40 */
static void push_effect_verdict(const AbilityEffect *effect)
{
    if (!effect || verdict_is_structural_type(rb_effect_action_type(effect))) return;
    char details[128];
    /* Rust: effect.count.or(effect.value_any()) — count first, then the
     * `value` extra; an absent value yields the bare action label. */
    if (effect->count >= 0)
        snprintf(details, sizeof(details), "%s %d", rb_effect_action_str(effect), effect->count);
    else if (rbe_value_has(effect))
        snprintf(details, sizeof(details), "%s %d", rb_effect_action_str(effect), rbe_value_int(effect));
    else
        snprintf(details, sizeof(details), "%s", rb_effect_action_str(effect));
    rb_log_push_verdict_effect(effect->text ? effect->text : "",
                               rb_effect_action_str(effect) ? rb_effect_action_str(effect) : "", details);
}

static int execute_misc(GameState *g, int actor, const AbilityEffect *effect, int host_cid)
{
    int resolved = 0;
    return rb_execute_misc_effect_ex(g, actor, &g->p[actor], effect, host_cid, &resolved);
}

/* ───────────────── the generic target="both" split ─────────────────────────────
 *
 * Rule 9.8 / Q158. engine/src/ability/effects/mod.rs:246-254 runs
 * AbilityResolver::handle_both_targets (target.rs:81-148) for EVERY action,
 * BEFORE the action dispatch and before the compound routing, so an effect
 * carrying target="both" is executed once with target="self" and once with
 * target="opponent" rather than once against a single collapsed player.
 *
 * The C had that split in only two places, both of them single-action:
 *   - rb_misc_handle_both_targets (misc.c:1726), reached only from
 *     rb_execute_misc_effect (misc.c:1853), i.e. only for the misc action table;
 *   - execute_move_cards_both_targets (previously executor.c:211), reached only
 *     from rb_executor_execute's own `move_cards` arm.
 * Any other action collapsed `both` onto the actor, because the per-player
 * resolvers all fall back to the actor for an unrecognised target string
 * (state.c:1603-1606 s_who; score.c:582-585 owner; draw.c's both-hand handler
 * `int pl = actor`). Four corpus cards are affected, and their text is explicit:
 *   change_state  PL!-bp5-111-P+ 綺羅ツバサ / PL!HS-pb1-008-P+ 桂城 泉
 *                 「自分と相手のステージ」 — only the actor's members waited.
 *   select        PL!S-bp7-004-P 黒澤ダイヤ
 *                 「自分と相手はそれぞれ、自身の手札」 — only the actor's hand.
 *   modify_score  PL!-bp3-022-L ユメノトビラ (per_unit + location=stage)
 *                 Rust counts members on BOTH stages; C scored off player1.
 *
 * The split therefore lives at the TOP of rb_executor_execute, which is the
 * C twin of Rust's `execute_effect` dispatch seam and sits above every action
 * arm in the table below. That is the same position the Rust call occupies:
 * before dispatch, and before the compound routing that Sequential and
 * LookAndSelect take (mod.rs:261).
 *
 * Delegated, not reimplemented. rb_misc_handle_both_targets is the faithful
 * port of target.rs:81-148 and already carries the three exemptions in Rust's
 * order (target.rs:87-91 then :95-117), the master-from-the-queue-entry
 * resolution (target.rs:121 `set_action_by`, abilities.rs:2675-2702), the
 * self-first ordering (target.rs:119-126), the defer-the-opponent-arm-when-self
 * opened a choice park (target.rs:129-138), and the s_activating_card save.
 * Duplicating it here would be a second implementation free to drift from the
 * first, which is exactly the failure mode this seam was split across in the
 * first place. The `move_cards` copy that used to live here is deleted: it was
 * reachable only from the `move_cards` arm below, which the new top-of-function
 * check now intercepts first, so it had become dead the moment this landed.
 *
 * NO DOUBLE APPLICATION. Both arms carry target "self"/"opponent", never
 * "both", and rb_misc_handle_both_targets keys on the LITERAL string "both"
 * (misc.c:1727, `!e->target || rb_target_player_is(e->target, RB_TARGET_BOTH)`), so re-entering it
 * from an arm returns 0 and the split cannot recurse. Its own arms re-dispatch
 * through rb_executor_execute (misc.c:1685-1697, both_dispatch_arm), which is
 * this function again — hence the check must be, and is, keyed on "both" alone.
 * A rewritten target matches nothing: "self" and "opponent" are the only other
 * values any of the exempt tests can compare against, and the two
 * multi-target-to-deck halves additionally require target == "deck".
 *
 * The wrapper pushes NO verdict of its own when the split fires, because Rust
 * returns from execute_effect at mod.rs:253 without ever reaching
 * dispatch.rs:233 — only the two arms log one. Returning early here, above the
 * dispatch table and above push_effect_verdict, reproduces that exactly. */

static int execute_modify_required_hearts_global(GameState *g, int actor,
                                                  const AbilityEffect *effect)
{
    const char *timing = rbe_timing_condition_str(effect);
    if (timing && !strcmp(timing, "opponent_live_start")) {
        rb_queue_opponent_live_start_heart_mod(g, actor, effect);
        return 1;
    }
    const char *colors[8];
    int n_colors = 0;
    const char *csv = rbe_heart_colors_str(effect);
    if (!csv) csv = rbe_heart_color_str(effect);
    if (csv) {
        char buffer[256];
        snprintf(buffer, sizeof(buffer), "%s", csv);
        char *token = strtok(buffer, ",");
        while (token && n_colors < 8) {
            colors[n_colors++] = token;
            token = strtok(NULL, ",");
        }
    }
    int value = effect->count >= 0 ? effect->count : 1;
    if (rbe_value_has(effect)) value = rbe_value_int(effect);
    const char *operation = rbe_operation_str(effect);
    if (!operation) operation = "increase";
    rb_execute_modify_required_hearts_standard(g, actor, operation, value,
                                                colors, n_colors,
                                                effect->target ? effect->target : "self",
                                                effect->text);
    return 1;
}

static int execute_repeat(GameState *g, int actor, AbilityEffect *effect, int host_cid)
{
    int count = effect->count >= 0 ? effect->count : 1;
    if (effect->repeat_limit > 0) count = effect->repeat_limit + 1;
    for (int r = 0; r < count; r++) {
        for (int i = 0; i < effect->n_child; i++) {
            rb_execute_effect_ex(g, actor, effect->child[i], host_cid);
            if (rb_has_pending_choice(g)) return 1;
        }
    }
    return 1;
}

int rb_executor_execute(GameState *g, int actor, AbilityEffect *effect, int host_cid)
{
    if (!g || !effect || !rb_effect_action_str(effect)) return 0;
    /* engine/src/ability/effects/mod.rs:184-185 --
     *     let mut dbg = AbDebug::new();
     *     dbg.effect(effect);
     * the FIRST two statements of AbilityResolver::execute_effect, ahead of the
     * trace!, ahead of gate_effect_activation, ahead of the both-targets split
     * and ahead of the sequential routing. rb_executor_execute is that
     * function's dispatch seam, so the tracer line belongs here, before the
     * find_executor guard: even a string Rust cannot reach traces on its way
     * to being rejected.
     *
     * A per-effect AbDebug, separate from the one resolve_ability owns --
     * resolver.c:717-719 is the same treatment for can_activate_effect's
     * resolver.rs:581-582 call. Both write the one global trace buffer
     * (debug.c:26), which resolver.c:1198-1199 flushes on every resolution
     * exit. DEBUG TRACING ONLY: rb_abdebug_effect returns immediately unless
     * rb_ability_debug_enabled() (debug.c:218), matching debug.rs:163-165. */
    RbAbDebug dbg;
    rb_abdebug_init(&dbg);
    rb_abdebug_effect(&dbg, effect);
    if (!rb_executor_has_executor_type(rb_effect_action_type(effect))) {
        fprintf(stderr, "[EXECUTOR_MISS] action=%s\n", rb_effect_action_str(effect));
        return 0;
    }
    /* Rule 9.8 / Q158 — engine/src/ability/effects/mod.rs:246-254 runs
     * handle_both_targets (target.rs:81-148) for EVERY action, before the
     * dispatch and before the compound routing. This is the same seam, so an
     * effect with target="both" is executed once for self and once for opponent
     * instead of collapsing onto one player. See the long comment above for the
     * exemption list and the double-application argument.
     *
     * It sits AFTER the find_executor guard on purpose: Rust's match is
     * exhaustive over ActionType, so an action with no executor here is not a
     * shape Rust can reach, and keeping the guard first preserves the
     * [EXECUTOR_MISS] diagnostic for exactly the actions that have no arm. */
    if (rb_misc_handle_both_targets(g, actor, effect))
        return 1;
    if (rb_ability_debug_enabled())
        fprintf(stderr, "[EXECUTOR] action=%s host=%d cond=%d\n",
                rb_effect_action_str(effect), host_cid, effect->has_condition);
    int at = rb_effect_action_type(effect);
    int result = 1;

    /* Exhaustive switch over the typed ActionType discriminant (Rust
     * dispatch.rs's `match effect.action`). Every RB_ACTION_* has an arm; the
     * compiler is asked to keep it that way via -Werror=switch on this file
     * (Makefile target-specific flags). */
    switch (at) {
    case RB_ACTION_DRAW_CARD:
        /* Rule 5.6.1-5.6.2: a draw moves the top card of the main deck to the
         * hand, repeated once per card. */
        result = rb_effect_draw_card(g, actor, effect, host_cid);
        break;
    case RB_ACTION_DRAW_UNTIL_COUNT:
        rb_effect_draw_until_count(g, actor, effect);
        break;
    case RB_ACTION_MOVE_CARDS:
        /* The target="both" split already ran at the top of this function
         * (mod.rs:246-254), so reaching this arm means the effect is
         * single-player, or is one of the two shapes handle_both_targets
         * exempts: position_change never gets here, and a multi-target-to-deck
         * move_cards is handled inside rb_effect_move_cards itself
         * (move_missing.c:139, the C twin of execute_move_cards_both at
         * engine/src/ability/move_cards.rs:3411-3445). */
        rb_effect_move_cards(g, actor, effect);
        break;
    case RB_ACTION_DISCARD_CARD:
        /* engine/src/ability/effects/dispatch.rs:74 —
         *   ActionType::DiscardCard => resolver.execute_logged_move(gs, effect,
         *                                                    "[[log_discard]]")
         * i.e. the SAME shared tail as MoveCards (:73), and
         * move/mod.rs:3594-3603 is that tail in full. It reads `effect.source`
         * / `effect.destination` exactly as decoded; there is NO defaulting. */
        rb_effect_move_cards(g, actor, effect);
        break;
    case RB_ACTION_SELECT:
        rb_effect_select_effect(g, actor, effect, host_cid);
        break;
    case RB_ACTION_SELECT_CARDS:
        rb_effect_select_cards(g, actor, effect);
        break;
    case RB_ACTION_LOOK_AND_SELECT:
        /* Rule 9.8.1 / Q85 / Q86: the look-and-select procedure resolves as one
         * one-shot effect, with the selection a choice inside it (9.6.3). */
        rb_effect_look_and_select(g, actor, effect);
        break;
    case RB_ACTION_SELECT_NUMBER:
        rb_effect_select_number(g, actor, effect);
        break;
    case RB_ACTION_LOOK_AT:
        /* Rule 5.7.1: 見る only lets the player know the top cards' information;
         * it moves nothing, which is why the handler just fills the look pool. */
        rb_effect_look_at(g, actor, effect);
        break;
    case RB_ACTION_REVEAL:
        rb_effect_reveal(g, actor, effect);
        break;
    case RB_ACTION_REVEAL_PER_GROUP:
        rb_effect_reveal_per_group(g, actor, effect);
        break;
    case RB_ACTION_REVEAL_UNTIL_LIVE_CARD:
        rb_effect_reveal_until_live_card(g, actor, effect);
        break;
    case RB_ACTION_REVEAL_UNTIL_CHOSEN_CARD:
        rb_effect_reveal_until_chosen_card(g, actor, effect);
        break;
    case RB_ACTION_CHANGE_STATE:
        /* Rule 5.2.1: アクティブにする / ウェイトにする sets the card's
         * orientation to the state the instruction names. */
        rb_effect_change_state(g, actor, effect, host_cid);
        break;
    case RB_ACTION_POSITION_CHANGE:
    case RB_ACTION_ROTATION:
        /* position_change is Rule 11.11.1-11.11.2: move the member to a
         * different area, and a member already there swaps into the vacated
         * area. rotation shares the misc handler. */
        result = execute_misc(g, actor, effect, host_cid);
        break;
    case RB_ACTION_GAIN_RESOURCE:
    case RB_ACTION_PLACE_ENERGY_UNDER_MEMBER:
    case RB_ACTION_PLAY_BATON_TOUCH:
    case RB_ACTION_PAY_ENERGY:
    case RB_ACTION_DISCARD_UNTIL_COUNT:
    case RB_ACTION_RESTRICTION:
    case RB_ACTION_ACTIVATION_RESTRICTION:
    case RB_ACTION_CHOICE:
    case RB_ACTION_CHOOSE_TARGET_PLAYER:
    case RB_ACTION_CHOOSE_REQUIRED_HEARTS:
    case RB_ACTION_RE_YELL:
    case RB_ACTION_PERFORM_YELL:
    case RB_ACTION_SHUFFLE:
        /* Rule mappings for this group: pay_energy is 5.9.1 (wait one active
         * energy), place_energy_under_member 5.10.1, shuffle 5.5.1,
         * play_baton_touch the バトンタッチ reduction of 9.6.2.3.3,
         * perform_yell / re_yell the エール of 8.3.11-8.3.13, and choice /
         * choose_target_player / choose_required_hearts are the resolution-time
         * choices of 9.6.3. */
        result = execute_misc(g, actor, effect, host_cid);
        break;
    case RB_ACTION_CUSTOM:
        /* engine/src/ability/effects/mod.rs:94-97 (prepare_opponent_routing):
         * "Empty action (default) with action_by means it was entirely handled
         * by opponent" — a Custom effect that carries `action_by` was already
         * routed to the opponent by the wrapper, so the executor must do
         * NOTHING. */
        if (rb_effect_action_by_any(effect)) {
            result = 1;
        } else {
            /* engine/src/ability/effects/dispatch.rs:172 —
             *   ActionType::Custom => resolver.execute_custom(gs, effect,
             *                                                       effect.action.to_str())
             * custom.c's rb_execute_custom_effect is the single owner. */
            result = rb_execute_custom_effect(g, actor, effect, "custom");
        }
        break;
    case RB_ACTION_MODIFY_SCORE:
        /* engine/src/ability/effects/dispatch.rs:135 —
         *   ActionType::ModifyScore => resolver.execute_modify_score(gs, effect)
         * with NO precondition and NO special case (score.rs:165-180). */
        result = rb_execute_modify_score(g, actor, effect);
        break;
    case RB_ACTION_MODIFY_REQUIRED_HEARTS:
        /* Rule 2.11 is the stat being changed (必要ハート); 9.9.1.5 orders the
         * additive continuous effects that change it. */
        result = rb_execute_modify_required_hearts(g, actor, effect);
        break;
    case RB_ACTION_MODIFY_REQUIRED_HEARTS_SUCCESS:
        result = rb_execute_modify_required_hearts_success(g, actor, effect);
        break;
    case RB_ACTION_MODIFY_REQUIRED_HEARTS_GLOBAL:
        result = execute_modify_required_hearts_global(g, actor, effect);
        break;
    case RB_ACTION_SET_COST:
        /* Rule 9.6.2.3.2: cost-changing effects are applied when the card is
         * played, to fix the total cost; several reductions may be applied in
         * any order. set_cost_to_use and modify_cost are the same step. */
        rb_effect_set_cost(g, actor, effect, host_cid);
        break;
    case RB_ACTION_SET_COST_TO_USE:
        rb_effect_set_cost_to_use(g, actor, effect, host_cid);
        break;
    case RB_ACTION_MODIFY_COST:
        rb_effect_modify_cost(g, actor, effect, host_cid);
        break;
    case RB_ACTION_MODIFY_YELL_COUNT:
        /* Rule 8.3.12: a yell reveals cards equal to the total blade count, so
         * this adjusts how many the next yell reveals. */
        result = rb_execute_modify_yell_count(g, actor, effect);
        break;
    case RB_ACTION_SET_BLADE_TYPE:
        rb_effect_set_blade_type(g, actor, effect, host_cid);
        break;
    case RB_ACTION_SET_BLADE_COUNT:
        /* Rule 9.9.1 orders continuous effects on card information: 9.9.1.4.1
         * puts a heart/blade count set to a specific number in the "specific
         * value" step, and 9.9.1.3 the non-numeric changes such as heart type
         * (set_heart_type below). */
        rb_effect_set_blade_count(g, actor, effect, host_cid);
        break;
    case RB_ACTION_SET_HEART_TYPE:
        rb_effect_set_heart_type(g, actor, effect, host_cid);
        break;
    case RB_ACTION_SPECIFY_HEART_COLOR:
        /* Rule 2.1.1.4: a chosen heart color is one of 桃/赤/黄/緑/青/紫 --
         * orange can never be chosen. */
        rb_effect_specify_heart_color(g, actor, effect, host_cid);
        break;
    case RB_ACTION_GRANT_BLADE_HEART:
        rb_effect_grant_blade_heart(g, actor, effect, host_cid);
        break;
    case RB_ACTION_TRANSFORM_HEART_COLORS:
        rb_effect_transform_heart_colors(g, actor, effect, host_cid);
        break;
    case RB_ACTION_ACTIVATE_ABILITY:
        result = rb_translated_execute_activate_ability(g, actor, effect, host_cid);
        break;
    case RB_ACTION_INVALIDATE_ABILITY:
        result = rb_translated_execute_invalidate_ability(g, actor, effect);
        break;
    case RB_ACTION_SUPPRESS_ABILITY_TRIGGER:
        result = rb_translated_execute_suppress_ability_trigger(g, actor, effect);
        break;
    case RB_ACTION_GAIN_ABILITY:
        result = rb_translated_execute_gain_ability_effect(g, actor, effect, host_cid);
        break;
    case RB_ACTION_GAIN_ABILITY_FROM_SOURCE:
        result = rb_translated_execute_gain_ability_from_source(g, actor, effect, host_cid);
        break;
    case RB_ACTION_SET_CARD_IDENTITY:
        result = rb_translated_execute_set_card_identity_effect(g, actor, effect, host_cid);
        break;
    case RB_ACTION_MODIFY_LIMIT:
        result = rb_execute_modify_limit(g, actor, effect);
        break;
    case RB_ACTION_REDUCE_LIVE_CARD_SET_LIMIT:
        rb_effect_reduce_live_card_set_limit(g, actor, effect, host_cid);
        break;
    case RB_ACTION_ALL_BLADE_TIMING:
        rb_effect_all_blade_timing(g, actor, effect, host_cid);
        break;
    case RB_ACTION_ENERGY_PLACEMENT:
        /* C wire alias (see rabuka.h RbActionType): state.c energy handler. */
        rb_effect_energy_placement(g, actor, effect);
        break;
    case RB_ACTION_ENERGY_STATE_CHANGE:
        rb_effect_energy_state_change(g, actor, effect);
        break;
    case RB_ACTION_ACTIVATION_COST:
        /* engine/src/ability/effects/executor.rs:175-178.
         * Rule 9.4.1-9.4.2: the cost is the action before the colon, and paying
         * it means executing that action -- which is what this arm resolves. */
        rb_effect_activation_cost(g, actor, effect, host_cid);
        break;
    case RB_ACTION_SEQUENTIAL:
        /* Rule 9.8.1: a sequential effect executes the indicated actions as one
         * one-shot effect (9.2.1.1). It is structural because
         * rb_compound_sequential owns the children's execution. */
        rb_compound_sequential(g, actor, effect, host_cid);
        break;
    case RB_ACTION_CONDITIONAL_ALTERNATIVE:
        rb_compound_conditional_alternative(g, actor, effect, -1, host_cid);
        break;
    case RB_ACTION_CONDITIONAL_ON_RESULT:
        rb_compound_conditional_on_result(g, actor, effect, host_cid);
        break;
    case RB_ACTION_CONDITIONAL_ON_OPTIONAL:
    case RB_ACTION_CONDITIONAL_OPTIONAL:
        rb_compound_conditional_on_optional(g, actor, effect, -1, host_cid);
        break;
    case RB_ACTION_REPEAT_PROCEDURE:
        result = execute_repeat(g, actor, effect, host_cid);
        break;
    case RB_ACTION_COMPOUND_ACTION:
        /* engine/src/ability/effects/dispatch.rs:226-231 — CompoundAction is in
         * the SAME `=> Ok(())` arm as OpponentAction / ActionBy / SequentialCost
         * / ChoiceCondition / EnergyCondition. */
        result = 1;
        break;
    case RB_ACTION_OPPONENT_ACTION: {
        /* engine/src/ability/effects/mod.rs:73-105 (prepare_opponent_routing).
         * Rust clones the NESTED `opponent_action` effect — never the wrapper —
         * forces target="opponent" when the nested target is absent or "self",
         * executes that clone, and then the wrapper itself resolves to Ok(true). */
        const AbilityEffect *nested = effect->opponent_action;
        if (nested) {
            AbilityEffect routed = *nested;
            if (!routed.target || rb_target_player_is(routed.target, RB_TARGET_SELF))
                routed.target = (char *)"opponent";
            rb_execute_effect_ex(g, actor, &routed, host_cid);
        }
        result = 1;
        break;
    }
    case RB_ACTION_MODIFY_YELL_SOURCE: {
        const char *source = rbe_yell_source_str(effect);
        if (!source) source = rb_effect_source_str(effect);
        int target = rb_target_player_index(effect->target, actor == 0 ? "p1" : "p2");
        if (target < 0) target = actor;
        /* Audit CE-4 (mirrors Rust execute_modify_yell_source,
           ability_ops.rs:312-350): only the deck-bottom form exists in the
           corpus; any other spelling is a source the yell path does not know
           and must not set the flag. A timed printing also registers a
           temporary effect so the flag expires with its own duration instead
           of being permanent for the rest of the game. */
        int is_bottom = source &&
                        (rb_core_zone_is(source, RB_CORE_ZONE_DECK_BOTTOM) ||
                         !strcmp(source, "bottom"));
        if (is_bottom && target >= 0 && target < 2) {
            snprintf(g->yell_source[target], sizeof(g->yell_source[target]), "%s", source);
            g->p[target].yell_from_bottom = 1;
            const char *dur = rbe_duration_str(effect);
            if (rb_duration_is_temporary(dur)) {
                RbTempEffect *te = rb_temp_effect_new(g);
                if (te) {
                    te->card_id = host_cid;
                    te->dur = rb_parse_duration(dur);
                    te->revert_kind = RB_REVERT_YELL_SOURCE;
                    te->previous_value = (int16_t)target;
                }
            }
        }
        result = 1;
        break;
    }
    case RB_ACTION_ACTION_BY:
    case RB_ACTION_CHOICE_CONDITION:
    case RB_ACTION_ENERGY_CONDITION:
    case RB_ACTION_DO_NOTHING:
        result = 1;
        break;
    case RB_ACTION_REPLACEMENT_APPEAR_WAIT:
    case RB_ACTION_COUNT_AS_MULTIPLE:
        /* engine/src/ability/effects/dispatch.rs:126 and :129 -- both are
         * `=> Ok(())`, NOT executors; the verdict below is still pushed exactly
         * as Rust pushes it at dispatch.rs:233. */
        result = 1;
        break;
    case RB_ACTION_SEQUENTIAL_COST:
        /* engine/src/ability/effects/executor.rs:187 — SequentialCost is in the
         * same `=> Ok(())` group: the sub-costs are already paid in order by the
         * dedicated cost path (cost.c's cost_is_sequential). */
        result = 1;
        break;
    default:
        /* Unreachable for decoded effects: every RB_ACTION_* is enumerated in
         * the switch above and -Werror=switch keeps it that way. Mirrors Rust's
         * "no state change" outcome; the verdict is still logged below. */
        result = 0;
        break;
    }

    /* engine/src/ability/effects/executor.rs:191 — the verdict is pushed
     * unconditionally after the match, including on the Err arms. */
    push_effect_verdict(effect);
    return result;
}

/* DELETED 2026-10-02: rb_execute_effect_via_registry was a zero-caller pure
 * alias of rb_executor_execute -- a second public name for the same body. Every
 * live route already reaches the dispatcher by rb_executor_execute: engine.c
 * :300-301 from rb_execute_effect_ex, and the internal re-dispatches in
 * executor.c / misc.c / move_missing.c all call it by name. A second entry point
 * is a third thing free to drift from the first, with no reader to catch it. The
 * body is gone; the declaration at rabuka.h:2982 is dropped by that file's
 * owner. Until it is, this translation unit inherits the header prototype and
 * simply never defines it, which is why the tree still links. */
