//! Central bot registry: version dispatch without renames.
//!
//! Adding a new bot version is three steps and NO renames:
//!   1. add `strategy_vN.rs` with the generic entry points
//!      `choose_action` / `choose_live_set` / `choose_mulligan`;
//!   2. add a `VN` variant below;
//!   3. add three dispatch lines in the `impl` block.
//!
//! `bot_arena.rs` (and any future harness) calls only this registry, so it
//! never names a versioned function directly.
//!
//! ## The 2026-10-14 cleanup
//!
//! The version numbers used to be a sprawl: `v8`–`v17` were eleven ablation
//! arms on a rewrite that lost to v7, ten of which measured null and one of
//! which (v17) measured 7.5% against the best bot. They are deleted. What
//! remains is a monotone improvement ladder:
//!
//! ```text
//! v7 ──56%──> v8 ──?%──> v9 ──?%──> v10 ── ...
//! ```
//!
//! where every arrow is a measured head-to-head and a rung ships only if it
//! beats the rung below it. The ladder record lives in `docs/BOT_LADDER.md`;
//! the deleted arms and their measurements live in
//! `docs/EXPERIMENT_ARCHIVE.md`.
//!
//! `v7` is kept as the ladder's base seat, and `vbr` is kept as the
//! best-response EVALUATION TOOL — it cheats by design and must never be
//! wired into a shipped policy.

use crate::card::CardDatabase;
use crate::game_setup::{Action, ActionType};
use crate::game_state::GameState;

use super::{strategy_v7, strategy_v8, strategy_azalea};

/// Every bot the arena can field. The string form is the CLI name.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BotKind {
    /// The heuristic dynasty's best Main phase + its own live set. The base
    /// of the ladder; `v8` must beat this to exist.
    V7,
    /// **Ladder rung 1.** v7's Main + the outcome-model live set + v7's
    /// mulligan. Measured ~56% against v7 (both seats, 800 games, seed 11).
    /// This is the bot every later rung has to beat.
    V8,
    /// **Ladder candidate.** `v8` with the live set solved as an EQUILIBRIUM of
    /// the commitment subgame (rules 8.2.1/8.2.2: both sets go down face down,
    /// the game's only simultaneous node) instead of an argmax against one
    /// fixed opponent distribution. Everything else is v8 exactly, so a
    /// `v8cg vs v8` arena is a single-variable measurement.
    V8Commit,
    /// **Mathematical Solver (`v11`).** Exact 18-state outer Bellman DP,
    /// full `LiveStart` engine projection + exact hypergeometric pass DP, and
    /// unified ability choice evaluator (`docs/MATH_SOLVER_DESIGN.md`).
    V11,
    /// **Lookahead-Free Solver (`v15`).** `v14` with the 2-turn Main-phase
    /// lookahead rerank removed. That rerank summed a win-probability value with
    /// a raw board score whose level dwarfs it; the level provably never
    /// reordered a branch (subtracting it is a bit-identical no-op at three
    /// different weights), so what remained was noise overriding the exact
    /// evaluator. Measured +1.00 / +0.75 / -0.50 pp on the three benchmark decks
    /// and **-30% wall clock**. `V15_LA_MODE=0` restores `v14` exactly; the
    /// count-conditioned opponent model (`V15_COUNT_SCORE_W`) and the
    /// First-Attacker equilibrium response (`V15_FA`) are kept as measured
    /// ablations, both default OFF.
    V15,
    /// AZALEA deck specialist. CLI name `azalea`.
    Azalea,
    /// ## EVALUATION TOOL — CHEATS. NOT A LEGAL BOT.
    /// CLI name `vbr`. v8's Main and mulligan with an omniscient live set.
    ///
    /// This reads the opponent's real board, hand and committed zone. It is a
    /// best-response instrument in the sense of Timbers et al., IJCAI 2022:
    /// a best response must see what it responds to, and cheating is what
    /// makes the result a lower bound instead of a guess.
    ///
    /// It exists because of a structural blind spot in the whole project.
    /// Every normal measurement is self-play, and a symmetric change cannot
    /// move a symmetric win rate off 50% — so none of them can see a defect
    /// BOTH seats share. `vbr` can win by exploiting a shared mistake, and
    /// the traces then name which decisions to encode. **Never wire this
    /// into a shipped policy**: a legal opponent has the same blind spot it
    /// does, and the whole result is worthless if it reaches a real game.
    Vbr,
    /// ## EVALUATION TOOL — CHEATS. NOT A LEGAL BOT.
    /// CLI name `vbr15`. `v15`'s Main and mulligan with `v15`'s live-set
    /// solver using `OppModel::omniscient`. Measures the exact hidden-info
    /// ceiling left in `v15`'s Live-set phase.
    Vbr15,
    /// **`v18` — policy-consistent realized-outcome rollout.** Same prior,
    /// gap, determinizations and prior weight as `v17`, but the rollout's first
    /// Main action uses the full `main_dag::choose_main_action`, its first
    /// pending Main choice uses `choice_eval::choose_main_choice_action`, the
    /// live set always uses `choose_live_set_v15`, and the terminal leaf prices
    /// realized successes / remaining deck depth / abilities that actually
    /// fired instead of the cheap `stage_cost_diff` proxy. `v17` is the
    /// single-variable ablation (`v18` with all continuations forced fast).
    V18,
    Neural,
    Random,
}

impl BotKind {
    /// THE name↔kind table (X10): single source for `ALL`, `parse`
    /// and `name` — previously three hand-synced copies that could
    /// drift independently. Row order is user-visible (help text
    /// joins `ALL`), so it matches the historical `ALL` order.
    /// Adding a variant = adding a row here (the round-trip pin in
    /// `bot_registry_tests` catches table-internal drift).
    const KINDS: &[(BotKind, &'static str)] = &[
        // B2: dead generations deleted (v1-v6, v7rollout, v9, v10, v12-v14,
        // v16, v15probe, v17, v19, conductor). Survivors keep historical order.
        (BotKind::V7, "v7"),
        (BotKind::V8, "v8"),
        (BotKind::V8Commit, "v8cg"),
        (BotKind::V11, "v11"),
        (BotKind::V15, "v15"),
        (BotKind::Azalea, "azalea"),
        (BotKind::Vbr, "vbr"),
        (BotKind::Vbr15, "vbr15"),
        (BotKind::V18, "v18"),
        (BotKind::Neural, "neural"),
        (BotKind::Random, "random"),
    ];

    /// All CLI names, for help text.
    pub const ALL: &'static [&'static str] = &{
        let mut names: [&'static str; Self::KINDS.len()] = [""; Self::KINDS.len()];
        let mut i = 0;
        while i < Self::KINDS.len() {
            names[i] = Self::KINDS[i].1;
            i += 1;
        }
        names
    };

    pub fn parse(s: &str) -> Self {
        // Catch-all preserved: unknown names parse as Random (the
        // arena validates against `ALL` first and errors there;
        // in-process callers have always relied on this fallback).
        Self::KINDS
            .iter()
            .find(|(_, n)| *n == s)
            .map(|(k, _)| *k)
            .unwrap_or(BotKind::Random)
    }

    pub fn name(self) -> &'static str {
        Self::KINDS
            .iter()
            .find(|(k, _)| *k == self)
            .map(|(_, n)| *n)
            .unwrap_or("random")
    }

    /// Main-phase (and any other action-phase) decision.
    /// (B2: the `v2_policy`/`plan` params died with v2/v3; the PROBE block
    /// died with `v8_main`.)
    pub fn choose_action(
        self,
        gs: &GameState,
        actions: &[Action],
        me: u8,
    ) -> Action {
        match self {
            BotKind::V7 => strategy_v7::choose_action(gs, actions, me),
            // Rung 1 shares v8's Main phase (= v7's Main). `Vbr` shares it
            // too and cheats only in the live set, so a measurement against
            // it stays a statement about the Main phase of whoever faces it.
            BotKind::V8 | BotKind::V8Commit | BotKind::Vbr => {
                strategy_v8::choose_action(gs, actions, me)
            }
            BotKind::V11 => super::solver::choose_action(gs, actions, me),
            BotKind::V15 | BotKind::Vbr15 => super::solver::choose_action_v15(gs, actions, me),
            BotKind::V18 => super::solver::pimc::choose_action_v18(gs, actions, me),
            BotKind::Azalea => strategy_azalea::choose_action(gs, actions, me),
            BotKind::Neural => actions.first().cloned().unwrap_or(Action {
                description: "pass".into(),
                description_ja: None,
                action_type: ActionType::Pass,
                parameters: None,
                selected: None,
            }),
            BotKind::Random => {
                // Deterministic harness random is handled by the caller; fall
                // back to the first action so this stays total.
                actions.first().cloned().unwrap_or_else(|| Action {
                    description: "pass".into(),
                    description_ja: None,
                    action_type: ActionType::Pass,
                    parameters: None,
                    selected: None,
                })
            }
        }
    }

    /// Live-card-set decision.
    pub fn choose_live_set(
        self,
        gs: &GameState,
        actions: &[Action],
        db: &CardDatabase,
    ) -> Action {
        match self {
            BotKind::V7 => strategy_v7::choose_live_set(gs, actions, db),
            BotKind::V8 => strategy_v8::choose_live_set(gs, actions, db),
            // The candidate: same bot, live set solved as the commitment
            // subgame's equilibrium. Single variable against `v8`.
            BotKind::V8Commit => super::v8_live::choose_live_set_v8_commit(gs, actions, db, 1.0),
            BotKind::V11 => {
                super::solver::choose_live_set(gs, actions, db)
            }
            BotKind::V15 => {
                super::solver::live_game::choose_live_set_v15(gs, actions, db)
            }
            BotKind::V18 => super::solver::pimc::choose_live_set_v18(gs, actions, db),
            // EVALUATION ONLY — `vbr` reads the opponent's real board, hand
            // and committed zone. A best response must see what it responds
            // to; that is also exactly why it must never ship into a real
            // seat. See the variant's doc.
            BotKind::Vbr => super::v8_live::choose_live_set_omniscient(gs, actions, db),
            BotKind::Vbr15 => super::solver::live_game::choose_live_set_vbr15(gs, actions, db),
            BotKind::Azalea => strategy_azalea::choose_live_set(gs, actions, db),
            BotKind::Neural => actions.first().cloned().unwrap_or(Action {
                description: "pass".into(),
                description_ja: None,
                action_type: ActionType::Pass,
                parameters: None,
                selected: None,
            }),
            BotKind::Random => actions
                .first()
                .cloned()
                .unwrap_or_else(|| crate::bot::evaluation::choose_live_set_action(gs, actions, db)),
        }
    }

    /// Mulligan decision.
    pub fn choose_mulligan(self, gs: &GameState, actions: &[Action], db: &CardDatabase) -> Action {
        match self {
            BotKind::Random => actions
                .iter()
                .find(|a| {
                    matches!(
                        a.action_type,
                        crate::game_setup::ActionType::ConfirmMulligan
                            | crate::game_setup::ActionType::SkipMulligan
                    )
                })
                .or_else(|| actions.first())
                .cloned()
                .unwrap_or_else(|| Action {
                    description: "skip".into(),
                    description_ja: None,
                    action_type: ActionType::SkipMulligan,
                    parameters: None,
                    selected: None,
                }),
            BotKind::V7 => strategy_v7::choose_mulligan(gs, actions, db),
            // `Vbr`'s doc says "v8's Main and mulligan", and v8's mulligan
            // IS v7's — spelling that out here keeps the dispatch honest.
            BotKind::V8 | BotKind::V8Commit | BotKind::Vbr => {
                strategy_v8::choose_mulligan(gs, actions, db)
            }
            // B2: v18's env-gated CRN mulligan arm (V17_MULL_CRN, default OFF)
            // is deleted with v17/v19; v18 takes the solver mulligan it fell
            // back to.
            BotKind::V11 | BotKind::V15 | BotKind::V18 | BotKind::Vbr15 => {
                super::solver::choose_mulligan(gs, actions, db)
            }
            BotKind::Neural => actions.first().cloned().unwrap_or(Action {
                description: "skip".into(),
                description_ja: None,
                action_type: ActionType::SkipMulligan,
                parameters: None,
                selected: None,
            }),
            BotKind::Azalea => strategy_azalea::choose_mulligan(gs, actions, db),
        }
    }

    /// Turn-order election (`Phase::ChooseFirstAttacker`) after winning RPS.
    ///
    /// Solver bots take **First Attacker** (see the A/B note in the body);
    /// other bots keep the doctrinal **Second Attacker** (S6: observe the
    /// First Attacker's face-down Live-Set count, Rule 8.2.2, before
    /// committing). Routing this through the bot registry fixes the
    /// historical `bot_arena` asymmetry where `decision_player` was stuck on P1
    /// (giving P1 Second Attacker 75% of the time and P2 only 25%).
    pub fn choose_first_attacker(self, _gs: &GameState, actions: &[Action]) -> Action {
        // Solver bots take FIRST attacker by default (shipped 2026-12-10).
        // The historical Second-Attacker doctrine (observe the First
        // Attacker's face-down count before committing) was never measured
        // in this harness; paired A/B `v15 vs v8` (400g/seat × 2 seeds ×
        // both seats on `ZF7R6`/`D5V7A`/`aqours_cup`, RPS-diluted) pooled
        // **+479/−412 discordant, p≈0.025** for First (ZF +40 net, D5 +27,
        // aqours 0) — tempo beats the information edge for the exact
        // solver, whose opponent model prices the hidden set either way.
        // `V15_OLD_SECOND_ATTACKER=1` restores the doctrinal Second.
        static OLD_SECOND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let old_second = *OLD_SECOND
            .get_or_init(|| crate::bot::solver::variant::env_flag("V15_OLD_SECOND_ATTACKER"));
        let want = match self {
            BotKind::Random => return actions.first().cloned().unwrap_or(Action {
                description: "choose_second_attacker".into(),
                description_ja: None,
                action_type: ActionType::ChooseSecondAttacker,
                parameters: None,
                selected: None,
            }),
            BotKind::V15 | BotKind::V18 if !old_second => {
                ActionType::ChooseFirstAttacker
            }
            // v8's Main and live decisions are now the solver's exact search
            // (strategy_v8), so the solver's measured rationale - tempo beats
            // the information edge - may transfer. That is an HYPOTHESIS to
            // measure, not a shipped change: the switch exists so the paired
            // A/B can decide it.
            BotKind::V8
                if crate::bot::solver::variant::env_flag("V8_GO_FIRST") =>
            {
                ActionType::ChooseFirstAttacker
            }
            _ => ActionType::ChooseSecondAttacker,
        };
        actions
            .iter()
            .find(|a| a.action_type == want)
            .or_else(|| actions.first())
            .cloned()
            .unwrap_or(Action {
                description: "choose_second_attacker".into(),
                description_ja: None,
                action_type: ActionType::ChooseSecondAttacker,
                parameters: None,
                selected: None,
            })
    }
}

/// Pick a league member for one game index by weight.
///
/// Deterministic in `(game, seed, seat)` so a run is reproducible and a
/// `--vs` comparison joins game-for-game: the same index always selects the
/// same member. Zero/negative/non-finite weights are never selected, and the
/// weights need not sum to 1 (they are normalized over the usable total).
/// Returns `None` when no member has a positive weight.
pub fn weighted_kind_pick(
    members: &[(BotKind, f64)],
    game: u32,
    seed: u32,
    seat_is_p1: bool,
) -> Option<BotKind> {
    let usable: Vec<(BotKind, f64)> = members
        .iter()
        .copied()
        .filter(|(_, w)| w.is_finite() && *w > 0.0)
        .collect();
    if usable.is_empty() {
        return None;
    }
    let total: f64 = usable.iter().map(|(_, w)| w).sum();
    let mut z = u64::from(game)
        ^ u64::from(seed).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ if seat_is_p1 { 0xA5A5_5A5A_A5A5_5A5A } else { 0 };
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    let u = (z as f64) / (u64::MAX as f64) * total;
    let mut acc = 0.0;
    for (kind, w) in &usable {
        acc += w;
        if u < acc {
            return Some(*kind);
        }
    }
    usable.last().map(|(k, _)| *k)
}
