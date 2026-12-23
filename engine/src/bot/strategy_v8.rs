//! Strategy bot v8 — improvement-ladder rung 1: the proven split.
//!
//! ## What this bot is (2026-10-14 cleanup)
//!
//! The `v8` name used to belong to a full architectural rewrite (its own
//! two-ply Main phase, its own forward-walk mulligan) that measured WORSE
//! than v7 — 43.7% head-to-head — and `v10`–`v17` were ablation arms on it
//! that measured null. All of that is gone (see `docs/EXPERIMENT_ARCHIVE.md`
//! for the record). What survived the cleanup is the single best split the
//! project ever measured, which was briefly called `v9`:
//!
//! - **Main phase** — v7's Main (`strategy_v7::choose_action`), the strongest
//!   Main phase on record. The crossover that produced this rung measured
//!   v8's Main at 43.7% against v7's at 53.9%; the deficit was entirely in
//!   the Main phase, so the Main phase is v7's.
//! - **Live set** — the outcome-model argmax (`v8_live::choose_live_set_v8`),
//!   worth ~3 points over v7's live set in the same crossover, and the
//!   component every subsequent improvement was built against.
//! - **Mulligan** — v7's (v4) mulligan. v8's forward-walk mulligan measured
//!   -3.4 points against v8 and -5.8 against this rung, so it is gone.
//!
//! The late-game band-crossing gate from the 2026-10-12 session is part of
//! `v8_live` and ships here (measured +0.77 net per game over 39,000 paired
//! games, McNemar p = 0.0000305).
//!
//! Measured: **v8 beats v7 ~56%** (234+214 of 800, both seats, seed 11,
//! `5CP3Z idou`). The next rung, `v9`, replaces the Main phase with an
//! ISMCTS search and has to beat THIS number to ship.
//!
//! Fairness: reads own hand / deck / stage / energy / waitroom plus the
//! opponent's PUBLIC zones (stage, success count, live-zone size). Never the
//! opponent's hand, deck, energy deck or set contents. Own-deck composition
//! (blade-heart density, live count) is fair information per
//! docs/BOT_STRATEGY.md §9.
//!
//! ## Experiment switches
//!
//! - `V8_LIVE_V7` - give the live set to v7, keeping everything else. The
//!   reciprocal crossover arm: the split above was measured this way, and
//!   the switch keeps that measurement reproducible from one binary.
//! - `V8_DEBUG` - decision table on stderr (UNTRACED runs only; logging
//!   perturbs allocation layout and changes outcomes, BOT_STRATEGY.md §8.4).

use crate::card::CardDatabase;
use crate::game_setup::Action;
use crate::game_state::GameState;

// ── The bot ─────────────────────────────────────────────────────────────

/// Which Main-phase policy the experiment switches select.
///
/// The SHIPPED default is `Full` (the solver's exact Main DAG): measured
/// 216-184 vs a 180-220 baseline over 400 paired games on deck 10003
/// (exact McNemar p = 0.00061), replicated on dl_0004 (134-66, p = 0.019)
/// and dl_0005 (131-69, p = 0.0046). The switches exist to reproduce the
/// ladder that led there; `V8_MAIN_ONE_PLY` restores the pre-ship v7 Main.
/// Precedence: `V8_MAIN_ONE_PLY` over `V8_MAIN_2PLY` over `V8_MAIN_FAST`
/// over `V8_MAIN_EXACT`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MainPolicy {
    /// The solver's exact Main-phase DAG (the shipped default).
    Full,
    /// `V8_MAIN_EXACT`: the same DAG with the exact live EV on the
    /// two-turn-lookahead leaves instead of a board proxy.
    Exact,
    /// `V8_MAIN_2PLY`: the solver's two-ply Main selector.
    TwoPly,
    /// `V8_MAIN_FAST`: the solver's one-pass Main selector.
    Fast,
    /// `V8_MAIN_ONE_PLY`: v7's Main phase (the pre-ship policy).
    OnePly,
}

/// Map the Main experiment switches to the policy they select.
pub fn main_policy(one_ply: bool, two_ply: bool, fast: bool, exact: bool) -> MainPolicy {
    if one_ply {
        MainPolicy::OnePly
    } else if two_ply {
        MainPolicy::TwoPly
    } else if fast {
        MainPolicy::Fast
    } else if exact {
        MainPolicy::Exact
    } else {
        MainPolicy::Full
    }
}

/// Which evaluator answers a pending Main-phase choice prompt.
///
/// The shipped default is v15's continuation-aware evaluator
/// (`choice_eval::choose_main_choice_action`: exact end-of-Main value plus the
/// best affordable follow-up) over v7's static heuristic. This is NOT the
/// older `V8_CHOICE_EVAL` arm: that one calls the generic
/// `choose_choice_action`, which does not use the continuation-aware ranking.
/// `V8_NO_MAIN_CHOICE_EVAL=1` restores v7's handler.
///
/// Measured paired against v15, 200 games per deck, seed 11: deck 10003
/// 51.0% -> 55.5% (discordant 5 vs 14, p = 0.064) and dl_0004 44.0% -> 47.5%
/// (12 vs 19, p = 0.281); POOLED 400 games discordant 17 vs 33, exact McNemar
/// p = 0.0328. Cost: 0.7 gps vs 2.7 on deck 10003 (the choice DAG re-prices up
/// to 12 candidates per prompt), 2.8 vs 4.3 on dl_0004.
/// Pure so the precedence is testable without touching process-global env.
pub fn use_main_choice_eval(arm_on: bool, is_main_choice: bool, one_ply: bool, depth: u8) -> bool {
    arm_on && is_main_choice && !one_ply && depth == 0
}

/// Shipped-default mapping for the Main-choice arm: on unless the restore
/// switch is set. Pure for the same reason as [`use_main_choice_eval`].
pub fn main_choice_arm(restored: bool) -> bool {
    !restored
}

/// Whether a Performance / LiveVictoryDetermination prompt goes to the
/// solver's exact choice evaluator (`V8_PERF_CHOICE_EVAL`, default OFF).
/// This is exactly the routing `v15` uses in those phases
/// (`solver::choose_action_v15` -> `choice_eval::choose_choice_action`);
/// `v8` otherwise answers them with v7's heuristic. Pure for the same reason
/// as [`use_main_choice_eval`].
pub fn use_perf_choice_eval(arm_on: bool, is_perf_choice: bool, depth: u8) -> bool {
    arm_on && is_perf_choice && depth == 0
}

thread_local! {
    /// Nesting depth of choice-evaluator delegation. The Main DAG settles
    /// pending choices on its own clones by calling back into this module, so an
    /// unguarded delegation would re-enter the choice evaluator forever.
    static CHOICE_EVAL_DEPTH: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

struct ChoiceEvalDepthGuard;

impl ChoiceEvalDepthGuard {
    fn enter() -> Self {
        CHOICE_EVAL_DEPTH.with(|d| d.set(d.get().saturating_add(1)));
        Self
    }
}

impl Drop for ChoiceEvalDepthGuard {
    fn drop(&mut self) {
        CHOICE_EVAL_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

/// `V8_LEAF_ABILITY`: enter the v8-only leaf scope for this evaluation.
/// The scope exists because v8 and v15 share the solver leaf - a shared term
/// would move both sides of the mirror and could never beat the v15 baseline.
fn v8_leaf_arm() -> Option<crate::bot::solver::variant::V8LeafArmGuard> {
    if std::env::var_os("V8_LEAF_ABILITY").is_some() {
        Some(crate::bot::solver::variant::V8LeafArmGuard::enter())
    } else {
        None
    }
}

/// `V8_LEAF_HAND_PASS`: enter the v8-only scope for the exact hand-live pass
/// arm (same symmetry reason as [`v8_leaf_arm`]).
fn v8_hand_pass_arm() -> Option<crate::bot::solver::variant::V8HandPassArmGuard> {
    if std::env::var_os("V8_LEAF_HAND_PASS").is_some() {
        Some(crate::bot::solver::variant::V8HandPassArmGuard::enter())
    } else {
        None
    }
}

/// Main-phase (and any other action-phase) decision.
///
/// The shipped policy is the solver's exact Main DAG
/// (`solver::main_dag::choose_main_action`) - it beat v7's one-ply Main in
/// every paired measurement (see [`MainPolicy`]). The switches reproduce the
/// shallower arms; `V8_MAIN_ONE_PLY` restores the pre-ship v7 Main.
pub fn choose_action(gs: &GameState, actions: &[Action], me: u8) -> Action {
    // Main-phase choice prompts are answered by v15's continuation-aware
    // evaluator (shipped 2026-12-21; `V8_NO_MAIN_CHOICE_EVAL=1` restores v7's
    // handler). `v15` routes every Main prompt there
    // (`solver::choose_action_v15`), so this closes the one Main decision point
    // where v8 still used a different evaluator.
    if use_main_choice_eval(
        main_choice_arm(std::env::var_os("V8_NO_MAIN_CHOICE_EVAL").is_some()),
        gs.current_phase == crate::types::Phase::Main && gs.has_pending_choice(),
        std::env::var_os("V8_MAIN_ONE_PLY").is_some(),
        CHOICE_EVAL_DEPTH.with(|d| d.get()),
    ) {
        let _guard = crate::bot::v8_model::RngGuard::new();
        let _v15 = crate::bot::solver::main_dag::V15LiveGuard::enter();
        let _leaf = v8_leaf_arm();
        let _hpass = v8_hand_pass_arm();
        let _depth = ChoiceEvalDepthGuard::enter();
        // `V8_MAIN_CHOICE_FOLLOWUPS=<0..=6>`: the 1-ply continuation playout
        // inside the Main-choice ranker prices up to this many follow-up
        // leaves per candidate. The choice evaluator is the single largest
        // depth-1 cost in the profiled default, so the SHIPPED default is 0
        // (no playout): measured 1.54x faster on dl_0004 (2.1 -> 3.2 gps) and
        // 2.3x on 10003 (0.7 -> 1.6 gps), with strength neutral-positive
        // (dl_0004 discordant 36 vs 38, p = 0.908; 10003 36 vs 44,
        // p = 0.434; pooled 72 vs 82). `V8_MAIN_CHOICE_FOLLOWUPS=6` restores
        // the full continuation playout.
        let followups = std::env::var("V8_MAIN_CHOICE_FOLLOWUPS")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|n| *n <= 6)
            .unwrap_or(0);
        return crate::bot::solver::choice_eval::choose_main_choice_action_with(
            gs, actions, me, followups,
        );
    }
    // `V8_PERF_CHOICE_EVAL`: answer Performance / LiveVictoryDetermination
    // prompts with the solver's exact choice evaluator - exactly the routing
    // `v15` uses there. Default OFF; the depth guard is shared with the Main
    // arm because both can be re-entered from a search clone's settlement.
    if use_perf_choice_eval(
        std::env::var_os("V8_PERF_CHOICE_EVAL").is_some(),
        matches!(
            gs.current_phase,
            crate::types::Phase::FirstAttackerPerformance
                | crate::types::Phase::SecondAttackerPerformance
                | crate::types::Phase::LiveVictoryDetermination
        ) && gs.has_pending_choice(),
        CHOICE_EVAL_DEPTH.with(|d| d.get()),
    ) {
        let _guard = crate::bot::v8_model::RngGuard::new();
        let _v15 = crate::bot::solver::main_dag::V15LiveGuard::enter();
        let _depth = ChoiceEvalDepthGuard::enter();
        return crate::bot::solver::choice_eval::choose_choice_action(gs, actions, me);
    }
    // `V8_CHOICE_EVAL`: answer pending choice prompts with the solver's
    // rollout evaluator (`solver::choice_eval::choose_choice_action`). The
    // original screen of this delegation (p = 0.711) ran against the much
    // weaker pre-ship bot; this arm re-tests it on the exact-search default.
    if gs.has_pending_choice() && std::env::var_os("V8_CHOICE_EVAL").is_some() {
        let _guard = crate::bot::v8_model::RngGuard::new();
        return crate::bot::solver::choice_eval::choose_choice_action(gs, actions, me);
    }
    // Only for the case the solver handles itself: a multi-action Main phase
    // with no pending choice. The solver selectors fall back to THIS function
    // everywhere else, so delegating unconditionally would recurse forever
    // (measured: stack overflow).
    if gs.current_phase == crate::types::Phase::Main
        && !gs.has_pending_choice()
        && actions.len() > 1
    {
        // Outermost arm: whole-turn PIMC, the last thing `v15` has that the
        // ladder below does not. It wins over the ladder switches. `v17` is
        // the fast-rollout variant: `v18` (faithful rollouts) could not finish
        // 100 games in 8 minutes at real-game roots, so it is unscreened.
        if std::env::var_os("V8_MAIN_PIMC").is_some() {
            let _guard = crate::bot::v8_model::RngGuard::new();
            return crate::bot::solver::pimc::choose_action_v17(gs, actions, me);
        }
        let policy = main_policy(
            std::env::var_os("V8_MAIN_ONE_PLY").is_some(),
            std::env::var_os("V8_MAIN_2PLY").is_some(),
            std::env::var_os("V8_MAIN_FAST").is_some(),
            std::env::var_os("V8_MAIN_EXACT").is_some(),
        );
        match policy {
            MainPolicy::Full => {
                let _guard = crate::bot::v8_model::RngGuard::new();
                // The solver's generation context, not just its DAG: it sets
                // the lookahead mode to v15's (rerank OFF) and the leaf's live
                // evaluator to the v14 one - exactly the two env arms whose
                // COMBINATION with v15's live chooser measured 285-315 (47.5%)
                // vs a 236-364 (39.3%) baseline over 600 paired games
                // (exact McNemar p = 0.00063). Each arm alone is neutral.
                let _v15 = crate::bot::solver::main_dag::V15LiveGuard::enter();
                let _leaf = v8_leaf_arm();
                let _hpass = v8_hand_pass_arm();
                return crate::bot::solver::main_dag::choose_main_action(gs, actions, me);
            }
            MainPolicy::Exact => {
                let _guard = crate::bot::v8_model::RngGuard::new();
                let _leaf = v8_leaf_arm();
                return crate::bot::solver::main_dag::choose_main_action_exact(gs, actions, me);
            }
            MainPolicy::TwoPly => {
                let _guard = crate::bot::v8_model::RngGuard::new();
                return crate::bot::solver::main_dag::choose_main_action_2ply(gs, actions, me);
            }
            MainPolicy::Fast => {
                let _guard = crate::bot::v8_model::RngGuard::new();
                return crate::bot::solver::main_dag::choose_main_action_fast(gs, actions, me);
            }
            MainPolicy::OnePly => {}
        }
    }
    crate::bot::strategy_v7::choose_action(gs, actions, me)
}

/// Which live-set policy the experiment switches select.
///
/// The SHIPPED default is `SolverV15` (v15's own live-set chooser): the exact
/// live search it replaces had measured 171-29 vs a 106-94 baseline (deck
/// 10003, p ≈ 0), and v15's chooser is the arm whose COMBINATION with v8's
/// generation context measured 285-315 (47.5%) vs a 236-364 (39.3%)
/// baseline over 600 paired games (p = 0.00063). The switches reproduce the
/// ladder; precedence is `V8_LIVE_V7` over `V8_LIVE_MODEL` (the outcome model
/// that shipped first) over `V8_LIVE_FAST` over `V8_LIVE_SYNERGY` over
/// `V8_LIVE_FULL` (the exact live search that shipped before this change).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LiveSetPolicy {
    /// `V8_LIVE_V7`: v7's live set.
    V7,
    /// `V8_LIVE_MODEL`: the v8 outcome-model argmax.
    OutcomeModel,
    /// `V8_LIVE_FAST`: the solver's bounded depth-3 live-set search.
    SolverFast,
    /// `V8_LIVE_SYNERGY`: depth-3, unlocking multi-live portfolios only when
    /// the board or hand carries an explicit multi-live trigger.
    SolverSynergy,
    /// `V8_LIVE_FULL`: the solver's exact live-set search (the previous
    /// default).
    SolverFull,
    /// v15's own live-set chooser (the shipped default).
    SolverV15,
}

/// Map the live-set experiment switches to the policy they select.
pub fn live_set_policy(
    v7: bool,
    model: bool,
    fast: bool,
    synergy: bool,
    full: bool,
) -> LiveSetPolicy {
    if v7 {
        LiveSetPolicy::V7
    } else if model {
        LiveSetPolicy::OutcomeModel
    } else if fast {
        LiveSetPolicy::SolverFast
    } else if synergy {
        LiveSetPolicy::SolverSynergy
    } else if full {
        LiveSetPolicy::SolverFull
    } else {
        LiveSetPolicy::SolverV15
    }
}

/// Live-card-set decision.
///
/// The shipped policy is v15's own live-set chooser
/// (`solver::live_game::choose_live_set_v15`). `V8_LIVE_FULL` restores the
/// solver's exact live search that shipped before it; the other switches
/// reproduce earlier rungs (see [`LiveSetPolicy`]).
pub fn choose_live_set(gs: &GameState, actions: &[Action], db: &CardDatabase) -> Action {
    match live_set_policy(
        std::env::var_os("V8_LIVE_V7").is_some(),
        std::env::var_os("V8_LIVE_MODEL").is_some(),
        std::env::var_os("V8_LIVE_FAST").is_some(),
        std::env::var_os("V8_LIVE_SYNERGY").is_some(),
        std::env::var_os("V8_LIVE_FULL").is_some(),
    ) {
        LiveSetPolicy::V7 => crate::bot::strategy_v7::choose_live_set(gs, actions, db),
        LiveSetPolicy::OutcomeModel => super::v8_live::choose_live_set_v8(gs, actions, db),
        LiveSetPolicy::SolverFast => {
            // Same reason as v8_live's simulations: the solver draws while
            // resolving, and a policy call that perturbs game RNG changes the game.
            let _guard = crate::bot::v8_model::RngGuard::new();
            crate::bot::solver::live_solver::choose_live_set_fast(gs, actions, db)
        }
        LiveSetPolicy::SolverSynergy => {
            // Same reason as v8_live's simulations: the solver draws while
            // resolving, and a policy call that perturbs game RNG changes the game.
            let _guard = crate::bot::v8_model::RngGuard::new();
            crate::bot::solver::live_solver::choose_live_set_fast_synergy(gs, actions, db)
        }
        LiveSetPolicy::SolverV15 => {
            // Same reason as v8_live's simulations: the solver draws while
            // resolving, and a policy call that perturbs game RNG changes the game.
            let _guard = crate::bot::v8_model::RngGuard::new();
            crate::bot::solver::live_game::choose_live_set_v15(gs, actions, db)
        }
        LiveSetPolicy::SolverFull => {
            // Same reason as v8_live's simulations: the solver draws while
            // resolving, and a policy call that perturbs game RNG changes the game.
            let _guard = crate::bot::v8_model::RngGuard::new();
            crate::bot::solver::live_solver::choose_live_set(gs, actions, db)
        }
    }
}

/// Mulligan: the solver's mask mulligan is the shipped default. The v7 curve
/// rule was the default until 2026-12-21; the paired screens on the shipped
/// exact-search bot gave discordant 578 vs 647 (seeds 11-12, 1,600 games,
/// p = 0.052) and 310 vs 349 (seed 13, 800 games, p = 0.139), POOLED
/// **1,884 pairs, 888 vs 996, exact McNemar p = 0.0137**. `V8_MULLIGAN_V7=1`
/// restores the curve rule; `V8_MULLIGAN_SOLVER` is now a no-op force-on kept
/// so the recorded arm command still reproduces.
///
/// Pure mapping for the switch so the default is pinned without touching
/// process-global env in tests.
pub fn use_solver_mulligan(restore_v7: bool) -> bool {
    !restore_v7
}

pub fn choose_mulligan(gs: &GameState, actions: &[Action], db: &CardDatabase) -> Action {
    if use_solver_mulligan(std::env::var_os("V8_MULLIGAN_V7").is_some()) {
        crate::bot::solver::mulligan::choose_mulligan(gs, actions, db)
    } else {
        crate::bot::strategy_v7::choose_mulligan(gs, actions, db)
    }
}

// ── Tooling (offline calibration / replay; never the played path) ───────

/// Per-action Main-phase score labels, for the replay scorer.
/// B2: delegates to v7's scorer (v8's Main is v7's Main); the archived
/// v8_main two-ply scorer is deleted.
pub fn score_actions_v8(gs: &GameState, actions: &[Action], me: u8) -> Vec<(f64, String)> {
    super::v7_main::score_actions(gs, actions, me)
}

pub use super::v8_live::LivePrediction;

/// The live-set decision's own numbers, for offline calibration against
/// engine outcomes. Recomputes the argmax from the same inputs and reads no
/// hidden state, so calling it cannot change a game.
pub fn predict_live_set_v8(gs: &GameState, db: &CardDatabase) -> Option<LivePrediction> {
    super::v8_live::predict_live_set(gs, db)
}
