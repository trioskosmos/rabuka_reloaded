//! Sequential routing and step preparation helpers

use crate::ability::condition::ConditionContext;
use crate::ability::enums::ActionType;
use crate::ability::resolver::AbilityResolver;
use crate::ability::types::{ExecutionContext, ZoneSnapshot};
use crate::card::{AbilityEffect, Condition};
use crate::game_state::GameState;
#[cfg(feature = "no_std")]
use alloc::{
    boxed::Box,
    string::String,
    vec::Vec,
};

/// Split trailing `repeat_procedure` off the step list.
/// Returns `(steps_to_run, total_iterations, has_repeat)`.
pub(crate) fn split_repeat_actions(
    actions: &[crate::Arc<AbilityEffect>],
) -> (&[crate::Arc<AbilityEffect>], u8, bool) {
    let has_repeat = actions
        .last()
        .is_some_and(|a| a.action == ActionType::RepeatProcedure);
    let repeat_max = if has_repeat {
        actions
            .last()
            .and_then(|a| a.filter().repeat_limit)
            .unwrap_or(1)
            + 1
    } else {
        1
    };
    let repeat_actions = if has_repeat {
        &actions[..actions.len() - 1]
    } else {
        actions
    };
    (repeat_actions, repeat_max, has_repeat)
}

/// Conditional routing for one sequential step.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum StepRoute {
    Execute,
    Skip,
}

/// Conditional routing for one sequential step:
///  • is_otherwise  → skip if condition met, execute if failed
///  • has condition  → evaluate directly (for otherwise routing)
///  • no condition + parent-conditional → skip if preceding failed
pub(crate) fn route_sequential_step(
    resolver: &mut AbilityResolver,
    gs: &mut GameState,
    repeat_actions: &[crate::Arc<AbilityEffect>],
    i: usize,
    repeat_idx: u8,
    condition_failed: &mut Option<bool>,
) -> StepRoute {
    let action = &repeat_actions[i];
    let is_otherwise = action
        .condition
        .as_ref()
        .is_some_and(|c| matches!(c.as_ref(), Condition::AlwaysTrue { .. }));
    if is_otherwise {
        match *condition_failed {
            Some(false) => {
                log::debug!("[SEQUENCE] source={:?} repeat={} step={} action={} skipped: otherwise branch after passed condition", resolver.session.activating_card_id, repeat_idx + 1, i + 1, action.action);
                *condition_failed = None;
                return StepRoute::Skip;
            }
            Some(true) => {
                *condition_failed = None;
                return StepRoute::Execute;
            }
            None => return StepRoute::Execute,
        }
    }
    if *condition_failed == Some(true) && action.condition.is_none() {
        log::debug!("[SEQUENCE] source={:?} repeat={} step={} action={} skipped: preceding condition failed", resolver.session.activating_card_id, repeat_idx + 1, i + 1, action.action);
        return StepRoute::Skip;
    }
    if let Some(cond) = action.condition.as_ref() {
        let same_as_prev = i > 0
            && repeat_actions[i - 1].condition.as_ref()
                == action.condition.as_ref();
        if same_as_prev {
            log::debug!("[SEQUENCE] source={:?} repeat={} step={} action={} decision={} verdict=previous_step condition_failed={:?}", resolver.session.activating_card_id, repeat_idx + 1, i + 1, action.action, if *condition_failed == Some(true) { "skip" } else { "continue" }, *condition_failed);
            if *condition_failed == Some(true) {
                return StepRoute::Skip;
            }
            return StepRoute::Execute;
        }
        let moved_cards = resolver.selection.moved_cards.clone();
        // The leg's condition may compare against the card an EARLIER LEG
        // selected (D22: PL!N-bp3-011-P/R 「そのメンバーが持つハートと…」).
        // Dropping the selection here left `selected_card_ids` empty, so every
        // `reference_card: "previous_selected"` comparison failed closed —
        // correct for the no-selection case, but wrong for every real one.
        let passed = ConditionContext::with_moved_selected_names(
            gs,
            &moved_cards,
            &resolver.selection.cards,
            &resolver.selection.chosen_names,
        )
        .evaluate_condition(cond);
        if !action.optional.unwrap_or(false) {
            *condition_failed = Some(!passed);
        }
        log::debug!("[SEQUENCE] source={:?} repeat={} step={} action={} decision={} passed={}", resolver.session.activating_card_id, repeat_idx + 1, i + 1, action.action, if passed { "continue" } else { "skip: condition failed" }, passed);
        if !passed {
            return StepRoute::Skip;
        }
    }
    StepRoute::Execute
}

/// A sequential step prepared for dispatch.
///
/// The point of this type is to avoid the unconditional `action.clone()` that
/// used to happen for EVERY step of EVERY repeat. `AbilityEffect::clone` is a
/// deep clone: an `Option<Arc<EffectFilter>>` wrapping a ~1.2 KB `EffectFilter`
/// with 26 `Box`es, i.e. ~4 allocations plus ~1.7 KB of memcpy, and it was paid
/// even though `prepare_sequential_action`'s entire job is to strip one field
/// and inherit at most five others — and on the overwhelming majority of steps
/// none of the inheritance branches fire.
///
/// `Borrowed` is therefore the common case: the step is used as-is. It is only
/// chosen when the step has no condition to strip, because the strip is a
/// mutation and `execute_effect` takes `&AbilityEffect`.
pub(crate) enum PreparedStep<'a> {
    /// Nothing to strip and nothing to inherit — use the step directly.
    Borrowed(&'a AbilityEffect),
    /// A condition had to be stripped, or a parent field was inherited.
    Owned(AbilityEffect),
}

/// The single source of truth for what a sequential step inherits from its
/// parent effect. Previously two copies of this 60-line guard chain had to stay
/// in sync (`sequential_step_needs_patch` mirrored `prepare_sequential_action`);
/// one computation now decides both whether a clone is needed and what to
/// write into it. References are borrowed so the common `Borrowed` path pays
/// no cloning at all.
#[derive(Default)]
struct StepPatch<'a> {
    strip_condition: bool,
    per_unit: Option<bool>,
    per_unit_count: Option<u8>,
    per_unit_type: Option<&'a str>,
    per_unit_mode: Option<crate::card::PerUnitMode>,
    distinct: Option<crate::card::DistinctType>,
    self_target: Option<bool>,
    card_names: Option<&'a Vec<String>>,
    group_names: Option<&'a Vec<String>>,
}

fn sequential_step_patch<'a>(
    effect: &'a AbilityEffect,
    action: &'a AbilityEffect,
    i: usize,
    first: &'a AbilityEffect,
) -> Option<StepPatch<'a>> {
    let mut patch = StepPatch {
        strip_condition: action.condition.is_some(),
        ..StepPatch::default()
    };

    let supports_per_unit = matches!(
        action.action,
        ActionType::DrawCard
            | ActionType::GainResource
            | ActionType::ModifyScore
            | ActionType::ModifyRequiredHearts
            | ActionType::GainAbility
            | ActionType::SetBladeCount
            | ActionType::LookAt
    );
    if supports_per_unit {
        if action.filter().per_unit.is_none() {
            patch.per_unit = effect.filter().per_unit;
        }
        if action.filter().per_unit_count.is_none() {
            patch.per_unit_count = effect.filter().per_unit_count;
        }
        if action.filter().per_unit_type.as_deref().is_none() {
            patch.per_unit_type = effect.filter().per_unit_type.as_deref();
        }
        if action.filter().per_unit_mode.is_none() {
            patch.per_unit_mode = effect.filter().per_unit_mode;
        }
        if action.action == ActionType::ModifyRequiredHearts
            && action.filter().distinct.as_deref().copied().is_none()
        {
            patch.distinct = effect.filter().distinct.as_deref().copied();
        }
    }

    // The parent's group_names name the PER-UNIT DRAW clause's unit
    // group (「ほかの『CYaRon！』のメンバー1人につき、カードを引く」):
    // the draw step must carry it or the multiplier counts every
    // staged member. DrawCard steps ONLY (the sole consumer is the
    // draw multiplier): a following discard step must NOT inherit the
    // group (its hand pool stays unfiltered), a flat gain step whose
    // parent group belongs to its CONDITION must not be re-targeted
    // (Kosuzu), and a per-unit gain whose parent group belongs to a
    // preceding SELECT step must keep counting any-group opponents
    // (SUNNY DAY SONG idx324). per_unit is read AFTER inheritance
    // above, so an explicit step-level `false` blocks propagation.
    if action.action == ActionType::DrawCard
        && action.filter().per_unit
            .or(patch.per_unit)
            .unwrap_or(false)
        && action.filter().group_names.as_deref().is_none_or(|v| v.is_empty())
        && effect.filter().group_names.as_deref().is_some_and(|v| !v.is_empty())
    {
        patch.group_names = effect.filter().group_names.as_deref();
    }

    if action.filter().self_target.is_none() {
        let inheritable = if i > 0 {
            !(first.filter().card_type.as_ref() != Some(&crate::card::CardType::Member)
                && action.filter().card_type.as_ref() == Some(&crate::card::CardType::Member))
        } else {
            true
        };
        if inheritable {
            let supports_self = matches!(
                action.action,
                ActionType::ModifyScore
                    | ActionType::ModifyRequiredHearts
                    | ActionType::GainResource
                    | ActionType::ChangeState
            );
            if supports_self {
                patch.self_target = effect.filter().self_target
                    .or_else(|| (i > 0).then(|| first.filter().self_target).flatten());
            }
        }
    }

    if Some(&*action.filter().card_names).is_none_or(|v| v.is_empty())
        && Some(&*effect.filter().card_names).is_some_and(|v| !v.is_empty())
    {
        patch.card_names = Some(&*effect.filter().card_names);
    }

    let has_patch = patch.strip_condition
        || patch.per_unit.is_some()
        || patch.per_unit_count.is_some()
        || patch.per_unit_type.is_some()
        || patch.per_unit_mode.is_some()
        || patch.distinct.is_some()
        || patch.self_target.is_some()
        || patch.card_names.is_some()
        || patch.group_names.is_some();
    has_patch.then_some(patch)
}

/// Clone a step for execution: strip the already-gated condition and
/// inherit per_unit / self_target / card_names from the parent effect.
/// Only inherit per_unit properties for actions that support them —
/// discard/move_cards actions must not inherit per_unit multipliers.
///
/// Returns [`PreparedStep::Borrowed`] when the step needs no change at all.
pub(crate) fn prepare_sequential_action<'a>(
    effect: &'a AbilityEffect,
    action: &'a AbilityEffect,
    i: usize,
    first: &'a AbilityEffect,
) -> PreparedStep<'a> {
    let Some(patch) = sequential_step_patch(effect, action, i, first) else {
        return PreparedStep::Borrowed(action);
    };
    let mut step = action.clone();
    if patch.strip_condition {
        step.condition = None;
    }
    if let Some(v) = patch.per_unit {
        step.set_per_unit(Some(v));
    }
    if let Some(v) = patch.per_unit_count {
        step.set_per_unit_count(Some(v));
    }
    if let Some(v) = patch.per_unit_type {
        step.set_per_unit_type(Some(v.into()));
    }
    if let Some(v) = patch.per_unit_mode {
        step.set_per_unit_mode(Some(v));
    }
    if let Some(d) = patch.distinct {
        if let Some(f) = step.kind.as_mut().map(crate::Arc::make_mut) {
            f.distinct = Some(Box::new(d));
        }
    }
    if let Some(v) = patch.self_target {
        step.set_self_target(Some(v));
    }
    if let Some(names) = patch.card_names {
        step.set_card_names(names.clone());
    }
    if let Some(groups) = patch.group_names {
        step.set_group_names(Some(Box::new(groups.clone())));
    }
    PreparedStep::Owned(step)
}

/// Execute sequential effect (Rule 9.2.1.1).
///
/// `steps` is the normalized step list, passed separately from `effect` so the
/// caller does not have to build a synthetic parent effect. Previously the
/// routing path deep-cloned the whole effect tree (~4 allocations and ~1.7 KB
/// per element) purely to set `compound.actions` on the copy — and nothing in
/// here or in `setup_sequential` / `prepare_sequential_action` ever read that
/// field back off the parent: they read `conditional`, `is_further`, `condition`
/// and the per-unit/self-target/card-names fields, none of which the clone
/// changed. `effect.action` is used only in a debug log, so `action_for_log`
/// carries it explicitly to keep that output byte-identical.
pub(crate) fn execute_sequential_effect(
    resolver: &mut AbilityResolver,
    gs: &mut GameState,
    effect: &AbilityEffect,
    steps: &[crate::Arc<AbilityEffect>],
    action_for_log: ActionType,
) -> Result<(), String> {
    let conditional = effect.conditional.unwrap_or(false);
    let seq_node = match crate::ability::compound::setup::setup_sequential(resolver, gs, effect) {
        Ok(node) => node,
        Err(()) => return Ok(()),
    };

    if !steps.is_empty() {
        let (repeat_actions, repeat_max, has_repeat) = split_repeat_actions(steps);

        if has_repeat {
            resolver.awaiting.deferred.clear_repeat_actions();
        }
        log::debug!(
            "[SEQUENCE] source={:?} action={} steps={} iterations={} conditional={} further={} actions={:?}",
            resolver.session.activating_card_id,
            action_for_log,
            repeat_actions.len(),
            repeat_max,
            conditional,
            effect.is_further.unwrap_or(false),
            repeat_actions.iter().map(|a| a.action).collect::<Vec<_>>()
        );
        let mut condition_failed: Option<bool>;
        for repeat_idx in 0..repeat_max {
            let repeats_remaining = repeat_max.saturating_sub(repeat_idx + 1);
            condition_failed = None;
            'action_loop: for (i, action) in repeat_actions.iter().enumerate() {
                if route_sequential_step(resolver, gs, repeat_actions, i, repeat_idx, &mut condition_failed)
                    == StepRoute::Skip
                {
                    continue 'action_loop;
                }

                let action_to_execute = prepare_sequential_action(
                    effect,
                    action,
                    i,
                    &repeat_actions[0],
                );
                let action_to_execute: &AbilityEffect = match &action_to_execute {
                    PreparedStep::Borrowed(a) => a,
                    PreparedStep::Owned(a) => a,
                };
                // Q362: single-node per-unit LookAndSelect (Yoshiko
                // PL!S-pb2-015-P＋) scales the LOOK only (2 per other
                // Guilty Kiss member); the take stays at the printed
                // count (1) however many units there are — official
                // ruling: with 2 others, look 4 and take 1. (A former
                // scaling here multiplied the take too; the corpus has
                // exactly one single-node per-unit LookAndSelect shape
                // and Q362 settles it.)

                if action.action == ActionType::OpponentAction
                    || action.action_by() == Some("opponent")
                {
                    resolver.in_flight.spawn_context.target =
                        Some(crate::ability::types::opponent_target());
                }

                let moved_before = resolver.selection.moved_cards.len();
                let selected_before = resolver.selection.cards.len();
                if crate::ability::compound::consequence::gate_sequential_consequence(resolver, action, repeat_idx, i) {
                    continue 'action_loop;
                }
                match resolver.execute_effect(gs, action_to_execute) {
                    Ok(_) => {
                        log::debug!(
                            "[SEQUENCE] source={:?} repeat={} step={} action={} result=ok pending={}",
                            resolver.session.activating_card_id,
                            repeat_idx + 1,
                            i + 1,
                            action.action,
                            resolver.awaiting.choice.is_some()
                        );
                        crate::ability::compound::post_step::record_step_output(resolver, gs, action, repeat_idx, i);
                        if resolver.awaiting.choice.is_some() {
                            crate::ability::compound::pause::pause_for_sequential_choice(
                                resolver,
                                gs,
                                repeat_actions,
                                steps,
                                i,
                                action,
                                conditional,
                                condition_failed,
                                repeats_remaining,
                                has_repeat,
                                repeat_idx,
                            );
                            return Ok(());
                        } else if crate::ability::compound::post_step::track_sequential_post_step(
                            resolver,
                            gs,
                            action,
                            conditional,
                            &mut condition_failed,
                            moved_before,
                            selected_before,
                            repeat_idx,
                            i,
                        ) {
                            return Ok(());
                        }
                    }
                    Err(e) => {
                        log::debug!("[SEQUENCE] source={:?} repeat={} step={} action={} result=error pending={} error={}", resolver.session.activating_card_id, repeat_idx + 1, i + 1, action.action, resolver.awaiting.choice.is_some(), e);
                        return Err(e);
                    }
                }
            }
            if crate::ability::compound::post_step::maybe_prompt_repeat_continue(resolver, gs, steps, repeat_actions, repeats_remaining) {
                return Ok(());
            }
        }
    }
    resolver.in_flight.execution_context = ExecutionContext::None;

    if let Some(mut node) = seq_node {
        node.after = Some(ZoneSnapshot::from_game_state(gs));
        resolver.in_flight.pipeline.trace.children.push(node);
    }

    Ok(())
}