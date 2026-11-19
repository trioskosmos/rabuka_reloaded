//! v7 ISMCTS — determinized root search that prices an action by PLAYING IT
//! OUT instead of by a one-ply feature delta.
//!
//! # Why this exists
//!
//! `v7_main::Search::complete` is a *chain* search: it re-enters our own
//! pending choice up to depth 8 under a 64-node budget, then reads a static
//! feature vector. It is a good one-ply-plus model, and it is still blind to
//! the only thing that decides this game: the live check. Nothing in it ever
//! answers "if I play this member, do I actually place a life next turn, and
//! do they?" — the eval prices hearts, blades, ammo, energy and stage-cost
//! growth, which are proxies for that question, not the question.
//!
//! `bot::ismcts` already had the right shape (determinize, roll out, average)
//! but was never reachable from v7: it is wired only into the generic `Bot` in
//! `bot/mod.rs`, it uses a *blind* rollout policy (`pick_rollout_action` ->
//! `strategy::choose_action_heuristic`, the weakest generation) on both
//! sides, and its leaf value is a bare success-zone delta normalized by
//! elapsed turns. Self-play value under a weak policy measures the policy's
//! skill, not the move.
//!
//! # What this module does instead
//!
//! 1. **Determinize honestly.** Opponent hidden zones (hand, main deck,
//!    energy deck, and an unset live-card zone) are replaced by a fair
//!    sample at their true sizes; every public zone, every modifier, the
//!    pending choice and the ability queue are preserved from the true state.
//!    The prior for that sample is *our own deck list* by default
//!    (`V7_ISMCTS_OPP_POOL=fair` restores the anonymous database-wide pool).
//!    Our own deck list is information a fair player has, and it is a far
//!    tighter prior than "any card in the database".
//!
//! 2. **Roll out with a good policy on BOTH sides.** One policy, derived
//!    from v7's own `value()` weights, so the sampled game is representative
//!    self-play. Member deploys and energy plays are scored *syntactically*
//!    (no engine round-trip); everything else is executed on a clone and
//!    scored with v7's `value()` delta. `V7_ISMCTS_EXEC_DEPLOY=1` executes
//!    deploys too — higher fidelity, several times the cost.
//!
//! 3. **Leaf on game value, not on features.** A win is +1, a loss -1, a draw
//!    0, and an unfinished rollout is scored on the actual race: success-zone
//!    lead, lives still in hand (the term determinization exists to produce —
//!    v7's static eval cannot see the opponent's hand at all), active blades,
//!    and stage-cost development. Every term is normalized so a win and a good
//!    position live on one scale.
//!
//! 4. **Never trust a thin sample.** The v7 static score enters as a prior in
//!    the same [-1, 1] units with `V7_ISMCTS_K0` pseudo-visits:
//!    `Q = (Σv + k0·prior) / (n + k0)`. An action the rollouts have barely
//!    seen cannot outrank the static eval, so the search can only *promote* a
//!    move v7 already considers reasonable. The failure mode is "v7 as
//!    before", not "noise".
//!
//! 5. **Spend the machine.** Round one prices EVERY candidate at once:
//!    an action with no visits has infinite UCB, so without this pass the
//!    policy silently freezes at the prior and never tests anything. Later
//!    rounds run a PUCT-selected batch of rollouts in parallel across
//!    `V7_ISMCTS_JOBS` threads. The engine RNG is thread-local, so each
//!    worker seeds itself from `(action, world, sim)` and results are
//!    aggregated by index: the search is bit-for-bit reproducible regardless
//!    of thread count or scheduling, which is what the arena's paired `--vs`
//!    statistics and the snapshot round-trip both depend on.
//!
//! # Budgets
//!
//! Deterministic on purpose — there is no wall-clock cap, so two runs of the
//! same position always agree. `V7_ISMCTS_JOBS` only changes how fast the
//! search runs, never the answer. Cost knobs: `V7_ISMCTS_WORLDS`,
//! `V7_ISMCTS_SIMS`, `V7_ISMCTS_VISITS`, `V7_ISMCTS_HORIZON`,
//! `V7_ISMCTS_TICKS`, `V7_ISMCTS_TOPK`.
//!
//! # Measured verdict: do not ship this on
//!
//! Paired mirror against `v7plain` (the `bot_arena v7 v7plain` ablation seat,
//! identical deals joined on engine seed, exact McNemar):
//!
//! | setting                        | pace P1 | McNemar p | verdict |
//! |--------------------------------|---------|-----------|---------|
//! | baseline `v7plain`             | 0.4383  | —         | —       |
//! | worlds3 sims5, race leaf, h3   | 0.4070  | 0.045     | regression |
//! | k0=16                          | 0.4102  | 0.089     | no diff |
//! | k0=4                           | 0.3981  | 0.004     | regression |
//! | sims=9 worlds=4                | 0.4076  | 0.069     | no diff |
//! | horizon 2                      | 0.4015  | 0.005     | regression |
//! | horizon 4                      | 0.4133  | 0.089     | no diff |
//! | exec_deploy                    | 0.4142  | 0.219     | no diff |
//! | opp_pool=fair                  | 0.4090  | ~0.1      | no diff |
//! | v7 leaf                        | 0.4108  | 0.114     | no diff |
//! | v7 leaf, min_z=1.0, paired     | 0.4086  | 0.003     | regression |
//! | v7 leaf, min_z=2.0, paired     | 0.4111  | 0.016     | regression |
//!
//! "pace" is placements per live phase, the metric that decides this game. It
//! falls 3-6pp under every configuration, and it falls even when the search
//! is only allowed to overrule v7 on a two-sigma PAIRED advantage — which is
//! the point. The per-move trace shows the overrides are not coin flips. They
//! are overwhelmingly re-placements of the same card into a different stage
//! area, chosen on tight, consistently positive paired differences (z up to
//! 13.7). The search is confidently wrong, and confidence is not the
//! deficiency.
//
//! Why: v7's `choose_live_set_experiment` scores a board with an exact
//! 256-sample pass model over the real zones. Inside a rollout that model is
//! still running, but the main-phase moves leading up to it are a synthetic
//! greedy policy, and the leaf is read three turns later. The rollout's
//! opinion about which board is better therefore comes from a game the real
//! v7 would never play, and it disagrees with the chooser that actually
//! scores. More rollouts tighten the estimate of the wrong thing.
//!
//! So the search is opt-in (`V7_ISMCTS=1`) and the parts worth keeping — the
//! determinized worlds, common-random-number paired rollouts, the parallel
//! batch runner, the paired significance test, the promote-only gate, and the
//! per-move trace — stay in place for the next attempt. What a real attempt
//! needs is a rollout policy that is v7 itself, including its live-set
//! chooser at every node, and a horizon long enough that games actually
//! finish. That is far too slow to afford per action tick, which is probably
//! the finding worth keeping.

use crate::bot::determinization::DeterminizationSampler;
use crate::bot::neural::PolicyNet;
use crate::bot::observation::PublicObservation;
use crate::core::constants::CountCast;
use crate::bot::strategy_v4::lives_in_hand;
use crate::bot::v7_main;
use crate::card::{CardDatabase, CardType};
use crate::game_setup::{self, Action, ActionType, ActionParameters};
use crate::game_state::{GameResult, GameState, Phase};
use crate::rng::Lcg;

/// v7's own terminal-win score. An action that reaches it short-circuits the
/// search: no rollout can be worth more than a proven win.
const TERMINAL_WIN: f64 = 10_000.0;

/// Search parameters. Every field is env-overridable for ablation.
#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub enabled: bool,
    pub worlds: usize,
    pub sims: usize,
    pub visits: usize,
    pub horizon: u8,
    pub ticks: usize,
    pub top_k: usize,
    pub k0: f64,
    pub prior_scale: f64,
    pub jobs: usize,
    pub own_pool: bool,
    pub exec_deploy: bool,
    pub promote_only: bool,
    pub v7_leaf: bool,
    pub min_z: f64,
    /// Minimum paired gain (in v7 leaf-value units) a challenger must beat the
    /// incumbent by before the search may override, on top of `min_z`.
    ///
    /// `min_z` alone is not enough and the omission was expensive. Under
    /// common random numbers the paired samples are frequently IDENTICAL
    /// (the trace shows `paired_spread` containing 0.0), so the variance of
    /// the difference is ~0 and z blows up: measured `z = 140000000.00` on a
    /// gain of 0.05. Gating on z alone therefore promotes every near-tie,
    /// and the search became v7 plus a coin flip — 339 overrides in 60 games,
    /// median gain **0.049**, where v7 pays 1000 for a success placement and
    /// ~50 for a good deploy. More search made it monotonically worse
    /// (43.4% at defaults, 38.3% at a 4x budget) because more search bought
    /// more overrides, not better ones.
    ///
    /// The threshold is in leaf units because that is the unit the gain is
    /// measured in: v7's own `value()` delta, where a placement is 1000 and a
    /// solid deploy is ~50. A gain below ~0.25 is a fraction of one deploy's
    /// worth — indistinguishable from the check-flicker the trace is full of
    /// — so the default refuses it. The bar is env-tunable (`V7_ISMCTS_MINGAIN`
    /// / `V9_MINGAIN`) because where it should sit is a measurement, not an
    /// argument.
    pub min_gain: f64,
    /// Which policy plays the determinized worlds out. The root search is
    /// identical for both; only the rollout differs — and the rollout is what
    /// a leaf value is defined over, so a search is only as good as the
    /// policy it samples.
    pub rollout: RolloutPolicy,
}

/// Which policy plays out a determinized world.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RolloutPolicy {
    /// v7's own development weights: member deploys and energy plays scored
    /// syntactically where the value is visible in the action's parameters,
    /// everything else executed on a clone and priced by v7's `value()`
    /// delta. The configuration this module was measured under.
    V7Weights,
    /// The v6 heuristic top to bottom — `strategy_v6::choose_action_v6`
    /// makes every decision in the sampled game, live set included. The
    /// `search_bot` (ladder rung 2 / `v9`) configuration: "PIMC over
    /// determinized rollouts with the v6 heuristic as the rollout policy".
    V6,
    /// The v6 heuristic for development, but v8's OUTCOME-MODEL live-set
    /// chooser for the live phase — on both seats.
    ///
    /// This exists because `V6` and the root disagree about which board is
    /// better, and the disagreement is the whole story of v9's regression.
    /// The root prior is v7's Main; v7's Main is built on v7's live-set
    /// chooser; but a `V6` rollout prices the future with v6's live-set
    /// chooser, which scores those same boards differently. The rollout then
    /// returns a leaf value in a different currency from the one the root
    /// acts on, and the search promotes the wrong actions. Measured: v9 at
    /// defaults loses 43.4%, and a BIGGER search is monotonically worse
    /// (38.3% at worlds=6 sims=10) — the signature of a rollout whose
    /// ordering is wrong rather than merely noisy, since variance averages
    /// out and bias does not.
    ///
    /// With `V8Live` the sampled game judges live sets the same way the live
    /// set it is being compared against was chosen: the leaf model and the
    /// root model finally speak the same language. Development stays on v6
    /// because that half of the rollout is not what the root is asking about
    /// — only the live set is.
    V8Live,
    /// The strongest same-model rollout: v7's OWN development policy
    /// (`strategy_v7::choose_action`) for Main, and v8's live-set chooser.
    ///
    /// `V8Live` reconciled only the live set; development stayed v6, and v8's
    /// Main is v7's, not v6's. `Both` makes the sampled game judge BOTH halves
    /// the way the root does — the leaf and the root finally use one model
    /// end to end. It is the expensive arm (v7's Main does a two-ply lookahead
    /// per decision) and exists to answer whether the residual wash of `V8Live`
    /// is the development half still speaking v6.
    V7Main,
    /// Score the leaf at the same horizon as every other arm, but with the
    /// trained value head (`PolicyNet::evaluate_state_value`) instead of v7's
    /// eval. Same position, same rollout, different model — that is the whole
    /// variable, and it is the AlphaZero split: the policy supplies priors, the
    /// value supplies the leaf, the search does the work.
    ///
    /// The development half stays v6, identical to `V6`, so `v9` vs
    /// `V9_ROLLOUT=netleaf` is a one-variable comparison of the leaf alone.
    ///
    /// Requires `V9_NET` (or `V7_ISMCTS_NET`) to point at a weights file. With
    /// no file, no net, or a non-finite value, the arm falls back to the v7
    /// leaf — a missing checkpoint degrades to the previous behaviour rather
    /// than to noise.
    ///
    /// **Measured: this arm LOSES to the v7 leaf.** 47.3% vs v7 and 42.7% vs
    /// v8, against 53.3% / 48.1% for the v7 leaf, paired, both seats, seeds
    /// 11/23/31, n = 2400 per pairing. The value head is sound on its own
    /// distribution (AUC 0.763, `tools/value_probe.py`) — but it was fitted to
    /// the returns of a policy that reaches 21.5% against v7, so it answers
    /// "good for a player who will play like the net", and the leaf asks about
    /// a player who will play like v6. A value function is a property of its
    /// policy. Kept opt-in for the retry: fit the head on v8-vs-v6 positions
    /// and re-run the same gate. See `ai_design/bot_v10_structured_selfplay.md`
    /// §10.
    NetLeaf,
}

pub(crate) fn env_usize(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|value: &usize| *value > 0)
        .unwrap_or(default)
}

pub(crate) fn env_f64(name: &str, default: f64) -> f64 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|value: &f64| value.is_finite() && *value > 0.0)
        .unwrap_or(default)
}

/// The evidence gate's minimum paired gain, read from the environment.
///
/// Unlike `env_f64` this must accept **0.0** (which disables the gate, for
/// reproducing the pre-fix behaviour) and rejects only non-finite or negative
/// values. The default is passed in because the gate is expressed in LEAF
/// UNITS and the leaves do not share a scale; see `NET_LEAF_MIN_GAIN`.
pub(crate) fn env_min_gain(name: &str, default: f64) -> f64 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|value: &f64| value.is_finite() && *value >= 0.0)
        .unwrap_or(default)
}

/// Default gate for the v7 leaf: a quarter of one good deploy. Measured — the
/// override population sat below it, and the whole point is to refuse the
/// near-ties that z alone could not.
pub(crate) const V7_LEAF_MIN_GAIN: f64 = 0.25;

/// Default gate for `RolloutPolicy::NetLeaf`, in the VALUE HEAD's units.
///
/// The v7 leaf pays 1000 for a placement, so its unit is ~1/1000 of a life and
/// 0.25 is a quarter of one. The net emits `tanh`, so a placement is not worth
/// 1.0 and the same threshold is not the same bar: measured over 38 overrides
/// in 10 games (`V9_MINGAIN=0`, seed 11), the paired gain distribution under
/// `NetLeaf` is min 0.006 / p25 0.036 / median 0.068 / p75 0.092 / max 0.296.
///
/// Reusing 0.25 here is what made the first `NetLeaf` measurement inert — 0
/// overrides in 81 decisions, i.e. the search never spoke and v9 stayed
/// byte-identical to v8. 0.07 sits at that distribution's median: the gate
/// refuses the bottom half of the challengers and lets the top half through.
pub(crate) const NET_LEAF_MIN_GAIN: f64 = 0.07;

#[cfg(not(feature = "no_std"))]
pub(crate) fn default_jobs() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get().saturating_sub(1).clamp(1, 8))
        .unwrap_or(1)
}

#[cfg(feature = "no_std")]
fn default_jobs() -> usize {
    1
}

impl Config {
    pub fn from_env() -> Self {
        // OPT-IN, and deliberately so.
        //
        // Measured against `v7plain` in a mirror with a paired McNemar test on
        // 2000 identical deals, the search is a consistent REGRESSION at every
        // setting tried (nine configurations in the first sweep, five in the
        // second): pace -3 to -6pp, McNemar p as low as 0.003, and the loss
        // survives an evidence gate that only lets a challenger through on a
        // two-sigma paired advantage. Because the overrides are consistently
        // wrong rather than merely noisy, more samples would not fix it — the
        // rollout policy disagrees with v7's real live-set chooser about which
        // board is better, and v7's chooser is the one that scores.
        //
        // So the infrastructure stays (it is the thing worth keeping: the
        // determinized worlds, common-random-number rollouts, parallel
        // batches, the paired test and the per-move trace) and the search
        // itself is opt-in. `V7_ISMCTS=1` turns it on. `v7plain` forces it off.
        let enabled = match std::env::var("V7_ISMCTS") {
            Ok(value) => value != "0",
            Err(_) => false,
        };
        let worlds = env_usize("V7_ISMCTS_WORLDS", 3);
        let sims = env_usize("V7_ISMCTS_SIMS", 5);
        let rollout = match std::env::var("V7_ISMCTS_ROLLOUT").as_deref() {
            Ok("v6") => RolloutPolicy::V6,
            Ok("v8live") => RolloutPolicy::V8Live,
            Ok("v7main") => RolloutPolicy::V7Main,
            Ok("netleaf") => RolloutPolicy::NetLeaf,
            _ => RolloutPolicy::V7Weights,
        };
        Self {
            enabled,
            worlds,
            sims,
            visits: env_usize("V7_ISMCTS_VISITS", worlds * sims * 2),
            horizon: env_usize("V7_ISMCTS_HORIZON", 3).u8_count(),
            ticks: env_usize("V7_ISMCTS_TICKS", 90),
            top_k: env_usize("V7_ISMCTS_TOPK", 8),
            k0: env_f64("V7_ISMCTS_K0", 8.0),
            prior_scale: env_f64("V7_ISMCTS_SCALE", 260.0),
            // The v7 leaf keeps the model that already judges a move (v7's own
            // tuned eval) and only moves WHEN it is applied, three turns later
            // with both sides played out. The hand-rolled `game_value` is a
            // coarser restatement of the same axes and measured worse.
            v7_leaf: std::env::var("V7_ISMCTS_LEAF").as_deref() != Ok("race"),
            jobs: env_usize("V7_ISMCTS_JOBS", default_jobs()),
            own_pool: std::env::var("V7_ISMCTS_OPP_POOL").as_deref() != Ok("fair"),
            exec_deploy: std::env::var_os("V7_ISMCTS_EXEC_DEPLOY").is_some(),
            promote_only: std::env::var("V7_ISMCTS_PROMOTE").as_deref() != Ok("any"),
            // How many paired standard errors a challenger must beat v7's own
            // pick by before the search is allowed to overrule it. 1.0 fires
            // on the stronger half of the evidence; 1.96 is the conventional
            // 95% bar. At the default budget of 4-5 paired samples almost
            // nothing clears either, which is the correct answer at that
            // budget — the point is to concentrate overrides where they are
            // real, not to force one every move.
            min_z: env_f64("V7_ISMCTS_MINZ", 1.0),
            // The gate is in leaf units and the two leaves do not share a
            // scale, so the default follows the leaf. Using the v7 default for
            // `NetLeaf` is what made its first measurement inert (0 overrides
            // in 81 decisions); see `NET_LEAF_MIN_GAIN`.
            min_gain: env_min_gain(
                "V7_ISMCTS_MINGAIN",
                match rollout {
                    RolloutPolicy::NetLeaf => NET_LEAF_MIN_GAIN,
                    _ => V7_LEAF_MIN_GAIN,
                },
            ),
            rollout,
        }
    }
}

/// Restores the engine RNG on drop. The search and every rollout it spawns
/// reseed deliberately; the caller's stream must survive it.
struct RngGuard(u32);

impl Drop for RngGuard {
    fn drop(&mut self) {
        crate::rng::restore(self.0);
    }
}

/// SplitMix64 finalizer: a bijection on 64 bits with good avalanche, so
/// adjacent `(action, world, sim)` triples land far apart in seed space.
fn mix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Common random numbers: a rollout's engine seed depends on its (world, sim)
/// slot and NOT on which root action is being tested.
///
/// This is the difference between a search that works and one that samples
/// noise. Two different actions play out in the same determinization with the
/// same shuffle and the same yell order, so the variance they share — the
/// overwhelming majority of it — cancels in the comparison, and what is left
/// is the difference the root action actually made. Seeding per action
/// instead makes every pair of actions an independent sample, and the argmax
/// of six such means is the winner's curse, not a decision.
pub fn rollout_seed(world: usize, sim: usize) -> u32 {
    let key = (world as u64) << 26 | (sim as u64);
    (mix64(0x7637_15A7_C713_0000 ^ key) % u64::from(u32::MAX)).u32_count()
}

/// Own deck list as card numbers — the fair prior for the opponent's hidden
/// cards. Everything here comes from our own visible zones.
fn own_visible_pool(gs: &GameState, me: u8) -> Vec<String> {
    let p = gs.seat_player(me);
    p.hand
        .cards
        .iter()
        .chain(p.stage.stage.iter())
        .chain(p.stage.under_cards.iter().flatten())
        .chain(p.waitroom.cards.iter())
        .chain(p.success_live_card_zone.cards.iter())
        .chain(p.live_card_zone.cards.iter())
        .chain(p.main_deck.cards.iter())
        .filter_map(|&cid| gs.card_database.get_card(cid))
        .filter(|card| card.card_type != CardType::Energy)
        .map(|card| card.card_no.to_string())
        .collect()
}

/// One determinized world: the true state with our deck order shuffled and
/// the opponent's hidden zones replaced by a fair sample.
pub fn sample_world(gs: &GameState, me: u8, cfg: &Config, index: usize) -> GameState {
    let pool = if cfg.own_pool {
        own_visible_pool(gs, me)
    } else {
        Vec::new()
    };
    // The sampler's shuffles run on the engine's thread-local RNG, so pin it
    // per world: a world must not depend on how many rollouts ran before it.
    crate::rng::seed(
        (mix64(0x51A7_0000_0000_0000 ^ index.u64_count())).u32_count(),
    );
    let observation = PublicObservation::from_state(gs, me);
    let sampler = DeterminizationSampler::with_policy(
        crate::Arc::clone(&gs.card_database),
        &[],
        if cfg.own_pool { Some(&pool[..]) } else { None },
    );
    let sampled = sampler.sample(&observation);
    let sampled_opp = sampled.seat_player(1 - me);

    let mut sim = gs.clone();
    let (own, opp) = if me == 0 {
        (&mut sim.player1, &mut sim.player2)
    } else {
        (&mut sim.player2, &mut sim.player1)
    };
    let mut deck_rng = Lcg::new(mix64(0xDE0C_0000_0000_0000 ^ index as u64));
    for i in (1..own.main_deck.cards.len()).rev() {
        own.main_deck.cards.swap(i, deck_rng.range(i + 1));
    }
    for i in (1..own.energy_deck.cards.len()).rev() {
        own.energy_deck.cards.swap(i, deck_rng.range(i + 1));
    }

    // Preserve the true zone SIZES (deck and hand counts are public) and
    // resample only their contents.
    let hand_size = opp.hand.cards.len();
    let deck_size = opp.main_deck.cards.len();
    let energy_size = opp.energy_deck.cards.len();
    opp.hand.cards = sampled_opp.hand.cards.clone();
    opp.main_deck.cards = sampled_opp.main_deck.cards.clone();
    opp.energy_deck.cards = sampled_opp.energy_deck.cards.clone();
    opp.hand.cards.resize(hand_size, -1);
    opp.main_deck.cards.resize(deck_size, -1);
    opp.energy_deck.cards.resize(energy_size, -1);

    // A committed live-card zone is public and survives verbatim; an unset
    // one is genuinely unknown, so it takes the sample.
    if matches!(
        gs.current_phase,
        Phase::Main | Phase::LiveCardSetFirstAttacker | Phase::LiveCardSetSecondAttacker
    ) {
        let zone_size = opp.live_card_zone.cards.len();
        if zone_size > 0 {
            let mut zone = sampled_opp.live_card_zone.cards.clone();
            zone.resize(zone_size, -1);
            opp.live_card_zone.cards = zone;
        }
    }
    // Before the opponent has performed, the resolution of their last live is
    // not ours to see.
    if !gs.opponent_has_performed(me as usize) {
        opp.last_resolution_cards.clear();
    }
    sim
}

/// Bound the bookkeeping a speculative game accumulates. The engine's Rule
/// 12-1 history is a full state hash per action plus an O(n) scan; a 90-tick
/// rollout would pay for a repetition check that can never fire in a game we
/// are about to throw away.
fn compact(gs: &mut GameState) {
    gs.debug_trace.clear();
    if gs.rule_log.len() > 96 {
        gs.rule_log.drain(0..gs.rule_log.len() - 96);
    }
    if gs.structured_log.len() > 96 {
        gs.structured_log.drain(0..gs.structured_log.len() - 96);
    }
    gs.game_state_history.clear();
}

/// Which seat is being asked to act right now. `active_player_index` answers
/// that for phases that require a decision; during a pending ability choice
/// the queue's stamp is the authority.
fn acting_seat(gs: &GameState) -> u8 {
    if gs.has_pending_choice() {
        if let Some(id) = gs.get_pending_choice_player_id() {
            return match id.as_str() {
                "player1" | "p1" => 0,
                "player2" | "p2" => 1,
                _ => gs.active_player_index(),
            };
        }
    }
    gs.active_player_index()
}

fn stage_cost(p: &crate::player::Player, db: &CardDatabase) -> i32 {
    p.stage
        .stage
        .iter()
        .filter(|&&cid| cid >= 0)
        .filter_map(|&cid| db.get_card(cid).and_then(|card| card.cost))
        .map(i32::from)
        .sum()
}

/// Leaf value in [-1, 1]. Terminal outcomes are exact; an unfinished rollout
/// is scored on the race that decides the game.
pub fn game_value(gs: &GameState, me: u8) -> f64 {
    match gs.game_result {
        GameResult::FirstAttackerWins => {
            if gs.player1.is_first_attacker == (me == 0) {
                1.0
            } else {
                -1.0
            }
        }
        GameResult::SecondAttackerWins => {
            if gs.player1.is_first_attacker == (me == 0) {
                -1.0
            } else {
                1.0
            }
        }
        GameResult::Draw => 0.0,
        GameResult::Ongoing => {
            let (my, opp) = gs.seated_pair(me);
            let db = &gs.card_database;
            let lead =
                my.success_live_card_zone.cards.len() as f64 - opp.success_live_card_zone.cards.len() as f64;
            // Conversion capacity — and the term determinization exists to
            // produce, since v7's static eval cannot see the opponent's hand
            // at all. A life in hand is only an ASSET if the board could pass
            // it: counting raw lives rewards passing, because passing draws a
            // card that might be a life while costing nothing the board can
            // see. So the contested value is placed lives (which need hearts
            // the board actually has) and the rest is worth a fraction.
            let my_covered = crate::bot::strategy_v7::passable_count_buffed(gs, me, db) as f64;
            let opp_covered = crate::bot::strategy_v7::passable_count_buffed(gs, 1 - me, db) as f64;
            let my_lives = lives_in_hand(my, db) as f64;
            let opp_lives = lives_in_hand(opp, db) as f64;
            let capacity = 0.24 * (my_covered - opp_covered) / 3.0
                + 0.06 * (my_lives - opp_lives) / 3.0;
            let my_blades = my.stage.total_blades(
                db,
                &gs.mods.blade_modifiers,
                &gs.mods.orientation_modifiers,
                false,
            ) as f64;
            let opp_blades = opp.stage.total_blades(
                db,
                &gs.mods.blade_modifiers,
                &gs.mods.orientation_modifiers,
                false,
            ) as f64;
            let my_cost = stage_cost(my, db) as f64;
            let opp_cost = stage_cost(opp, db) as f64;
            (lead / 3.0
                + capacity
                + 0.18 * ((my_blades - opp_blades) / 4.0).tanh()
                + 0.10 * ((my_cost - opp_cost) / 20.0).tanh())
                .clamp(-1.0, 1.0)
        }
    }
}

/// Leaf value that defers to v7's OWN evaluation, read at the horizon
/// position instead of at the root.
///
/// This is the smallest honest increment over v7: nothing about how a move is
/// judged changes, the model that judges it is the same tuned one v7 already
/// ships, and the only new thing is that it is applied three turns later with
/// both sides played out. Measured against the hand-rolled `game_value` above,
/// which is a coarser restatement of the same axes plus a sampled opponent —
/// the version that lost 5pp of placements per live phase.
fn game_value_v7(gs: &GameState, me: u8, root: &v7_main::Features) -> f64 {
    match gs.game_result {
        GameResult::Draw => 0.0,
        GameResult::FirstAttackerWins => {
            if gs.player1.is_first_attacker == (me == 0) {
                1.0
            } else {
                -1.0
            }
        }
        GameResult::SecondAttackerWins => {
            if gs.player1.is_first_attacker == (me == 0) {
                -1.0
            } else {
                1.0
            }
        }
        GameResult::Ongoing => {
            let now = v7_main::features(gs, me);
            // Scale is the point where the leaf stops saturating. v7 pays 1000
            // for a success zone card and ~50 for a good deploy, so a success
            // really is worth twenty turns of board. Dividing by 400 clamped
            // "placed a life" and "won the game" to the same 1.0 — the trace
            // was full of `mean=1.000`, which is a coin flip wearing a
            // number. Dividing by 1000 puts a success at exactly 1.0 and
            // leaves an ordinary three-turn swing of board around 0.15, so
            // the leaf still orders states by how much they matter.
            (v7_main::value(&now, root, false) / 1000.0).clamp(-1.0, 1.0)
        }
    }
}

fn printed_hearts(db: &CardDatabase, cid: i16) -> i32 {
    db.get_card(cid)
        .and_then(|card| card.base_heart.as_ref())
        .map(|hearts| hearts.hearts.values_sum() as i32)
        .unwrap_or(0)
}

fn printed_blades(db: &CardDatabase, cid: i16) -> i32 {
    db.get_card(cid).map(|card| card.blade as i32).unwrap_or(0)
}

/// Stage area an action targets, resolved the way `game_setup` does.
fn target_area(p: &ActionParameters) -> Option<usize> {
    if let Some(index) = p.stage_area_index {
        if let Some(area) = crate::zones::MemberArea::from_index(index as usize) {
            return Some(area.to_index());
        }
    }
    p.stage_area
        .as_deref()
        .and_then(|text| text.parse().ok())
        .map(|area: crate::zones::MemberArea| area.to_index())
}

/// v7's development weights, reused so the rollout policy grades a move the
/// same way the root eval does.
const W_DEV: f64 = 8.0;
const W_HEART: f64 = 3.0;
const W_BLADE: f64 = 6.0;
const W_ENERGY: f64 = 2.0;

/// Syntactic estimate for the action kinds whose value is fully visible in
/// the action's own parameters: a member deploy (including a baton swap) and
/// an energy play. No engine round-trip, which is what makes the rollout
/// policy affordable.
fn syntactic_score(gs: &GameState, me: u8, action: &Action) -> Option<f64> {
    let p = action.parameters.as_ref()?;
    match action.action_type {
        ActionType::PlayMemberToStage => {
            let cid = p.card_id?;
            let card = gs.card_database.get_card(cid)?;
            if card.card_type != CardType::Member {
                return None;
            }
            let me_player = gs.seat_player(me);
            let existing = target_area(p)
                .and_then(|area| me_player.stage.stage.get(area).copied())
                .unwrap_or(-1);
            let stage_discount = me_player
                .stage
                .stage
                .iter()
                .filter(|&&cid| cid >= 0)
                .filter_map(|&cid| gs.card_database.get_card(cid))
                .filter_map(|card| card.cost)
                .max();
            // A baton swap pays the discounted cost, so the development it
            // buys is only the increment over what is already on the board.
            let paid = if existing >= 0 {
                i32::from(card.cost.unwrap_or(0)).min(i32::from(stage_discount.unwrap_or(0)))
            } else {
                i32::from(card.cost.unwrap_or(0))
            };
            let d_hearts = printed_hearts(&gs.card_database, cid)
                - if existing >= 0 {
                    printed_hearts(&gs.card_database, existing)
                } else {
                    0
                };
            // A waiting member already contributes no blades, so replacing one
            // costs no blades.
            let existing_blades = if existing >= 0
                && gs.mods.get_orientation_modifier(existing) != Some("wait")
            {
                printed_blades(&gs.card_database, existing)
            } else {
                0
            };
            let d_blades = printed_blades(&gs.card_database, cid) - existing_blades;
            Some(W_DEV * paid as f64 + W_HEART * d_hearts as f64 + W_BLADE * d_blades as f64)
        }
        ActionType::EnergyCharge => Some(W_ENERGY),
        _ => None,
    }
}

/// Exact grade for an action whose effect is not visible in its parameters:
/// execute it on a clone and read v7's own value delta.
fn executed_score(
    gs: &GameState,
    me: u8,
    action: &Action,
    base: &v7_main::Features,
) -> Option<f64> {
    let mut sim = gs.clone();
    crate::rng::seed(0x7637);
    if game_setup::execute_action(&mut sim, action).is_err() {
        return None;
    }
    game_setup::settle_single_player_state(&mut sim);
    let after = v7_main::features(&sim, me);
    let deploy = action.action_type == ActionType::PlayMemberToStage;
    Some(v7_main::value(&after, base, deploy))
}

/// Rollout policy. One policy for both sides: value is then measured as
/// self-play from the sampled position, which is the quantity an MCTS leaf is
/// defined to estimate. Grading a move by v7's own `value()` keeps the rollout
/// consistent with the prior it is refining. `RolloutPolicy::V6` hands every
/// decision to the v6 heuristic instead — same shape, different policy.
///
/// Public so a test can pin "which policy plays the sampled game" directly:
/// `NetLeaf` must develop with exactly the same policy as `V6`, or the arm
/// stops isolating the leaf as the one variable it changed.
pub fn rollout_action(
    gs: &GameState,
    actions: &[Action],
    me: u8,
    exec_deploy: bool,
    rollout: RolloutPolicy,
) -> Action {
    if actions.len() == 1 {
        return actions[0].clone();
    }
    match gs.current_phase {
        Phase::RockPaperScissors | Phase::ChooseFirstAttacker => return actions[0].clone(),
        Phase::MulliganFirstAttacker | Phase::MulliganSecondAttacker => {
            return crate::bot::strategy_v4::choose_mulligan_v4(gs, actions, &gs.card_database);
        }
        _ => {}
    }

    // The v6 heuristic, top to bottom. Its chooser is a full action chooser
    // (it executes each candidate on a clone and prices the result), so it
    // covers every phase the rollouts walk through. The short-circuits above
    // stay ahead of it: a single legal action is not a decision, and the
    // RPS / first-attacker picks are harness conventions, not strategy.
    if rollout == RolloutPolicy::V6
        || rollout == RolloutPolicy::V8Live
        || rollout == RolloutPolicy::NetLeaf
    {
        return crate::bot::strategy_v6::choose_action_v6(gs, actions, me);
    }
    // `V7Main`: v8's Main IS v7's Main, so the rollout's development half uses
    // the same policy the root acts on. This is the full same-model rollout.
    if rollout == RolloutPolicy::V7Main {
        return crate::bot::strategy_v7::choose_action(gs, actions, me);
    }

    let base = v7_main::features(gs, me);
    let mut best = 0usize;
    let mut best_score = f64::NEG_INFINITY;
    for (index, action) in actions.iter().enumerate() {
        if action.parameters.as_ref().and_then(|p| p.disabled) == Some(true) {
            continue;
        }
        let score = if action.action_type == ActionType::Pass && !gs.has_pending_choice() {
            // v6 doctrine, kept verbatim: Pass ends the development phase and
            // is chosen only when nothing useful is on offer.
            0.0
        } else if let Some(estimate) = syntactic_score(gs, me, action) {
            if exec_deploy {
                executed_score(gs, me, action, &base).unwrap_or(estimate)
            } else {
                estimate
            }
        } else {
            executed_score(gs, me, action, &base).unwrap_or(f64::NEG_INFINITY)
        };
        if score > best_score {
            best_score = score;
            best = index;
        }
    }
    actions[best].clone()
}

/// The learned value function, loaded once per process.
///
/// One global rather than a field on `Config`: `Config` is `Copy` and is
/// rebuilt per decision (the arena re-reads the environment on every tick), so
/// owning 4.3M f32 there would re-load a 17 MB file thousands of times per
/// game. The path comes from the environment for the same reason the rest of
/// the search's knobs do — an ablation must be settable from the shell.
///
/// `None` is cached too. A missing or unloadable checkpoint is a permanent
/// condition for the process, and retrying the open per rollout would turn a
/// configuration mistake into a silent 10x slowdown.
static SEARCH_NET: std::sync::OnceLock<Option<std::sync::Arc<PolicyNet>>> =
    std::sync::OnceLock::new();

fn search_net() -> Option<&'static PolicyNet> {
    SEARCH_NET
        .get_or_init(|| {
            let path = std::env::var("V9_NET")
                .or_else(|_| std::env::var("V7_ISMCTS_NET"))
                .ok()?;
            let mut net = PolicyNet::new();
            match net.load_weights(&path) {
                Ok(()) => Some(std::sync::Arc::new(net)),
                Err(error) => {
                    eprintln!("v7_ismcts: cannot load net at {path}: {error}");
                    None
                }
            }
        })
        .as_deref()
}

/// Leaf value from the trained net, in [-1, 1] and in the SAME units as every
/// other leaf here (terminal wins are ±1, the prior is `score / prior_scale`).
///
/// `None` means "the net has no opinion", and the caller falls back to the v7
/// leaf: no checkpoint, a terminal position (where the exact answer is
/// already known), or a non-finite forward pass.
///
/// The net is a parameter rather than a lookup so the contract is testable
/// without the process-global loader: a test hands in its own net (or `None`)
/// and gets a deterministic answer regardless of the environment.
pub fn net_leaf_value_with(net: Option<&PolicyNet>, gs: &GameState, me: u8) -> Option<f64> {
    if gs.game_result != GameResult::Ongoing {
        return None;
    }
    let net = net?;
    let obs = PublicObservation::from_state(gs, me);
    let value = f64::from(net.evaluate_state_value(&net.encode_state(&obs)));
    value.is_finite().then(|| value.clamp(-1.0, 1.0))
}

/// Play `root` out from `world` and return its leaf value.
fn play_out(
    world: &GameState,
    me: u8,
    cfg: &Config,
    root: &Action,
    start_turn: u8,
    root_features: &v7_main::Features,
    net: Option<&PolicyNet>,
) -> f64 {
    let horizon_end = start_turn.saturating_add(cfg.horizon);
    let mut sim = world.clone();
    compact(&mut sim);

    if game_setup::execute_action(&mut sim, root).is_err() {
        return -1.0;
    }
    game_setup::settle_single_player_state(&mut sim);

    // A live-set decision resolves over several action ticks while the policy
    // is stateless, so the same portfolio — and its 256-sample pass model —
    // would be recomputed on every tick of the phase. Memoize it per phase.
    let mut live_plan: Option<(u8, u8, Vec<usize>)> = None;

    // The leaf is read at the START of the horizon turn's Main phase, not at
    // whichever tick the budget happened to run out on.
    //
    // This matters more than it looks. A tick budget stops wherever it stops:
    // possibly with one live card selected and a pending choice outstanding,
    // one player mid-ability, energy half-spent. `lives_in_hand` and
    // `passable_count_buffed` are then describing a state that does not exist
    // at any decision point, so the value function scores noise — and a noisy
    // leaf is worse than no leaf, because the search still trusts it. The Main
    // phase of turn N is the one position every rollout can be compared at:
    // fresh hand, refreshed energy, complete board, no pending choice. It is
    // also exactly where the next decision happens, so it is the position the
    // root action is actually being judged for.
    let mut ticks = 0usize;
    let net_leaf = cfg.rollout == RolloutPolicy::NetLeaf;
    loop {
        crate::turn::TurnEngine::check_victory_condition(&mut sim);
        if sim.game_result != GameResult::Ongoing {
            break;
        }
        if sim.turn_number >= horizon_end && matches!(sim.current_phase, Phase::Main) {
            break;
        }
        if ticks >= cfg.ticks || sim.turn_number > horizon_end {
            break;
        }
        if game_setup::auto_advance_one(&mut sim) {
            ticks += 1;
            continue;
        }
        let actions = game_setup::generate_possible_actions(&sim);
        if actions.is_empty() {
            crate::turn::TurnEngine::advance_phase(&mut sim);
            ticks += 1;
            continue;
        }
        let chosen = match sim.current_phase {
            Phase::LiveCardSetFirstAttacker | Phase::LiveCardSetSecondAttacker => {
                let side = u8::from(sim.current_phase == Phase::LiveCardSetSecondAttacker);
                let plan = match live_plan.as_ref() {
                    Some((turn, cached_side, plan))
                        if *turn == sim.turn_number && *cached_side == side =>
                    {
                        plan.clone()
                    }
                    _ => {
                        let plan = live_set_plan(&sim, me, cfg.rollout);
                        live_plan = Some((sim.turn_number, side, plan.clone()));
                        plan
                    }
                };
                crate::bot::strategy_common::emit_live_set(&sim, &actions, &plan)
            }
            _ => rollout_action(&sim, &actions, me, cfg.exec_deploy, cfg.rollout),
        };
        if game_setup::execute_action(&mut sim, &chosen).is_err() {
            crate::turn::TurnEngine::advance_phase(&mut sim);
            ticks += 1;
            continue;
        }
        // A speculative game must never stop to ask whether it is looping.
        if sim.pending_loop_protocol.is_some() {
            sim.resolve_loop_protocol(true);
        }
        if sim.game_state_history.len() > 24 {
            sim.game_state_history.clear();
        }
        game_setup::settle_single_player_state(&mut sim);
        ticks += 1;
    }
    crate::turn::TurnEngine::check_victory_condition(&mut sim);
    if net_leaf {
        if let Some(value) = net_leaf_value_with(net, &sim, me) {
            return value;
        }
    }
    if cfg.v7_leaf {
        game_value_v7(&sim, me, root_features)
    } else {
        game_value(&sim, me)
    }
}

/// The live-card portfolio for the seat now acting. Ours is v7's measured
/// best; the opponent is v6, which is both the arena's default opposition and
/// a fair stand-in for a competent player. Under `RolloutPolicy::V6` both
/// seats are v6 — the policy is ONE policy on both sides, which is what makes
/// the leaf self-play value rather than a seat-specific artifact.
fn live_set_plan(gs: &GameState, me: u8, rollout: RolloutPolicy) -> Vec<usize> {
    if rollout == RolloutPolicy::V6 || rollout == RolloutPolicy::NetLeaf {
        let actions = game_setup::generate_possible_actions(gs);
        if actions.is_empty() {
            return Vec::new();
        }
        let chosen = crate::bot::strategy_v6::choose_live_set_v6(gs, &actions, &gs.card_database);
        return selected_after(gs, &chosen);
    }
    // `V8Live`: the rollout's live set is v8's outcome-model argmax for BOTH
    // seats. This is the fix for the rollout/root disagreement above — the
    // sampled game now scores the live set in the same currency the root
    // does. `v8_live::choose_live_set_v8` emits one toggle per tick exactly
    // like every other live-set chooser here, so `selected_after` recovers
    // the plan it is walking.
    if rollout == RolloutPolicy::V8Live || rollout == RolloutPolicy::V7Main {
        let actions = game_setup::generate_possible_actions(gs);
        if actions.is_empty() {
            return Vec::new();
        }
        let chosen =
            crate::bot::v8_live::choose_live_set_v8(gs, &actions, &gs.card_database);
        return selected_after(gs, &chosen);
    }
    if acting_seat(gs) == me {
        crate::bot::strategy_v7::live_set_plan(gs, &gs.card_database)
    } else {
        let actions = game_setup::generate_possible_actions(gs);
        if actions.is_empty() {
            return Vec::new();
        }
        let chosen = crate::bot::strategy_v6::choose_live_set_v6(gs, &actions, &gs.card_database);
        selected_after(gs, &chosen)
    }
}

/// The hand indices a one-step live-set action is trying to move toward: the
/// toggle it selected (if any) plus everything already selected. v6's chooser
/// returns one emission step, so this recovers the plan it is walking.
fn selected_after(gs: &GameState, chosen: &Action) -> Vec<usize> {
    let mut plan: Vec<usize> = gs
        .live_card_selected_indices
        .iter()
        .map(|&index| index as usize)
        .collect();
    if chosen.action_type == ActionType::SelectLiveCard {
        if let Some(index) = chosen.parameters.as_ref().and_then(|p| p.card_index) {
            match chosen.selected {
                Some(true) if !plan.contains(&index) => plan.push(index),
                Some(false) => plan.retain(|&held| held != index),
                _ => {}
            }
        }
    }
    if chosen.action_type == ActionType::SkipLiveCardSet {
        plan.clear();
    }
    plan
}

/// Run a batch of independent rollouts, in parallel when asked. Results are
/// written by index, so the caller sees the same numbers at any job count.
fn run_batch(
    actions: &[Action],
    worlds: &[GameState],
    me: u8,
    cfg: &Config,
    items: &[(usize, usize, usize)],
    start_turn: u8,
    root_features: &v7_main::Features,
    net: Option<&PolicyNet>,
) -> Vec<f64> {
    if items.is_empty() {
        return Vec::new();
    }
    let run = |item: &(usize, usize, usize)| -> f64 {
        let (action, world, sim) = *item;
        crate::rng::seed(rollout_seed(world, sim));
        play_out(
            &worlds[world],
            me,
            cfg,
            &actions[action],
            start_turn,
            root_features,
            net,
        )
    };

    if cfg.jobs <= 1 || items.len() == 1 {
        return items.iter().map(run).collect();
    }

    let jobs = cfg.jobs.min(items.len());
    let chunk = items.len().div_ceil(jobs);
    let mut out = vec![0.0f64; items.len()];
    std::thread::scope(|scope| {
        for (worker, slice) in out.chunks_mut(chunk).enumerate() {
            let start = worker * chunk;
            let part = &items[start..start + slice.len()];
            let actions = &*actions;
            let worlds = &*worlds;
            scope.spawn(move || {
                for (offset, item) in part.iter().enumerate() {
                    let (action, world, sim) = *item;
                    crate::rng::seed(rollout_seed(world, sim));
                    slice[offset] = play_out(
                        &worlds[world],
                        me,
                        cfg,
                        &actions[action],
                        start_turn,
                        root_features,
                        net,
                    );
                }
            });
        }
    });
    out
}

/// Refine v7's static scores with a determinized root search.
///
/// `forced` overrides the environment for callers that must not be at the
/// mercy of a process-wide switch: the arena's `v7plain` ablation bot passes
/// `Some(false)` so a mirror `v7 vs v7plain` measures the search and nothing
/// else. Every failure path (disabled, nothing to choose, proven win,
/// non-finite scores) returns the input scores, so the search can only add
/// signal, never remove it.
pub fn refine_scores(
    gs: &GameState,
    actions: &[Action],
    me: u8,
    scores: &[(f64, String)],
    forced: Option<bool>,
) -> Vec<(f64, String)> {
    let mut cfg = Config::from_env();
    if let Some(enabled) = forced {
        cfg.enabled = enabled;
    }
    match search(gs, actions, me, scores, &cfg) {
        Some(refined) => refined,
        None => scores.to_vec(),
    }
}

pub fn search(
    gs: &GameState,
    actions: &[Action],
    me: u8,
    scores: &[(f64, String)],
    cfg: &Config,
) -> Option<Vec<(f64, String)>> {
    search_with_net(gs, actions, me, scores, cfg, search_net())
}

/// `search` with the value function supplied explicitly.
///
/// The leaf's dependence on a checkpoint is a real input, so it is a parameter
/// here and the process-global lookup happens once, in `search`. A test can
/// therefore pin the leaf to a net it built itself (`Some`) or to the v7 leaf
/// (`None`) and get the same answer on every run.
pub fn search_with_net(
    gs: &GameState,
    actions: &[Action],
    me: u8,
    scores: &[(f64, String)],
    cfg: &Config,
    net: Option<&PolicyNet>,
) -> Option<Vec<(f64, String)>> {
    if !cfg.enabled || actions.len() < 2 || scores.len() != actions.len() {
        return None;
    }
    // SCOPE: Main-phase development decisions only.
    //
    // A live-card set and a mulligan are not single decisions — they are
    // multi-tick emission chains that v7 plans ONCE (`live_set_plan`) and
    // then walks out one toggle at a time. Re-deciding each tick with a fresh
    // leaf-value search has no strategic content (the strategy IS the
    // portfolio, already computed) and is actively destructive: consecutive
    // ticks select different cards, the selection never converges, the
    // confirm never happens, and the game walks into a Rule 12-1 repetition.
    // Measured: 94 draws in 200 games, from 0 without the search.
    if !matches!(gs.current_phase, Phase::Main) {
        return None;
    }
    // The Rule 12-1 repetition protocol is a rules question — "is this game
    // repeating, yes or no" — not a strategic one, and it must never be
    // arbitrated by rollouts. The offered options are "Stop (draw)" and
    // "Continue", and a search whose rollout policy is weaker than the real
    // one estimates "Continue" as a loss more often than it is, so a draw
    // scores 0.0 against a -1.0 and the search picks the draw. Measured:
    // 309 draws in 600 games, from 0 without the search. The static path
    // answers this prompt.
    if gs.pending_loop_protocol.is_some() {
        return None;
    }
    // A proven win needs no search, and a proven no-op needs no search either.
    if let Some(winner) = scores
        .iter()
        .position(|(score, _)| *score >= TERMINAL_WIN)
    {
        let mut out = scores.to_vec();
        out[winner].0 += 1.0;
        return Some(out);
    }

    let mut candidates: Vec<usize> = (0..actions.len())
        .filter(|&index| {
            scores[index].0.is_finite()
                && actions[index].parameters.as_ref().and_then(|p| p.disabled) != Some(true)
        })
        .collect();
    if candidates.len() < 2 {
        return None;
    }
    // Only the strongest `top_k` static candidates earn rollouts; the tail
    // keeps its prior, which is where v7 already decided.
    candidates.sort_by(|&left, &right| {
        scores[right]
            .0
            .total_cmp(&scores[left].0)
            .then_with(|| left.cmp(&right))
    });
    candidates.truncate(cfg.top_k);

    let _guard = RngGuard(crate::rng::checkpoint());
    let start_turn = gs.turn_number;

    // Prior in rollout units. This is v7's OWN score, normalized — NOT
    // regret relative to the best action.
    //
    // The regret form looks reasonable and is wrong. v7 scores `Pass` at
    // exactly 0.0 as a BASELINE: a deploy is worth 15-165, a no-op is -1000.
    // Measured against the leader, Pass lands at -0.63 and every useful
    // deploy is squeezed into 0.0..-0.05, so a noisy rollout beats Pass
    // almost always. v7 then cycles `use_ability -> pass -> use_ability`
    // until Rule 12-1 fires: 136 draws in 300 games, from 0 without the
    // search. Keeping the shape v7 actually uses (Pass at 0, better moves
    // above) makes the prior point the same way the static eval does, and at
    // n = 0 the argmax of the prior is byte-for-byte v7's own pick.
    let prior: Vec<f64> = candidates
        .iter()
        .map(|&index| (scores[index].0 / cfg.prior_scale).clamp(-1.0, 1.0))
        .collect();

    let worlds: Vec<GameState> = (0..cfg.worlds)
        .map(|index| sample_world(gs, me, cfg, index))
        .collect();
    // The reference position for the v7 leaf: v7's own features at the root,
    // so `value(features(leaf), features(root))` reads as "how much better is
    // the board three turns from now than it is now".
    let root_features = v7_main::features(gs, me);

    let mut sums = vec![0.0f64; candidates.len()];
    let mut counts = vec![0u32; candidates.len()];
    let mut used = 0usize;
    // Balanced budget: every candidate gets the same visit count, so the
    // comparison is not a contest between actions that were sampled
    // differently. `visits` is only a ceiling.
    let target = cfg.visits.min(candidates.len() * cfg.sims.max(1));

    // Balanced visits, round-robin, one rollout per candidate per round. No
    // PUCT.
    //
    // PUCT is the standard choice and it is wrong here, and the per-move trace
    // shows exactly why. The v7 leaf is near-binary: a rollout that places a
    // life reads 1.0, one that does not reads -1.0, so Q saturates and stops
    // discriminating. With a saturated Q the exploration bonus is the only
    // thing separating children, and the search piles onto whichever child
    // drew a winning sample first:
    //
    //   cand0 play_member_to_stage:2551  n=1  mean=0.171
    //   cand1 play_member_to_stage:2537  n=23 mean=1.000
    //   cand4 play_member_to_stage:2551  n=1  mean=0.024  <= PICKED
    //
    // Twenty-three visits, all 1.0, and the actual pick a one-visit candidate.
    // That is not an estimate, it is a race.
    //
    // Every action already walks the SAME (world, sim) sequence by
    // construction — common random numbers make action A's j-th rollout paired
    // with action B's j-th — so a round-robin over that shared sequence is a
    // properly paired estimate for every child. It removes the visit-count
    // artifact without giving up any information, and it parallelizes
    // perfectly: each round is one rollout per candidate.
    let mut samples: Vec<Vec<f64>> = vec![Vec::new(); candidates.len()];
    while used < target {
        let batch = (target - used).min(cfg.jobs.max(1));
        let mut items: Vec<(usize, usize, usize)> = Vec::with_capacity(batch);
        for offset in 0..batch {
            let slot = (used + offset) % candidates.len();
            let visit = samples[slot].len();
            items.push((slot, visit % worlds.len(), visit / worlds.len()));
        }
        for (value, item) in
            run_batch(actions, &worlds, me, cfg, &items, start_turn, &root_features, net)
                .into_iter()
                .zip(&items)
        {
            sums[item.0] += value;
            counts[item.0] += 1;
            samples[item.0].push(value);
            used += 1;
        }
    }

    let mut out = scores.to_vec();
    let mut priced = vec![false; out.len()];

    // The incumbent is the move v7 itself would make, restricted to the moves
    // the promote-only gate allows. Every candidate's rollouts are kept per
    // paired sample rather than summed, because the decision is a PAIRED one.
    let incumbent = candidates[0];
    let incumbent_slot = 0usize;

    for (slot, &index) in candidates.iter().enumerate() {
        priced[index] = true;
        let n = f64::from(counts[slot]);
        let blended = (sums[slot] + cfg.k0 * prior[slot]) / (n + cfg.k0);
        out[index].0 = blended;
        out[index].1 = format!(
            "{} ismcts={:.3} n={} sum={:.2}",
            out[index].1, blended, counts[slot], sums[slot]
        );
    }
    // Actions outside the candidate set were cut by the prior, so they get
    // the prior in rollout units rather than their raw v7 score. Leaving raw
    // scores in place would mix a [-1, 1] scale with values up to 10000 and
    // silently re-order the tail against everything the search looked at.
    for index in 0..out.len() {
        if !priced[index] {
            out[index].0 = (scores[index].0 / cfg.prior_scale).clamp(-1.0, 1.0);
        }
    }

    // PROMOTE-ONLY GATE. v7's doctrine is that `Pass` scores exactly 0.0 as a
    // baseline and only a genuinely positive action is worth playing, and it
    // takes that seriously: `pick_best` breaks a Pass/deploy tie toward Pass
    // via strict `>`. A leaf-value search has no such tie to break, so
    // without this gate a repeatable-but-worthless action (use an ability
    // that nets nothing, pass, use it again) beats Pass on rollout noise and
    // the game walks into a Rule 12-1 repetition — measured 136 draws in 300
    // games, against 0 without the search. The gate restates the doctrine as
    // an invariant: the search may only re-rank among actions v7 already
    // scored above its own Pass baseline.
    let promotable: Vec<bool> = if cfg.promote_only {
        let baseline = scores[static_baseline(actions, scores)].0;
        candidates
            .iter()
            .enumerate()
            .map(|(slot, _)| {
                let index = candidates[slot];
                slot == 0 || scores[index].0 > baseline
            })
            .collect()
    } else {
        vec![true; candidates.len()]
    };
    if promotable.iter().filter(|keep| **keep).count() < 2 {
        // Nothing v7 was willing to play over Pass: hand the decision back
        // untouched rather than re-rank on rollouts alone.
        return None;
    }
    let best_promotable = promotable
        .iter()
        .enumerate()
        .filter(|(_, keep)| **keep)
        .map(|(slot, _)| out[candidates[slot]].0)
        .fold(f64::NEG_INFINITY, f64::max);
    for (slot, &index) in candidates.iter().enumerate() {
        if !promotable[slot] {
            out[index].0 = f64::min(out[index].0, best_promotable - 1.0);
        }
    }

    // EVIDENCE GATE — a paired test against the incumbent, not a plurality.
    //
    // This is the conclusion the per-move trace forces. A three-turn horizon
    // in this game spans about one live check, so a leaf is dominated by a
    // single Bernoulli — did that check go my way. v7 pays 1000 for a success
    // zone card and about 50 for a good deploy, so the leaf is ~95% "did I
    // place" and ~5% board. The trace is full of candidates at `mean=1.000`
    // sitting next to each other at `mean=0.534`, all four samples deep. Among
    // candidates whose static scores differ by 15 points, taking the argmax of
    // that is taking a coin flip, and it displaces a better move.
    //
    // Because every action walks the same (world, sim) sequence, the
    // difference between two actions is measured on paired samples and the
    // variance that dominates it — the check's own randomness — cancels. What
    // is left is the standard error of the difference, and the search may only
    // override v7 when the challenger's mean beats that error bar. With four
    // paired samples of a coin flip that is almost never, which is the honest
    // answer: at this budget the rollouts usually do not know more than v7
    // does, and a search that overrides anyway is just v7 plus noise.
    let mut winner = incumbent_slot;
    let mut best_gain = 0.0f64;
    let mut best_z = f64::NEG_INFINITY;
    for slot in 0..candidates.len() {
        if !promotable[slot] || slot == incumbent_slot {
            continue;
        }
        let challenger = &samples[slot];
        let base = &samples[incumbent_slot];
        let paired = challenger.len().min(base.len());
        if paired < 2 {
            continue;
        }
        let diffs: Vec<f64> = (0..paired)
            .map(|j| challenger[j] - base[j])
            .collect();
        let mean = diffs.iter().sum::<f64>() / paired as f64;
        if mean <= 0.0 {
            continue;
        }
        let variance = diffs
            .iter()
            .map(|d| (d - mean) * (d - mean))
            .sum::<f64>()
            / (paired as f64 - 1.0);
        let z = mean / (variance / paired as f64).sqrt().max(1e-9);
        if z < cfg.min_z {
            continue;
        }
        // Second gate: the gain itself must clear `min_gain`. z is not enough
        // because identical paired samples collapse the variance to ~0 and
        // send z to infinity — see the `min_gain` field docs. Selecting on
        // `z > best_z` alone therefore ranks by "how few of my samples
        // differed" (a near-tie scores highest), which is exactly backwards:
        // it promotes the challengers the rollouts are LEAST sure about.
        if mean < cfg.min_gain {
            continue;
        }
        if z > best_z {
            best_z = z;
            best_gain = mean;
            winner = slot;
        }
    }
    if winner != incumbent_slot {
        // Promote the winner above everything else so the caller's argmax
        // lands on it, and record how much evidence stood behind that.
        let promoted = out[candidates[winner]].0.max(best_promotable) + 1.0;
        for (slot, &index) in candidates.iter().enumerate() {
            if promotable[slot] {
                out[index].0 = f64::min(out[index].0, promoted - 1.0);
            }
        }
        out[candidates[winner]].0 = promoted;
        log::debug!(
            "v7 ismcts t{} me{} OVERRIDE {} -> {} gain={:.3} z={:.2} n={}",
            gs.turn_number,
            me,
            action_label(actions, incumbent),
            action_label(actions, candidates[winner]),
            best_gain,
            best_z,
            samples[winner].len(),
        );
    }

    let static_best = incumbent;
    let searched_best = candidates[winner];
    let overrode = searched_best != static_best;
    if std::env::var_os("V7_ISMCTS_TRACE").is_some() && overrode {
        eprintln!(
            "V7ISMOVERRIDE t={} me={} {} -> {} gain={:.3} z={:.2} n={} paired_spread={:?}",
            gs.turn_number,
            me,
            action_label(actions, static_best),
            action_label(actions, searched_best),
            best_gain,
            best_z,
            samples[winner].len(),
            samples[winner]
                .iter()
                .zip(samples[incumbent_slot].iter())
                .map(|(a, b)| (a - b).abs())
                .collect::<Vec<_>>(),
        );
    }
    if std::env::var_os("V7_ISMCTS_TRACE").is_some() {
        eprintln!(
            "V7ISMCTS t={} me={} phase={:?} cands={} visits={} static={}:{}({:.1}) searched={}:{}({:.3}) overrode={}",
            gs.turn_number,
            me,
            gs.current_phase,
            candidates.len(),
            used,
            static_best,
            action_label(actions, static_best),
            scores[static_best].0,
            searched_best,
            action_label(actions, searched_best),
            out[searched_best].0,
            overrode,
        );
        if overrode {
            let me_player = gs.seat_player(me);
            let opp_player = gs.seat_player(1 - me);
            eprintln!(
                "    BOARD t{} me{} energy={}/{} hand={} stage={:?} blades={} covered={} succ={}..{} | opp blades={} succ={} opp_hand={}",
                gs.turn_number,
                me,
                me_player.energy_zone.cards.len(),
                me_player.energy_zone.active_energy_count,
                me_player.hand.cards.len(),
                me_player.stage.stage,
                me_player
                    .stage
                    .total_blades(
                        &gs.card_database,
                        &gs.mods.blade_modifiers,
                        &gs.mods.orientation_modifiers,
                        false,
                    ),
                crate::bot::strategy_v7::passable_count_buffed(gs, me, &gs.card_database),
                me_player.success_live_card_zone.cards.len(),
                opp_player.success_live_card_zone.cards.len(),
                opp_player
                    .stage
                    .total_blades(
                        &gs.card_database,
                        &gs.mods.blade_modifiers,
                        &gs.mods.orientation_modifiers,
                        false,
                    ),
                opp_player.success_live_card_zone.cards.len(),
                opp_player.hand.cards.len(),
            );
            for (slot, &index) in candidates.iter().enumerate() {
                eprintln!(
                    "    cand{} {:<34} static={:>8.1} prior={:>6.3} n={} sum={:>7.2} mean={:>6.3} -> blended={:>6.3}{}",
                    slot,
                    action_label(actions, index),
                    scores[index].0,
                    prior[slot],
                    counts[slot],
                    sums[slot],
                    if counts[slot] > 0 {
                        sums[slot] / f64::from(counts[slot])
                    } else {
                        0.0
                    },
                    out[index].0,
                    if candidates[slot] == searched_best {
                        "  <= PICKED"
                    } else {
                        ""
                    },
                );
            }
        }
    }
    log::debug!(
        "v7 ismcts t{} me{} phase={:?} candidates={} visits={} worlds={} horizon={} overrode={}",
        gs.turn_number,
        me,
        gs.current_phase,
        candidates.len(),
        used,
        worlds.len(),
        cfg.horizon,
        overrode,
    );

    // PROMOTE-ONLY GATE. v7's doctrine is that `Pass` scores exactly 0.0 as a
    // baseline and only a genuinely positive action is worth playing, and it
    // takes that seriously: `pick_best` breaks a Pass/deploy tie toward Pass
    // via strict `>`. A leaf-value search has no such tie to break, so
    // without this gate a repeatable-but-worthless action (use an ability
    // that nets nothing, pass, use it again) beats Pass on rollout noise and
    // the game walks into a Rule 12-1 repetition — measured 136 draws in 300
    // games, against 0 without the search. The gate restates the doctrine as
    // an invariant: the search may only re-rank among actions v7 already
    // scored above its own Pass baseline. A move v7 thought was worthless has
    // to earn promotion from v7, not from a five-sample rollout.
    if !cfg.promote_only {
        return Some(out);
    }
    let baseline = scores[static_baseline(actions, scores)].0;
    let promotable: Vec<bool> = candidates
        .iter()
        .enumerate()
        .map(|(slot, _)| {
            let index = candidates[slot];
            slot == 0 || scores[index].0 > baseline
        })
        .collect();
    if promotable.iter().filter(|keep| **keep).count() < 2 {
        // Nothing v7 was willing to play over Pass: hand the decision back
        // untouched rather than re-rank on rollouts alone.
        return None;
    }
    let best_promotable = promotable
        .iter()
        .enumerate()
        .filter(|(_, keep)| **keep)
        .map(|(slot, _)| out[candidates[slot]].0)
        .fold(f64::NEG_INFINITY, f64::max);
    for (slot, &index) in candidates.iter().enumerate() {
        if !promotable[slot] {
            out[index].0 = f64::min(out[index].0, best_promotable - 1.0);
        }
    }
    Some(out)
}

/// The action v7 treats as the do-nothing baseline: `Pass` when it is on
/// offer, else the lowest finite static score.
pub fn static_baseline(actions: &[Action], scores: &[(f64, String)]) -> usize {
    if let Some(index) = actions
        .iter()
        .position(|action| action.action_type == ActionType::Pass)
    {
        return index;
    }
    scores
        .iter()
        .enumerate()
        .filter(|(_, (score, _))| score.is_finite())
        .fold(0usize, |worst, (index, (score, _))| {
            if *score < scores[worst].0 {
                index
            } else {
                worst
            }
        })
}

/// Short identity for a root action, for traces.
fn action_label(actions: &[Action], index: usize) -> String {
    let Some(action) = actions.get(index) else {
        return "-".into();
    };
    let card = action
        .parameters
        .as_ref()
        .and_then(|p| p.card_id)
        .map(|id| id.to_string())
        .unwrap_or_else(|| "-".into());
    format!("{}:{}", action.action_type, card)
}

/// The rollout policy, exposed as a real bot so it can be MEASURED instead of
/// assumed.
///
/// This exists because the search's entire value rests on an unexamined
/// premise: that a position which wins under this policy is a position that
/// wins under v7. That premise deserves a win rate, not a comment. Register
/// it as `v7rollout` and run `bot_arena v7rollout v7plain` — whatever that
/// scores is the ceiling on how much signal a leaf can possibly carry.
///
/// Read the policy before trusting it. It is a greedy one-ply player: member
/// deploys are scored syntactically at `8*paid_cost + 3*d_hearts + 6*d_blades`
/// and never executed, so a member's DEBUT ability is invisible to it — and in
/// this game a lot of the reason to play a particular member is its debut. It
/// has no notion of holding a live card back, no notion of saving energy for a
/// check, and no ability sequencing beyond "does this ability move v7's
/// feature vector right now". It is a much weaker player than the bot it is
/// being used to overrule.
/// Per-class value of an ability, in v7's own score units where a good member
/// deploy is worth roughly 50-165 and `Pass` is 0.0.
///
/// Blades and hearts are the most valuable because they are the currency the
/// check reads (blades are the deck draws the check gets to see), so `Power`
/// is priced above tempo. `Inactive` is negative on purpose: an ability we
/// could not read is one whose repetition risk we cannot price, and refusing
/// it is the safe side of that.
pub(crate) fn class_value(class: crate::bot::strategy_v7::AbilityClass) -> f64 {
    use crate::bot::strategy_v7::AbilityClass;
    match class {
        AbilityClass::Power => 120.0,
        AbilityClass::Tempo => 80.0,
        AbilityClass::Energy => 55.0,
        AbilityClass::Score => 45.0,
        AbilityClass::Disposal => 15.0,
        AbilityClass::Inactive => -40.0,
        // Automatic abilities are free and unavoidable; they are not a
        // decision, so they must not buy a Main-phase action.
        AbilityClass::Automatic => -60.0,
    }
}

/// Should v7 spend a Main-phase action on this ability at all?
///
/// Binary, per ability, with no coefficient anywhere — replacing a per-class
/// weight that was pure tuning slop and measured as a regression even with the
/// draw gate on (831-669 vs a 910-590 baseline, p=0.00001). A coefficient on
/// "Power is worth 120" is a number fitted to the arena; the printed card
/// already says what the ability IS, so the decision should be read off it.
///
/// The two rules, from the card markers:
///
/// 1. `{{常時}}` / `{{自動}}` / `{{常駐}}` — always / automatic / resident.
///    These resolve on their own. Spending a member (or a Main-phase turn) to
///    "use" one is a category error: the effect happens whether or not anyone
///    decides anything. v7's favourite ability — 46 of 65 uses in one run — is
///    in this family. Refuse.
///
/// 2. `{{起動}}` — activation. The only kind a player chooses. Spend it only if
///    it produces something the check or the curve cares about: blades (the
///    check's draw count), hearts, a draw, or a search. An activation that
///    resolves to no recognisable production is the Rule 12-1 hazard the
///    no-op gate also catches, but this catches it *before* execution.
///
/// `Disposal` is allowed but not encouraged: discarding a dead card is hygiene
/// that the live-zone junk fill already does for free under 8.3.4, so spending
/// a member for it is strictly worse.
pub(crate) fn ability_is_worth_spending(class: crate::bot::strategy_v7::AbilityClass) -> bool {
    use crate::bot::strategy_v7::AbilityClass;
    match class {
        // Never: it resolves on its own.
        AbilityClass::Automatic => false,
        // Never: no recognisable production, and the live zone already disposes
        // of dead cards without costing a member.
        AbilityClass::Inactive | AbilityClass::Disposal => false,
        // Yes: each of these produces something the game reads.
        AbilityClass::Power | AbilityClass::Tempo | AbilityClass::Energy | AbilityClass::Score => true,
    }
}

pub fn choose_rollout_policy(gs: &GameState, actions: &[Action], me: u8) -> Action {
    rollout_action(gs, actions, me, true, RolloutPolicy::V7Weights)
}
