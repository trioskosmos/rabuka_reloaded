//! Conditional-on-optional and conditional-on-result effect execution

use crate::ability::enums::ActionType;
use crate::ability::condition::ConditionContext;
use crate::ability::resolver::AbilityResolver;
use crate::ability::types::Choice;
use crate::ability::queue::ConditionalChoice;
use crate::card::AbilityEffect;
use crate::game_state::GameState;
#[cfg(feature = "no_std")]
use alloc::string::{String, ToString};

/// Execute conditional-on-result effect.
pub(crate) fn execute_conditional_on_result(
    resolver: &mut AbilityResolver,
    gs: &mut GameState,
    effect: &AbilityEffect,
) -> Result<(), String> {
    let cost_was_paid = gs.ability_queue.current_entry().is_none_or(|e| {
        // A WAIVED cost is not a paid one: 「…コストを支払わずに発動させる」 skips
        // the cost, so a consequence gated on 「そうした場合」 must not happen
        // (QA Q343 — 大沢瑠璃乃: the hand discard cannot be paid, therefore the
        // draw does not happen). Without the `!e.cost_waived` guard, Q345's
        // waiver would make every such consequence fire for free.
        e.optional_cost_result == Some(true)
            || (e.cost_paid && !e.cost_waived)
            || e.ability.cost.is_none()
    });
    if !cost_was_paid {
        return Ok(());
    }

    let primary_action = effect
        .compound_branch()
        .and_then(|c| c.primary_effect.as_ref());
    let result_condition = effect
        .compound_branch()
        .and_then(|c| c.result_condition.as_ref());
    let followup_action = effect
        .compound_branch()
        .and_then(|c| c.followup_action.as_ref());

    if let Some(primary) = primary_action {
        if let Err(e) = resolver.execute_effect(gs, primary) {
            log::debug!("Primary action failed in conditional_on_result: {}", e);
            return Err(e);
        }
        if resolver.awaiting.choice.is_some() {
            let mut finish = effect.clone();
            finish.compound_branch_mut().primary_effect = None;
            finish.condition = None;
            gs.ability_queue.save_pending_actions(vec![finish]);
            return Ok(());
        }
    }

    let condition_met = result_condition
        .map(|c| {
            if let Some(reference) = c.get_action_reference() {
                resolver
                    .carried.memos.last_action_result
                    .is_some_and(|(action, succeeded)| action.to_str() == reference && succeeded)
            } else if (primary_action
                .is_some_and(|p| p.action == ActionType::ChangeState)
                // Resumed after a prompt: the finish clone has its
                // primary stripped (conditional_on:52), but the changed
                // card is in selection.cards — the binding below still
                // applies (idx298 prompted own/opponent boards).
                || (primary_action.is_none() && !resolver.selection.cards.is_empty()))
                && matches!(&**c, crate::card::Condition::Location { .. })
                && c.get_location() == Some("stage")
            {
                // 「…相手のステージにいるメンバーをアクティブにした場合」
                // (idx298) binds to the card the primary ACTUALLY
                // changed (recorded in selection.cards), not to any
                // member happening to be on that stage: activating our
                // OWN member still fired the followup whenever the
                // opponent merely had an (already active) member out.
                let changed = resolver.selection.cards.last().copied();
                let target = c.get_target().unwrap_or("self");
                let met = changed.is_some_and(|cid| {
                    gs.try_resolve_target_player(target)
                        .is_some_and(|p| p.stage.stage.contains(&cid))
                });
                log::debug!(
                    "[CONDITIONAL_RESULT] change_state binding changed={:?} target={} met={}",
                    changed,
                    target,
                    met
                );
                met
            } else {
                // Carry BOTH moved and selected cards: result
                // conditions may bind to either (preceding_moved
                // batches, previous_selected name matches — idx591).
                let ctx = ConditionContext::with_moved_selected_names(
                    gs,
                    &resolver.selection.moved_cards,
                    &resolver.selection.cards,
                    &resolver.selection.chosen_names,
                );
                ctx.evaluate_condition(c)
            }
        })
        .unwrap_or(false);
    if result_condition.is_none() && followup_action.is_some() {
        // Fail closed (D40): every corpus `conditional_on_result` node
        // carries a `result_condition`, so a missing one is a parser
        // gap. The pre-D40 `unwrap_or(true)` fired the follow-up
        // unconditionally in that case.
        log::warn!(
            "[CONDITIONAL_RESULT] no result_condition — followup suppressed (activating={:?})",
            resolver.session.activating_card_id
        );
    }
    log::debug!(
        "[CONDITIONAL_RESULT] source={:?} action_reference={} action_succeeded={:?} condition_met={}",
        resolver.session.activating_card_id,
        result_condition
            .and_then(|condition| condition.get_action_reference())
            .unwrap_or("none"),
        resolver
            .carried.memos.last_action_result
            .as_ref()
            .map(|(_, succeeded)| *succeeded),
        condition_met
    );

    if condition_met {
        if let Some(followup) = followup_action {
            resolver.selection.cards.clear();
            resolver.selection.chosen_names.clear();
            resolver.execute_effect(gs, followup)?;
        }
    } else {
        log::debug!("Result condition not met, skipping followup action");
    }
    if let Some(entry_mut) = gs.ability_queue.current_entry_mut() {
        entry_mut.conditional_choice = None;
    }
    Ok(())
}

/// Q92 / Q217: Conditional-on-optional effect
pub(crate) fn execute_conditional_on_optional(
    resolver: &mut AbilityResolver,
    gs: &mut GameState,
    effect: &AbilityEffect,
) -> Result<(), String> {
    let optional_action = effect
        .compound_branch()
        .and_then(|c| c.optional_action.as_ref());
    let conditional_action = effect
        .compound_branch()
        .and_then(|c| c.conditional_action.as_ref());
    let is_negation = effect
        .compound_branch()
        .and_then(|c| c.conditional_negation)
        .unwrap_or(false);

    if let (Some(opt), Some(cond)) = (optional_action, conditional_action) {
        if opt.action == ActionType::PayEnergy {
            let need = opt.filter().energy_count.unwrap_or(0) as usize;
            if need > 0 {
                let active = gs
                    .try_resolve_target_player(opt.target.as_deref().unwrap_or("self"))
                    .map_or(0, |p| p.energy_zone.active_count() as usize);
                if active < need {
                    log::debug!("[CONDITION] source={:?} action={} branch=conditional next_action={} reason=insufficient_energy active={} need={} negation={}", resolver.session.activating_card_id, effect.action, cond.action, active, need, is_negation);
                    if crate::core::runtime_flags::logging_enabled() {
                        let pp = gs.player_prefix_id().clone();
                        gs.push_rule_log_fmt(format_args!(
                            "{}: [[log_cost_skip:reason=compound_insufficient_energy,need={},active={}]]",
                            pp, need, active
                        ));
                    }
                    if is_negation {
                        // 「支払わないかぎり…」: the penalty is the consequence
                        // of NOT paying, so queue it.
                        let cmd: AbilityEffect = cond.as_ref().clone();
                        gs.ability_queue.set_pending_actions(vec![cmd]);
                        return resolver.resume_pending_actions(gs);
                    }
                    // 「支払ってもよい。そうした場合…」: unpayable means the
                    // optional cost is not paid, so the follow-up must NOT run
                    // (the (false, false) route fires nothing). Auto-skip
                    // without presenting the gate - the same rule as the
                    // unpayable hand-discard offer below.
                    return Ok(());
                }
            }
        }
    }

    // Unpayable hand-discard offer (empty/short hand): auto-skip without
    // presenting the gate — the printed 「〜してもよい」 cannot be paid, so
    // there is no decision to offer (PL!N-bp7-022-N empty-hand ruling pin).
    if let Some(opt) = optional_action {
        if opt.action == ActionType::MoveCards
            && opt.source.map(|z| z.as_str()) == Some("hand")
            && opt.destination.map(|z| z.as_str()) == Some("discard")
        {
            let need = opt.count.unwrap_or(0).max(0) as usize;
            let hand_len = gs
                .try_resolve_target_player(opt.target.as_deref().unwrap_or("self"))
                .map_or(0, |p| p.hand.cards.len());
            if need > 0 && hand_len < need {
                log::debug!(
                    "[CONDITION] source={:?} action={} optional discard unpayable (hand {} < {}) — auto-skip",
                    resolver.session.activating_card_id,
                    effect.action,
                    hand_len,
                    need
                );
                return Ok(());
            }
        }
    }

    if optional_action.is_some() && conditional_action.is_some() {
        let result = gs
            .ability_queue
            .current_entry()
            .and_then(|e| e.optional_cost_result);
        if let Some(cost_was_paid) = result {
            let chose_yes = cost_was_paid;
            let cmd = crate::ability::compound::conditional::route_conditional_branch(effect, chose_yes, is_negation);
            log::debug!("[CONDITION] source={:?} action={} answer=stored accepted={} negation={} branch={} next_action={:?}", resolver.session.activating_card_id, effect.action, chose_yes, is_negation, if cmd.is_none() { "none" } else if chose_yes && is_negation { "optional" } else { "conditional" }, cmd.as_ref().map(|a| a.action));
            if let Some(cmd) = cmd {
                gs.ability_queue.set_pending_actions(vec![(*cmd).clone()]);
            }
            return resolver.resume_pending_actions(gs);
        }
        if let Some(entry) = gs.ability_queue.current_entry_mut() {
            entry.conditional_choice = Some(ConditionalChoice::Effect(effect.clone()));
        }
        resolver.awaiting.choice = Some(Choice::SelectTarget {
            target: "conditional_optional".to_string(),
            description: "Pay optional cost or skip".to_string(),
            description_en: Some("Pay optional cost or skip".to_string()),
            description_ja: Some("オプションコストを支払うかスキップ".to_string()),
            allow_skip: true,
            options: Some(vec!["Skip".to_string(), "Pay".to_string()]),
        });
        if let Some(entry) = gs.ability_queue.current_entry_mut() {
            entry.choice_card_no = Some(crate::ability::types::ChoiceRoute::OptionalCost);
        }
        return Ok(());
    }

    if let Some(optional) = optional_action {
        resolver.execute_effect(gs, optional)?;
    }
    if let Some(conditional) = conditional_action {
        if !is_negation {
            resolver.execute_effect(gs, conditional)?;
        }
    }
    Ok(())
}

/// Handle choice string selection for prohibition effects.
pub(crate) fn handle_choice_string_selection(
    resolver: &mut AbilityResolver,
    gs: &mut GameState,
    selected: &str,
    conditional_choice: Option<ConditionalChoice>,
) -> Result<(), String> {
    log::debug!("[HANDLE_CHOICE_STRING_SELECTION] selected={} conditional_choice={:?} parent_effect_or_card_types={:?} current_effect_or_card_types={:?}", 
        selected, conditional_choice, 
        resolver.owner.parent.as_ref().and_then(|e| e.filter().or_card_types.as_deref()),
        resolver.owner.executing.as_ref().and_then(|e| e.filter().or_card_types.as_deref()));
    let is_or_card_types = resolver.owner.parent.as_ref().and_then(|e| e.filter().or_card_types.as_deref()).is_some();
    if let Some(ConditionalChoice::Strings(options)) = conditional_choice {
        log::debug!("[HANDLE_CHOICE_STRING_SELECTION] options={:?}", options);
        if let Ok(idx) = selected.parse::<usize>() {
            log::debug!("[HANDLE_CHOICE_STRING_SELECTION] idx={} options.len()={}", idx, options.len());
            if idx < options.len() {
                let val = &options[idx];
                log::debug!("[HANDLE_CHOICE_STRING_SELECTION] val={}", val);
                if val.starts_with("heart")
                    || ["赤", "桃", "緑", "青", "黄", "紫"].contains(&val.as_str())
                {
                    gs.prohibition_effects
                        .push(crate::core::types::Prohibition::SelectedHeartColor(
                            val.clone(),
                        ));
                }
                // Store the selected option for or_card_types handling
                if let Some(entry) = gs.ability_queue.current_entry_mut() {
                    entry.conditional_choice = Some(ConditionalChoice::Str(val.clone()));
                }
            }
        }
    }
    // Re-queue the parent effect if it's a look_and_select (has or_card_types)
    // so that execute_look_and_select continues after the or_card_types choice.
    if is_or_card_types {
        log::debug!("[HANDLE_CHOICE_STRING_SELECTION] Re-queueing look_and_select effect");
        let mut existing = gs.ability_queue.take_pending_actions();
        existing.push(resolver.owner.parent.clone().unwrap());
        gs.ability_queue.set_pending_actions(existing);
    }
    resolver.awaiting.choice = None;
    // For or_card_types, preserve conditional_choice for the re-queued effect.
    // Only clear choice_card_no and pending_deferred_costs.
    if is_or_card_types {
        if let Some(entry) = gs.ability_queue.current_entry_mut() {
            entry.choice_card_no = None;
        }
        resolver.awaiting.deferred.clear_deferred_costs();
    } else {
        resolver.clear_choice_meta(gs);
    }
    resolver.resume_pending_actions(gs)?;
    Ok(())
}

/// Handle choice string store: the number/heart-color pick made by a
/// preceding `select_number` / `select` step. Persists the chosen value as
/// `ConditionalChoice::Str` so later comparison conditions (e.g. Kosuzu's
/// "cost >= chosen number") can read it, then resumes the sequential chain.
pub(crate) fn handle_choice_string_store(
    resolver: &mut AbilityResolver,
    gs: &mut GameState,
    selected: &str,
    conditional_choice: Option<ConditionalChoice>,
) -> Result<(), String> {
    let chosen = conditional_choice.and_then(|cc| match cc {
        ConditionalChoice::Strings(opts) => selected
            .parse::<usize>()
            .ok()
            .and_then(|idx| opts.get(idx).cloned()),
        _ => None,
    });
    log::debug!(
        "[DBG_CHOICE] handle_choice_string_store: selected={} chosen_is_some={}",
        selected,
        chosen.is_some()
    );
    if let Some(ref s) = chosen {
        if let Some(entry) = gs.ability_queue.current_entry_mut() {
            entry.conditional_choice = Some(ConditionalChoice::Str(s.clone()));
        }
        log::debug!("[DBG_CHOICE] stored conditional_choice");
    }
    // Mirror handle_choice_string_selection: settle deferred sub-costs on
    // every resume path so a stale vec cannot leak into the next entry.
    log::debug!("[DBG_CHOICE] handle_choice_string_store: clearing deferred_costs={}", resolver.awaiting.deferred.deferred_costs_len());
    resolver.awaiting.deferred.clear_deferred_costs();
    resolver.awaiting.choice = None;
    resolver.resume_pending_actions(gs)?;
    Ok(())
}