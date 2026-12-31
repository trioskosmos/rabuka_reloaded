//! Characterization tests for the typed §4.1 continuation sub-states.
//!
//! These lock in the phase/transition invariants that used to be expressed as
//! raw `u8` phase codes and loose boolean flags on `Selection` / `Carried`.

use core::str::FromStr;

use rabuka_engine::ability::resolver::{BothActivationBudget, KeepShufflePhase, KeepShuffleState};
use rabuka_engine::ability::types::Choice;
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
