//! The `ActionType` dispatch table, plus the fallback for ability text the
//! parser could not turn into a known action.
//!
//! 2 of the 936 unique abilities in `cards/abilities.json` parse to no known
//! action and land on `execute_custom`, so the fallback belongs beside the
//! table that routes to it rather than in a 24-line file of its own.
//!
//! This is the one place in the engine where all 68 `ActionType` variants
//! meet their executors, which is why it is a file rather than living in
//! `mod.rs` with the guards that run before it.
use crate::card::PlacementOrder;
use super::super::enums::ZoneId;
use crate::ability::enums::ActionType;
use crate::ability::resolver::AbilityResolver;
use crate::card::AbilityEffect;
use crate::game_state::GameState;

#[cfg(feature = "no_std")]
use alloc::{boxed::Box, string::String};

pub fn push_effect_verdict(effect: &AbilityEffect) {
    // Gated HERE rather than in the callers: this builds 3-4 `String`s that
    // `push_verdict` discards when debug is off, and it runs once per effect
    // dispatch. Four ActionTypes that do nothing at all (ModifyYellSource,
    // ReplacementAppearWait, CountAsMultiple, RepeatProcedure) are not in the
    // `is_structural` list below, so they paid the full build too.
    if !crate::ability::log::debug_enabled() {
        return;
    }
    let is_structural = matches!(
        effect.action,
        ActionType::CompoundAction
            | ActionType::Sequential
            | ActionType::Choice
            | ActionType::ConditionalAlternative
            | ActionType::ConditionalOnResult
            | ActionType::ConditionalOnOptional
    );
    if is_structural {
        return;
    }
    #[cfg(not(feature = "no_std"))]
    let val = effect
        .count
        .or(effect.value_any())
        .map(|v| v.to_string())
        .unwrap_or_default();
    #[cfg(not(feature = "no_std"))]
    let details = if !val.is_empty() {
        format!("{} {}", effect.action, val)
    } else {
        effect.action.to_string()
    };
    #[cfg(not(feature = "no_std"))]
    crate::ability::log::push_verdict(crate::ability::log::AbilityLogItem::Effect {
        text: effect.text.to_string(),
        action: effect.action.to_string(),
        details,
    });
}

pub fn execute_effect(
    resolver: &mut AbilityResolver,
    gs: &mut GameState,
    effect: &AbilityEffect,
) -> Result<(), String> {
    let result = match effect.action {
        ActionType::DrawCard => resolver.execute_draw_wrapper(gs, effect),
        ActionType::DrawUntilCount => resolver.execute_draw_until_count(gs, effect),
        ActionType::MoveCards => resolver.execute_logged_move(gs, effect, "[[log_move]]"),
        ActionType::DiscardCard => resolver.execute_logged_move(gs, effect, "[[log_discard]]"),
        ActionType::Select => {
            resolver.rule_log_activated(gs, "[[log_select]]");
            resolver.execute_select_effect(gs, effect)
        }
        ActionType::SelectCards => resolver.execute_select_cards(gs, effect),
        ActionType::LookAndSelect => resolver.execute_look_and_select(gs, effect),
        ActionType::LookAt => resolver.execute_look_at(gs, effect),
        ActionType::Reveal => resolver.execute_reveal_effect(gs, effect),
        ActionType::RevealPerGroup => resolver.execute_reveal_per_group(gs, effect),
        ActionType::RevealUntilLiveCard => resolver.execute_reveal_until_live_card(gs, effect),
        ActionType::RevealUntilChosenCard => resolver.execute_reveal_until_chosen_card(gs, effect),
        ActionType::ChangeState => resolver.execute_change_state(gs, effect),
        ActionType::PositionChange => resolver.execute_position_change(
            gs,
            effect,
            // Borrowed, not cloned: `execute_position_change` only reads the
            // position info, and `PositionInfo::String` made that clone an
            // allocation per position-change effect.
            effect.position_any(),
            effect.target_name(),
            effect.target_member_any().unwrap_or("this_member"),
        ),
        ActionType::Rotation => resolver.execute_rotation(gs, effect, effect.target_name()),
        ActionType::PlaceEnergyUnderMember => {
            resolver.execute_place_energy_under_member(gs, effect);
            Ok(())
        }
        ActionType::SetCardIdentity => resolver.execute_set_card_identity_effect(gs, effect),
        ActionType::ModifyRequiredHeartsSuccess => {
            resolver.execute_modify_required_hearts_success(gs, effect);
            Ok(())
        }
        ActionType::GainResource => resolver.execute_gain_resource(gs, effect),
        ActionType::PayEnergy => resolver.execute_pay_energy(gs, effect),
        ActionType::GainAbility => resolver.execute_gain_ability_effect(gs, effect),
        ActionType::GainAbilityFromSource => resolver.execute_gain_ability_from_source(gs, effect),
        ActionType::InvalidateAbility => resolver.execute_invalidate_ability(gs, effect),
        ActionType::ActivateAbility => {
            resolver.execute_activate_ability(gs, effect);
            Ok(())
        }
        ActionType::ModifyCost => {
            resolver.execute_modify_cost(gs, effect);
            Ok(())
        }
        // 常時 printings are applied by the constant modifier scan in
        // core::game_state::modifiers; NON-constant printings (PL!S-cl1-007-CL's
        // ライブ開始時 「ライブ終了時まで…」) arrive here instead, and used to be a
        // silent no-op — the effect never applied.
        ActionType::ModifyYellSource => {
            resolver.execute_modify_yell_source(gs, effect);
            Ok(())
        }
        // Also not an executor, and deliberately NOT a constant either: a
        // replacement rule is resolved once, at the moment the card is placed, by
        // `GameState::replacement_appear_wait_applies` (called from
        // turn::phases::handle_play_member_to_stage). Dispatching it would apply it a
        // second time at an unrelated trigger.
        ActionType::ReplacementAppearWait => Ok(()),
        // A counting weight, consumed by the count path
        // (`GameState::weighted_zone_count`), never by dispatch.
        ActionType::CountAsMultiple => Ok(()),
        ActionType::SetCost => {
            resolver.execute_set_cost(gs, effect);
            Ok(())
        }
        ActionType::SetCostToUse => resolver.execute_set_cost_to_use(gs, effect),
        ActionType::ModifyScore => resolver.execute_modify_score(gs, effect),
        ActionType::ModifyRequiredHearts => resolver.execute_modify_required_hearts(gs, effect),
        ActionType::SetBladeType => {
            resolver.execute_set_blade_type(gs, effect);
            Ok(())
        }
        ActionType::SetBladeCount => {
            resolver.execute_set_blade_count(gs, effect);
            Ok(())
        }
        ActionType::GrantBladeHeart => {
            resolver.execute_grant_blade_heart(gs, effect);
            Ok(())
        }
        ActionType::SetHeartType => {
            resolver.execute_set_heart_type(gs, effect);
            Ok(())
        }
        ActionType::TransformHeartColors => {
            resolver.execute_transform_heart_colors(gs, effect);
            Ok(())
        }
        ActionType::SpecifyHeartColor => {
            resolver.execute_specify_heart_color(gs, effect);
            Ok(())
        }
        ActionType::ChooseRequiredHearts => {
            resolver.execute_choose_required_hearts(gs);
            Ok(())
        }
        ActionType::Sequential => resolver.execute_sequential_effect(gs, effect),
        ActionType::ConditionalAlternative => resolver.execute_conditional_alternative(gs, effect),
        ActionType::ConditionalOnResult => resolver.execute_conditional_on_result(gs, effect),
        ActionType::ConditionalOnOptional => resolver.execute_conditional_on_optional(gs, effect),
        ActionType::Restriction => resolver.execute_restriction(gs, effect),
        ActionType::ActivationRestriction => {
            resolver.execute_activation_restriction(gs, effect);
            Ok(())
        }
        ActionType::ModifyLimit => resolver.execute_modify_limit(gs, effect),
        ActionType::Shuffle => resolver.execute_shuffle(gs, effect),
        ActionType::ReYell => {
            resolver.execute_re_yell(gs, effect);
            Ok(())
        }
        ActionType::Custom => resolver.execute_custom(gs, effect, effect.action.to_str()),
        ActionType::DoNothing => Ok(()),
        ActionType::Choice => resolver.execute_choice(gs, effect),
        // Repeat marker: expanded by compound::sequential into concrete steps.
        ActionType::RepeatProcedure => Ok(()),
        ActionType::DiscardUntilCount => resolver.execute_discard_until_count(gs, effect),
        ActionType::AllBladeTiming => {
            resolver.execute_all_blade_timing(gs, effect);
            Ok(())
        }
        ActionType::ReduceLiveCardSetLimit => {
            resolver.execute_reduce_live_card_set_limit(gs, effect);
            Ok(())
        }
        ActionType::ChooseTargetPlayer => resolver.execute_choose_target_player(gs, effect),
        ActionType::SelectNumber => resolver.execute_select_number(gs, effect),
        ActionType::PlayBatonTouch => resolver.execute_play_baton_touch(gs, effect),
        ActionType::ModifyRequiredHeartsGlobal => {
            // The 登場 print on PL!S-bp5-010-N / PL!S-bp5-011-N is dated
            // 「相手のライブ開始時」. Applying it in dispatch hit the opponent's
            // CURRENT live cards, and a live card set after the debut escaped
            // the penalty entirely. Park it for that player's next live start.
            if effect.timing_condition_any() == Some("opponent_live_start") {
                resolver.queue_opponent_live_start_required_hearts(gs, effect)
            } else {
                resolver.execute_modify_required_hearts_standard(
                    gs,
                    effect.operation_typed_or(crate::card::Operation::Increase),
                    effect.value_or_count(1),
                    effect.heart_colors_any(),
                    effect.target_name(),
                    // The printed scope: 「ライブカード1枚」 names a count; the
                    // constant form 「すべてのライブカード」 sets `all` and
                    // leaves `count` unset. `None` here means "every live card
                    // in the zone" (Wien), `Some(n)` means "at most n cards".
                    if effect.all_any().unwrap_or(false) {
                        None
                    } else {
                        effect.count_any()
                    },
                    &effect.text,
                )
            }
        }
        ActionType::ModifyYellCount => {
            resolver.execute_modify_yell_count(gs, effect);
            Ok(())
        }
        ActionType::ActivationCost => {
            resolver.execute_activation_cost(gs, effect);
            Ok(())
        }
        ActionType::PerformYell => {
            resolver.execute_perform_yell(gs, effect);
            Ok(())
        }
        ActionType::ConditionalOptional => resolver.execute_conditional_on_optional(gs, effect),
        // Markers and costs, not executors. Reaching this arm means the effect
        // was already unwrapped or consumed upstream, so there is nothing left
        // for dispatch to do:
        //   OpponentAction   - unwrapped in effects::prepare_opponent_routing
        //   SequentialCost / ChoiceCondition / EnergyCondition
        //                    - sub-cost forms, paid in cost::handlers
        //   RepeatProcedure  - expanded by compound::sequential before this
        //   CompoundAction / ActionBy
        //                    - structural tags only (see push_effect_verdict,
        //                      and effect.action_by for the tag itself)
        //   SuppressAbilityTrigger
        //                    - declarative board property, evaluated by
        //                      turn::trigger_scan::is_trigger_suppressed
        ActionType::SuppressAbilityTrigger
        | ActionType::CompoundAction
        | ActionType::OpponentAction
        | ActionType::ActionBy
        | ActionType::SequentialCost
        | ActionType::ChoiceCondition
        | ActionType::EnergyCondition => Ok(()),
    };
    push_effect_verdict(effect);
    result
}

impl AbilityResolver {
    pub(crate) fn execute_custom(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
        action_str: &str,
    ) -> Result<(), String> {
        // 1) Deck reordering: placement_order=any_order → route as move_cards looked_at→deck_top
        if effect.placement_order_any() == Some(PlacementOrder::AnyOrder) {
            let mut routed = effect.clone();
            routed.action = crate::ability::enums::ActionType::MoveCards;
            if routed.source.is_none() {
                routed.source = Some(ZoneId::LookedAt.to_str().into());
            }
            if routed.destination.is_none() {
                routed.destination = Some(ZoneId::DeckTop.to_str().into());
            }
            self.owner.executing = Some(routed.clone());
            return self.execute_move_cards(gs, &routed);
        }

        // 2) Complex conditional scoring / gain_ability: has duration
        if effect.duration_any().is_some() {
            let text = if effect.text.is_empty() {
                action_str
            } else {
                &effect.text
            };
            return self.execute_gain_ability(
                gs,
                text,
                effect.target_any().unwrap_or("self"),
                effect.duration_any(),
                effect.gained_effect_any().cloned().map(Box::new),
                effect.ability_gain_trigger_any(),
                gs.activating_card,
            );
        }

        // 3) Parse gap: the parser could not type this effect. Nothing to run.
        // Error (not debug): a custom action is a whole clause silently
        // doing nothing; it must be visible without RUST_LOG=debug.
        log::error!(
            "Unhandled custom action (parser gap) card={:?} action={}: {}",
            gs.activating_card,
            action_str,
            effect.text
        );
        if crate::core::runtime_flags::logging_enabled() {
            let pp = self.player_prefix(gs);
            let act_name = gs
                .activating_card
                .map(|c| self.card_name(c))
                .unwrap_or_default();
            gs.push_rule_log_fmt(format_args!("{} {}: [[log_custom_effect]]", pp, act_name));
        }
        Ok(())
    }
}