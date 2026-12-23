//! Experiment switches select the intended policy.
//!
//! `strategy_v8::{choose_action, choose_live_set}` are v8's dispatch points.
//! Their switches are read from the environment, which tests must not touch
//! (process-global, and the suite runs in parallel), so the precedence itself
//! is a pure function and that is what is pinned here:
//!
//! - no switch -> the shipped policy (the default must never drift),
//! - the solver arms -> the corresponding solver selector,
//! - the older/outer arm wins where two are set.
//!
//! Shipped defaults: the solver's EXACT Main DAG (under v15's generation
//! context) and v15's live-set chooser. The combination of the generation
//! context with v15's live chooser measured 285-315 (47.5%) vs a 236-364
//! (39.3%) baseline over 600 paired games (p = 0.00063); each arm alone is
//! neutral. Evidence in `docs/BOT_GAME_ANALYSIS.md`.

use rabuka_engine::bot::strategy_v8::{
    live_set_policy, main_choice_arm, main_policy, use_main_choice_eval, use_perf_choice_eval,
    use_solver_mulligan, LiveSetPolicy, MainPolicy,
};

#[test]
fn no_switch_is_the_shipped_v15_live_chooser() {
    assert_eq!(
        live_set_policy(false, false, false, false, false),
        LiveSetPolicy::SolverV15
    );
}

#[test]
fn full_switch_restores_the_exact_live_search() {
    assert_eq!(
        live_set_policy(false, false, false, false, true),
        LiveSetPolicy::SolverFull
    );
}

#[test]
fn fast_switch_selects_the_depth_three_solver() {
    assert_eq!(
        live_set_policy(false, false, true, false, false),
        LiveSetPolicy::SolverFast
    );
}

#[test]
fn model_switch_restores_the_outcome_model_and_wins_over_the_solver_arms() {
    assert_eq!(
        live_set_policy(false, true, false, false, false),
        LiveSetPolicy::OutcomeModel
    );
    assert_eq!(
        live_set_policy(false, true, true, true, true),
        LiveSetPolicy::OutcomeModel
    );
}

#[test]
fn v7_switch_wins_over_the_solver_arms() {
    assert_eq!(live_set_policy(true, false, false, false, false), LiveSetPolicy::V7);
    assert_eq!(live_set_policy(true, true, true, true, true), LiveSetPolicy::V7);
}

#[test]
fn synergy_switch_selects_the_gated_live_arm() {
    assert_eq!(
        live_set_policy(false, false, false, true, false),
        LiveSetPolicy::SolverSynergy
    );
}

#[test]
fn no_switch_is_the_shipped_full_search_main() {
    assert_eq!(main_policy(false, false, false, false), MainPolicy::Full);
}

#[test]
fn main_one_ply_switch_restores_the_pre_ship_policy() {
    assert_eq!(main_policy(true, false, false, false), MainPolicy::OnePly);
}

#[test]
fn main_fast_switch_selects_the_one_pass_solver() {
    assert_eq!(main_policy(false, false, true, false), MainPolicy::Fast);
}

#[test]
fn main_two_ply_switch_selects_the_two_ply_solver() {
    assert_eq!(main_policy(false, true, false, false), MainPolicy::TwoPly);
}

#[test]
fn main_exact_switch_selects_the_exact_leaf_eval() {
    assert_eq!(main_policy(false, false, false, true), MainPolicy::Exact);
}

#[test]
fn main_switch_precedence_is_one_ply_then_two_ply_then_fast_then_exact() {
    assert_eq!(main_policy(true, true, true, true), MainPolicy::OnePly);
    assert_eq!(main_policy(false, true, true, true), MainPolicy::TwoPly);
    assert_eq!(main_policy(false, false, true, true), MainPolicy::Fast);
}

#[test]
fn main_choice_eval_is_the_shipped_default() {
    // Shipped 2026-12-21 after the pooled paired screen (p = 0.0328); the
    // restore switch must still turn it off.
    assert!(main_choice_arm(false));
    assert!(!main_choice_arm(true));
}

#[test]
fn solver_mulligan_is_the_shipped_default() {
    // Shipped 2026-12-21 after the pooled paired screen (p = 0.0137).
    assert!(use_solver_mulligan(false));
    assert!(!use_solver_mulligan(true));
}

#[test]
fn main_choice_eval_is_off_without_the_arm() {
    assert!(!use_main_choice_eval(false, true, false, 0));
}

#[test]
fn main_choice_eval_routes_a_top_level_main_choice() {
    assert!(use_main_choice_eval(true, true, false, 0));
}

#[test]
fn main_choice_eval_never_outranks_the_one_ply_restore() {
    assert!(!use_main_choice_eval(true, true, true, 0));
}

#[test]
fn main_choice_eval_does_not_reenter_from_inside_the_dag() {
    // The DAG settles its clones' choices through this module; delegating there
    // would recurse forever, so any nested call keeps the old handler.
    assert!(!use_main_choice_eval(true, true, false, 1));
    assert!(!use_main_choice_eval(true, true, false, 2));
}

#[test]
fn main_choice_eval_leaves_non_main_prompts_alone() {
    assert!(!use_main_choice_eval(true, false, false, 0));
}

#[test]
fn perf_choice_eval_is_off_without_the_arm() {
    assert!(!use_perf_choice_eval(false, true, 0));
}

#[test]
fn perf_choice_eval_routes_a_top_level_performance_prompt() {
    assert!(use_perf_choice_eval(true, true, 0));
}

#[test]
fn perf_choice_eval_does_not_reenter_from_inside_the_search() {
    assert!(!use_perf_choice_eval(true, true, 1));
}

#[test]
fn perf_choice_eval_leaves_other_prompts_alone() {
    assert!(!use_perf_choice_eval(true, false, 0));
}
