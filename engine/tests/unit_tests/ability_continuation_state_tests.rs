//! Characterization tests for the typed §4.1 continuation sub-states.
//!
//! These lock in the phase/transition invariants that used to be expressed as
//! raw `u8` phase codes and loose boolean flags on `Selection` / `Carried`.

use core::str::FromStr;

use rabuka_engine::ability::queue::{ChoiceContinuation, ConditionalChoice, CostSettlement};
use rabuka_engine::ability::resolver::{
    BothActivationBudget, DeferredWork, FlowControl, KeepShufflePhase, KeepShuffleState,
    LookedAtState, ReplacementState, StageSelectState,
};
use rabuka_engine::ability::types::ChoiceRoute;
use rabuka_engine::ability::types::{Choice, StageSelectIntent};
use rabuka_engine::zones::MemberArea;

#[test]
fn keep_shuffle_phase_transitions_are_atomic() {
    let mut state = KeepShuffleState::default();
    assert_eq!(state.phase(), KeepShufflePhase::Idle);
    assert!(!state.is_active());

    state.begin_self(2, vec![10, 20, 30]);
    assert!(state.is_active());
    assert!(state.awaiting_self());
    assert!(!state.awaiting_opponent());
    assert_eq!(state.count, 2);
    assert_eq!(state.snapshots.len(), 1);
    assert_eq!(state.snapshots[0], vec![10, 20, 30]);

    state.selected.push(0);
    state.advance_to_opponent(vec![40, 50]);
    assert!(state.awaiting_opponent());
    assert!(!state.awaiting_self());
    assert!(state.selected.is_empty(), "advancing clears self's kept positions");
    assert_eq!(state.snapshots.len(), 2);
    assert_eq!(state.snapshots[1], vec![40, 50]);
    assert_eq!(state.count, 2, "count survives the self -> opponent transition");

    state.finish();
    assert_eq!(state.phase(), KeepShufflePhase::Idle);
    assert!(!state.is_active());
    assert!(state.snapshots.is_empty());
    assert!(state.selected.is_empty());
}

#[test]
fn both_activation_budget_enforces_one_member_across_halves() {
    let mut budget = BothActivationBudget::default();
    assert!(!budget.pending_self);
    assert!(!budget.spent);

    budget.begin_self_half();
    assert!(budget.pending_self);

    // Skip leaves the combined budget free for the opponent half.
    budget.clear_pending_self();
    assert!(!budget.pending_self);
    assert!(!budget.spent);

    // A pick spends the budget so the opponent half no-ops.
    budget.begin_self_half();
    budget.clear_pending_self();
    budget.mark_spent();
    assert!(budget.spent);

    budget.reset();
    assert!(!budget.pending_self);
    assert!(!budget.spent);
}

#[test]
fn looked_at_pool_state_resets_caps_and_consumes_deck_position() {
    let mut state = LookedAtState::default();
    assert_eq!(state.origin(), "deck_top");
    assert_eq!(state.taken(), 0);
    assert!(state.taken_series().is_empty());
    assert_eq!(state.take_deck_position(), None);

    state.begin_pool("hand");
    assert_eq!(state.origin(), "hand");
    state.set_deck_position(Some(4));
    assert_eq!(state.take_deck_position(), Some(4));
    assert_eq!(state.take_deck_position(), None, "deck position is consumed once");

    state.record_taken(1);
    state.record_series("alpha");
    state.record_series("alpha");
    state.record_series("beta");
    assert_eq!(state.taken(), 1);
    assert_eq!(state.series_taken("alpha"), 2);
    assert_eq!(state.series_taken("beta"), 1);
    assert_eq!(state.series_taken("gamma"), 0);
    assert_eq!(state.taken_series().len(), 2);

    // A fresh pool clears origin-dependent caps and any stashed position.
    state.begin_pool("deck_top");
    assert_eq!(state.taken(), 0);
    assert!(state.taken_series().is_empty());
    assert_eq!(state.take_deck_position(), None);

    // reset_caps leaves the origin intact for a re-offer of the same pool.
    state.set_origin("waitroom");
    state.record_taken(3);
    state.record_series("alpha");
    state.reset_caps();
    assert_eq!(state.origin(), "waitroom");
    assert_eq!(state.taken(), 0);
    assert!(state.taken_series().is_empty());
}

#[test]
fn stage_select_state_keeps_intent_and_drain_budget_in_lockstep() {
    let mut state = StageSelectState::default();
    assert_eq!(state.intent(), None);
    assert_eq!(state.take_drain_limit(), None);

    state.begin_under_member_move(Some(1));
    assert_eq!(state.intent(), Some(StageSelectIntent::UnderMemberMove));
    assert_eq!(state.take_drain_limit(), Some(1));
    assert_eq!(state.take_drain_limit(), None, "drain limit is consumed once");
    assert_eq!(state.take_intent(), Some(StageSelectIntent::UnderMemberMove));
    assert_eq!(state.intent(), None);

    // A plain stage prompt clears any drain budget from an earlier prompt.
    state.begin_under_member_move(None);
    assert_eq!(state.take_drain_limit(), None);
    state.begin(StageSelectIntent::CollectTargets);
    assert_eq!(state.intent(), Some(StageSelectIntent::CollectTargets));
    assert_eq!(state.take_drain_limit(), None);
}

#[test]
fn replacement_state_keeps_parked_choice_and_suppression_atomic() {
    let mut state = ReplacementState::default();
    assert!(state.pending.is_none());
    assert!(!state.resolving);
    assert!(!state.take_original_suppressed());

    state.park(3, rabuka_engine::card::AbilityEffect::default());
    assert_eq!(state.take_parked().map(|(idx, _)| idx), Some(3));
    assert_eq!(state.take_parked(), None);

    state.resolving = true;
    state.original_suppressed = true;
    assert!(state.take_original_suppressed());
    assert!(!state.take_original_suppressed(), "verdict is consumed once");
    state.resolving = false;
}

#[test]
fn deferred_work_keeps_reprompt_repeats_costs_and_energy_atomic() {
    let mut work = DeferredWork::default();
    assert_eq!(work.take_reprompt(), None);
    assert!(!work.has_repeat_actions());
    assert_eq!(work.repeat_actions_len(), 0);
    assert_eq!(work.deferred_costs_len(), 0);
    assert_eq!(work.take_energy_payment(), None);

    let reprompt = Choice::SelectPosition {
        position: "left".into(),
        description: String::new(),
        description_en: None,
        description_ja: None,
        allow_skip: true,
    };
    work.set_reprompt(reprompt);
    work.extend_repeat_actions([
        rabuka_engine::Arc::new(rabuka_engine::card::AbilityEffect::default()),
        rabuka_engine::Arc::new(rabuka_engine::card::AbilityEffect::default()),
    ]);
    work.push_deferred_cost(rabuka_engine::Arc::new(
        rabuka_engine::card::AbilityEffect::default(),
    ));
    work.set_energy_payment(3);

    assert!(work.has_repeat_actions());
    assert_eq!(work.repeat_actions_len(), 2);
    assert_eq!(work.deferred_costs_len(), 1);
    assert!(work.take_reprompt().is_some());
    assert_eq!(work.take_reprompt(), None, "reprompt is consumed once");
    assert!(work.take_next_repeat_action().is_some());
    assert_eq!(work.repeat_actions_len(), 1, "repeat actions drain in order");
    assert_eq!(work.take_energy_payment(), Some(3));
    assert_eq!(work.take_energy_payment(), None, "energy payment is consumed once");
    assert_eq!(work.take_deferred_costs().len(), 1);
    assert_eq!(work.deferred_costs_len(), 0, "deferred costs are taken as a batch");

    work.extend_repeat_actions([rabuka_engine::Arc::new(
        rabuka_engine::card::AbilityEffect::default(),
    )]);
    work.push_deferred_cost(rabuka_engine::Arc::new(
        rabuka_engine::card::AbilityEffect::default(),
    ));
    work.set_energy_payment(1);
    work.clear_repeat_actions();
    work.clear_deferred_costs();
    work.clear_energy_payment();
    assert!(!work.has_repeat_actions());
    assert_eq!(work.deferred_costs_len(), 0);
    assert_eq!(work.take_energy_payment(), None);
}

#[test]
fn step_memos_clear_step_verdicts_but_keep_offer_signatures() {
    use rabuka_engine::ability::resolver::StepMemos;

    let mut memos = StepMemos::default();
    memos.last_debug_choice_sig = Some("offer-1".into());
    memos.last_move_moved_any = Some(true);
    memos.last_action_result = Some((rabuka_engine::ability::enums::ActionType::MoveCards, true));
    memos.last_gain_effect_data = Some(rabuka_engine::core::types::EffectData::GainAbility {
        card_id: 1,
        amount: 0,
        is_live_total: false,
    });

    memos.clear_step_verdicts();

    assert_eq!(memos.last_debug_choice_sig.as_deref(), Some("offer-1"));
    assert_eq!(memos.last_move_moved_any, None);
    assert_eq!(memos.last_action_result, None);
    assert!(memos.last_gain_effect_data.is_none());
}

#[test]
fn member_area_destination_roundtrips_wire_labels() {
    for area in MemberArea::ALL {
        let label = area.as_str();
        assert_eq!(MemberArea::from_str(label).unwrap(), area);
        assert_eq!(MemberArea::from_index(area.to_index()), Some(area));
        assert_eq!(area.display_name().to_lowercase(), label);
    }
    assert_eq!(MemberArea::from_str("left_side"), Ok(MemberArea::LeftSide));
    assert_eq!(MemberArea::from_str("right_side"), Ok(MemberArea::RightSide));
    assert!(MemberArea::from_str("unknown").is_err());
}

#[test]
fn mandatory_choices_separate_type_verdict_from_legacy_decline() {
    let mandatory: [Choice; 4] = [
        Choice::SelectHeartColor { count: 1, options: vec!["heart00".into()], description: String::new(), description_en: None, description_ja: None },
        Choice::SelectHeartType { count: 1, options: vec!["all".into()], description: String::new(), description_en: None, description_ja: None },
        Choice::SelectAutoAbility { player_id: "p1".into(), options: vec![], description: String::new(), description_en: None, description_ja: None },
        Choice::SelectLiveSuccess { player_id: "p1".into(), count: 1, options: vec![], description: String::new(), description_en: None, description_ja: None },
    ];
    for choice in &mandatory {
        assert!(!choice.allow_skip(), "mandatory variant must be type-level non-skippable");
        assert!(choice.legacy_fail_open_skip(), "legacy decline adapter stays explicit");
    }
    let optional = Choice::SelectPosition {
        position: "left".into(), description: String::new(), description_en: None,
        description_ja: None, allow_skip: true,
    };
    assert!(optional.allow_skip());
    assert!(optional.legacy_fail_open_skip());
    let required = Choice::SelectPosition {
        position: "left".into(), description: String::new(), description_en: None,
        description_ja: None, allow_skip: false,
    };
    assert!(!required.allow_skip());
    assert!(!required.legacy_fail_open_skip());
}

#[test]
fn choice_continuation_keeps_route_prompt_seat_and_repeat_budget_atomic() {
    let mut choice = ChoiceContinuation::default();
    choice.route = Some(ChoiceRoute::Choice);
    choice.conditional = Some(ConditionalChoice::Effects(vec![]));
    choice.effect_text = Some("choose one".into());
    choice.repeats_remaining = 2;

    choice.ensure_player_id("p1".into());
    assert_eq!(choice.player_id.as_deref(), Some("p1"));
    choice.set_player_id("p2".into());
    assert_eq!(choice.player_id.as_deref(), Some("p2"));
    choice.ensure_player_id("p1".into());
    assert_eq!(choice.player_id.as_deref(), Some("p2"));

    assert!(choice.has_repeats());
    assert!(choice.take_repeat());
    assert_eq!(choice.repeats_remaining, 1);
    assert!(choice.take_repeat());
    assert!(!choice.has_repeats());
    assert!(!choice.take_repeat());

    choice.clear_routing();
    assert!(choice.route.is_none());
    assert!(choice.conditional.is_none());
    assert_eq!(choice.effect_text.as_deref(), Some("choose one"));
    assert_eq!(choice.player_id.as_deref(), Some("p2"));

    let mut restored = ChoiceContinuation::default();
    restored.clone_from_reset(&choice);
    assert_eq!(format!("{restored:?}"), format!("{choice:?}"));
}

#[test]
fn flow_control_consumes_each_answer_signal_at_most_once() {
    let mut control = FlowControl::default();
    control.mark_sub_choice();
    assert!(control.sub_choice_created());
    assert!(control.take_sub_choice_created());
    assert!(!control.sub_choice_created());
    assert!(!control.take_sub_choice_created());

    control.mark_sub_choice();
    control.clear_sub_choice_created();
    assert!(!control.sub_choice_created());

    control.defer_conditional_gate();
    assert!(control.deferred_conditional_gate());
    assert!(control.take_deferred_conditional_gate());
    assert!(!control.take_deferred_conditional_gate());

    control.cancel_commands();
    assert!(control.take_cancel_commands());
    assert!(!control.take_cancel_commands());
}

#[test]
fn cost_settlement_resets_every_field_on_journal_restore() {
    let mut source = CostSettlement::default();
    source.paid = true;
    source.waived = true;
    source.paid_index = 2;
    source.optional_result = Some(false);
    source.optional_moves_all_moved = Some(true);

    let mut target = CostSettlement::default();
    target.clone_from_reset(&source);
    assert_eq!(format!("{target:?}"), format!("{source:?}"));
}
