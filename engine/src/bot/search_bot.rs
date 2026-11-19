//! Strategy bot v9 — improvement-ladder rung 2: the searched Main phase.
//!
//! ## What this bot is
//!
//! v9 is v8 with ONE component replaced: the Main phase. Everything else is
//! v8 verbatim — the outcome-model live set (`v8_live`), v7's mulligan, the
//! same fairness boundary (own hand/deck/stage/energy/waitroom plus the
//! opponent's PUBLIC zones; never the opponent's hand, deck, energy deck or
//! set contents — docs/BOT_STRATEGY.md §9). The registry wires the shared
//! arms as `V8 | V9` for exactly that reason: a `bot_arena v9 v8` measurement
//! is a statement about the Main phase and nothing else.
//!
//! ## Why the rung exists
//!
//! Search had never actually been wired into a production policy in this
//! project. `bot::ismcts` — the generic search — rolled out with the v1
//! heuristic and no ladder bot ever called it, so "ISMCTS doesn't do
//! anything" was literally true of the codebase. `v7_ismcts` fixed the
//! rollout and carried a determinized root search inside v7's own Main
//! phase, but that one is opt-in (`V7_ISMCTS=1`) and measured as a
//! regression at its budgets (pace -3 to -6pp under every configuration
//! tried; see the module's measured verdict table). The one dimension that
//! search never got a fair trial under is the ROLLOUT POLICY — every
//! measurement so far sampled the game with a v7-weights-derived greedy that
//! disagrees with v7's real live-set chooser about which board is better.
//! This rung is that trial: the same measured machinery, the same gates,
//! with the sampled games played by the v6 heuristic top to bottom
//! (`RolloutPolicy::V6`).
//!
//! ## What it reuses (and does not reinvent)
//!
//! - `v7_ismcts::sample_world` — the determinized worlds (fair sampling at
//!   true zone sizes, public zones preserved verbatim).
//! - `v7_ismcts::rollout_seed` — common random numbers: every candidate
//!   walks the SAME (world, sim) sequence, so the comparison is paired and
//!   the check's own randomness cancels in the difference.
//! - `v7_ismcts::search` — the whole driver: the balanced round-robin
//!   visit schedule, the prior in rollout units, the promote-only gate (the
//!   search may only re-rank among actions v7 already scored above its Pass
//!   baseline), and the paired evidence gate (a challenger must beat the
//!   incumbent by `min_z` paired standard errors before it overrides).
//! - `strategy_v7::score_actions` as the prior and `v7_main::pick_best` as
//!   the selection rule — v8's Main, byte for byte, when the search has
//!   nothing to say.
//!
//! ## Status: UNMEASURED — this is a rung under test, not a shipped policy
//!
//! Per the ladder doctrine (registry.rs), a rung ships only if it beats the
//! rung below it in a paired head-to-head. v8's number is **~56% against v7**
//! (234+214 of 800, both seats, seed 11, `5CP3Z idou`), so v9 has to beat
//! ~56%: `bot_arena v9 v8`. Until that run exists, nothing here is known to
//! help — the honest expectation from the v7_ismcts record is "no
//! difference", and a null result is a result.
//!
//! ## Status: the evidence gate was the bug (measured 2026-10-14)
//!
//! v9 was a large regression at its defaults — **40.6%** against v8 (325-475,
//! n=800, seed 22) — and, tellingly, a BIGGER search was monotonically worse
//! (38.3% at a 4x budget). That signature (bias, not variance) pointed at the
//! rollout, and the fix looked like it: give the sampled game v8's own
//! live-set chooser (`RolloutPolicy::V8Live`, `V9_ROLLOUT=v8live`). It changed
//! **nothing** — byte-identical override counts — because the real fault was
//! one layer up, in the EVIDENCE GATE.
//!
//! The gate let the search override v8 whenever the paired z cleared 1.0. But
//! the rollouts use common random numbers, so the paired samples of two
//! actions are frequently IDENTICAL; the variance of their difference is then
//! ~0 and z explodes. Measured directly: `z = 140000000.00` on a gain of
//! **0.049**, and 339 overrides in 60 games at a median gain of 0.049 — where
//! v8 pays 1000 for a success placement and ~50 for a good deploy. The search
//! was overriding on noise, and selecting by `z` alone ranked the challengers
//! the rollouts were LEAST sure about (a near-tie scores highest).
//!
//! The fix is `min_gain` (`V9_MINGAIN`, default 0.25 leaf units): a challenger
//! must beat v8's pick by a real margin, not just by an unbounded z. Measured
//! sweep, n=800, seed 22:
//!
//! | min_gain | v9 win rate vs v8 |
//! |----------|-------------------|
//! | 0 (old)  | 40.6%             |
//! | 0.10     | 50.3%             |
//! | 0.25     | 52.5%             |
//! | 0.50     | 51.5%             |
//! | 1.00     | 51.5%             |
//!
//! So the regression is gone and the search is now mildly positive — but it is
//! a **coin flip, not a rung**: across seeds 11/22/33 at min_gain 0.25 and the
//! default horizon it reads 51.4 / 52.5 / 47.4, averaging ~50.4%. That does
//! NOT clear the ~56% the ladder requires to ship, and `V9_HORIZON=4`, which
//! looked like a +1.5pp win on seed 11, failed to replicate (51.0% on seed 22,
//! 47.8% on seed 33 — seed noise). The honest state is: the search no longer
//! hurts, and it still does not know more than v8 at any budget tried.
//!
//! ## Status: `RolloutPolicy::NetLeaf` measured as a regression (2026-11-18)
//!
//! The one arm that was still untried was a LEARNED leaf: keep the v6 rollout
//! and the horizon, and score the leaf with the trained value head instead of
//! v7's `value()`. That is the AlphaZero split, and it is the answer to "look
//! at potential game states like a chess engine would".
//!
//! It loses. Paired, both seats, seeds 11/23/31, n = 2400 per pairing, zero
//! draws (`tools/netleaf_gate.sh`):
//!
//! | v9 leaf | vs v7 | vs v8 |
//! | --- | --- | --- |
//! | v7's `value()` (this file's default) | 53.3% | 48.1% |
//! | net value head (`V9_ROLLOUT=netleaf`) | 47.3% | 42.7% |
//!
//! The value head itself is fine on its own distribution — `tools/value_probe.py`
//! reads AUC 0.763 for V(s) predicting a win on `corpus_9.bin`. The problem is
//! that `V` was fitted to the returns of a policy that reaches 21.5% against
//! v7, so it answers "how good is this for a player who will go on to play like
//! the net", and the leaf asks about a player who will go on to play like v6.
//! A value function is a property of its policy; it does not transfer.
//!
//! Two things this measurement cost that are worth not repeating:
//!
//! - **`min_gain` is in leaf units and the leaves do not share a scale.** At
//!   the v7 default of 0.25 the net leaf produced 0 overrides in 81 decisions
//!   and the arm measured nothing. It now defaults per leaf (0.07 for the value
//!   head, its measured override median).
//! - **Truncating the rollout early is worse, not better.** A 16-tick cut
//!   measured 40-45% vs v8; the longer the rollouts run, the less the net's
//!   opinion matters. Both leaves now read the same horizon.
//!
//! `NetLeaf` stays as an opt-in arm (`V9_ROLLOUT=netleaf`, `V9_NET=<file>`)
//! because the next attempt reuses it unchanged: fit the value head on
//! positions from v8-vs-v6 games and re-run the same gate. Until that clears
//! 53.3% vs v7, this file's default leaf stays v7's.
//!
//! ## Budgets
//!
//! Deterministic on purpose (no wall-clock cap), same as v7_ismcts: two runs
//! of the same position always agree, and `V9_JOBS` only changes speed, never
//! the answer. Env knobs mirror the v7_ismcts names with a `V9_` prefix so a
//! sweep on this seat cannot disturb the v7 ablation numbers:
//! `V9_WORLDS`, `V9_SIMS`, `V9_VISITS`, `V9_HORIZON`, `V9_TICKS`,
//! `V9_TOPK`, `V9_K0`, `V9_SCALE`, `V9_MINZ`, `V9_JOBS`, `V9_OWN_POOL`,
//! `V9_TRACE` (per-move override log). Defaults start at the v7_ismcts
//! measured-default budget; the sweep moves them one at a time.

use crate::bot::strategy_v7;
use crate::bot::v7_ismcts::{self, Config, RolloutPolicy};
use crate::bot::v7_main;
use crate::game_setup::{Action, ActionType};
use crate::game_state::GameState;

/// v9's Main-phase (and any other action-phase) decision.
///
/// Shape: v8's static scores are the prior, the PIMC search may promote a
/// challenger over them, and v7's own selection rule makes the final pick.
/// Every failure path inside `v7_ismcts::search` (nothing to choose, a
/// proven win, non-finite scores, a non-Main phase, a pending loop protocol)
/// returns `None`, and this function then answers with v8's pick unchanged —
/// so v9 can only ever differ from v8 where rollouts actually spoke.
pub fn choose_action(gs: &GameState, actions: &[Action], me: u8) -> Action {
    if actions.len() <= 1 {
        return actions.first().cloned().unwrap_or_else(pass);
    }
    let static_scores = strategy_v7::score_actions(gs, actions, me);
    let scores = match v7_ismcts::search(gs, actions, me, &static_scores, &config()) {
        Some(refined) => refined,
        None => static_scores,
    };
    let best = v7_main::pick_best(gs, me, actions, &scores);
    actions.get(best).cloned().unwrap_or_else(pass)
}

fn pass() -> Action {
    Action {
        description: "pass".into(),
        description_ja: None,
        action_type: ActionType::Pass,
        parameters: None,
        selected: None,
    }
}

/// The v9 search configuration. Mirrors `v7_ismcts::Config`'s measured
/// defaults, with two deliberate differences:
///
/// - `enabled: true`. The seat IS the opt-in: `bot_arena v9 …` is the
///   experiment, so there is no process-wide switch to forget to set. The
///   v7 search stays env-gated because it lives inside a SHIPPED policy.
/// - `rollout: RolloutPolicy::V6` — the one variable this rung exists to
///   test. The sampled games are played by the v6 heuristic on both seats.
fn config() -> Config {
    let worlds = v7_ismcts::env_usize("V9_WORLDS", 3);
    let sims = v7_ismcts::env_usize("V9_SIMS", 5);
    let rollout = match std::env::var("V9_ROLLOUT").as_deref() {
        Ok("v8live") => RolloutPolicy::V8Live,
        Ok("v7main") => RolloutPolicy::V7Main,
        Ok("netleaf") => RolloutPolicy::NetLeaf,
        _ => RolloutPolicy::V6,
    };
    Config {
        enabled: true,
        worlds,
        sims,
        visits: v7_ismcts::env_usize("V9_VISITS", worlds * sims * 2),
        horizon: v7_ismcts::env_usize("V9_HORIZON", 3) as u8,
        ticks: v7_ismcts::env_usize("V9_TICKS", 90),
        top_k: v7_ismcts::env_usize("V9_TOPK", 8),
        k0: v7_ismcts::env_f64("V9_K0", 8.0),
        prior_scale: v7_ismcts::env_f64("V9_SCALE", 260.0),
        jobs: v7_ismcts::env_usize("V9_JOBS", v7_ismcts::default_jobs()),
        // Our own deck list is the fair prior for the opponent's hidden
        // cards — information a legal player has, and far tighter than the
        // database-wide anonymous pool.
        own_pool: std::env::var("V9_OWN_POOL").as_deref() != Ok("fair"),
        // Meaningless under `RolloutPolicy::V6`: v6's chooser executes every
        // candidate on a clone anyway, so there is no syntactic path to skip.
        exec_deploy: false,
        promote_only: true,
        // The v7 leaf (v7's own value read at the horizon, scaled by 1000)
        // measured better than the hand-rolled race leaf in the v7_ismcts
        // sweep — a success at exactly 1.0, an ordinary three-turn swing of
        // board around 0.15. Keep it: the leaf model stays the same one that
        // scores the root, and only WHEN it is applied changes.
        v7_leaf: true,
        min_z: v7_ismcts::env_f64("V9_MINZ", 1.0),
        // Minimum paired gain before the search may override v8's pick, in
        // LEAF units. Without this the search promoted every near-tie on a z
        // that exploded to infinity under common random numbers — the measured
        // cause of the regression. The units are the leaf's, so the default
        // follows the leaf: 0.25 for v7's eval (a quarter of one good deploy),
        // 0.07 for the value head (the median of its measured override
        // population). `V9_MINGAIN` overrides either.
        min_gain: v7_ismcts::env_min_gain(
            "V9_MINGAIN",
            match rollout {
                RolloutPolicy::NetLeaf => v7_ismcts::NET_LEAF_MIN_GAIN,
                _ => v7_ismcts::V7_LEAF_MIN_GAIN,
            },
        ),
        // The rollout policy. `v6` (default) plays the sampled game with the
        // v6 heuristic top to bottom; `v8live` keeps v6 for development but
        // scores the live set with v8's own outcome-model chooser, so the
        // sampled leaf is valued in the same currency the root acts on. That
        // mismatch is the diagnosed cause of the v9 regression (a bigger
        // search is monotonically worse — bias, not variance).
        rollout,
    }
}
