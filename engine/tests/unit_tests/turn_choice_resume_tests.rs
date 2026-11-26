use rabuka_engine::turn::actions::choice_resume::{
    classify_resume, ResumeDecision, ResumeSignals, SkipReason,
};

#[test]
fn declined_optional_cost_completes_as_optional_declined() {
    let s = ResumeSignals {
        cost_paid: true,
        effect_started: false,
        had_pending_actions_before: false,
        has_pending_actions_after: false,
        optional_cost_result: Some(false),
        is_optional_cost_route: true,
    };
    assert_eq!(
        classify_resume(s),
        ResumeDecision::CompleteSkipped(SkipReason::OptionalDeclined)
    );
}

#[test]
fn cleared_pre_effect_pending_actions_completes_as_pending_cleared() {
    let s = ResumeSignals {
        cost_paid: true,
        effect_started: false,
        had_pending_actions_before: true,
        has_pending_actions_after: false,
        optional_cost_result: None,
        is_optional_cost_route: false,
    };
    assert_eq!(
        classify_resume(s),
        ResumeDecision::CompleteSkipped(SkipReason::PendingActionsCleared)
    );
}

#[test]
fn paid_cost_before_effect_starts_reprocesses() {
    let s = ResumeSignals {
        cost_paid: true,
        effect_started: false,
        had_pending_actions_before: false,
        has_pending_actions_after: false,
        optional_cost_result: Some(true),
        is_optional_cost_route: true,
    };
    assert_eq!(classify_resume(s), ResumeDecision::Reprocess);
}

#[test]
fn chose_to_pay_inside_sequential_reprocesses_remaining_actions() {
    let s = ResumeSignals {
        cost_paid: true,
        effect_started: false,
        had_pending_actions_before: true,
        has_pending_actions_after: true,
        optional_cost_result: Some(true),
        is_optional_cost_route: false,
    };
    assert_eq!(classify_resume(s), ResumeDecision::Reprocess);
}

#[test]
fn mid_execution_sequential_finishes_paid_even_when_pending_actions_drained() {
    // Once effect_started=true, draining pending_actions means the effect
    // actually finished — it must FinishPaid, NOT CompleteSkipped.
    let s = ResumeSignals {
        cost_paid: true,
        effect_started: true,
        had_pending_actions_before: true,
        has_pending_actions_after: false,
        optional_cost_result: Some(true),
        is_optional_cost_route: false,
    };
    assert_eq!(classify_resume(s), ResumeDecision::FinishPaid);
}

#[test]
fn unpaid_choice_completes_idle() {
    let s = ResumeSignals {
        cost_paid: false,
        effect_started: false,
        had_pending_actions_before: false,
        has_pending_actions_after: false,
        optional_cost_result: None,
        is_optional_cost_route: false,
    };
    assert_eq!(classify_resume(s), ResumeDecision::CompleteIdle);
}
