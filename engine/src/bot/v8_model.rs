//! V8 shared decision model.
//!
//! Every v8 decision is an argmax over ONE model. There are no per-branch
//! magic constants, no role gates, no stance floors and no hand-tuned weight
//! vector. The model has three parts:
//!
//! 1. **Exact own-side check resolution.** Own board hearts plus own-deck yell
//!    flips are sampled *without replacement* using shared common random numbers
//!    across every candidate, so two portfolios are compared on identical
//!    shuffle realisations. The paired comparison removes the sampling noise
//!    that made v7's independent 256-sample estimates jitter around floors.
//! 2. **Public-information opponent model.** The opponent's hidden set is
//!    never read. Their achievable score is a *distribution* derived from their
//!    public stage hearts/blades crossed with the guides' score bands
//!    (docs/BOT_STRATEGY.md section 3.3) and an honest uncertainty prior on how
//!    many hearts their blades actually produce (guide sources 3 / 9 / 15 quote
//!    per-blade hit rates between ~50% and ~73%).
//! 3. **Rule-exact payoff.** The joint (we-place, they-place) distribution is
//!    turned into expected payoff with the real win rules (1.2.1.1, 8.4.7,
//!    8.4.7.1) plus a derived placement credit: winning needs three successes
//!    and a won check places exactly one card, so one placement is worth 1/3
//!    of the game. That is where `PLACEMENT_CREDIT` comes from - a rule
//!    derivation, not a tuned weight.
//!
//! The same module also supplies the forward development term used by the Main
//! phase (`reachable_ceiling`), which prices the guides' cost curve
//! (T1=4 -> T2=9 -> T3=13, section 1 / S1) as a FORWARD reachable ceiling
//! instead of a one-ply cost delta. That is what lets a sideways baton upgrade
//! score correctly without a flat baton bonus (measured catastrophic in v7,
//! -18pp).

use crate::bot::strategy_common::acc_slot;
use crate::core::constants::CountCast;
use crate::card::{CardDatabase, CardType};
use crate::core::stats_pipeline;
use crate::game_state::GameState;
use crate::player::Player;

use super::strategy_common::{acc_add, Acc, Pool};
use super::solver::variant;

/// Shared shuffle realisations per live-set decision. Every candidate
/// portfolio is scored on the SAME realisations, so `p_pass` differences are
/// paired and reproducible rather than independent noisy estimates.
///
/// Tunable because the decision this feeds is a TAIL probability. At 192
/// samples a `p_pass` of 0.05 carries a standard error of about 0.016, which
/// is the same order as the differences between competing portfolios ? so the
/// argmax is partly reading sampling noise. The guide is explicit that hits are
/// a distribution and that mean-sized portfolios fail about half the time
/// (section 4, "DERIVED QUANTITIES"), which is exactly the regime where a
/// coarse tail estimate decides the wrong portfolio.
///
/// `V8_FLIP_SAMPLES` overrides it so the resolution can be traded against
/// runtime by measurement instead of by taste.
pub fn flip_samples() -> usize {
    // Called once per portfolio check, deep inside the exact live solver.
    // Arena `--env` knobs are fixed before any game starts, so cache per site.
    variant::env_once!(usize, {
        std::env::var("V8_FLIP_SAMPLES")
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|&n: &usize| n > 0)
            .unwrap_or(FLIP_SAMPLES)
    })
}

/// Default realisation count. See [`flip_samples`].
pub const FLIP_SAMPLES: usize = 192;

/// Score bands measured from every live in cards.json (409 lives, 2026-12-18;
/// docs/BOT_STRATEGY.md section 3.3): hearts needed to pass a live of the given
/// printed score. Index = printed score, clamped. tools/analysis/guide_model.py
/// keeps a Python copy - regenerate BOTH from cards.json when the pool changes.
pub const SCORE_MEDIAN: [i32; 12] = [2, 3, 5, 7, 10, 12, 14, 16, 18, 21, 24, 24];
const SCORE_MAX: [i32; 12] = [14, 4, 9, 9, 12, 14, 15, 18, 21, 36, 24, 24];
pub const SCORE_SLOTS: usize = SCORE_MEDIAN.len();

/// One placement is 1/3 of the game: three successes win it (1.2.1.1) and a
/// won check places exactly one card (8.4.7).
pub const PLACEMENT_CREDIT: f64 = 1.0 / 3.0;

/// Prior on hearts contributed per ACTIVE BLADE by the OPPONENT's yell.
///
/// Their decklist is not fair information, so this is the one place v8 uses a
/// prior instead of a measurement. The spread is deliberately wide and
/// weighted low: under-estimating their check ability makes v8 contest more
/// often, and S4 is explicit that folding a contestable check is the
/// expensive error - at opponent match point it loses outright.
const YIELD_PRIOR: [(f64, f64); 5] = [
    (0.00, 0.20), // their deck yields no usable blade-hearts
    (0.30, 0.25),
    (0.55, 0.30), // central case
    (0.90, 0.15),
    (1.30, 0.10), // blade-heart-dense list, favourable flips
];

/// Restores the engine RNG on drop. The sampling below uses a private PRNG and
/// never touches `crate::rng`, but a policy call must leave the game RNG
/// bit-identical no matter what engine helpers it ran.
pub struct RngGuard(u32);
impl RngGuard {
    pub fn new() -> Self {
        Self(crate::rng::checkpoint())
    }
}
impl Drop for RngGuard {
    fn drop(&mut self) {
        crate::rng::restore(self.0);
    }
}

#[inline]
pub fn clamp_score(score: i32) -> usize {
    score.clamp(0, SCORE_SLOTS.i32_count() - 1).usize_count()
}

pub fn score_median_hearts(score: i32) -> i32 {
    SCORE_MEDIAN[clamp_score(score)]
}

// -- Board accounting ------------------------------------------------------

/// Board heart pool in the 8-slot check index space
/// (`Heart00..Heart06`, `BAll`), buff-aware: `get_available_hearts` already
/// folds in `heart_override` / `heart_modifiers` / `heart_color_multiplier` /
/// `heart_copy`, so live-granted buffs are priced.
pub fn board_pool(gs: &GameState, me: u8, db: &CardDatabase) -> Pool {
    let p = gs.seat_player(me);
    let hearts = p.stage.get_available_hearts(
        db,
        &gs.mods.heart_override,
        &gs.mods.heart_modifiers,
        &gs.mods.heart_color_multiplier,
        &gs.mods.heart_copy,
    );
    let mut pool: Pool = [0; 8];
    for (color, count) in &hearts.hearts {
        let idx = color.index();
        if idx < 8 {
            pool[idx] = pool[idx].saturating_add(i16::from(*count));
        }
    }
    pool
}

/// Active blades; waiting members contribute none (Q133).
pub fn active_blades(gs: &GameState, me: u8, db: &CardDatabase) -> i32 {
    i32::from(gs.seat_player(me).stage.total_blades(
        db,
        &gs.mods.blade_modifiers,
        &gs.mods.orientation_modifiers,
        false,
    ))
}

/// Total printed stage cost - the guides' development metric (section 1 / S1).
/// Exposed because the arena's audit tooling reports the same number.
pub fn stage_cost(gs: &GameState, me: u8, db: &CardDatabase) -> i32 {
    gs.seat_player(me)
        .stage
        .stage
        .iter()
        .filter(|&&cid| cid >= 0)
        .filter_map(|&cid| db.get_card(cid).and_then(|c| c.cost))
        .map(i32::from)
        .sum()
}

pub fn lives_in_hand(p: &Player, db: &CardDatabase) -> usize {
    p.hand
        .cards
        .iter()
        .filter(|&&cid| {
            db.get_card(cid)
                .is_some_and(|c| c.card_type == CardType::Live)
        })
        .count()
}

pub fn card_cost(db: &CardDatabase, cid: i16) -> i32 {
    i32::from(db.get_card(cid).and_then(|c| c.cost).unwrap_or(0))
}

pub fn printed_score(db: &CardDatabase, cid: i16) -> i32 {
    i32::from(db.get_card(cid).and_then(|c| c.score).unwrap_or(0))
}

// -- Rule-exact feasibility ------------------------------------------------

/// Can `need` be satisfied by `pool`? Index space matches [`Acc`]:
/// 0 = Heart00 grey bucket, 1..6 = specific colors, 7 = BAll blade-heart
/// wildcard, 8/9 = Draw/Score (never a check requirement), 10 = All wildcard.
///
/// Semantics follow rules 2.11.3 / 2.1: specific colors are met exactly, BAll
/// (a blade heart) and All act as wildcards for ONE specific color each, and
/// the Heart00 bucket absorbs colorless hearts plus every leftover.
pub fn feasible(pool: &Pool, need: &Acc) -> bool {
    let mut wildcard = pool[7];
    let mut bucket = pool[0];
    for c in 1..=6 {
        let have = pool[c];
        let want = need[c];
        if have >= want {
            bucket = bucket.saturating_add(have.saturating_sub(want));
        } else {
            let deficit = want.saturating_sub(have);
            if wildcard < deficit {
                return false;
            }
            wildcard = wildcard.saturating_sub(deficit);
        }
    }
    bucket = bucket.saturating_add(wildcard);
    bucket >= need[0].saturating_add(need[7]).saturating_add(need[10])
}

/// A live whose requirement includes a Draw or Score icon is not something we
/// can price as passing a heart check, so it is excluded from every candidate.
pub fn has_unpassable_icon(need: &Acc) -> bool {
    need[8] > 0 || need[9] > 0
}

/// Effective heart requirement of a live card, modifier-aware.
pub fn life_need(gs: &GameState, cid: i16) -> Acc {
    let mut need = [0i16; 11];
    let printed = gs
        .card_database
        .get_card(cid)
        .and_then(|c| c.need_heart.as_ref());
    if let Some(effective) =
        stats_pipeline::effective_need_heart(printed, cid, &gs.mods.need_heart_modifiers)
    {
        for (color, count) in &effective.hearts {
            need[acc_slot(*color)] = need[acc_slot(*color)].saturating_add(i16::from(*count));
        }
    }
    need
}

// -- Yell flip sampling (own side, exact) ----------------------------------

/// Own-deck flip content collapsed into distinct [`Pool`] categories with
/// multiplicities. Built ONCE per decision and reused by every candidate, so
/// candidate comparison never pays the deck-scan cost twice.
pub struct FlipSampler {
    pub cats: Vec<(Pool, u32)>,
    pub deck_len: usize,
    pub draws: usize,
}

/// Fast yell-icon extractor matching `turn::live::process_yell_revealed_card_icons`
/// identically without allocating/updating a `HeartMap` (`BaseHeart`).
#[inline]
pub(crate) fn card_yell_icons_fast(
    card: &crate::card::Card,
    override_color: Option<crate::card::HeartColor>,
) -> (Pool, u8) {
    let mut total = [0i16; 8];
    let mut cheer = 0u8;
    if let Some(ref bh) = card.blade_heart {
        for &(color, count) in &bh.hearts {
            let amount = if color == crate::card::HeartColor::Heart00 {
                count.saturating_mul(2)
            } else {
                count
            };
            let eff = if matches!(
                color,
                crate::card::HeartColor::Heart00
                    | crate::card::HeartColor::Draw
                    | crate::card::HeartColor::Score
            ) {
                color
            } else {
                override_color.unwrap_or(color)
            };
            match eff {
                crate::card::HeartColor::BAll => total[7] += i16::from(amount),
                crate::card::HeartColor::Draw => {}
                crate::card::HeartColor::Score => cheer = cheer.saturating_add(amount),
                crate::card::HeartColor::Orange => total[0] += i16::from(amount),
                other => {
                    let idx = other.index();
                    if idx < 8 {
                        total[idx] += i16::from(amount);
                    }
                }
            }
        }
    }
    (total, cheer)
}

impl FlipSampler {
    pub fn build(gs: &GameState, me: u8, db: &CardDatabase) -> Self {
        Self::build_with_draws(gs, me, db, usize::try_from(active_blades(gs, me, db)).unwrap_or(0))
    }

    /// The same deck, with the draw count supplied rather than read.
    ///
    /// Used to price the OPPONENT's check. Their deck is hidden, so this samples
    /// ours and calls it theirs — an assumption, but one that produces a
    /// gradient, where sampling nothing produces a constant. `draws` is their
    /// blade count, which is public (it is on their stage).
    pub fn build_with_draws(gs: &GameState, me: u8, db: &CardDatabase, draws: usize) -> Self {
        let p = gs.seat_player(me);
        let override_color = p.stage.stage.iter().find_map(|cid| {
            gs.mods
                .blade_type_modifiers
                .get(cid)
                .copied()
                .map(crate::turn::live::blade_color_to_heart)
        });
        let mut cats: Vec<(Pool, u32)> = Vec::with_capacity(12);
        for &cid in &p.main_deck.cards {
            let vector = if let Some(card) = db.get_card(cid) {
                card_yell_icons_fast(card, override_color).0
            } else {
                [0i16; 8]
            };
            if let Some((_, count)) = cats.iter_mut().find(|(v, _)| *v == vector) {
                *count += 1;
            } else {
                cats.push((vector, 1));
            }
        }
        cats.sort_unstable_by_key(|(vector, _)| *vector);
        let deck_len = p.main_deck.cards.len();
        let draws = draws.min(deck_len);
        Self {
            cats,
            deck_len,
            draws,
        }
    }

    /// Per-colour totals across the whole deck, for spreading a heart
    /// requirement over the colours actually available.
    pub fn deck_colour_totals(&self) -> [i32; 8] {
        let mut out = [0i32; 8];
        for (vector, count) in &self.cats {
            for c in 0..8 {
                out[c] += i32::from(vector[c]) * i32::try_from(*count).unwrap_or(0);
            }
        }
        out
    }

    /// Shared, deterministic sample pools: `samples` board-plus-yell pools.
    ///
    /// One private PRNG stream with a fixed seed, independent of engine RNG and
    /// of how many candidates the caller evaluates, so a decision is
    /// reproducible and every portfolio sees the same shuffles.
    pub fn sample_pools(&self, board: &Pool, samples: usize) -> Vec<Pool> {
        let samples = samples.max(1);
        if self.draws == 0 || self.cats.is_empty() || self.deck_len == 0 {
            return vec![*board; samples];
        }
        let mut deck = Vec::with_capacity(self.deck_len);
        for &(vector, count) in &self.cats {
            deck.extend(std::iter::repeat_n(
                vector,
                count.usize_count(),
            ));
        }
        deck.resize(self.deck_len, [0; 8]);
        let mut pools = Vec::with_capacity(samples);
        let mut rng = 0x9E37_79B9_7F4A_7C15u64;
        let mut sampled = deck.clone();
        for _ in 0..samples {
            sampled.copy_from_slice(&deck);
            let mut pool = *board;
            for k in 0..self.draws {
                // xorshift64*
                rng ^= rng >> 12;
                rng ^= rng << 25;
                rng ^= rng >> 27;
                let span = (self.deck_len - k) as u64;
                let index =
        k + (rng.wrapping_mul(0x2545_F491_4F6C_DD1D) % span.u64_count()).usize_count();
                sampled.swap(k, index);
                for (have, extra) in pool.iter_mut().zip(sampled[k]) {
                    *have = have.saturating_add(extra);
                }
            }
            pools.push(pool);
        }
        pools
    }
}

/// `P(need satisfied)` over pre-sampled pools.
pub fn pass_probability(pools: &[Pool], need: &Acc) -> f64 {
    if pools.is_empty() {
        return 0.0;
    }
    pools.iter().filter(|pool| feasible(pool, need)).count() as f64 / pools.len() as f64
}

// -- Public-information opponent model ------------------------------------

/// Whether the opponent's live zone is a fact or a forecast.
///
/// This distinction is the largest single defect v8 shipped with, and it was
/// invisible until the model was scored against the engine's own verdicts.
///
/// Sets are committed face-down, in attacker order (8.2.2). The SECOND attacker
/// sees the first attacker's set SIZE, and 8.4.3.2 makes that size decisive: a
/// sole passer places regardless of contents. The FIRST attacker sees nothing,
/// because the second attacker's set does not exist yet - and an empty live
/// zone is the NORMAL state at that point in the phase order, not evidence of a
/// fold.
///
/// The model read `live_card_zone.len()` as a commitment either way, so for the
/// first attacker it read "not yet chosen" as "chose nothing", set the
/// opponent's pass probability to exactly zero, and concluded that any check it
/// passed was a free placement. Measured over 1762 first-attacker live phases
/// against the engine's verdicts: the model predicted `P(place) = 0.589` and
/// `P(they place) = 0.000`; the truth was `0.154` and `0.157`, with the
/// opponent committing and passing on 47.9% of them. The same model read as the
/// second attacker - where the zone IS a fact - predicted `0.437` against a
/// truth of `0.428`.
///
/// The consequence is not a mistuned number. As first attacker the live set
/// collapses to "maximise the chance my own check passes", because score only
/// ever matters inside a comparison (section 2) and the model believed there
/// would not be one; the Main-phase leaf reads the same blind model, so its
/// development signal is wrong on the majority of turns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Commitment {
    /// The opponent has already set. Their zone is public information.
    Observed,
    /// We attack first. Their set does not exist yet and must be forecast.
    Unobserved,
}

/// Should the opponent model forecast the commitment, or read it?
///
/// In a live-set phase the answer is the phase itself. Outside one - the Main
/// phase, the mulligan - it is turn order (8.4.13): whoever is first attacker
/// this check will face a set that does not exist yet, and whoever is not gets
/// to see it.
pub fn commitment_of(gs: &GameState, me: u8) -> Commitment {
    use crate::game_state::Phase;
    match gs.current_phase {
        Phase::LiveCardSetSecondAttacker
        | Phase::FirstAttackerPerformance
        | Phase::SecondAttackerPerformance
        | Phase::LiveVictoryDetermination => Commitment::Observed,
        Phase::LiveCardSetFirstAttacker => Commitment::Unobserved,
        Phase::Main => {
            // During Main phase, NEITHER player has committed to live_card_zone
            // yet (observed == 0 by construction). Previously this returned
            // Observed for Second Attacker, causing OppModel::build to read
            // observed == 0 as "opponent already folded (pass_prob = 0)",
            // flattening live_v to 100% win on every Second-Attacker Main phase
            // (including 2-2 match point). Fixed by default (+2.55 pp pooled
            // across 2,000 paired games on 5 decks, 57/109, p = 0.00007).
            // `V15_OLD_MAIN_COMMIT=1` restores the pre-fix bug for ablation.
            static OLD: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            if *OLD.get_or_init(|| std::env::var("V15_OLD_MAIN_COMMIT").as_deref() == Ok("1")) {
                if gs.seat_player(me).is_first_attacker {
                    Commitment::Unobserved
                } else {
                    Commitment::Observed
                }
            } else {
                Commitment::Unobserved
            }
        }
        _ => {
            if gs.seat_player(me).is_first_attacker {
                Commitment::Unobserved
            } else {
                Commitment::Observed
            }
        }
    }
}

/// The forecast to use for an unobserved opponent set.
///
/// `V8_NO_ASSUME_COMMIT=1` restores the pre-fix behaviour (assume a fold), and
/// is kept as the ablation handle, because the measurement that settled the
/// question is the one that should be re-runnable: an unobserved commitment
/// read as a fold is a 3.8x over-estimate of `P(place)`, not a small bias.
///
/// `V8_ASSUME_SET` overrides the assumed set size and `V8_ASSUME_COMMIT` the
/// probability that the second attacker commits at all, so the rate can be
/// measured instead of asserted. The 48% figure came from the 1762-phase
/// sample; the corrected per-check join (`live_calibrate` 2026-10-29, 2000
/// games) measured 75.2% against v8's public board and that is the default
/// now — see `assume_commit_rate`.
/// `V8_OPP_GRADIENT` is off by default.
///
/// The opponent's pass probability is a hard threshold over `YIELD_PRIOR` and
/// takes 6 distinct values across 369 board/blade combinations, which is why
/// every opponent-horizon method in `V8_NEXT_METHODS.md` §6 measures nothing:
/// the model cannot express a rate of change. `with_board_sampled` replaces
/// that threshold with the same coverage sampler v8 uses for its own check, so
/// the value varies with the board.
///
/// On by default since 2026-10-29: with the corrected per-check join,
/// `live_calibrate` (2000 games, seed 23) measured the density recentring as
/// strictly helpful — opp_pass Brier 0.2274 -> 0.2150 alone, and the
/// commit-rate raise plus density together is the best measured combination
/// (opp_place 0.2484 -> 0.2193). Opt out with `V8_OPP_DENSITY=off` for A/B.
/// The yield distribution to price the opponent with, recentred on a measured
/// density unless `V8_OPP_DENSITY=off`.
///
/// ## Why this exists
///
/// `YIELD_PRIOR` above is a hand-picked distribution with a mean of **0.505**
/// blade-hearts per blade. Independent community calculation puts the real
/// figure at about **0.733** per yell
/// (note.com/miumi_loveca, "1回のエールでブレードハートがめくれる確率"), so the
/// prior is low by roughly 45%.
///
/// That matters more than a 45% error in a prior usually would, because of an
/// asymmetry this file created and never questioned: **v8 prices its own check
/// exactly**, by sampling the actual deck through `FlipSampler`, while pricing
/// the opponent's from this prior. So v8 knows its yield to the card and
/// guesses theirs to a constant, and in a mirror — the measurement configuration
/// this whole project runs in — the two answers describe the same deck.
///
/// The spread is kept and only the mean is moved, so the uncertainty the prior
/// encodes (a dense list and an empty one still differ) survives the
/// calibration. Rescaling every quantile by the same factor does that without
/// inventing a new shape, and the weights are untouched.
fn yield_prior(density: Option<f64>) -> Vec<(f64, f64)> {
    let prior_mean: f64 = YIELD_PRIOR.iter().map(|(y, w)| y * w).sum();
    match density {
        Some(d) if d.is_finite() && d > 0.0 && prior_mean > 0.0 => {
            let k = d / prior_mean;
            YIELD_PRIOR.iter().map(|(y, w)| (y * k, *w)).collect()
        }
        _ => YIELD_PRIOR.to_vec(),
    }
}

/// The measured blade density of the deck actually in play, or `None` when the
/// switch is off. Falls back to `None` (i.e. the prior) if the deck cannot be
/// read, so this can only ever make the model *less* wrong, never crash a turn.
fn measured_opp_density(gs: &GameState, me: u8, db: &CardDatabase) -> Option<f64> {
    if variant::env_once!(bool, std::env::var("V8_OPP_DENSITY").as_deref() == Ok("off")) {
        return None;
    }
    // V17 arm: the opponent's discard IS public information (stage, waitroom,
    // success zone, and a face-up live zone). Track it: start from the same
    // total blade-heart count our own deck implies, subtract the blade-heart
    // cards we have actually SEEN in the opponent's public zones, and divide
    // by the number of cards still hidden in their deck. This is a real
    // multiset update, unlike the old proxy which just reused OUR deck density.
    if variant::env_once!(bool, std::env::var("V17_OPP_DENSITY").as_deref() == Ok("1")) {
        let (_, own_density) = crate::bot::strategy_common::flip_stats(gs, me, db);
        let (_, opp) = gs.seated_pair(me);
        let mut seen = 0usize;
        let mut seen_bh = 0usize;
        let mut inspect = |cid: i16| {
            if cid >= 0 {
                if let Some(card) = db.get_card(cid) {
                    seen += 1;
                    if card.blade_heart.is_some() {
                        seen_bh += 1;
                    }
                }
            }
        };
        for &cid in &opp.stage.stage {
            inspect(cid);
        }
        for &cid in &opp.waitroom.cards {
            inspect(cid);
        }
        for &cid in &opp.success_live_card_zone.cards {
            inspect(cid);
        }
        // Face-down live-zone cards are public only as a COUNT, not an identity.
        if opp.live_card_zone.face_up {
            for &cid in &opp.live_card_zone.cards {
                inspect(cid);
            }
        }
        const DECK_SIZE: f64 = 60.0;
        if seen >= DECK_SIZE as usize {
            return None;
        }
        let remaining = (own_density * DECK_SIZE - seen_bh as f64) / (DECK_SIZE - seen as f64);
        return (remaining.is_finite() && remaining > 0.0)
            .then_some(remaining.clamp(0.02, 0.98));
    }
    let (_, density) = crate::bot::strategy_common::flip_stats(gs, me, db);
    (density.is_finite() && density > 0.0).then_some(density)
}

fn opp_gradient_enabled() -> bool {
    variant::env_once!(bool, std::env::var_os("V8_OPP_GRADIENT").is_some())
}

/// Ensemble determinization over the opponent's unknown heart composition.
/// See the `V8_OPP_ENSEMBLE` block in `build_with` for why §14.7's measured
/// inversion calls for it.
fn opp_ensemble_enabled() -> bool {
    variant::env_once!(bool, std::env::var_os("V8_OPP_ENSEMBLE").is_some())
}

/// `V8_OPP_SCORE_ICONS`: credit the opponent with the yell score icons we credit
/// ourselves. See the block above `score_dist`'s normalisation in `build_with`.
fn opp_score_icons_enabled() -> bool {
    variant::env_once!(bool, std::env::var_os("V8_OPP_SCORE_ICONS").is_some())
}

/// `V8_OPP_SAMPLED_YIELD`: price the opponent's yell yield from the deck in
/// play instead of `YIELD_PRIOR`. See the `build_with` block for the
/// measurement that motivates it and the assumption it makes in their place.
fn opp_sampled_yield_enabled() -> bool {
    variant::env_once!(bool, std::env::var_os("V8_OPP_SAMPLED_YIELD").is_some())
}

/// `V8_OPP_SAMPLED_SCORE`: the score axis only. See the `build_with` block for
/// why the score axis and the pass axis have to be measured apart.
fn opp_sampled_score_enabled() -> bool {
    variant::env_once!(bool, std::env::var_os("V8_OPP_SAMPLED_SCORE").is_some())
}

fn opp_sampled_yield_samples() -> usize {
    variant::env_once!(usize, {
        std::env::var("V8_OPP_YIELD_SAMPLES")
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|&n: &usize| (1..=4096).contains(&n))
            .unwrap_or(64)
    })
}

fn opp_ensemble_samples() -> usize {
    variant::env_once!(usize, {
        std::env::var("V8_OPP_ENSEMBLE_N")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|&n: &usize| (1..=4096).contains(&n))
            .unwrap_or(64)
    })
}

fn assume_commitment_enabled() -> bool {
    variant::env_once!(bool, std::env::var_os("V8_NO_ASSUME_COMMIT").is_none())
}

fn assume_set_size() -> usize {
    variant::env_once!(usize, {
        std::env::var("V8_ASSUME_SET")
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|&n: &usize| (1..=3).contains(&n))
            .unwrap_or(1)
    })
}

pub fn assume_commit_rate() -> f64 {
    variant::env_once!(f64, {
        std::env::var("V8_ASSUME_COMMIT")
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|w: &f64| w.is_finite() && *w > 0.0 && *w <= 1.0)
        // Measured 2026-10-29 (`live_calibrate`, 2000 games, seed 23, fixed
        // per-check join): the second attacker commits 75.2% of the time
        // against v8's public board, not the 55% guessed here. Raising it cut
        // opp_pass Brier 0.2274 -> 0.1895 and opp_place 0.2484 -> 0.2332;
        // combined with the measured density (default below) it is the best
        // of the nine switch combinations measured that day (0.2193).
            .unwrap_or(0.752)
    })
}

/// The measured second-attacker commit rate as a function of their PUBLIC
/// supply (stage hearts + blades), linearly interpolated over the response
/// table `live_calibrate` measured on 2026-10-29 (2000 games, seed 23, fixed
/// per-check join; ai_design/bot_v9_rebuild.md §11.5, "WHAT A FIRST ATTACKER
/// SHOULD ASSUME"):
///
/// ```text
/// opp board+blades   ~0     ~3     ~6     ~9    ~12    ~15    ~18    ~21    ~24
/// committed        0.000  0.474  0.656  0.805  0.942  0.940  0.906  0.897  0.936
/// ```
///
/// The scalar `assume_commit_rate` (0.752) is the supply-weighted mean of this
/// curve; it over-predicts commitment on a bare board by ~0.47 and
/// under-predicts it at 12+ supply by ~0.19. The table applies only to the
/// `Commitment::Unobserved` forecast — the first-attacker phase — which is
/// exactly the configuration it was measured in, so there is no distribution
/// shift. `V8_OPP_COMMIT_TABLE=off` restores the scalar for A/B.
fn measured_commit_rate(supply: i32) -> f64 {
    const TABLE: [(i32, f64); 9] = [
        (0, 0.000),
        (3, 0.474),
        (6, 0.656),
        (9, 0.805),
        (12, 0.942),
        (15, 0.940),
        (18, 0.906),
        (21, 0.897),
        (24, 0.936),
    ];
    if supply <= TABLE[0].0 {
        return TABLE[0].1;
    }
    let last = TABLE[TABLE.len() - 1];
    if supply >= last.0 {
        return last.1;
    }
    for w in TABLE.windows(2) {
        let (x0, y0) = w[0];
        let (x1, y1) = w[1];
        if supply <= x1 {
            let t = f64::from(supply - x0) / f64::from(x1 - x0);
            return y0 + t * (y1 - y0);
        }
    }
    last.1
}

/// What the guides allow us to infer about the opponent from public zones
/// only. Their hand, deck and set contents are never read.
#[derive(Clone, Debug)]
pub struct OppModel {
    /// How many cards the opponent committed to their live zone. The SIZE is
    /// public to the second attacker (8.2.2 sets face-down, 8.4.3.2 gives a
    /// sole passer the placement regardless of contents). Zero means they did
    /// not commit, which is why `pass_prob` is then exactly zero.
    pub set_size: usize,
    pub success: usize,
    /// `P(they achieve this printed score on a check)`, from their public
    /// board hearts and blades and the guides' score bands.
    pub score_dist: [f64; SCORE_SLOTS],
    /// `P(their committed set passes its own check)`.
    pub pass_prob: f64,
    /// Whether the set size above is observed or forecast. Kept in the model
    /// so the tie rule and any future diagnostic can tell "they set one card"
    /// from "we assume they set one card" - the two differ in exactly the case
    /// that was broken.
    pub commitment: Commitment,
    /// `P(they commit a set at all this check)`. 1.0 when observed; the
    /// forecast rate when they attack second and we cannot see them yet.
    pub commit_rate: f64,
    /// How many extra score points the opponent is expected to buy with the
    /// information our own set size gives them.
    ///
    /// ## This is the term the whole live-set model was missing
    ///
    /// 8.2.2 sets our cards face-down; 8.2.4 then lets the opponent set theirs;
    /// 8.3 is where anything is revealed. **The only thing that crosses the
    /// boundary is a COUNT.** They never see which card, only how many - and a
    /// count is exactly the signal they need, because in this deck a bigger set
    /// is a bigger score: the four lives score 1/2/4/7.
    ///
    /// Every other part of `OppModel` treats the opponent's score as a fixed
    /// distribution that our choice cannot move. That is a Nash-within-one-head
    /// error: it assumes we commit into a static environment when our own
    /// commitment is an input to what they can build. So the bot cannot see
    /// that showing a big set *invites* a bigger counter, and it picks its set
    /// as if the comparison were already booked.
    ///
    /// Measured context for why this matters more than it sounds: the whole
    /// score comparison turns on about a point (median deficit on a lost
    /// comparison is 1, p75 is 2), and 29% of contested checks are exact ties.
    /// One point of score is the entire game, and one extra card is several
    /// points - which is precisely what the opponent gets to answer.
    ///
    /// 0.0 is the shipped behaviour exactly. `v13` exists to find out whether
    /// the term is worth a non-zero weight at all before anyone decides it
    /// should have one.
    pub counter: f64,
    /// P(they pass | they must REACH score t), indexed by 	.
    /// See V8_PRESSURE in uild_with for why this is the largest term.
    pub pressure: [f64; SCORE_SLOTS],
    /// Whether pressure carries real information or is a flat placeholder.
    pub pressure_known: bool,
}

impl OppModel {
    /// ## EVALUATION TOOL — NOT A LEGAL BOT
    ///
    /// An exact model of the opponent, built by reading their **real** board and
    /// their **real** committed set. It cheats deliberately and must never be
    /// reachable from a shipped policy: it is an evaluation instrument, not a
    /// strategy.
    ///
    /// ## Why a cheating evaluator is the right instrument
    ///
    /// A best response needs the information it responds to. That is not a flaw
    /// in the instrument — it is what makes the result a *lower bound* rather
    /// than another guess. Timbers et al., *Approximate Exploitability:
    /// Learning a Best Response in Large Games*, IJCAI 2022 / arXiv:2004.09677,
    /// show that swapping the exact opponent policy for an approximate one only
    /// loosens the bound and still leaves it a valid lower bound.
    ///
    /// ## Why this is the only thing left that can find a bug
    ///
    /// Every intervention in this project's record is self-play. A symmetric
    /// change cannot move a symmetric win rate off 50%, so all of them are blind
    /// to any defect **both seats share** — and `v9` is compared almost
    /// exclusively against itself. A flaw in `v9` is therefore invisible to the
    /// entire existing record, and no further self-play tuning will surface it.
    ///
    /// This reads the opponent's true position, so it can win by exploiting a
    /// shared mistake. **The per-decision traces are the point**: a large win
    /// names the decisions `v9` gets wrong, and those become legitimate rules to
    /// encode. A small win means `v9` is genuinely hard.
    ///
    /// The set is a point mass, not a distribution: nothing is left to be
    /// uncertain about.
    pub fn omniscient(gs: &GameState, me: u8, db: &CardDatabase) -> Self {
        let opp = 1 - me;
        let board = board_pool(gs, opp, db);
        let sampler = FlipSampler::build(gs, opp, db);
        let pools = sampler.sample_pools(&board, flip_samples());
        let zone = &gs.seat_player(opp).live_card_zone;
        let mut score: i32 = expected_yell_score(gs, opp, db, active_blades(gs, opp, db));
        let mut need: Acc = [0i16; 11];
        for &cid in zone.cards.iter() {
            score += printed_score(db, cid);
            for (k, v) in need.iter_mut().zip(life_need(gs, cid).iter()) {
                *k += *v;
            }
        }
        let mut dist = [0.0f64; SCORE_SLOTS];
        if !zone.cards.is_empty() {
            dist[clamp_score(score)] = 1.0;
        }
        Self {
            set_size: zone.cards.len(),
            success: gs.seat_player(opp).success_live_card_zone.cards.len(),
            score_dist: dist,
            // 8.4.3.2: an empty live zone is no live and no placement.
            pass_prob: if zone.cards.is_empty() {
                0.0
            } else {
                pass_probability(&pools, &need)
            },
            commitment: Commitment::Observed,
            commit_rate: 1.0,
            counter: 0.0,
            pressure: [0.0; SCORE_SLOTS],
            pressure_known: false,
        }
    }

    /// `build_with`, plus the count-as-signal term. See `OppModel::counter`.
    pub fn with_counter(mut self, k: f64) -> Self {
        if k.is_finite() && k > 0.0 {
            self.counter = k;
        }
        self
    }

    /// `with_counter`, plus our published score: the opponent must REACH it.
    ///
    /// This is the `V8_PRESSURE` application point. `pass_prob` as built is the
    /// rate against the shipped bar (`2 * their_set_size`); under a published
    /// total they have to clear a bigger requirement, and `pressure[t]` is
    /// exactly `P(they clear enough to reach t)`. Only the forecast case is
    /// conditioned: when we attack second their commitment is already observed
    /// and already inside the model, so re-deriving it from a score we would
    /// publish *after* they committed would be fiction.
    pub fn under_our_score(&self, our_score: i32) -> Self {
        if !self.pressure_known || our_score <= 0 {
            return self.clone();
        }
        if matches!(self.commitment, Commitment::Observed) {
            return self.clone();
        }
        let need = clamp_score(our_score).saturating_sub(1);
        let mut out = self.clone();
        if self.pass_prob > 0.0 && self.commit_rate > 0.0 {
            out.pass_prob = (self.pressure[need] * self.commit_rate).clamp(0.0, 1.0);
        }
        out
    }

    pub fn build(gs: &GameState, me: u8, db: &CardDatabase) -> Self {
        Self::build_with(gs, me, db, commitment_of(gs, me), false)
    }

    /// v15 solver only: cap the assumed opponent live requirement by what their
    /// public board can plausibly reach. v8 keeps the original `2 * set_size`
    /// bar so paired A/B against v8 is not contaminated by the arm.
    pub fn build_for_solver(gs: &GameState, me: u8, db: &CardDatabase) -> Self {
        let cap_bar = variant::env_flag("V15_OPP_BAR");
        Self::build_with(gs, me, db, commitment_of(gs, me), cap_bar)
    }

    /// Build the model, given whether the opponent's zone is readable.
    pub fn build_with(
        gs: &GameState,
        me: u8,
        db: &CardDatabase,
        commitment: Commitment,
        cap_bar: bool,
    ) -> Self {
        let (_, opp) = gs.seated_pair(me);
        let observed = opp.live_card_zone.cards.len();
        // An unobserved zone is empty by construction, never by choice, so the
        // forecast replaces it rather than reading it. `V8_NO_ASSUME_COMMIT`
        // restores the pre-fix reading - empty means fold - which is the
        // ablation that keeps the measurement re-runnable.
        let forecast = commitment == Commitment::Unobserved
            && observed == 0
            && assume_commitment_enabled();
        let set_size = if forecast {
            assume_set_size()
        } else {
            observed
        };
        let success = opp.success_live_card_zone.cards.len();
        let yield_source = measured_opp_density(gs, me, db);

        let hearts = stats_pipeline::stage_hearts(
            &opp.stage.stage,
            db,
            &gs.mods.heart_override,
            &gs.mods.heart_copy,
            &gs.mods.heart_color_multiplier,
            &gs.mods.heart_modifiers,
        );        let board_total: i32 = hearts.hearts.values().map(|v| i32::from(*v)).sum();
        let blades = i32::from(opp.stage.total_blades(
            db,
            &gs.mods.blade_modifiers,
            &gs.mods.orientation_modifiers,
            false,
        ));

        // Capability distribution: for each yield quantile, which score bands
        // their supply reaches. Total supply is used as the summary because
        // the flip COLORS are unknown - a heart of the wrong color is worth
        // nothing, so total supply is an upper bound and the quantile spread
        // carries the color risk.
        //
        // `V8_OPP_SAMPLED_YIELD=1` replaces the yield QUANTILES with the ones
        // the deck actually in play produces at the opponent's blade count,
        // sampled through the same `FlipSampler` that prices our own check.
        //
        // WHY, measured (100 games, seed 11, `V8_CAL2` joined against the
        // arena's own live-result log, 1324 decisions):
        //
        //     turn            1      2      3      4      5      6
        //     modelled E[opp] 0.50  0.89  1.25  1.57  2.02  2.56
        //     observed   opp  1.00  1.56  1.94  2.49  3.40  4.21
        //     gap            -0.50 -0.67 -0.70 -0.92 -1.38 -1.64
        //
        // The model under-predicts the opponent's score, and the error GROWS
        // with the turn. That shape is the signature of a per-blade bias: the
        // error is `blades * (assumed yield - real yield)`, and the mean of
        // `YIELD_PRIOR` is 0.505 blade-hearts per blade against the ~0.733
        // this file's own docstring cites. At 2 blades that is 0.5 hearts, at 8
        // blades 1.8 - which is the measured column.
        //
        // This matters more than a one-point bias usually would, because the
        // score comparison decides more than half of all live phases and the
        // deciding margin is ONE point (§14.2: +1 wins 33/33, -1 loses 32/32).
        // `V8_OPP_SCORE_BIAS` is the knob for a constant version of this and
        // cannot express a bias that scales with the board; a constant shift
        // large enough for T6 over-predicts T1 by more than a point.
        //
        // The sampler reads OUR decklist to stand in for theirs - the same
        // substitution `FlipSampler::build_with_draws` and `with_board_sampled`
        // already make and document, and in the mirror configuration this
        // project measures in, the two lists are the same list.
        //
        // `V8_OPP_SAMPLED_SCORE` and `V8_OPP_SAMPLED_YIELD` are deliberately
        // separate arms, because the two consumers behave differently and the
        // combined switch is not a fair test of either:
        //
        // * `score_dist` decides WHICH CARD. The published doctrine for this
        //   game is that you can read the opponent's maximum score this turn off
        //   their board - hearts and blades are public - and that spending a 1pt
        //   live against a board that can reach 2 is mostly waste
        //   (note.com/miya_duel/n/n1cefd065b054: "相手の場にあるハートの数や
        //   ブレードの数を見れば相手がそのターンに出せる最大のスコアは予測
        //   することができます" and "無駄なライブカードは切らない"). The score
        //   band table this loops over is the same table that guide states as
        //   doctrine: 1pt needs 3-4 hearts, 2pt 5-6 (SCORE_MEDIAN/SCORE_MAX).
        //
        // * `clears` decides WHETHER TO SHOW UP AT ALL, and its only effect is on
        //   the fold. Measured together, correcting the yield moved 11-62 games
        //   in 1200 and won nothing (p=1.000 / 0.503 / 0.162), because raising
        //   the opponent's pass probability pushes toward folding and that
        //   swamps any improvement in the card choice behind it.
        //
        // So the score arm alone is the one that tests the doctrine, and it is
        // the arm that has never been run.
        let sampled_score: Option<Vec<i32>> = if opp_sampled_score_enabled() && blades > 0 {
            Some(
                FlipSampler::build_with_draws(gs, me, db, usize::try_from(blades).unwrap_or(0))
                    .sample_pools(&[0i16; 8], opp_sampled_yield_samples())
                    .iter()
                    .map(|pool| pool.iter().map(|v| i32::from(*v)).sum())
                    .collect(),
            )
        } else {
            None
        };
        let sampled_yield: Option<Vec<i32>> = if opp_sampled_yield_enabled() && blades > 0 {
            Some(
                FlipSampler::build_with_draws(gs, me, db, usize::try_from(blades).unwrap_or(0))
                    .sample_pools(&[0i16; 8], opp_sampled_yield_samples())
                    .iter()
                    .map(|pool| pool.iter().map(|v| i32::from(*v)).sum())
                    .collect(),
            )
        } else {
            None
        };
        let mut score_dist = [0.0f64; SCORE_SLOTS];
        match &sampled_score {
            Some(totals) if !totals.is_empty() => {
                let n = totals.len() as f64;
                for &yield_hearts in totals.iter() {
                    let supply = board_total + yield_hearts;
                    for score in 0..SCORE_SLOTS {
                        if supply >= SCORE_MAX[score] {
                            score_dist[score] += 1.0 / n;
                        } else if supply >= SCORE_MEDIAN[score] {
                            score_dist[score] += 0.5 / n;
                        }
                    }
                }
            }
            _ => {
                for (yield_hearts, weight) in yield_prior(yield_source) {
                    let supply = board_total
                        + crate::constants::score_to_i32_rounded(blades as f64 * yield_hearts);
                    for score in 0..SCORE_SLOTS {
                        if supply >= SCORE_MAX[score] {
                            score_dist[score] += weight;
                        } else if supply >= SCORE_MEDIAN[score] {
                            score_dist[score] += weight * 0.5;
                        }
                    }
                }
            }
        }
        // `V8_OPP_SCORE_ICONS`: shift the opponent's score distribution up by the
        // score icons their own yell will bank.
        //
        // The yell's [score +1] icons are added to OUR total before the
        // comparison and never to the opponent's, so an equal-printed-score check
        // is priced as though we bank icons and they cannot. That asymmetry has a
        // measured cost: over the 349 contested checks in a 300-game trace where
        // the printed scores are EQUAL and both sides passed - 55% of all
        // contested checks, so the comparison falls entirely to the icons -
        // v9 wins 21.5%, and 3.3% on turn 1. A sign test on 349 near-coin-flips
        // does not land at p = 0.0000 by accident.
        //
        // The icons are NOT biased, which is what makes this a model error rather
        // than luck: v9 banks 0.291 per check against v7's 0.279 and the
        // realised surplus is symmetric to within 0.04 at every turn. The bias is
        // in the SHAPE - at turn 1 v9 is ahead in 4.5% of these checks with a
        // mean surplus of +0.012, so it almost never takes the edge and when it
        // does it takes it large. That is the signature of a model pricing ties
        // more generously than ties arrive, and `contested_masses` builds the tie
        // mass from this distribution.
        //
        // §28.9 measured this at 3600 games and called it a null, which was the
        // right call at that power and the wrong power. The two proper tests of
        // the same idea - a uniform `p_place` rescale (§28.20, null at 15,000)
        // and the band table (§28.7, -20) - do not isolate the tie mass from the
        // rest of the value. This arm is the specific one.
        if opp_score_icons_enabled() {
            let bonus = expected_yell_score(gs, 1 - me, db, blades) as f64;
            if bonus > 0.0 {
                let whole = (bonus.floor() as usize).min(SCORE_SLOTS - 1);
                let frac = bonus - whole as f64;
                let mut shifted = [0.0f64; SCORE_SLOTS];
                for (s, w) in score_dist.iter().enumerate() {
                    if *w <= 0.0 {
                        continue;
                    }
                    let lo = (s + whole).min(SCORE_SLOTS - 1);
                    let hi = (s + whole + 1).min(SCORE_SLOTS - 1);
                    shifted[lo] += w * (1.0 - frac);
                    shifted[hi] += w * frac;
                }
                score_dist = shifted;
            }
        }
        let total: f64 = score_dist.iter().sum();
        if total > 0.0 {
            for value in score_dist.iter_mut() {
                *value /= total;
            }
        } else {
            score_dist[0] = 1.0;
        }

        // `V8_OPP_SCORE_BIAS=<k>` shifts the opponent's score distribution up by
        // k slots.
        //
        // Measured over 187 committed opponent sets (V8_CAL2 joined against the
        // arena's own verdict log): the model's expected opponent score was
        // **1.67** against a realised **2.60** - a **-0.93 under-prediction**,
        // with 47.1% of cases more than a point low versus 11.2% over-high.
        //
        // That matters far more than 0.93 usually would. The score comparison
        // decides 51.2% of live phases (§14.2), and there **+1 wins 33/33 while
        // -1 loses 32/32** - the deciding margin is a single point. A systematic
        // ~1-point bias IS that margin, and erring this way means the bot
        // believes it is ahead in precisely the comparisons it is losing.
        //
        // The direction is trustworthy because the distribution still carries
        // signal - pearson r = 0.601 between predicted and realised - so this is
        // a mis-centred prior, not the inverted-and-flat failure `pass_prob` had
        // (§14.7). That distinction is why this one is actionable and that one
        // was not.
        let score_bias = variant::env_once!(i32, {
            std::env::var("V8_OPP_SCORE_BIAS")
                .ok()
                .and_then(|v| v.parse::<i32>().ok())
                .filter(|&k| (-4..=4).contains(&k))
                .unwrap_or(0)
        });
        if score_bias != 0 {
            let mut shifted = [0.0f64; SCORE_SLOTS];
            for (slot, w) in score_dist.iter().enumerate() {
                let dst = (slot as i32 + score_bias).clamp(0, SCORE_SLOTS as i32 - 1) as usize;
                shifted[dst] += *w;
            }
            score_dist = shifted;
        }

        // Whether they pass at all: they commit a set they believe will pass,
        // so the bar is the median requirement of a set roughly worth
        // `2 * set_size` points.
        //
        // When the commitment is a FORECAST, this is the probability they both
        // commit and pass - the product, because either half failing means they
        // place nothing. The bar itself is the same, evaluated against the
        // assumed set size, so the forecast is conditioned on their public
        // board rather than being a flat rate: a second attacker with a big
        // board commits more reliably than one with an empty stage.
        let target = (2 * set_size).clamp(1, SCORE_SLOTS - 1).i32_count();
        let mut bar = score_median_hearts(target);
        let my_successes = gs.seat_player(me).success_live_card_zone.cards.len();
        if cap_bar && bar >= 10 && my_successes >= 1 && success >= 1 {
            // A set of N cards is usually ONE live plus N-1 junk, not an N-live
            // combo worth 2N points. Deriving the assumed live requirement from
            // `2 * set_size` therefore explodes for the common 3-card set
            // (bar = score_median_hearts(6) = 14 hearts), making `clears` assert
            // the opponent cannot pass even when their public board easily
            // clears a 2-point live. Cap the bar by the score their board can
            // plausibly reach (already summarised in `score_dist`), which keeps
            // a rational-opponent model: they choose a live within their supply.
            let expected_score: f64 = score_dist
                .iter()
                .enumerate()
                .map(|(s, &p)| s as f64 * p)
                .sum();
            let cap = score_median_hearts(expected_score.round() as i32).max(2);
            bar = bar.min(cap);
        }
        // `V8_PRESSURE`: their pass probability as a function of the score WE
        // publish, indexed by our total. Computed now, resolved after `clears`.
        //
        // ## Why this is the biggest remaining term
        //
        // 43% of all placements come from the OPPONENT failing their own check
        // (measured: they pass 55.7% of committed checks). That is the single
        // largest source of placements in the game, and until now it was
        // exogenous — `bar` came from THEIR set size alone:
        //
        //     let target = (2 * set_size).clamp(1, ...);
        //     let bar    = score_median_hearts(target);
        //
        // which never mentions what we published. But 8.4.6 compares TOTALS, so
        // to place at all they must reach `our_score + 1`, and a bigger score
        // needs a bigger requirement. **Publishing a high score therefore
        // suppresses their pass rate** — a channel our own play can push which
        // the bot cannot currently express.
        //
        // This is a different mechanism from `OppModel::counter`, which refuted
        // at -6 pp. That one shifted the score COMPARISON — who wins when both
        // pass. This one shifts whether they pass AT ALL, feeding the term that
        // produces 43% of placements rather than the small correction on `we_c`.
        //
        // It is also why this is not the `V8_COMMIT_GAME` equilibrium, which was
        // behaviourally identical to the control: a constant shift across
        // candidates cannot reorder them, but a per-candidate bar can, because
        // `our_score` differs between candidates.
        let sampled_pressure: Option<[f64; SCORE_SLOTS]> = match sampled_yield {
            Some(ref totals) if !totals.is_empty() => {
                let n = totals.len() as f64;
                Some(core::array::from_fn(|slot| {
                    // To beat a total of `slot` they must REACH slot + 1.
                    let need = score_median_hearts(slot as i32 + 1);
                    (totals.iter().filter(|&&t| board_total + t >= need).count() as f64 / n)
                        .min(1.0)
                }))
            }
            // Without the coverage sampler, fall back to `YIELD_PRIOR` — the same
            // hand-fitted yield distribution the shipped `clears` already uses, so
            // the pressure curve carries no NEW assumption. It is a hard
            // threshold, but it still varies with the target, which is all this
            // term needs.
            _ => Some(core::array::from_fn(|slot| {
                let need = score_median_hearts(slot as i32 + 1);
                YIELD_PRIOR
                    .iter()
                    .filter(|(yield_per_blade, _)| {
                        f64::from(board_total) + yield_per_blade * blades as f64 >= f64::from(need)
                    })
                    .map(|(_, w)| *w)
                    .sum::<f64>()
                    .min(1.0)
            })),
        };
        // `V8_OPP_ENSEMBLE`: ensemble determinization over the opponent's
        // UNKNOWN heart composition, replacing the single hard threshold.
        //
        // §14.7 measured `clears` to be inverted and flat - realized 86.2-88.3%
        // in every predicted bucket, including the bucket that asserts they
        // fold - which is the textbook **strategy fusion** defect (Frank &
        // Basin): one guess about hidden information treated as truth. The
        // published remedy is to sample MANY consistent opponent states and
        // aggregate (Cowling/Ward/Powley, IEEE TCIAIG 2012; Kruse & Bartels,
        // IPMU 2018), and they report most of the available gain comes from
        // declining to trust a single guess.
        //
        // The distinction from the step function: instead of gating one
        // aggregate `supply >= bar`, this draws many (board, yield) pairs and
        // asks each one independently whether it clears, so a wrong prior
        // degrades the average smoothly instead of switching the whole term
        // to zero at a threshold. The yield values remain the one hand-fitted
        // input -- their decklist is hidden -- but they are now summed over a
        // distribution of boards rather than compared against one.
        let clears = if let Some(totals) = &sampled_yield {
            // Same sampled yields `score_dist` was built from. Reading the
            // opponent's supply from one quantity in both places is the point:
            // a model that believes their yield is 0.505 per blade in the
            // score comparison and 0.733 in the pass comparison is not a
            // model of the opponent, it is two models averaged by accident.
            let n = totals.len() as f64;
            let acc = totals
                .iter()
                .filter(|&&t| board_total + t >= bar)
                .count() as f64;
            (acc / n).min(1.0)
        } else if opp_ensemble_enabled() {
            let samples = opp_ensemble_samples();
            let prior = yield_prior(yield_source);
            let total: f64 = prior.iter().map(|(_, w)| *w).sum();
            let mut acc = 0.0;
            let mut rng = 0x9E37_79B9_7F4A_7C15u64;
            let mut unit = || {
                rng = rng
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                (rng >> 11) as f64 / (1u64 << 53) as f64
            };
            for _ in 0..samples {
                // Walk the prior once per sample. `prior` is an already
                // renormalised weighted case list, so walking it IS sampling it.
                let mut pick = unit() * total.max(1e-9);
                let mut yield_hearts = prior.first().map(|p| p.0).unwrap_or(0.0);
                for (y, w) in &prior {
                    if pick <= *w {
                        yield_hearts = *y;
                        break;
                    }
                    pick -= *w;
                }
                // Spread the observed board by the uncertainty in what is on
                // their stage: a fraction of the prior yield spread, since we
                // cannot see member identities (8.2.2 hides contents).
                let jitter = (unit() - 0.5) * 2.0;
                let eff_yield = (yield_hearts + jitter * 0.35).max(0.0);
                let supply =
                    board_total + crate::constants::score_to_i32_rounded(blades as f64 * eff_yield);
                if supply >= bar {
                    acc += 1.0;
                }
            }
            (acc / samples as f64).min(1.0)
        } else {
            yield_prior(yield_source)
                .iter()
                .filter(|(yield_hearts, _)| {
                    board_total
                        + crate::constants::score_to_i32_rounded(blades as f64 * yield_hearts)
                        >= bar
                })
                .map(|(_, weight)| *weight)
                .sum::<f64>()
                .min(1.0)
        };
        let commit_rate = if forecast {
            if variant::env_once!(bool, std::env::var("V8_OPP_COMMIT_TABLE").as_deref() == Ok("off")) {
                assume_commit_rate()
            } else {
                measured_commit_rate(board_total + blades)
            }
        } else {
            1.0
        };
        // `V8_OPP_CLEARED=<p>` replaces the `clears` step function with a
        // constant. This is the falsification test for §14.7, which measured
        // that `clears` is INVERTED and flat: the realized opponent pass rate
        // was 86.2-88.3% in every predicted bucket, including the bucket where
        // the model asserts they fold (86.4%). If that reading is right, setting
        // `clears` to a flat measured rate must be near-bit-identical, because
        // the quantity being replaced carries no information.
        //
        // If it is NOT identical, §14.7 is wrong: the step function was carrying
        // signal that the bucket analysis missed, and that signal is worth more
        // than the calibration it appeared to lack. Either result is informative
        // and both are cheap at n=1200.
        let clears = variant::env_once!(Option<f64>, {
            std::env::var("V8_OPP_CLEARED")
                .ok()
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|p| (0.0..=1.0).contains(p))
        })
        .unwrap_or(clears);
        let pass_prob = if set_size == 0 {
            0.0
        } else {
            clears * commit_rate
        };
        // Without a sampled yield there is nothing to condition on, so the
        // honest fallback is the shipped bar for every target. Degrading to known
        // behaviour beats inventing a slope.
        let pressure = sampled_pressure.unwrap_or_else(|| core::array::from_fn(|_| clears));

        log::debug!(
            "v8 opp t{} me{} {} zone={observed} modelled_set={set_size} board={board_total} \
             blades={blades} bar={bar} clears={clears:.3} commit={commit_rate:.3} \
             pass={pass_prob:.3}",
            gs.turn_number,
            me,
            match commitment {
                Commitment::Observed => "observed",
                Commitment::Unobserved => "FORECAST",
            },
        );

        Self {
            set_size,
            success,
            score_dist,
            pass_prob,
            commitment,
            commit_rate,
            counter: 0.0,
            pressure,
            pressure_known: sampled_pressure.is_some(),
        }
    }

    /// The same model, re-evaluated as if the opponent's public board had
    /// reached `board_total` hearts and `blades` blades.
    ///
    /// `build_with` reads the opponent's board once, and during our own Main
    /// phase that board cannot change — so re-reading it per search node would
    /// return an identical model. That is why "refresh the opponent model
    /// through the search" (V8_NEXT_METHODS.md §6.5) is a no-op as written: it
    /// is aimed at depth, and the staleness is in the *horizon*, not the depth.
    ///
    /// The horizon term in `v8_main::leaf_value` runs our forward walk two
    /// turns ahead and then prices the opponent at their CURRENT board, so the
    /// opponent never grows in a term whose whole purpose is to see the race
    /// two turns out. Both players draw the same cards and gain the same
    /// energy each turn (section 3.2), so the fair correction is to advance
    /// theirs by the same amount ours advanced. This is a symmetry ASSUMPTION,
    /// not a forecast of them: their hand and deck are hidden and are never
    /// read. It is worth stating that plainly, because the alternative — the
    /// status quo — is also an assumption, and it is the one that says the
    /// opponent stands still while we race.
    ///
    /// The set size, commitment and success count are carried over unchanged:
    /// a two-turn projection of their board is not a projection of what they
    /// will set, and inventing one would be a second assumption stacked on the
    /// first.
    pub fn with_board(&self, board_total: i32, blades: i32) -> Self {
        // The horizon projection has no game state of its own to measure a
        // density from, so it keeps the uncalibrated prior. `build_with` is
        // where the measured density enters.
        self.with_board_calibrated(board_total, blades, None)
    }

    pub fn with_board_calibrated(
        &self,
        board_total: i32,
        blades: i32,
        yield_source: Option<f64>,
    ) -> Self {
        let mut score_dist = [0.0f64; SCORE_SLOTS];
        for (yield_hearts, weight) in yield_prior(yield_source) {
            let supply =
                board_total + crate::constants::score_to_i32_rounded(blades as f64 * yield_hearts);
            for score in 0..SCORE_SLOTS {
                if supply >= SCORE_MAX[score] {
                    score_dist[score] += weight;
                } else if supply >= SCORE_MEDIAN[score] {
                    score_dist[score] += weight * 0.5;
                }
            }
        }
        let total: f64 = score_dist.iter().sum();
        if total > 0.0 {
            for value in score_dist.iter_mut() {
                *value /= total;
            }
        } else {
            score_dist[0] = 1.0;
        }

        let target = (2 * self.set_size).clamp(1, SCORE_SLOTS - 1).i32_count();
        let bar = score_median_hearts(target);
        let clears = YIELD_PRIOR
            .iter()
            .filter(|(yield_hearts, _)| {
                board_total
                    + crate::constants::score_to_i32_rounded(blades as f64 * yield_hearts)
                    >= bar
            })
            .map(|(_, weight)| *weight)
            .sum::<f64>()
            .min(1.0);
        // The commit rate is a function of THEIR public supply
        // (`measured_commit_rate`), so a projection to a hypothetical board has
        // to re-price it. Freezing the observed board's rate collapsed the
        // projection: built at supply 0 the frozen rate is 0.0, and then every
        // projected board had `pass_prob = clears * 0 = 0` — one distinct value
        // across the whole 0..=40 x 0..=8 grid, where the model used to have
        // six. An observed set is a fact, not a rate, so it keeps its own.
        let commit_rate = if self.commitment == Commitment::Unobserved {
            measured_commit_rate(board_total + blades)
        } else {
            self.commit_rate
        };
        let pass_prob = if self.set_size == 0 {
            0.0
        } else {
            clears * commit_rate
        };
        Self {
            set_size: self.set_size,
            success: self.success,
            score_dist,
            pass_prob,
            commitment: self.commitment,
            commit_rate,
            counter: self.counter,
            pressure: self.pressure,
            pressure_known: self.pressure_known,
        }
    }

    /// Re-evaluate the model against a projected board, using the coverage
    /// sampler instead of the hard threshold.
    ///
    /// ## Why this exists
    ///
    /// `build_with` decides whether the opponent clears their bar with a step
    /// function: `clears` sums `YIELD_PRIOR` weights gated on `supply >= bar`
    /// and clamps to 1.0. Across 369 board/blade combinations covering the
    /// guides' entire real range the resulting `pass_prob` takes **6 distinct
    /// values**. `V8_OPP_HORIZON` — which re-evaluates this model against their
    /// board two turns further along — consequently produced **zero discordant
    /// games in 400**: p=1.00, every one of 16163 actions identical. Not a small
    /// effect under the noise floor; the model was handed a question it is
    /// structurally unable to answer, because "the opponent is catching up" is
    /// not a thing a six-valued step function can say.
    ///
    /// ## The replacement
    ///
    /// Price their check the way v8 prices its own: sample the deck, draw
    /// `blades` cards, ask whether the pool covers the requirement. That
    /// returns a continuous value, so a board one heart short of the bar scores
    /// differently from one three hearts short.
    ///
    /// Two things are honest limitations, not oversights. The bar is a *count*
    /// (`score_median_hearts`) and we spread it across colours using our own
    /// deck's distribution, because their deck is hidden and ours is the only
    /// card pool available; and we draw from ours rather than theirs. Both are
    /// assumptions that the threshold version was also making — it assumed a
    /// hard yield and ignored colour entirely — and this one at least varies
    /// with the board.
    pub fn with_board_sampled(
        &self,
        gs: &GameState,
        me: u8,
        db: &CardDatabase,
        board_total: i32,
        blades: i32,
    ) -> Self {
        if !opp_gradient_enabled() {
            return self.with_board(board_total, blades);
        }
        let mut projected = self.with_board(board_total, blades);
        if self.set_size == 0 || blades <= 0 {
            return projected;
        }
        let target = (2 * self.set_size).clamp(1, SCORE_SLOTS - 1).i32_count();
        let bar = score_median_hearts(target);
        if bar <= 0 {
            projected.pass_prob *= self.commit_rate;
            return projected;
        }
        // Spread the bar across the colours a deck actually holds, in the
        // proportions this deck holds them. Their deck is hidden; ours is the
        // only card pool available, and a bare count would be satisfied by any
        // cards at all, which is the same colour-blindness the old threshold
        // had.
        let sampler = FlipSampler::build_with_draws(gs, me, db, usize::try_from(blades).unwrap_or(0));
        let totals = sampler.deck_colour_totals();
        let total_in_deck: i32 = totals.iter().sum();
        if total_in_deck <= 0 {
            return projected;
        }
        let mut need: Acc = [0; 11];
        for c in 0..8usize {
            need[c] = (bar * totals[c]).div_euclid(total_in_deck) as i16;
        }
        // Rounding down leaves the pooled requirement short of the bar, which
        // would make the opponent look better than a whole-heart count says.
        let placed: i32 = need[0..8].iter().map(|&v| i32::from(v)).sum();
        if placed < bar {
            let biggest = (0..8usize).max_by_key(|&c| i32::from(need[c])).unwrap_or(0);
            need[biggest] += (bar - placed) as i16;
        }
        let board: Pool = {
            let mut b = [0i16; 8];
            let mut left = board_total;
            for c in 0..8usize {
                if left <= 0 {
                    break;
                }
                let take = left.min(i32::from(need[c]));
                b[c] = take as i16;
                left -= take;
            }
            b
        };
        let pools = sampler.sample_pools(&board, flip_samples());
        let sampled = pass_probability(&pools, &need);
        projected.pass_prob = (sampled * self.commit_rate).min(1.0);
        projected
    }

    /// Highest printed score this model expects the opponent to reach, i.e. the
    /// top score band carrying meaningful mass.
    ///
    /// This is the "what can they score this turn" number the published guides
    /// tell you to read off their board: their hearts and their blades are both
    /// public, and the score bands are the guides' own. A tie is deliberately
    /// treated as reachable, because a check lost on equal printed score is
    /// still lost when the score icons go the other way.
    pub fn top_score(&self) -> i32 {
        let mut best = 0;
        for (score, weight) in self.score_dist.iter().enumerate() {
            if *weight >= crate::bot::v8_live::band_min_mass() {
                best = score;
            }
        }
        best.i32_count()
    }

    /// Placement masses inside a contested check, from rules 8.4.6 / 8.4.7.1.
    ///
    /// A tie only places for a player who is below two successes (8.4.7.1), so
    /// a tie is worth nothing to a player at match point. That is exactly why v7
    /// needed a `+1` score surcharge in its minimum-win rule; here it falls out of
    /// the payoff.
    pub fn contested_masses(
        &self,
        our_score: i32,
        our_set_size: usize,
        our_success: usize,
    ) -> (f64, f64, f64) {
        // The count they can see raises the score they are building to beat.
        // `self.set_size` is what they actually committed when we attack second
        // and it is already inside `score_dist`, so the shift is only for the
        // forecast case - us attacking first, where they will choose their set
        // size *after* seeing ours. Applying it unconditionally would double
        // count the observed case.
        let lift = if matches!(self.commitment, Commitment::Unobserved) {
            (self.counter * our_set_size as f64).round() as i32
        } else {
            0
        };
        let mut below = 0.0;
        let mut above = 0.0;
        let idx = clamp_score(our_score + lift).max(0) as usize;
        for (score, weight) in self.score_dist.iter().enumerate() {
            if *weight <= 0.0 {
                continue;
            }
            if score < idx {
                below += weight;
            } else if score > idx {
                above += weight;
            }
        }
        let tie = if lift > 0 { 0.0 } else { self.score_dist[idx] };
        let we_tie_place = our_success < 2;
        let they_tie_place = self.success < 2;
        let we_place = below + if we_tie_place { tie } else { 0.0 };
        let they_place = above + if they_tie_place { tie } else { 0.0 };
        let both = if we_tie_place && they_tie_place { tie } else { 0.0 };
        (we_place.min(1.0), they_place.min(1.0), both)
    }
}

// -- Check outcome: the single currency of v8 ------------------------------

/// Outcome of one check, in the only units that matter: placements and rule
/// payoff. docs/BOT_STRATEGY.md section 2: "Every won check places exactly ONE
/// card no matter the margin (8.4.7). Score only matters inside a contested
/// comparison - so P(win the comparison) is the ONLY quality metric."
#[derive(Clone, Copy, Debug)]
pub struct CheckOutcome {
    /// `P(we pass our own check)`.
    pub p_pass: f64,
    /// `P(we place a card in the success zone this check)`.
    pub p_place: f64,
    /// `P(they place a card this check)`.
    pub opp_place: f64,
    /// Expected value: rule payoff in {-1, 0, +1} plus the placement credit.
    pub value: f64,
}

/// Rule payoff of FINAL success counts (1.2.1.1 / 1.2.1.2).
pub fn rule_payoff(my_final: usize, opp_final: usize) -> f64 {
    if my_final >= 3 && opp_final >= 3 {
        0.0
    } else if my_final >= 3 {
        1.0
    } else if opp_final >= 3 {
        -1.0
    } else {
        0.0
    }
}

/// Combine our pass probability with the public opponent model into the joint
/// placement distribution and the expected value.
pub fn check_outcome(
    p_pass: f64,
    our_score: i32,
    our_set_size: usize,
    our_success: usize,
    opp: &OppModel,
) -> CheckOutcome {
    let opp_pass = opp.pass_prob;
    let (we_c, they_c, both_c) = opp.contested_masses(our_score, our_set_size, our_success);

    let contested = p_pass * opp_pass;
    // Passing alone wins the check outright (8.4.3.2): score is irrelevant.
    let p_place = p_pass * (1.0 - opp_pass) + contested * we_c;
    let opp_place = opp_pass * (1.0 - p_pass) + contested * they_c;

    let both = contested * both_c;
    let ours_only = (p_place - both).max(0.0);
    let theirs_only = (opp_place - both).max(0.0);

    let value = ours_only * rule_payoff(our_success + 1, opp.success)
        + theirs_only * rule_payoff(our_success, opp.success + 1)
        + both * rule_payoff(our_success + 1, opp.success + 1)
        + p_place * PLACEMENT_CREDIT;

    CheckOutcome {
        p_pass,
        p_place: p_place.min(1.0),
        opp_place: opp_place.min(1.0),
        value,
    }
}

// -- Expected yell score (rule 8.4.2.1) -----------------------------------

/// `E[+1 per Score icon flipped during our yell]`, added to the comparison
/// total. Uses our own decklist, which is fair information.
pub fn expected_yell_score(gs: &GameState, me: u8, db: &CardDatabase, blades: i32) -> i32 {
    if blades <= 0 {
        return 0;
    }
    let p = gs.seat_player(me);
    let deck_len = p.main_deck.cards.len();
    if deck_len == 0 {
        return 0;
    }
    let score_icons: usize = p
        .main_deck
        .cards
        .iter()
        .filter_map(|&cid| db.get_card(cid))
        .filter_map(|card| card.special_heart.as_ref())
        .filter_map(|hearts| hearts.hearts.get(&crate::card::HeartColor::Score).copied())
        .map(usize::from)
        .sum();
    let draws = usize::try_from(blades).unwrap_or(usize::MAX).min(deck_len);
    (score_icons * draws / deck_len).i32_count()
}

// -- The guides' continuous development-to-score currency ------------------

/// The largest score band our supply can clear, per the guides' own formula
/// (docs/BOT_STRATEGY.md section 4, "DERIVED QUANTITIES"):
///
/// ```text
/// hearts(t) = sum of base_heart over ALL my stage members
/// flips(t)  = sum of blade over ACTIVE members
/// hits(t)   ~ Binomial(flips, blade-heart density of MY deck)
/// ceiling(t)~= largest s with median_hearts(s) <= hearts + hits
/// ```
///
/// This exists because `P(place)` is a poor development signal. It is a
/// threshold test against whichever lives happen to be in hand, so while the
/// board is still short of every one of those lives it sits at a hard zero and
/// a member deploy moves it not at all. Measured over 725 decision points that
/// left the Main-phase leaf with 1.74 distinct values across 5.4 offered
/// actions, tied at the top in 81.8% of decisions - the placement model was
/// inert and `TieKey` was deciding almost everything.
///
/// `ceiling` is the guide's own bridge from development to comparison score and
/// it is MONOTONE in both hearts and blades, so it supplies the gradient
/// `P(place)` lacks, in the unit the check is actually scored in. It is a mean
/// not a distribution, which is deliberate and cheap: as a Main-phase
/// development signal it only has to order boards, and the live-set decision
/// still prices the real Binomial.
pub fn score_ceiling(gs: &GameState, me: u8, db: &CardDatabase) -> i32 {
    let (blades, density) = super::strategy_common::flip_stats(gs, me, db);
    let supply =
        supply_hearts(gs, me, db) + crate::constants::score_to_i32_rounded(blades as f64 * density);
    largest_clearable(supply)
}

/// `largest s` such that `median_hearts(s) <= supply`, from the section 3.3
/// score bands. Monotone and unbounded in `supply`, which is the property the
/// Main phase needs.
pub fn largest_clearable(supply: i32) -> i32 {
    // The highest band whose median is still within `supply` — i.e. the slot
    // BEFORE the first one that is not, not that slot itself.
    let first_unclear = SCORE_MEDIAN.iter().position(|&median| median > supply);
    match first_unclear {
        Some(0) => 0,
        Some(i) => (i - 1).i32_count(),
        None => (SCORE_SLOTS - 1).i32_count(),
    }
}

/// Total heart supply on our board, buff-aware, in hearts (not per-colour).
/// Per-colour shortfall of the biggest life in hand: how many hearts the board
/// still cannot supply, colour by colour, after wildcards are applied.
///
/// ## Why this and not another leaf term
///
/// Everything the leaf already reads — `supply_hearts`, `active_blades`,
/// `board_supply`'s total, `band_progress` — is colour-blind. Two boards with
/// the same total hearts and the same blades are therefore *indistinguishable*
/// to the current leaf, and the log's nine failed leaf-term experiments are
/// explained by exactly that: each one was a monotone function of quantities
/// `band_progress` already reads, so none of them could ever reorder the argmax
/// (V8_IMPROVEMENT_LOG.md §0, and the dead-end table in §8).
///
/// This is a different function of the state, not another reading of the same
/// one. It is a function of the board's colour VECTOR against the requirement
/// of a specific card. Two actions that add three hearts each get identical
/// leaf values today and different ones here — the colour-matching one is
/// strictly better, which is the claim that has never been tested.
///
/// ## Which life
///
/// The biggest one in hand, by total coloured requirement — the same choice
/// `strategy_v7::best_life_deficit` makes, and for the same reason: a
/// minimum-over-lives version collapses. The easiest life in hand is usually
/// nearly covered already, so the minimum sits near zero whatever the board
/// does, and the term goes inert for the same reason the previous eight did.
/// The biggest life is the one worth building a board for, and it cannot be
/// satisfied by accident.
///
/// ## Units
///
/// Hearts, unclamped, and deliberately NOT a probability. Every attempt to
/// convert this into one has had to invent a conversion constant, and the
/// result then inherits the inventedness. The caller scales it; a probability
/// would smuggle in a claim about the deck this function has not looked at.
pub fn colour_shortfall(gs: &GameState, me: u8, db: &CardDatabase) -> i32 {
    let board = board_pool(gs, me, db);
    let mut worst: Option<Acc> = None;
    let mut worst_size = 0i32;
    for &cid in &gs.seat_player(me).hand.cards {
        if !lives_in_hand_card(db, cid) {
            continue;
        }
        let need = life_need(gs, cid);
        // A Draw or Score icon requirement is not a heart check at all, and a
        // life carrying one cannot be priced here. Same filter the live set
        // applies; without it a 0.0 shortfall would be a false "already
        // covered" and would make a bad life look like the best one.
        if has_unpassable_icon(&need) {
            continue;
        }
        let size: i32 = need[0..=6].iter().map(|&v| i32::from(v)).sum();
        if worst.is_none() || size > worst_size {
            worst = Some(need);
            worst_size = size;
        }
    }
    let Some(need) = worst else {
        // No life we could price. Not "zero shortfall" — there is no target,
        // so the term must not reward or punish any board.
        return 0;
    };
    shortfall_for(&board, &need)
}

/// The pure arithmetic, split out so the property that matters can be tested
/// without a board: **the shortfall depends on the colour VECTOR, not the
/// total.** Equal totals, different distributions, different answers — which is
/// the entire reason this function exists, and the thing every colour-blind
/// term in the leaf cannot do.
pub fn shortfall_for(board: &Pool, need: &Acc) -> i32 {
    let mut residual = 0i32;
    for c in 0..=6 {
        residual += (i32::from(need[c]) - i32::from(board[c])).max(0);
    }
    // `need[7]` is the any-colour wildcard: it can stand in for one missing
    // heart of whichever colour is short, so it cancels shortfall one-for-one
    // and cannot take the total below zero.
    residual -= i32::from(need[7]);
    residual.max(0)
}

fn lives_in_hand_card(db: &CardDatabase, cid: i16) -> bool {
    db.get_card(cid)
        .is_some_and(|c| c.card_type == crate::card::CardType::Live)
}

/// v7's linear feature-delta value function, as a scoreable delta between two
/// states. Lives here rather than beside `v8_main::v7_term_score` because that
/// one is a nested item inside `evaluate_actions` and cannot be reached from
/// `Search::chain`; this module is clean and both callers can see it.
///
/// Coverage is applied by the caller, because `coverage_delta` needs the best
/// life in hand and lives in `v8_main`. Everything else is a zone count, which
/// is what this module is for.
///
/// The reason a *delta* scorer is wanted at all is §11.3: a saturated level does
/// not compose, so a search over one cannot see two moves that only pay off
/// together, and a linear delta does. Weights are v7's own, read from
/// `V8_ALL_TERMS` / `V8_TERM_*`; all zero means "no terms on".
pub fn v7_delta_score(base: &GameState, after: &GameState, me: u8, db: &CardDatabase) -> f64 {
    let all = std::env::var_os("V8_ALL_TERMS").is_some();
    let weight = |name: &str, default: f64| -> f64 {
        let key = format!("V8_TERM_{name}");
        if !all && std::env::var_os(&key).is_none() {
            return 0.0;
        }
        std::env::var(&key)
            .ok()
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|w: &f64| w.is_finite())
            .unwrap_or(default)
    };
    // Read once per call rather than per term: this runs inside a search loop.
    let w_cost = weight("COST", 8.0);
    let w_hearts = weight("HEARTS", 3.0);
    let w_blades = weight("BLADES", 6.0);
    let w_ammo = weight("AMMO", 25.0);
    let w_energy = weight("ENERGY", 2.0);
    let w_hand = weight("HAND", 3.0);
    let w_reserve = weight("RESERVE", 0.5);
    let w_success = weight("SUCCESS", 1000.0);
    let w_opp_cost = weight("OPP_COST", 8.0);
    let w_opp_blades = weight("OPP_BLADES", 6.0);
    let w_opp_hand = weight("OPP_HAND", 10.0);
    let w_opp_success = weight("OPP_SUCCESS", 1000.0);
    if w_cost == 0.0
        && w_hearts == 0.0
        && w_blades == 0.0
        && w_ammo == 0.0
        && w_energy == 0.0
        && w_hand == 0.0
        && w_reserve == 0.0
        && w_success == 0.0
        && w_opp_cost == 0.0
        && w_opp_blades == 0.0
        && w_opp_hand == 0.0
        && w_opp_success == 0.0
    {
        return 0.0;
    }
    let opp = 1 - me;
    let a = after.seat_player(me);
    let b = base.seat_player(me);
    let oa = after.seat_player(opp);
    let ob = base.seat_player(opp);
    let zone = |x: &crate::player::Player, y: &crate::player::Player, f: fn(&crate::player::Player) -> usize| {
        (f(x) as i32 - f(y) as i32) as f64
    };
    w_cost * (stage_cost(after, me, db) - stage_cost(base, me, db)) as f64
        + w_hearts * (supply_hearts(after, me, db) - supply_hearts(base, me, db)) as f64
        + w_blades * (active_blades(after, me, db) - active_blades(base, me, db)) as f64
        + w_ammo * (lives_in_hand(a, db) - lives_in_hand(b, db)) as f64
        + w_energy * (i32::from(a.energy_zone.active_count()) - i32::from(b.energy_zone.active_count())) as f64
        + w_hand * zone(a, b, |p| p.hand.cards.len())
        + w_reserve * zone(a, b, |p| p.main_deck.cards.len())
        + w_success * zone(a, b, |p| p.success_live_card_zone.cards.len())
        - w_opp_cost * (stage_cost(after, opp, db) - stage_cost(base, opp, db)) as f64
        - w_opp_blades * (active_blades(after, opp, db) - active_blades(base, opp, db)) as f64
        - w_opp_hand * zone(oa, ob, |p| p.hand.cards.len())
        - w_opp_success * zone(oa, ob, |p| p.success_live_card_zone.cards.len())
}

/// v7's own weight for a named term, or 0 when it is off. Shared so the caller
/// can add the one term this module cannot compute (coverage) under the same
/// gate and the same weight.
pub fn v7_term_weight(name: &str, default: f64) -> f64 {
    let all = std::env::var_os("V8_ALL_TERMS").is_some();
    let key = format!("V8_TERM_{name}");
    if !all && std::env::var_os(&key).is_none() {
        return 0.0;
    }
    std::env::var(&key)
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|w: &f64| w.is_finite())
        .unwrap_or(default)
}

/// What the cards actually in hand are worth, as opposed to how many there are.
///
/// ## Why count is not enough
///
/// `v7_term_score` pays `3.0 * dHand` — the hand's *size*. Every option of a
/// tutor choice changes the size by exactly +1, so every option scores
/// identically and the pick is arbitrary. The deck the bots actually play has
/// two of them on cost-2 bodies:
///
/// - 葉月 恋 `PL!SP-BP1-005-R` (cost 2): look at top 5, reveal **1 Liella card**
///   to hand.
/// - 米女メイ `PL!SP-BP2-007-R` (cost 5): look at top 5, reveal **1 Liella
///   member** to hand.
///
/// So the bot is choosing between a cost-11 body and a cost-2 vanilla on a coin
/// flip, at the exact moment it is trying to set up the turn. That is the same
/// class of defect as the ones §3 found: the leaf reads a quantity that is
/// constant across the candidates it is being asked to separate.
///
/// ## What a card is worth here
///
/// Deliberately crude and deliberately about *playability*, not printed power:
///
/// - a **member** is worth its printed cost, because cost is what the energy
///   curve (`+1/turn` on 3 setup, and baton-touching reuses a body's cost) has
///   to pay for, and a body the bot cannot afford for three turns is a body it
///   is holding instead of drawing one it can use;
/// - a **live** is worth its printed requirement, because the live zone takes
///   three and a bigger requirement is a bigger check — capped, because a
///   requirement the board can never cover is not worth anything and a linear
///   term would reward exactly that.
///
/// Gated: this is an additive change to a leaf that ten prior term additions
/// could not move, so the prior is that it is also inert. It differs in that it
/// is not a function of the *board* at all — it is a function of the *hand*,
/// which nothing else in the leaf reads, and the choices it can separate are ones
/// where every board term is provably equal.
pub fn hand_quality(gs: &GameState, me: u8, db: &CardDatabase) -> i32 {
    const LIVE_CAP: i32 = 12;
    gs.seat_player(me)
        .hand
        .cards
        .iter()
        .filter_map(|&cid| db.get_card(cid).map(|card| (cid, card)))
        .map(|(cid, card)| match card.card_type {
            crate::card::CardType::Member => i32::from(card.cost.unwrap_or(0)),
            crate::card::CardType::Live => life_need(gs, cid)
                .iter()
                .map(|v| i32::from(*v))
                .sum::<i32>()
                .min(LIVE_CAP),
            crate::card::CardType::Energy => 0,
        })
        .sum()
}

pub fn supply_hearts(gs: &GameState, me: u8, db: &CardDatabase) -> i32 {
    stats_pipeline::stage_hearts(
        &gs.seat_player(me).stage.stage,
        db,
        &gs.mods.heart_override,
        &gs.mods.heart_copy,
        &gs.mods.heart_color_multiplier,
        &gs.mods.heart_modifiers,
    )
    .hearts
    .values()
    .map(|v| i32::from(*v))
    .sum()
}

/// [`supply_hearts`] and [`board_pool`] from ONE `stage_hearts` fold.
///
/// Both were computing the identical `BaseHeart` — `get_available_hearts` is a
/// one-line delegation to `stats_pipeline::stage_hearts` — and the Main-DAG
/// leaf paid for both on every one of its ~12 leaf calls per decision. One fold
/// produces the same two numbers: the scalar sum is exactly `supply_hearts`,
/// and the 8-slot fold is exactly `board_pool` (`Orange` has index 8 and is
/// deliberately outside the pool, but still counts in the sum, which is what
/// `supply_hearts` did).
pub fn hearts_and_pool(gs: &GameState, me: u8, db: &CardDatabase) -> (i32, Pool) {
    let p = gs.seat_player(me);
    let base = stats_pipeline::stage_hearts(
        &p.stage.stage,
        db,
        &gs.mods.heart_override,
        &gs.mods.heart_copy,
        &gs.mods.heart_color_multiplier,
        &gs.mods.heart_modifiers,
    );
    let mut hearts = 0i32;
    let mut pool: Pool = [0; 8];
    for (color, count) in &base.hearts {
        hearts += i32::from(*count);
        let idx = color.index();
        if idx < 8 {
            pool[idx] = pool[idx].saturating_add(i16::from(*count));
        }
    }
    (hearts, pool)
}

/// Continuous companion to [`score_ceiling`], in the SAME unit: score bands.
///
/// The integer band was the right idea in the wrong execution. Measured over
/// 700 games, v8's Main phase and v7's reach an identical stage-cost curve
/// (T4 11.7 vs 12.2, T7 24.5 vs 25.9) and both track the guide, yet v8 loses
/// 8.7 points more. So the cost ladder is NOT what differs. What feeds a check
/// is hearts and blades (3.2), and cost is only a proxy for them.
///
/// The banded integer is a bad proxy because it is coarse AND because it is
/// quantised on a cost-like scale, which rewards a high-cost low-heart member
/// exactly as much as a high-cost high-heart one. Interpolating between the
/// guide's own band medians makes the term continuous, so it responds to a
/// single extra heart or blade, and it stays in score-band units so no
/// conversion constant to "probability" is invented.
pub fn band_progress(gs: &GameState, me: u8, db: &CardDatabase) -> f64 {
    let (blades, density) = super::strategy_common::flip_stats(gs, me, db);
    let supply =
        supply_hearts(gs, me, db) + crate::constants::score_to_i32_rounded(blades as f64 * density);
    band_progress_for(supply)
}

/// `band_progress` from a raw heart-equivalent supply, split out so the
/// interpolation can be tested without building a GameState.
pub fn band_progress_for(supply: i32) -> f64 {
    let band = largest_clearable(supply);
    let b = band.usize_count();
    if b + 1 >= SCORE_SLOTS {
        // Past the last tabulated band, keep climbing at the final band's slope
        // so the term never goes flat above the table.
        let last = SCORE_MEDIAN[SCORE_SLOTS - 1];
        let prev = SCORE_MEDIAN[SCORE_SLOTS - 2];
        let slope = 1.0 / f64::from(last - prev).max(1.0);
        return (band - 1) as f64 + 1.0 + (supply - last) as f64 * slope;
    }
    let lo = SCORE_MEDIAN[b];
    let hi = SCORE_MEDIAN[b + 1];
    let span = f64::from(hi - lo).max(1.0);
    f64::from(band) + f64::from(supply - lo) / span
}

// -- Forward development model (the guides' cost curve) -------------------

/// The printed turn structure, run forward: energy phase `+1` (7.5), draw
/// phase `+1` card (7.6), one Main-phase deploy.
///
/// - A baton into an occupied slot costs `own_cost - sent_cost` (9.6.2.3.2), so
///   a new member is reachable at `budget + max_stage_cost`. That is the guides'
///   4 -> 9 -> 13 ladder.
/// - The baton targets the CHEAPEST occupied slot, so the most expensive member
///   survives as the next discount.
/// - Among affordable candidates the largest cost wins, which is section 4's
///   energy doctrine: "higher-cost members are simply better".
///
/// The heart/blade bookkeeping follows 3.2 exactly, and the asymmetry between
/// the two inputs is the whole point:
///
/// - the heart pool is ALL members, active AND wait (3.2), so a baton ADDS the
///   sent member's hearts to the pool and the new member's;
/// - the yell count is ACTIVE members only (Q133), so a baton REPLACES the sent
///   member's blades rather than adding to them.
///
/// ## Why this is one type and not two functions
///
/// This walk existed twice. The Main-phase leaf's copy handled the baton
/// correctly; the mulligan's copy overwrote the stage slot and moved on, so it
/// counted the sent member's blades as still active and its hearts as lost, and
/// the error compounded with every step of the ladder. Two copies of a rule is
/// how a number stops meaning what its comment says, so there is one walk now
/// and both callers build it from their own opening.
#[derive(Clone, Debug)]
pub struct Forward {
    pub hearts: Acc,
    pub blades: i32,
    /// Left, centre, right. `-1` is an empty slot.
    pub stage: [i16; 3],
    pub budget: i32,
    pub hand: Vec<i16>,
    pub deck: Vec<i16>,
    pub cursor: usize,
    /// Lives held, which are ammunition (section 2: every placement is a
    /// success card and a success card only arrives through a won check).
    pub lives: usize,
    pub density: f64,
    /// Cards the opening's replacement drew, in resolution order. They are part
    /// of the hand BEFORE turn 1, which is the entire reason a mulligan
    /// replacement can ever look like an improvement - and the reason the deck
    /// walk has to start past them.
    pub redraw: Vec<i16>,
}

impl Forward {
    /// A walk seeded from the real position: our hand and our own deck, both of
    /// which are fair information (section 9).
    pub fn from_state(gs: &GameState, me: u8, db: &CardDatabase) -> Self {
        let p = gs.seat_player(me);
        let (_blades, density) = super::strategy_common::flip_stats(gs, me, db);
        Self {
            hearts: board_supply(gs, me, db),
            blades: active_blades(gs, me, db),
            stage: p.stage.stage,
            budget: i32::from(p.energy_zone.active_count()),
            hand: p.hand.cards.to_vec(),
            deck: p.main_deck.cards.to_vec(),
            cursor: 0,
            lives: lives_in_hand(p, db),
            density,
            redraw: Vec::new(),
        }
    }

    /// A walk seeded from a hypothetical opening.
    ///
    /// `redraw` names the cards the opening's replacement drew; they are added
    /// to the hand immediately AND removed from the deck walk. That second part
    /// is the one that was missing: a mulligan replacement draws from the top
    /// of the deck, so if the forward walk then starts again at the top it
    /// deals the same card twice - once as a replacement and once as turn 1's
    /// draw - and an opening that replaces three cards gets three phantom
    /// members for free.
    pub fn from_opening(
        db: &CardDatabase,
        energy: i32,
        deck: Vec<i16>,
        keep: &[i16],
        redraw: &[i16],
    ) -> Self {
        let mut walk = Self {
            hearts: [0; 11],
            blades: 0,
            stage: [-1; 3],
            budget: energy,
            hand: Vec::new(),
            deck,
            cursor: 0,
            lives: 0,
            density: 0.0,
            redraw: Vec::new(),
        };
        for &cid in keep {
            walk.add(db, cid);
        }
        for &cid in redraw {
            walk.add(db, cid);
            walk.redraw.push(cid);
        }
        walk.cursor = walk.redraw.len();
        walk
    }

    fn add(&mut self, db: &CardDatabase, cid: i16) {
        let Some(card) = db.get_card(cid) else { return };
        match card.card_type {
            CardType::Member => {
                if card.cost.unwrap_or(0) > 0 {
                    self.hand.push(cid);
                } else {
                    if let Some(base) = &card.base_heart {
                        acc_add(&mut self.hearts, &base.hearts);
                    }
                }
            }
            CardType::Energy => {
                // Energy exists only to buy a deploy (7.5); +1 is what it buys.
                self.budget += 1;
            }
            CardType::Live => self.lives += 1,
        }
    }

    fn deployable(&self, db: &CardDatabase, cid: i16) -> bool {
        db.get_card(cid)
            .is_some_and(|c| c.card_type == CardType::Member && c.cost.unwrap_or(0) > 0)
    }

    /// One of our Main phases. Returns whether anything was deployed.
    pub fn step(&mut self, db: &CardDatabase) -> bool {
        self.budget += 1; // rule 7.5

        // Draw phase (7.6): the next member off our own deck, in deck order.
        while self.cursor < self.deck.len() {
            let cid = self.deck[self.cursor];
            self.cursor += 1;
            if self.deployable(db, cid) {
                self.hand.push(cid);
                break;
            }
        }

        let occupied: Vec<usize> = self
            .stage
            .iter()
            .enumerate()
            .filter(|(_, c)| **c >= 0)
            .map(|(i, _)| i)
            .collect();
        let baton_slot = occupied
            .iter()
            .copied()
            .min_by_key(|&i| card_cost(db, self.stage[i]));
        let free_slot = self.stage.iter().position(|&c| c < 0);
        // Rule 9.6.2.3.2: a baton costs `own_cost - sent_cost`, and the SENT
        // member is the one in the replaced slot. This used the MOST EXPENSIVE
        // occupied member while sending the cheapest, so with stage costs
        // [2, 7] a cost-7 card looked free instead of costing 5.
        let discount = baton_slot
            .map(|i| card_cost(db, self.stage[i]))
            .unwrap_or(0);

        // A baton is preferred: a discounted swap beats a fresh play (9.6.2.3.2).
        let mut chosen: Option<(usize, usize, i32)> = None; // (hand index, slot, cost)
        for (slot, is_baton) in [(baton_slot, true), (free_slot, false)] {
            let Some(slot) = slot else { continue };
            for (hi, &cid) in self.hand.iter().enumerate() {
                let cost = card_cost(db, cid);
                let effective = if is_baton {
                    cost.saturating_sub(discount)
                } else {
                    cost
                };
                if effective > self.budget {
                    continue;
                }
                if chosen.is_none_or(|(_, _, best)| cost > best) {
                    chosen = Some((hi, slot, cost));
                }
            }
            if chosen.is_some() {
                break;
            }
        }
        let Some((hand_index, slot, cost)) = chosen else {
            return false;
        };
        let cid = self.hand.remove(hand_index);
        let sent = self.stage[slot];
        if sent >= 0 {
            // Baton. The sent member leaves the active set, so its blades go
            // with it (Q133) and its hearts stay in the pool as a waiting member
            // (3.2, heart pool is ALL members).
            if let Some(card) = db.get_card(sent) {
                self.blades -= i32::from(card.blade);
                if let Some(base) = &card.base_heart {
                    acc_add(&mut self.hearts, &base.hearts);
                }
            }
        }
        if let Some(card) = db.get_card(cid) {
            if let Some(base) = &card.base_heart {
                acc_add(&mut self.hearts, &base.hearts);
            }
            self.blades += i32::from(card.blade);
        }
        self.stage[slot] = cid;
        self.budget -= cost.saturating_sub(if sent >= 0 { discount } else { 0 });
        self.blades = self.blades.max(0);
        true
    }

    /// Run `turns` of our own Main phases and report what the check would then
    /// read: `(hearts by colour, active blades)`.
    pub fn run(&mut self, turns: u8, db: &CardDatabase) -> (Acc, i32) {
        for _ in 0..turns {
            if !self.step(db) {
                break;
            }
        }
        (self.hearts, self.blades)
    }
}

/// Board supply after `turns` more of OUR Main phases, as (hearts, active
/// blades) - the two quantities that decide a check (section 3.2). This is what
/// makes the Main phase's leaf non-myopic: it prices the check the guides'
/// curve is aimed at, not the one this turn happens to afford.
pub fn forward_supply(gs: &GameState, me: u8, turns: u8, db: &CardDatabase) -> (Acc, i32) {
    Forward::from_state(gs, me, db).run(turns, db)
}

/// Highest total stage cost reachable after `turns` more of OUR Main phases,
/// using the printed turn structure. `turns == 0` returns the CURRENT stage
/// cost, which is the guides' development metric read directly.
///
/// This is a FORWARD quantity, and that is the whole point. A one-ply cost
/// delta prices an upgrade by what it changes right now, which is how v7 could
/// pass over a free 2 -> 7 baton step and end up a full turn behind. It is
/// deliberately the *cheapest* member each turn rather than the largest, so it
/// is a lower bound on reachable development and not a second opinion about
/// which member to deploy - the leaf is the one that decides that.
pub fn reachable_ceiling(gs: &GameState, me: u8, turns: u8, db: &CardDatabase) -> i32 {
    let p = gs.seat_player(me);
    let mut stage: Vec<i32> = p
        .stage
        .stage
        .iter()
        .map(|&cid| if cid < 0 { 0 } else { card_cost(db, cid) })
        .collect();
    let budget = i32::from(p.energy_zone.active_count());

    let mut pool: Vec<i32> = p
        .hand
        .cards
        .iter()
        .filter_map(|&cid| db.get_card(cid))
        .filter(|c| c.card_type == CardType::Member)
        .map(|c| i32::from(c.cost.unwrap_or(0)))
        .filter(|&cost| cost > 0)
        .collect();
    // Assumed future draws from our own deck, best-first.
    let mut draws: Vec<i32> = p
        .main_deck
        .cards
        .iter()
        .filter_map(|&cid| db.get_card(cid))
        .filter(|c| c.card_type == CardType::Member)
        .map(|c| i32::from(c.cost.unwrap_or(0)))
        .filter(|&cost| cost > 0)
        .collect();
    draws.sort_unstable_by(|a, b| b.cmp(a));

    // rule 7.5: each assumed draw costs one more energy, so the budget for
    // the i-th draw is the opening budget plus i. Zipping the counter into the
    // loop keeps that relationship explicit instead of a bare `+= 1`.
    let n_draws = draws.len().min(usize::from(turns));
    for (draw_index, drawn) in draws.iter().take(n_draws).enumerate() {
        let budget = budget + draw_index.i32_count();
        pool.push(*drawn);
        // Baton into the CHEAPEST occupied slot, and discount by THAT slot's
        // member - the one actually sent (rule 9.6.2.3.2). Charging the most
        // expensive member's cost while sending the cheapest made a cost-7
        // play look free when a 2-cost member was replaced.
        let baton_slot = stage
            .iter()
            .enumerate()
            .filter(|(_, cost)| **cost > 0)
            .min_by_key(|(_, cost)| **cost)
            .map(|(i, _)| i);
        let discount = baton_slot.map(|i| stage[i]).unwrap_or(0);
        let has_occupied = baton_slot.is_some();
        let free_slot = stage.iter().position(|cost| *cost == 0);

        // Prefer a baton when one is affordable: a cost-9 swap for 5 energy
        // strictly beats a fresh cost-5 for 5 energy.
        let pick = |baton: bool| -> Option<(usize, i32)> {
            let mut best: Option<(usize, i32)> = None;
            for (i, &cost) in pool.iter().enumerate() {
                let effective = if baton {
                    if !has_occupied {
                        continue;
                    }
                    cost.saturating_sub(discount)
                } else {
                    if free_slot.is_none() {
                        continue;
                    }
                    cost
                };
                if effective > budget {
                    continue;
                }
                if best.is_none_or(|(_, best_cost)| cost > best_cost) {
                    best = Some((i, cost));
                }
            }
            best
        };

        let chosen = if has_occupied { pick(true) } else { None }.or_else(|| pick(false));
        let Some((pool_index, cost)) = chosen else {
            break;
        };
        pool.remove(pool_index);
        let slot = if has_occupied {
            baton_slot.unwrap_or(0)
        } else {
            free_slot.unwrap_or(0)
        };
        if let Some(cell) = stage.get_mut(slot) {
            *cell = cost;
        }
    }
    stage.iter().sum()
}


// -- Cheap pass estimate for Main-phase ranking ---------------------------

/// `P(need satisfied)` given a deterministic board, the number of active
/// blades, and the own-deck probability that one flip yields a blade heart.
///
/// The Main phase ranks many actions and pays this at every search leaf, so it
/// uses this closed form rather than 192 shuffle samples. The live-set
/// decision, which actually commits cards, uses the exact sampler. Two
/// precisions, each where it earns its cost. Measuring the shortfall against
/// the PURE board (`confidence = 0.0`) keeps the binomial from double-counting
/// the flips `heart_pool_inner` would otherwise fold into the mean.
pub fn pass_estimate_from_supply(board: &Acc, blades: i32, density: f64, need: &Acc) -> f64 {
    // `i32` accumulator: `deficit` is a sum over six specific colours plus the
    // grey bucket and both wildcards — up to nine terms — before the wildcard
    // credit is subtracted. The terms are `i16`; the running total is widened
    // once here rather than saturating at every step.
    let mut deficit = 0i32;
    for c in 1..=6 {
        deficit += i32::from(need[c].saturating_sub(board[c]).max(0));
    }
    deficit += i32::from(need[0].saturating_sub(board[0]).max(0));
    deficit += i32::from(need[7].max(0)) + i32::from(need[10].max(0));
    let wildcard = i32::from(board[7]) + i32::from(board[10]);
    let shortfall = deficit.saturating_sub(wildcard);
    if shortfall <= 0 {
        return 1.0;
    }
    super::strategy_common::binom_ge(blades, shortfall, density)
}

/// Deterministic board hearts (buff-aware) in [`Acc`] index space with NO flip
/// expectation folded in.
///
/// Design note, formerly expressed as dead code: a one-turn projection
/// (`{hearts, blades}` for the best affordable member deploy) used to live here,
/// feeding a `best_life_pass_now_and_next` that priced an in-hand life by the
/// placement it would make *later* rather than at full `PLACEMENT_CREDIT`.
/// Pricing at full credit says a life is only worth committing when it is more
/// likely than not to pass, which folded roughly a third of all checks and
/// starved the success zone — the exact placement starvation measured at -9pp
/// with `beam`. Nothing ended up calling it; the value is now computed inline
/// where the life is actually priced. This is the shape it had, if a projection
/// is ever needed again.
pub fn board_supply(gs: &GameState, me: u8, db: &CardDatabase) -> Acc {
    super::strategy_common::heart_pool_buffed(gs, me, db, 0.0)
}
