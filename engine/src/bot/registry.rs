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
//! `v7`/`v7plain`/`v7rollout` are kept as ablation seats for the ISMCTS
//! question (v7 with the search forced off, and the rollout policy played as
//! a real bot), and `vbr` is kept as the best-response EVALUATION TOOL —
//! it cheats by design and must never be wired into a shipped policy.

use crate::card::CardDatabase;
use crate::game_setup::{Action, ActionType};
use crate::game_state::GameState;

use super::{conductor, strategy, strategy_v2, strategy_v3, strategy_v4, strategy_v5, strategy_v6, strategy_v7, strategy_v8, strategy_azalea};

/// Every bot the arena can field. The string form is the CLI name.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BotKind {
    V1,
    V2,
    V3,
    V4,
    V5,
    V6,
    /// The heuristic dynasty's best Main phase + its own live set. The base
    /// of the ladder; `v8` must beat this to exist.
    V7,
    /// v7 with the ISMCTS refinement forced off — the ablation seat for a
    /// mirror `v7 vs v7plain`. Same build, same heuristics, one variable.
    V7Plain,
    /// The ISMCTS rollout policy played as a real bot. This is how you grade
    /// the thing a leaf is measured with, instead of assuming it is good.
    V7Rollout,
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
    /// **Ladder rung 2.** v8 with the Main phase replaced by an ISMCTS
    /// search (`search_bot`): PIMC over determinized rollouts with the v6
    /// heuristic as the rollout policy. The rung exists because search had
    /// never been wired into a production policy — the old `ismcts::search`
    /// rolled out with the v1 heuristic and no ladder bot called it, so
    /// "ISMCTS doesn't do anything" was literally true. See
    /// `docs/BOT_LADDER.md` for its measured record.
    V9,
    /// **Ladder candidate.** v8's Main and mulligan with the live set re-scored
    /// by an exact multivariate-hypergeometric own-pass DP instead of v8's
    /// 192-sample estimate. Everything else is v8, so `v10 vs v8` is a
    /// single-variable measurement. See `bot/v10_live_solver.rs`.
    ///
    /// Measured 2026-11-19: 54.2% vs v7, 49.7% vs v8. Did not clear the gate.
    V10,
    /// **Mathematical Solver (`v11`).** Exact 18-state outer Bellman DP,
    /// full `LiveStart` engine projection + exact hypergeometric pass DP, and
    /// unified ability choice evaluator (`docs/MATH_SOLVER_DESIGN.md`).
    V11,
    /// **Fair Determinized Multi-Turn Rollout Solver (`v12`).** PIMC with
    /// Common Random Numbers powered by fast `v11` rollouts over 2 full turns.
    V12,
    /// **Exact Next-Turn Live-Check Lookahead (`v13`).** `v11` with one change:
    /// the 2-turn lookahead prices the simulated next turn with the exact
    /// `live_solver` end-of-Main leaf (real next-turn pass probability and
    /// yell-score EV) instead of a scalar board proxy. Single variable vs `v11`.
    V13,
    /// **First-Principles Adversarial Live-Set Solver (`v14`).** `v11` with
    /// `v8_live` / `v8_residual` completely removed: exact Bellman live-burn
    /// starvation cost + exact hypergeometric junk-filtering draw credit +
    /// CFR+ adversarial sealed-bid equilibrium against rational opponent archetypes.
    V14,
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
    /// **ABLATION SEAT — measured negative, NOT a promoted rung.** `v15` with
    /// the next turn rolled by the same DAG value function as the current turn
    /// instead of the greedy stat-ranked playout. −2.75 pp over 1,200 games and
    /// ~6× slower than `v15`; kept re-runnable alongside `v13`.
    /// `V15_LA_MODE=2` reproduces `v15` exactly. See `MATH_SOLVER_DESIGN.md` §4.7.
    V16,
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
    /// ## DIAGNOSTIC CEILING PROBE (`v15probe`).
    /// `v15`'s Mulligan/Live-Set/Choice with full-game CRN terminal rollouts
    /// reranking `v15`'s top Main-phase candidates (`V15_PROBE_DETS`,
    /// `V15_PROBE_OMNISCIENT`). Measures how much Elo remains in Main-phase
    /// multi-turn planning.
    V15Probe,
    /// **Ladder candidate (`v17`).** `v15` with fast selective full-game CRN
    /// terminal rollouts on contested Main-phase actions (`V17_DETS`, `V17_GAP`,
    /// `V17_TOPK`, `V17_PRIOR_W`, `V17_LIVE_MODE`). Same Mulligan, Live-Set,
    /// and Choice evaluators as `v15` (single variable: Main phase).
    V17,
    /// **`v18` — policy-consistent realized-outcome rollout.** Same prior,
    /// gap, determinizations and prior weight as `v17`, but the rollout's first
    /// Main action uses the full `main_dag::choose_main_action`, its first
    /// pending Main choice uses `choice_eval::choose_main_choice_action`, the
    /// live set always uses `choose_live_set_v15`, and the terminal leaf prices
    /// realized successes / remaining deck depth / abilities that actually
    /// fired instead of the cheap `stage_cost_diff` proxy. `v17` is the
    /// single-variable ablation (`v18` with all continuations forced fast).
    V18,
    /// **`v19` — Exact Paired-CRN Adaptive Engine Search.** Unbiased candidate
    /// set (top-K + `UseAbility`/`Pass` rescue), multi-turn faithful `v15`
    /// engine playouts (`V19_FULL_MAIN`, `V19_FULL_CHOICE`, `V19_HORIZON`), and
    /// adaptive paired-CRN t-elimination (`V19_MIN_DETS`..`V19_MAX_DETS`, `V19_Z`).
    V19,
    Neural,
    Conductor,
    Random,
}

impl BotKind {
    /// All CLI names, for help text.
    pub const ALL: &'static [&'static str] = &[
        "v1",
        "v2",
        "v3",
        "v4",
        "v5",
        "v6",
        "v7",
        "v7plain",
        "v7rollout",
        "v8",
        "v8cg",
        "v9",
        "v10",
        "v11",
        "v12",
        "v13",
        "v14",
        "v15",
        "v16",
        "azalea",
        "vbr",
        "vbr15",
        "v15probe",
        "v17",
        "v18",
        "v19",
        "neural",
        "conductor",
        "random",
    ];

    pub fn parse(s: &str) -> Self {
        match s {
            "v1" => BotKind::V1,
            "v2" => BotKind::V2,
            "v3" => BotKind::V3,
            "v4" => BotKind::V4,
            "v5" => BotKind::V5,
            "v6" => BotKind::V6,
            "v7" => BotKind::V7,
            "v7plain" => BotKind::V7Plain,
            "v7rollout" => BotKind::V7Rollout,
            "v8" => BotKind::V8,
            "v8cg" => BotKind::V8Commit,
            "v9" => BotKind::V9,
            "v10" => BotKind::V10,
            "v11" => BotKind::V11,
            "v12" => BotKind::V12,
            "v13" => BotKind::V13,
            "v14" => BotKind::V14,
            "v15" => BotKind::V15,
            "v16" => BotKind::V16,
            "azalea" => BotKind::Azalea,
            "vbr" => BotKind::Vbr,
            "vbr15" => BotKind::Vbr15,
            "v15probe" => BotKind::V15Probe,
            "v17" => BotKind::V17,
            "v18" => BotKind::V18,
            "v19" => BotKind::V19,
            "neural" => BotKind::Neural,
            "conductor" => BotKind::Conductor,
            _ => BotKind::Random,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            BotKind::V1 => "v1",
            BotKind::V2 => "v2",
            BotKind::V3 => "v3",
            BotKind::V4 => "v4",
            BotKind::V5 => "v5",
            BotKind::V6 => "v6",
            BotKind::V7 => "v7",
            BotKind::V7Plain => "v7plain",
            BotKind::V7Rollout => "v7rollout",
            BotKind::V8 => "v8",
            BotKind::V8Commit => "v8cg",
            BotKind::V9 => "v9",
            BotKind::V10 => "v10",
            BotKind::V11 => "v11",
            BotKind::V12 => "v12",
            BotKind::V13 => "v13",
            BotKind::V14 => "v14",
            BotKind::V15 => "v15",
            BotKind::V16 => "v16",
            BotKind::Azalea => "azalea",
            BotKind::Vbr => "vbr",
            BotKind::Vbr15 => "vbr15",
            BotKind::V15Probe => "v15probe",
            BotKind::V17 => "v17",
            BotKind::V18 => "v18",
            BotKind::V19 => "v19",
            BotKind::Neural => "neural",
            BotKind::Conductor => "conductor",
            BotKind::Random => "random",
        }
    }

    /// Main-phase (and any other action-phase) decision.
    /// `v2_policy` / `plan` are only read by the generations that need them;
    /// every other bot ignores them, so the arena can pass shared values.
    pub fn choose_action(
        self,
        gs: &GameState,
        actions: &[Action],
        me: u8,
        v2_policy: &strategy_v2::V2Policy,
        plan: &strategy_v3::V3Plan,
    ) -> Action {
        let _ = v2_policy;
        // `PROBE=<bot>` runs this bot's Main-phase policy and the archived
        // two-ply `v8_main` on the same state and logs every disagreement.
        // It lives here rather than inside a strategy so it works for **any**
        // bot — the old per-strategy probe never fired for the shipping bot.
        //
        // Comparing the ladder's Main against `v8_main` is still useful: the
        // archived rewrite lost to v7's Main by ~10 points, and a divergence
        // log localises which decisions the two disagree on.
        //
        // UNTRACED by construction — an `eprintln!` in the policy path, and
        // `BOT_STRATEGY.md` section 8.4 records that logging changes outcomes.
        // It finds defects; it never reports numbers.
        static PROBE_BOT: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
        let probe_match = PROBE_BOT
            .get_or_init(|| std::env::var("PROBE").ok())
            .as_deref()
            == Some(self.name());
        if probe_match {
            if gs.current_phase == crate::types::Phase::Main && !gs.has_pending_choice() {
                let db = &gs.card_database;
                let ours = self.choose_action(gs, actions, me, v2_policy, plan);
                let theirs = super::v8_main::choose_action_v8(gs, actions, me);
                if ours.action_type != theirs.action_type
                    || ours.description != theirs.description
                {
                    eprintln!(
                        "PROBE t={} me={} bl={} cost={} h={} lives={} hand={} deck={} | \
                         opp: bl={} h={} | {}(main)={:?} v8main={:?}",
                        gs.turn_number,
                        me,
                        super::v8_model::active_blades(gs, me, db),
                        super::v8_model::stage_cost(gs, me, db),
                        super::v8_model::supply_hearts(gs, me, db),
                        super::v8_model::lives_in_hand(gs.seat_player(me), db),
                        gs.seat_player(me).hand.cards.len(),
                        gs.seat_player(me).main_deck.cards.len(),
                        super::v8_model::active_blades(gs, 1 - me, db),
                        super::v8_model::supply_hearts(gs, 1 - me, db),
                        self.name(),
                        ours.action_type,
                        theirs.action_type,
                    );
                }
            }
        }
        match self {
            BotKind::V1 => strategy::choose_action_heuristic(gs, actions, me),
            BotKind::V2 => strategy_v2::choose_action_heuristic_v2(gs, actions, me),
            BotKind::V3 => strategy_v3::choose_action_heuristic_v3(gs, actions, me, plan),
            BotKind::V4 => strategy_v4::choose_action(gs, actions, me),
            BotKind::V5 => strategy_v5::choose_action(gs, actions, me),
            BotKind::V6 => strategy_v6::choose_action(gs, actions, me),
            BotKind::V7 => strategy_v7::choose_action(gs, actions, me),
            BotKind::V7Plain => super::v7_main::choose_action_plain(gs, actions, me),
            BotKind::V7Rollout => super::v7_ismcts::choose_rollout_policy(gs, actions, me),
            // Rungs 1 and 2 share v8's Main phase as the INCUMBENT: v9's
            // search may only promote a move v8's own scorer already rates
            // above its Pass baseline, so v8 must answer with the same
            // chooser. `Vbr` shares it too — it is v8's Main (which is v7's
            // Main) and cheats in the live set and nowhere else, so an arena
            // measurement against it stays a statement about the Main phase
            // of whoever it faces.
            BotKind::V8 | BotKind::V8Commit | BotKind::Vbr | BotKind::V10 => {
                strategy_v8::choose_action(gs, actions, me)
            }
            BotKind::V9 => super::search_bot::choose_action(gs, actions, me),
            BotKind::V11 => super::solver::choose_action(gs, actions, me),
            BotKind::V14 => super::solver::choose_action_v14(gs, actions, me),
            BotKind::V15 | BotKind::Vbr15 => super::solver::choose_action_v15(gs, actions, me),
            BotKind::V15Probe => super::solver::pimc::choose_action_v15_probe(gs, actions, me),
            BotKind::V17 => super::solver::pimc::choose_action_v17(gs, actions, me),
            BotKind::V18 => super::solver::pimc::choose_action_v18(gs, actions, me),
            BotKind::V19 => super::solver::pimc::choose_action_v19(gs, actions, me),
            BotKind::V16 => super::solver::choose_action_v16(gs, actions, me),
            BotKind::V12 => super::solver::pimc::choose_action(gs, actions, me),
            BotKind::V13 => super::solver::choose_action_exact(gs, actions, me),
            BotKind::Azalea => strategy_azalea::choose_action(gs, actions, me),
            BotKind::Neural => actions.first().cloned().unwrap_or(Action {
                description: "pass".into(),
                description_ja: None,
                action_type: ActionType::Pass,
                parameters: None,
                selected: None,
            }),
            BotKind::Conductor => conductor::choose_main_conductor(gs, actions, me),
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
        v2_policy: &strategy_v2::V2Policy,
        plan: &strategy_v3::V3Plan,
    ) -> Action {
        match self {
            BotKind::V1 => strategy::choose_live_set_action(gs, actions, db),
            BotKind::V2 => strategy_v2::choose_live_set_action_v2(gs, actions, db, v2_policy),
            BotKind::V3 => strategy_v3::choose_live_set_action_v3(gs, actions, db, v2_policy, plan),
            BotKind::V4 => strategy_v4::choose_live_set(gs, actions, db),
            BotKind::V5 => strategy_v5::choose_live_set(gs, actions, db),
            BotKind::V6 => strategy_v6::choose_live_set(gs, actions, db),
            BotKind::V7 => strategy_v7::choose_live_set(gs, actions, db),
            BotKind::V7Plain => strategy_v7::choose_live_set(gs, actions, db),
            BotKind::V7Rollout => strategy_v7::choose_live_set(gs, actions, db),
            // The ladder's live set: rungs 1 and 2 share it by design, so a
            // rung-2 measurement is a statement about the Main phase alone.
            BotKind::V8 | BotKind::V9 => strategy_v8::choose_live_set(gs, actions, db),
            // The candidate: same bot, live set solved as the commitment
            // subgame's equilibrium. Single variable against `v8`.
            BotKind::V8Commit => super::v8_live::choose_live_set_v8_commit(gs, actions, db, 1.0),
            // The v10 candidate: same candidates and opponent model, exact
            // own-pass DP. Single variable against `v8`.
            BotKind::V10 => super::v10_live_solver::choose_live_set(gs, actions, db),
            BotKind::V11 | BotKind::V12 | BotKind::V13 => {
                super::solver::choose_live_set(gs, actions, db)
            }
            BotKind::V14 => super::solver::live_game::choose_live_set(gs, actions, db),
            BotKind::V15 | BotKind::V16 | BotKind::V15Probe | BotKind::V17 | BotKind::V19 => {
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
            BotKind::Conductor => conductor::choose_live_set_conductor(gs, actions, db),
            BotKind::Random => actions
                .first()
                .cloned()
                .unwrap_or_else(|| strategy::choose_live_set_action(gs, actions, db)),
        }
    }

    /// Mulligan decision.
    pub fn choose_mulligan(self, gs: &GameState, actions: &[Action], db: &CardDatabase) -> Action {
        match self {
            BotKind::V1 | BotKind::Random => actions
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
            BotKind::V2 => strategy_v2::choose_mulligan_action_v2(gs, actions, db),
            BotKind::V3 => strategy_v3::choose_mulligan_action_v3(gs, actions, db),
            BotKind::V4 => strategy_v4::choose_mulligan(gs, actions, db),
            BotKind::V5 => strategy_v5::choose_mulligan(gs, actions, db),
            BotKind::V6 => strategy_v6::choose_mulligan(gs, actions, db),
            BotKind::V7 => strategy_v7::choose_mulligan(gs, actions, db),
            BotKind::V7Plain => strategy_v7::choose_mulligan(gs, actions, db),
            BotKind::V7Rollout => strategy_v7::choose_mulligan(gs, actions, db),
            // Ladder rungs share the mulligan: rung 2 changes the Main phase
            // only, so its measurement is not confounded by the mulligan.
            // `Vbr`'s doc says "v8's Main and mulligan", and v8's mulligan
            // IS v7's — spelling that out here keeps the dispatch honest.
            BotKind::V8 | BotKind::V8Commit | BotKind::V9 | BotKind::Vbr | BotKind::V10 => {
                strategy_v8::choose_mulligan(gs, actions, db)
            }
            BotKind::V11 | BotKind::V12 | BotKind::V13 | BotKind::V14 | BotKind::V15
            | BotKind::V16 | BotKind::Vbr15 | BotKind::V15Probe => {
                super::solver::choose_mulligan(gs, actions, db)
            }
            BotKind::V17 | BotKind::V18 | BotKind::V19 => {
                if super::solver::variant::env_once!(
                    bool,
                    super::solver::variant::env_flag("V17_MULL_CRN")
                ) {
                    let me = gs
                        .mulligan_owner_index()
                        .map(|i| i as u8)
                        .unwrap_or_else(|| gs.active_player_index());
                    let mask = super::solver::pimc::choose_mulligan_mask_crn(gs, me, db);
                    super::solver::mulligan::emit_mulligan_mask(actions, mask)
                } else {
                    super::solver::choose_mulligan(gs, actions, db)
                }
            }
            BotKind::Neural => actions.first().cloned().unwrap_or(Action {
                description: "skip".into(),
                description_ja: None,
                action_type: ActionType::SkipMulligan,
                parameters: None,
                selected: None,
            }),
            BotKind::Conductor => strategy_v4::choose_mulligan(gs, actions, db),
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
            BotKind::V14 | BotKind::V15 | BotKind::V18 | BotKind::V19 if !old_second => {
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
