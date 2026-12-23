//! Offline decision log and reach weights for belief research.
//!
//! Poker's central lesson for this project is that a sampled hidden world
//! should be weighted by the probability the opponent would have played their
//! observed actions - their *reach* - instead of being averaged uniformly. The
//! weight needs two things per decision: the information set the player decided
//! from and what they chose. This module records exactly that (the acting
//! seat's `PublicObservation`, the legal actions, the chosen index), then
//! accumulates per-particle log-likelihoods by re-scoring each decision in
//! determinized worlds.
//!
//! **No model is trained here.** The log is data capture; the likelihood is a
//! plain softmax over scores the bot already produces; the "particles" are
//! determinizations from the existing fair sampler.
//!
//! The record stores the observation rather than the whole `GameState` on
//! purpose: the sampler only needs an information set, the log stays small,
//! and transient engine state (ability context, pending choice internals) is
//! not something the reach model should pretend to know.
//!
//! Binary format (little-endian, streamable):
//!
//! ```text
//! "RBDL" u8 version=3
//! repeated until EOF:
//!   u8 seat
//!   u32 obs_len,    observation (RMP)
//!   u32 actions_len, actions     (JSON array of Action)
//!   u32 scores_len,  scores      (JSON array of f64; empty when unscored)
//!   u32 chosen
//! ```

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;

use crate::card::CardDatabase;
use crate::game_setup::Action;
use crate::game_state::GameState;
use crate::Arc;

use super::determinization::DeterminizationSampler;
use super::observation::PublicObservation;
use super::strategy_v8::score_actions_v8;

const MAGIC: &[u8; 4] = b"RBDL";
const VERSION: u8 = 4;
/// Refuse to allocate more than this from a corrupt length field.
const MAX_BLOB: usize = 64 * 1024 * 1024;

/// One decision: the acting seat's information set, the legal actions, the
/// static score of each action (empty when the seat has no static scorer), and
/// the pick.
#[derive(Clone)]
pub struct DecisionRecord {
    pub seat: u8,
    pub observation: PublicObservation,
    pub actions: Vec<Action>,
    pub scores: Vec<f64>,
    pub chosen: usize,
}

/// Write the whole log at once.
pub fn write_decision_log(path: &Path, records: &[DecisionRecord]) -> io::Result<()> {
    let mut w = BufWriter::new(File::create(path)?);
    w.write_all(MAGIC)?;
    w.write_all(&[VERSION])?;
    for record in records {
        let obs = rmp_serde::to_vec(&record.observation)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let actions = serde_json::to_vec(&record.actions)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let scores = serde_json::to_vec(&record.scores)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        w.write_all(&[record.seat])?;
        w.write_all(&(obs.len() as u32).to_le_bytes())?;
        w.write_all(&obs)?;
        w.write_all(&(actions.len() as u32).to_le_bytes())?;
        w.write_all(&actions)?;
        w.write_all(&(scores.len() as u32).to_le_bytes())?;
        w.write_all(&scores)?;
        w.write_all(&(record.chosen as u32).to_le_bytes())?;
    }
    w.flush()
}

/// Read a log written by [`write_decision_log`]. Returns an error (never a
/// panic) on a bad magic, an unknown version, a truncated record or a corrupt
/// payload.
pub fn read_decision_log(path: &Path) -> io::Result<Vec<DecisionRecord>> {
    let mut r = BufReader::new(File::open(path)?);
    let mut magic = [0u8; 4];
    r.read_exact(&mut magic)?;
    if &magic != MAGIC {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "not a decision log (bad magic)",
        ));
    }
    let mut version = [0u8; 1];
    r.read_exact(&mut version)?;
    if version[0] != VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unsupported decision log version {}", version[0]),
        ));
    }
    let mut out = Vec::new();
    while let Some(seat) = read_byte(&mut r)? {
        let obs_bytes = read_blob(&mut r)?.ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "truncated observation record")
        })?;
        let action_bytes = read_blob(&mut r)?.ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "truncated action record")
        })?;
        let score_bytes = read_blob(&mut r)?.ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "truncated score record")
        })?;
        let mut chosen = [0u8; 4];
        r.read_exact(&mut chosen)?;
        let observation: PublicObservation = rmp_serde::from_slice(&obs_bytes)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let actions: Vec<Action> = serde_json::from_slice(&action_bytes)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let scores: Vec<f64> = serde_json::from_slice(&score_bytes)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        out.push(DecisionRecord {
            seat,
            observation,
            actions,
            scores,
            chosen: u32::from_le_bytes(chosen) as usize,
        });
    }
    Ok(out)
}

fn read_byte(r: &mut impl Read) -> io::Result<Option<u8>> {
    let mut b = [0u8; 1];
    match r.read_exact(&mut b) {
        Ok(()) => Ok(Some(b[0])),
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(None),
        Err(e) => Err(e),
    }
}

fn read_blob(r: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut len = [0u8; 4];
    match r.read_exact(&mut len) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let n = u32::from_le_bytes(len) as usize;
    if n > MAX_BLOB {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "decision log blob length out of range",
        ));
    }
    let mut buf = vec![0u8; n];
    r.read_exact(&mut buf)?;
    Ok(Some(buf))
}

/// Softmax probability of `chosen` given per-action `scores`.
///
/// `temperature` is in score units. Non-finite scores are treated as
/// unavailable (zero probability). A deterministic bot is an argmax, but a hard
/// argmax gives a 0/1 likelihood that cannot reweight anything, so the reach
/// model deliberately uses a soft response. Degenerate inputs fall back to
/// uniform rather than panicking.
pub fn softmax_likelihood(scores: &[f64], chosen: usize, temperature: f64) -> f64 {
    if scores.is_empty() {
        return 1.0;
    }
    let uniform = 1.0 / scores.len() as f64;
    if chosen >= scores.len() {
        return uniform;
    }
    let t = if temperature.is_finite() && temperature > 1e-9 {
        temperature
    } else {
        1.0
    };
    let max = scores
        .iter()
        .copied()
        .filter(|s| s.is_finite())
        .fold(f64::NEG_INFINITY, f64::max);
    if !max.is_finite() {
        return uniform;
    }
    let mut z = 0.0;
    let mut p = 0.0;
    for (i, &s) in scores.iter().enumerate() {
        if !s.is_finite() {
            continue;
        }
        let e = ((s - max) / t).exp();
        z += e;
        if i == chosen {
            p = e;
        }
    }
    if z > 0.0 {
        p / z
    } else {
        uniform
    }
}

/// Log-likelihood that `seat` would have chosen `chosen` in `world`, using the
/// v8 score model and a softmax response. `None` when the scorer does not
/// return one value per legal action (a bug, not a preference).
///
/// The caller owns the RNG: `score_actions_v8` may draw, so seed or checkpoint
/// around it if reproducibility matters.
pub fn action_log_likelihood(
    world: &crate::game_state::GameState,
    actions: &[Action],
    chosen: usize,
    seat: u8,
    temperature: f64,
) -> Option<f64> {
    if actions.is_empty() || chosen >= actions.len() {
        return None;
    }
    let scored = score_actions_v8(world, actions, seat);
    if scored.len() != actions.len() {
        return None;
    }
    let values: Vec<f64> = scored.iter().map(|(v, _)| *v).collect();
    let p = softmax_likelihood(&values, chosen, temperature);
    Some(p.max(1e-12).ln())
}

/// Per-particle log-likelihood of the logged actions of `seat`.
///
/// Particle `k` is a stream of determinized worlds: at every logged decision
/// with at least two legal actions, the world is re-sampled from that
/// decision's information set with a seed derived from `(seed, decision, k)`.
/// The log-likelihood accumulates `log pi(a_chosen | scores(world))`. The
/// proposal is identical for every particle, so the product is the reach weight
/// up to a common factor and normalizing over particles is valid
/// ([`normalized_weights`]).
///
/// Limitations, deliberately not hidden: the sampler rebuilds a world from the
/// observation, so transient mid-effect state (a pending choice, ability
/// context) is not carried into the world; and the response is a softmax with a
/// temperature that has to be fitted, because a deterministic bot otherwise
/// assigns probability 0 or 1. The engine RNG is checkpointed and restored.
pub fn reach_log_likelihoods(
    records: &[DecisionRecord],
    seat: u8,
    particles: usize,
    temperature: f64,
    seed: u64,
    db: &Arc<CardDatabase>,
) -> Vec<f64> {
    let mut loglik = vec![0.0f64; particles];
    for ws in collect_world_scores(
        records,
        seat,
        particles,
        seed,
        db,
        PolicyModel::V8Static,
        usize::MAX,
    ) {
        for k in 0..particles {
            let p = softmax_likelihood(&ws.per_particle[k], ws.chosen, temperature);
            loglik[k] += p.max(1e-12).ln();
        }
    }
    loglik
}

/// Which policy prices the logged actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolicyModel {
    /// v8's static Main scorer. Cheap, but it models a different player.
    V8Static,
    /// v15's own leaf evaluator: execute each legal action in the world and
    /// price the resulting board with `evaluate_end_of_main`. Expensive, but
    /// it is the value function the opponent's search actually used.
    V15Leaf,
}

impl PolicyModel {
    /// Parse the CLI short name (`v8`, `v15`).
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "v8" => Some(Self::V8Static),
            "v15" => Some(Self::V15Leaf),
            _ => None,
        }
    }
}

/// One decision re-scored in `particles` determinized worlds.
struct WorldScores {
    /// `per_particle[k][a]` = score of action `a` in world `k`.
    per_particle: Vec<Vec<f64>>,
    chosen: usize,
}

/// Score every legal action in one world under `model`.
///
/// `V15Leaf` restores the engine RNG around each action so all actions are
/// priced from the same stream, and returns `None` if nothing is playable.
fn action_scores(
    world: &GameState,
    actions: &[Action],
    seat: u8,
    model: PolicyModel,
    db: &CardDatabase,
) -> Option<Vec<f64>> {
    match model {
        PolicyModel::V8Static => {
            let scored = score_actions_v8(world, actions, seat);
            if scored.len() != actions.len() {
                return None;
            }
            Some(scored.iter().map(|(v, _)| *v).collect())
        }
        PolicyModel::V15Leaf => {
            let root_deck = world.seat_player(seat).main_deck.cards.clone();
            let root_refreshed = world.seat_player(seat).deck_refreshed_this_turn;
            let mut out = Vec::with_capacity(actions.len());
            for action in actions {
                let rng = crate::rng::checkpoint();
                let mut child = world.clone();
                let played = crate::bin_common::execute_and_settle(&mut child, action);
                let value = match played {
                    Ok(()) => super::solver::main_dag::evaluate_end_of_main(
                        &child,
                        Some(&root_deck),
                        root_refreshed,
                        seat,
                        db,
                    ),
                    Err(_) => f64::NEG_INFINITY,
                };
                crate::rng::restore(rng);
                out.push(value);
            }
            if out.iter().all(|v| !v.is_finite()) {
                None
            } else {
                Some(out)
            }
        }
    }
}

/// Sample the worlds once and keep every action's score, so a temperature
/// sweep is free. Decisions the scorer cannot price (arity mismatch) are
/// dropped whole rather than half-filled.
fn collect_world_scores(
    records: &[DecisionRecord],
    seat: u8,
    particles: usize,
    seed: u64,
    db: &Arc<CardDatabase>,
    model: PolicyModel,
    max_decisions: usize,
) -> Vec<WorldScores> {
    let mut out = Vec::new();
    if particles == 0 {
        return out;
    }
    let rng_before = crate::rng::checkpoint();
    let mut decision = 0u64;
    for record in records.iter().filter(|r| r.seat == seat) {
        if out.len() >= max_decisions {
            break;
        }
        if record.actions.len() < 2 || record.chosen >= record.actions.len() {
            continue;
        }
        let own = own_card_numbers(&record.observation, db);
        let sampler = DeterminizationSampler::new_fair(Arc::clone(db), &own);
        let mut per_particle = Vec::with_capacity(particles);
        let mut complete = true;
        for k in 0..particles {
            crate::rng::seed(world_seed(seed, decision, k as u64));
            let world = sampler.sample(&record.observation);
            match action_scores(&world, &record.actions, seat, model, db) {
                Some(scores) => per_particle.push(scores),
                None => {
                    complete = false;
                    break;
                }
            }
        }
        if complete {
            out.push(WorldScores {
                per_particle,
                chosen: record.chosen,
            });
        }
        decision += 1;
    }
    crate::rng::restore(rng_before);
    out
}

/// Per-decision mixture log-likelihoods of the logged actions under `model`,
/// capped at `max_decisions`. Two models compared on the same records, seed and
/// cap see exactly the same decisions, so the comparison is paired.
pub fn per_decision_mixture_log_likelihoods(
    records: &[DecisionRecord],
    seat: u8,
    particles: usize,
    seed: u64,
    db: &Arc<CardDatabase>,
    model: PolicyModel,
    max_decisions: usize,
) -> Vec<f64> {
    collect_world_scores(records, seat, particles, seed, db, model, max_decisions)
        .iter()
        .map(|ws| mixture_log_likelihood(&ws.per_particle, ws.chosen, 1.0))
        .collect()
}

/// Log of the predictive probability of `chosen`, marginalizing uniformly over
/// the particles (the belief before any weighting).
pub fn mixture_log_likelihood(per_particle: &[Vec<f64>], chosen: usize, temperature: f64) -> f64 {
    if per_particle.is_empty() {
        return 0.0;
    }
    let mean: f64 = per_particle
        .iter()
        .map(|scores| softmax_likelihood(scores, chosen, temperature))
        .sum::<f64>()
        / per_particle.len() as f64;
    mean.max(1e-12).ln()
}

/// Result of fitting the response temperature on one split of the log.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Calibration {
    /// Best temperature on the training split.
    pub temperature: f64,
    /// Mean per-decision mixture log-likelihood on the training split.
    pub train_mean_ll: f64,
    /// The same on held-out decisions.
    pub heldout_mean_ll: f64,
    /// Effective sample size of the weighted particle posterior over the
    /// held-out decisions at the chosen temperature.
    pub heldout_ess: f64,
    pub heldout_decisions: usize,
}

/// Fit the softmax temperature on even-indexed decisions and report the
/// held-out result on odd-indexed ones.
///
/// The calibration target is the **mixture** likelihood `log mean_k p(a|w_k)`,
/// i.e. how well the model predicts the action when the hidden world is
/// marginalized out - not the log of one lucky particle. The returned ESS is
/// computed from the per-particle product, because that is what a weighted
/// world average would actually use.
pub fn calibrate_temperature(
    records: &[DecisionRecord],
    seat: u8,
    particles: usize,
    seed: u64,
    db: &Arc<CardDatabase>,
    temperatures: &[f64],
    model: PolicyModel,
) -> Option<Calibration> {
    if temperatures.is_empty() {
        return None;
    }
    let scores = collect_world_scores(records, seat, particles, seed, db, model, usize::MAX);
    if scores.len() < 2 {
        return None;
    }
    let train: Vec<&WorldScores> = scores.iter().step_by(2).collect();
    let heldout: Vec<&WorldScores> = scores.iter().skip(1).step_by(2).collect();
    if heldout.is_empty() {
        return None;
    }
    let mean_ll = |set: &[&WorldScores], t: f64| -> f64 {
        if set.is_empty() {
            return f64::NEG_INFINITY;
        }
        set.iter()
            .map(|ws| mixture_log_likelihood(&ws.per_particle, ws.chosen, t))
            .sum::<f64>()
            / set.len() as f64
    };
    let (temperature, train_mean_ll) = temperatures
        .iter()
        .map(|&t| (t, mean_ll(&train, t)))
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    let heldout_mean_ll = mean_ll(&heldout, temperature);
    let mut loglik = vec![0.0f64; particles];
    for ws in &heldout {
        for k in 0..particles {
            loglik[k] += softmax_likelihood(&ws.per_particle[k], ws.chosen, temperature)
                .max(1e-12)
                .ln();
        }
    }
    let ess = effective_sample_size(&normalized_weights(&loglik));
    Some(Calibration {
        temperature,
        train_mean_ll,
        heldout_mean_ll,
        heldout_ess: ess,
        heldout_decisions: heldout.len(),
    })
}

/// Normalize log-likelihoods into a probability distribution (log-sum-exp).
pub fn normalized_weights(loglik: &[f64]) -> Vec<f64> {
    if loglik.is_empty() {
        return Vec::new();
    }
    let max = loglik.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if !max.is_finite() {
        return vec![1.0 / loglik.len() as f64; loglik.len()];
    }
    let mut w: Vec<f64> = loglik.iter().map(|x| (x - max).exp()).collect();
    let total: f64 = w.iter().sum();
    if total > 0.0 {
        for x in &mut w {
            *x /= total;
        }
    }
    w
}

/// Effective sample size `1 / sum(w^2)` of a normalized weight vector: the
/// number of particles the weighted average is really worth. A small ESS is
/// the warning that reach weighting would be averaging one world.
pub fn effective_sample_size(weights: &[f64]) -> f64 {
    let sq: f64 = weights.iter().map(|w| w * w).sum();
    if sq > 0.0 {
        1.0 / sq
    } else {
        0.0
    }
}

/// Systematic resampling: one uniform offset, then evenly spaced targets
/// through the cumulative distribution. Deterministic given `u`, and lower
/// variance than multinomial resampling.
fn systematic_resample(weights: &[f64], u: f64) -> Vec<usize> {
    let n = weights.len();
    let mut out = Vec::with_capacity(n);
    if n == 0 {
        return out;
    }
    let step = 1.0 / n as f64;
    let mut cumulative = weights[0];
    let mut i = 0usize;
    let mut target = u.clamp(0.0, 1.0 - 1e-12) * step;
    for _ in 0..n {
        while target > cumulative && i + 1 < n {
            i += 1;
            cumulative += weights[i];
        }
        out.push(i);
        target += step;
    }
    out
}

/// Sequential reach tracker over `particles` streams.
///
/// Each step multiplies in one decision's per-particle log-likelihood and,
/// when the effective sample size falls below half the particle count,
/// resamples the streams (duplicating the likely ones) and resets the weights.
/// The stream seeds are carried through resampling, so a duplicated stream
/// keeps its identity.
///
/// This is the resampling core of the in-arena particle filter; it is
/// deliberately pure so it can be tested without a game.
#[derive(Clone, Debug)]
pub struct ReachTracker {
    particles: usize,
    seed: u64,
    decision: u64,
    log_weights: Vec<f64>,
    /// Per-slot stream seed, preserved through resampling.
    stream_seeds: Vec<u64>,
    resamples: u64,
}

impl ReachTracker {
    pub fn new(particles: usize, seed: u64) -> Self {
        Self {
            particles,
            seed,
            decision: 0,
            log_weights: vec![0.0; particles],
            stream_seeds: (0..particles).map(|k| seed ^ (k as u64 + 1)).collect(),
            resamples: 0,
        }
    }

    pub fn particles(&self) -> usize {
        self.particles
    }

    pub fn stream_seeds(&self) -> &[u64] {
        &self.stream_seeds
    }

    pub fn resamples(&self) -> u64 {
        self.resamples
    }

    /// Current normalized weights.
    pub fn weights(&self) -> Vec<f64> {
        normalized_weights(&self.log_weights)
    }

    pub fn ess(&self) -> f64 {
        effective_sample_size(&self.weights())
    }

    /// Multiply in one decision's log-likelihoods. Returns the ESS measured
    /// before any resampling.
    pub fn update(&mut self, loglik: &[f64]) -> f64 {
        let n = self.particles;
        if n == 0 {
            return 0.0;
        }
        for (k, slot) in self.log_weights.iter_mut().enumerate() {
            *slot += loglik.get(k).copied().unwrap_or(0.0);
        }
        let weights = self.weights();
        let ess = effective_sample_size(&weights);
        if ess < n as f64 * 0.5 {
            // Deterministic offset from (seed, decision): reproducible runs.
            let mut x = self.seed ^ self.decision.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            let u = ((x ^ (x >> 31)) as f64) / (u64::MAX as f64);
            let picked = systematic_resample(&weights, u);
            self.stream_seeds = picked.iter().map(|&i| self.stream_seeds[i]).collect();
            self.log_weights = vec![0.0; n];
            self.resamples += 1;
        }
        self.decision += 1;
        ess
    }
}

/// One supervised target for the P3 value function: the exact DAG value of
/// taking `action_index` at an information set, distilled from the search.
#[derive(Clone)]
pub struct ValueTarget {
    /// Identifies the root solve this record came from, so records of one
    /// decision can be grouped back together (the observation has no Eq key).
    pub decision_id: u32,
    pub observation: PublicObservation,
    pub action_index: usize,
    /// Encoded action type (`bot::encoding::action_type_index`), or
    /// `ACTION_TYPE_UNENCODED`. The policy head needs the real action identity;
    /// a position in the root list carries none across decisions.
    pub action_type: u8,
    /// Printed cost of the card the action plays, or -1 when it plays none.
    /// Card identity is the measured ceiling of a type-only policy head.
    pub card_cost: i16,
    pub value: f64,
}

const VALUE_MAGIC: &[u8; 4] = b"RBVT";
const VALUE_VERSION: u8 = 4;

/// Write a value-target dataset (the P3 training input).
///
/// Format: `"RBVT" u8 version`, then repeated
/// `u32 obs_len, observation (RMP), u32 action_index, u8 action_type,
/// i16 card_cost, u32 decision_id, f64 value`.
pub fn write_value_targets(path: &Path, targets: &[ValueTarget]) -> io::Result<()> {
    let mut w = BufWriter::new(File::create(path)?);
    w.write_all(VALUE_MAGIC)?;
    w.write_all(&[VALUE_VERSION])?;
    write_target_body(&mut w, targets)?;
    w.flush()
}

/// Append targets to an existing dataset, writing the header only when the
/// file is new or empty. Lets a running game collect targets incrementally
/// without holding the whole dataset in memory.
pub fn append_value_targets(path: &Path, targets: &[ValueTarget]) -> io::Result<()> {
    let has_header = match std::fs::metadata(path) {
        Ok(meta) => meta.len() > 0,
        Err(_) => false,
    };
    let mut w = BufWriter::new(
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?,
    );
    if !has_header {
        w.write_all(VALUE_MAGIC)?;
        w.write_all(&[VALUE_VERSION])?;
    }
    write_target_body(&mut w, targets)?;
    w.flush()
}

fn write_target_body(w: &mut impl Write, targets: &[ValueTarget]) -> io::Result<()> {
    for target in targets {
        let obs = rmp_serde::to_vec(&target.observation)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        w.write_all(&(obs.len() as u32).to_le_bytes())?;
        w.write_all(&obs)?;
        w.write_all(&(target.action_index as u32).to_le_bytes())?;
        w.write_all(&[target.action_type])?;
        w.write_all(&target.card_cost.to_le_bytes())?;
        w.write_all(&target.decision_id.to_le_bytes())?;
        w.write_all(&target.value.to_le_bytes())?;
    }
    Ok(())
}

/// Group value targets by decision, preserving first-seen order.
pub fn group_value_targets(targets: &[ValueTarget]) -> Vec<(u32, Vec<ValueTarget>)> {
    let mut out: Vec<(u32, Vec<ValueTarget>)> = Vec::new();
    for target in targets {
        match out.iter_mut().find(|e| e.0 == target.decision_id) {
            Some(e) => e.1.push(target.clone()),
            None => out.push((target.decision_id, vec![target.clone()])),
        }
    }
    out
}

/// Regret-matched policy target for one grouped decision.
///
/// `values` is `(action_index, DAG value)` for that decision; the current
/// strategy is uniform (the fresh root has no prior policy). Returns
/// `(action_index, probability)`, preserving the input order.
pub fn policy_target_for_decision(values: &[(usize, f64)]) -> Vec<(usize, f64)> {
    if values.is_empty() {
        return Vec::new();
    }
    let uniform = vec![1.0 / values.len() as f64; values.len()];
    let raw: Vec<f64> = values.iter().map(|e| e.1).collect();
    let target = crate::bot::solver::matrix_game::regret_matching_target(&raw, &uniform);
    values
        .iter()
        .zip(target)
        .map(|(e, p)| (e.0, p))
        .collect()
}

/// Read a value-target dataset written by [`write_value_targets`].
pub fn read_value_targets(path: &Path) -> io::Result<Vec<ValueTarget>> {
    let mut r = BufReader::new(File::open(path)?);
    let mut magic = [0u8; 4];
    r.read_exact(&mut magic)?;
    if &magic != VALUE_MAGIC {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "not a value-target file (bad magic)",
        ));
    }
    let mut version = [0u8; 1];
    r.read_exact(&mut version)?;
    if version[0] != VALUE_VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unsupported value-target version {}", version[0]),
        ));
    }
    let mut out = Vec::new();
    while let Some(obs_bytes) = read_blob(&mut r)? {
        let mut idx = [0u8; 4];
        r.read_exact(&mut idx)?;
        let mut action_type = [0u8; 1];
        r.read_exact(&mut action_type)?;
        let mut cost = [0u8; 2];
        r.read_exact(&mut cost)?;
        let mut decision = [0u8; 4];
        r.read_exact(&mut decision)?;
        let mut value = [0u8; 8];
        r.read_exact(&mut value)?;
        let observation: PublicObservation = rmp_serde::from_slice(&obs_bytes)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        out.push(ValueTarget {
            decision_id: u32::from_le_bytes(decision),
            observation,
            action_index: u32::from_le_bytes(idx) as usize,
            action_type: action_type[0],
            card_cost: i16::from_le_bytes(cost),
            value: f64::from_le_bytes(value),
        });
    }
    Ok(out)
}

/// Width of the compact feature vector a value head consumes.
pub const VALUE_FEATURE_DIM: usize = 32;

/// Features for one `(information set, action)` pair.
///
/// Deliberately small and public-only: an action bucket plus the board and
/// resource scalars the bot can actually see. This is the input shape a learned
/// value head replaces the board proxy with; it is not itself a model.
pub fn value_features(obs: &PublicObservation, action_index: usize) -> Vec<f64> {
    let mut f = vec![0.0; VALUE_FEATURE_DIM];
    f[action_index % 16] = 1.0;
    let m = &obs.me.features;
    let o = &obs.opp.features;
    f[16] = m.stage_cost as f64 / 20.0;
    f[17] = m.active_blades as f64 / 5.0;
    f[18] = m.stage_hearts as f64 / 20.0;
    f[19] = m.active_stage_slots as f64 / 3.0;
    f[20] = m.live_score as f64 / 20.0;
    f[21] = o.stage_cost as f64 / 20.0;
    f[22] = o.active_blades as f64 / 5.0;
    f[23] = o.stage_hearts as f64 / 20.0;
    f[24] = o.active_stage_slots as f64 / 3.0;
    f[25] = o.live_score as f64 / 20.0;
    f[26] = obs.me.success_zone.len() as f64 / 3.0;
    f[27] = obs.opp.success_zone.len() as f64 / 3.0;
    f[28] = obs.me.hand.len() as f64 / 10.0;
    f[29] = obs.opp.hand_size as f64 / 10.0;
    f[30] = obs.turn_number as f64 / 10.0;
    f[31] = obs.me.active_energy_count as f64 / 10.0;
    f
}

/// A trained linear value head: `bias + weights . features`.
#[derive(Clone, Debug, PartialEq)]
pub struct LinearValueHead {
    pub weights: Vec<f64>,
    pub bias: f64,
}

impl LinearValueHead {
    pub fn predict(&self, obs: &PublicObservation, action_index: usize) -> f64 {
        let f = value_features(obs, action_index);
        self.bias
            + self
                .weights
                .iter()
                .zip(&f)
                .map(|(w, x)| w * x)
                .sum::<f64>()
    }

    pub fn mse(&self, targets: &[ValueTarget]) -> f64 {
        if targets.is_empty() {
            return 0.0;
        }
        targets
            .iter()
            .map(|t| {
                let d = self.predict(&t.observation, t.action_index) - t.value;
                d * d
            })
            .sum::<f64>()
            / targets.len() as f64
    }
}

/// Fit the linear value head by full-batch gradient descent on squared error.
/// Deterministic: same targets and hyper-parameters give the same weights.
pub fn train_linear_value_head(
    targets: &[ValueTarget],
    epochs: usize,
    lr: f64,
) -> LinearValueHead {
    let dim = VALUE_FEATURE_DIM;
    let mut w = vec![0.0f64; dim];
    if targets.is_empty() {
        return LinearValueHead {
            weights: w,
            bias: 0.0,
        };
    }
    let mean = targets.iter().map(|t| t.value).sum::<f64>() / targets.len() as f64;
    let mut bias = mean;
    let feats: Vec<Vec<f64>> = targets
        .iter()
        .map(|t| value_features(&t.observation, t.action_index))
        .collect();
    let n = targets.len() as f64;
    for _ in 0..epochs {
        let mut gw = vec![0.0f64; dim];
        let mut gb = 0.0f64;
        for (t, f) in targets.iter().zip(&feats) {
            let pred = bias + w.iter().zip(f).map(|(a, b)| a * b).sum::<f64>();
            let err = pred - t.value;
            gb += err;
            for (k, x) in f.iter().enumerate() {
                gw[k] += err * x;
            }
        }
        bias -= lr * gb / n;
        for (k, g) in gw.iter().enumerate() {
            w[k] -= lr * g / n;
        }
    }
    LinearValueHead { weights: w, bias }
}

/// Persist a trained head as plain text: `bias` on the first line, then one
/// weight per line. Human-readable and diffable, which matters for a
/// checkpoint that gates a bot.
pub fn write_value_head(path: &Path, head: &LinearValueHead) -> io::Result<()> {
    let mut out = String::new();
    out.push_str(&format!("{}\n", head.bias));
    for w in &head.weights {
        out.push_str(&format!("{w}\n"));
    }
    std::fs::write(path, out)
}

/// Read a head written by [`write_value_head`], rejecting a truncated file.
pub fn read_value_head(path: &Path) -> io::Result<LinearValueHead> {
    let text = std::fs::read_to_string(path)?;
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let bias: f64 = lines
        .next()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "empty value head"))?
        .trim()
        .parse()
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let weights: Vec<f64> = lines
        .map(|l| {
            l.trim()
                .parse()
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
        })
        .collect::<io::Result<_>>()?;
    if weights.len() != VALUE_FEATURE_DIM {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "value head has {} weights, expected {VALUE_FEATURE_DIM}",
                weights.len()
            ),
        ));
    }
    Ok(LinearValueHead { weights, bias })
}

/// Width of the policy head's feature vector: 25 action-type one-hots, two
/// card-cost slots, and the board/resource scalars the bot can see.
pub const POLICY_FEATURE_DIM: usize =
    crate::bot::encoding::ACTION_TYPE_COUNT + 2 + (VALUE_FEATURE_DIM - 16);

/// The public identity of one root action for the policy head.
///
/// `action_type` is the real encoded type; `card_cost` is the printed cost of
/// the card the action plays (-1 when it plays none). Type alone ties every
/// same-type action at a decision - the measured ceiling of the first head.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ActionKey {
    pub action_type: u8,
    pub card_cost: i16,
}

/// Features for one `(information set, action)` pair the policy head will rank.
///
/// Unlike [`value_features`] the action is encoded SEMANTICALLY (its real type
/// plus the cost of the card it plays) rather than by position mod 16: a
/// position in the root list carries no meaning across decisions, which capped
/// the first policy head at near-uniform.
pub fn policy_features(obs: &PublicObservation, action: ActionKey) -> Vec<f64> {
    let mut f = vec![0.0; POLICY_FEATURE_DIM];
    let ty = action.action_type as usize;
    if ty < crate::bot::encoding::ACTION_TYPE_COUNT {
        f[ty] = 1.0;
    }
    let n = crate::bot::encoding::ACTION_TYPE_COUNT;
    if action.card_cost >= 0 {
        f[n] = action.card_cost as f64 / 30.0;
        f[n + 1] = 1.0;
    }
    let board = value_features(obs, 0);
    f[n + 2..].copy_from_slice(&board[16..]);
    f
}

/// One supervised policy example: the information set and the regret-matched
/// action distribution derived from exact DAG root values.
#[derive(Clone)]
pub struct PolicyTarget {
    pub observation: PublicObservation,
    /// `(action_index, action key, probability)`, probabilities summing to 1.
    pub actions: Vec<(usize, ActionKey, f64)>,
}

/// Turn a value-target dataset into policy examples: group records by
/// decision, then regret-match each group against a uniform current strategy.
pub fn policy_targets_from_values(targets: &[ValueTarget]) -> Vec<PolicyTarget> {
    group_value_targets(targets)
        .into_iter()
        .filter_map(|(_, group)| {
            let observation = group.first()?.observation.clone();
            let values: Vec<(usize, f64)> =
                group.iter().map(|t| (t.action_index, t.value)).collect();
            let keys: std::collections::HashMap<usize, ActionKey> = group
                .iter()
                .map(|t| {
                    (
                        t.action_index,
                        ActionKey {
                            action_type: t.action_type,
                            card_cost: t.card_cost,
                        },
                    )
                })
                .collect();
            let actions = policy_target_for_decision(&values)
                .into_iter()
                .map(|(idx, p)| {
                    let key = keys.get(&idx).copied().unwrap_or(ActionKey {
                        action_type: u8::MAX,
                        card_cost: -1,
                    });
                    (idx, key, p)
                })
                .collect();
            Some(PolicyTarget {
                observation,
                actions,
            })
        })
        .collect()
}

/// A linear policy head: a softmax over `bias + weights . features`, restricted
/// to the actions available at the information set.
#[derive(Clone, Debug, PartialEq)]
pub struct LinearPolicyHead {
    pub weights: Vec<f64>,
    pub bias: f64,
}

impl LinearPolicyHead {
    /// Raw score for one action (higher is better).
    pub fn score(&self, obs: &PublicObservation, action: ActionKey) -> f64 {
        let f = policy_features(obs, action);
        self.bias
            + self.weights.iter().zip(&f).map(|(w, x)| w * x).sum::<f64>()
    }

    /// Softmax probabilities over the given actions, in the same order.
    pub fn probabilities(&self, obs: &PublicObservation, actions: &[ActionKey]) -> Vec<f64> {
        let scores: Vec<f64> = actions.iter().map(|&a| self.score(obs, a)).collect();
        softmax(&scores)
    }

    /// Mean cross-entropy against the regret-matched targets.
    pub fn cross_entropy(&self, examples: &[PolicyTarget]) -> f64 {
        if examples.is_empty() {
            return 0.0;
        }
        examples
            .iter()
            .map(|e| {
                let keys: Vec<ActionKey> = e.actions.iter().map(|a| a.1).collect();
                let p = self.probabilities(&e.observation, &keys);
                e.actions
                    .iter()
                    .zip(p)
                    .map(|(a, q)| if a.2 > 0.0 { -a.2 * q.max(1e-12).ln() } else { 0.0 })
                    .sum::<f64>()
            })
            .sum::<f64>()
            / examples.len() as f64
    }

    /// Fraction of examples where the head's argmax matches the target's.
    pub fn accuracy(&self, examples: &[PolicyTarget]) -> f64 {
        if examples.is_empty() {
            return 0.0;
        }
        let hits = examples
            .iter()
            .filter(|e| {
                let keys: Vec<ActionKey> = e.actions.iter().map(|a| a.1).collect();
                let p = self.probabilities(&e.observation, &keys);
                let pred = p
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.total_cmp(b.1))
                    .map(|(i, _)| i);
                let want = e
                    .actions
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1 .2.total_cmp(&b.1 .2))
                    .map(|(i, _)| i);
                pred == want
            })
            .count();
        hits as f64 / examples.len() as f64
    }
}

fn softmax(scores: &[f64]) -> Vec<f64> {
    if scores.is_empty() {
        return Vec::new();
    }
    let max = scores.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let exps: Vec<f64> = scores.iter().map(|s| (s - max).exp()).collect();
    let total: f64 = exps.iter().sum();
    if !(total > 0.0) || !total.is_finite() {
        return vec![1.0 / scores.len() as f64; scores.len()];
    }
    exps.into_iter().map(|e| e / total).collect()
}

/// Fit the policy head by full-batch cross-entropy gradient descent.
/// Deterministic: same examples and hyper-parameters give the same weights.
pub fn train_linear_policy_head(
    examples: &[PolicyTarget],
    epochs: usize,
    lr: f64,
) -> LinearPolicyHead {
    let dim = POLICY_FEATURE_DIM;
    let mut w = vec![0.0f64; dim];
    let mut bias = 0.0f64;
    if examples.is_empty() {
        return LinearPolicyHead { weights: w, bias };
    }
    // Preextract features so the epoch loop is pure arithmetic.
    let prepared: Vec<(Vec<Vec<f64>>, Vec<f64>)> = examples
        .iter()
        .map(|e| {
            (
                e.actions
                    .iter()
                    .map(|a| policy_features(&e.observation, a.1))
                    .collect(),
                e.actions.iter().map(|a| a.2).collect(),
            )
        })
        .collect();
    let n = prepared.len() as f64;
    for _ in 0..epochs {
        let mut gw = vec![0.0f64; dim];
        let mut gb = 0.0f64;
        for (feats, targets) in &prepared {
            let scores: Vec<f64> = feats
                .iter()
                .map(|f| bias + w.iter().zip(f).map(|(a, b)| a * b).sum::<f64>())
                .collect();
            let p = softmax(&scores);
            for (a, f) in feats.iter().enumerate() {
                let err = p[a] - targets[a];
                gb += err;
                for (k, x) in f.iter().enumerate() {
                    gw[k] += err * x;
                }
            }
        }
        bias -= lr * gb / n;
        for (k, g) in gw.iter().enumerate() {
            w[k] -= lr * g / n;
        }
    }
    LinearPolicyHead { weights: w, bias }
}

/// Persist a policy head in the same plain-text format as the value head.
pub fn write_policy_head(path: &Path, head: &LinearPolicyHead) -> io::Result<()> {
    let mut out = String::new();
    out.push_str(&format!("{}\n", head.bias));
    for w in &head.weights {
        out.push_str(&format!("{w}\n"));
    }
    std::fs::write(path, out)
}

/// Read a policy head, rejecting a truncated file.
pub fn read_policy_head(path: &Path) -> io::Result<LinearPolicyHead> {
    let text = std::fs::read_to_string(path)?;
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let bias: f64 = lines
        .next()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "empty policy head"))?
        .trim()
        .parse()
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let weights: Vec<f64> = lines
        .map(|l| {
            l.trim()
                .parse()
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
        })
        .collect::<io::Result<_>>()?;
    if weights.len() != POLICY_FEATURE_DIM {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "policy head has {} weights, expected {POLICY_FEATURE_DIM}",
                weights.len()
            ),
        ));
    }
    Ok(LinearPolicyHead { weights, bias })
}

/// A constant-per-action value baseline: the floor any P3 value head must beat.
#[derive(Clone, Debug, PartialEq)]
pub struct ValueBaseline {
    pub global_mean: f64,
    /// Mean target per action index, for actions seen while fitting.
    pub per_action: std::collections::HashMap<usize, f64>,
}

impl ValueBaseline {
    pub fn predict(&self, action_index: usize) -> f64 {
        self.per_action
            .get(&action_index)
            .copied()
            .unwrap_or(self.global_mean)
    }
}

/// Fit the baseline: global mean and per-action means.
pub fn fit_value_baseline(targets: &[ValueTarget]) -> ValueBaseline {
    let global_mean = if targets.is_empty() {
        0.0
    } else {
        targets.iter().map(|t| t.value).sum::<f64>() / targets.len() as f64
    };
    let mut sums: std::collections::HashMap<usize, (f64, usize)> =
        std::collections::HashMap::new();
    for t in targets {
        let e = sums.entry(t.action_index).or_insert((0.0, 0));
        e.0 += t.value;
        e.1 += 1;
    }
    let per_action = sums
        .into_iter()
        .map(|(k, (sum, n))| (k, sum / n as f64))
        .collect();
    ValueBaseline {
        global_mean,
        per_action,
    }
}

/// Mean squared error of the baseline on `targets`.
pub fn value_baseline_mse(targets: &[ValueTarget], baseline: &ValueBaseline) -> f64 {
    if targets.is_empty() {
        return 0.0;
    }
    targets
        .iter()
        .map(|t| {
            let d = baseline.predict(t.action_index) - t.value;
            d * d
        })
        .sum::<f64>()
        / targets.len() as f64
}

/// Deterministic even/odd split: even indices train, odd indices evaluate.
/// Two models compared on the same targets therefore see the same split.
pub fn split_value_targets(targets: &[ValueTarget]) -> (Vec<ValueTarget>, Vec<ValueTarget>) {
    (
        targets.iter().step_by(2).cloned().collect(),
        targets.iter().skip(1).step_by(2).cloned().collect(),
    )
}

/// A determinized root state with its reach weight.
#[derive(Clone)]
pub struct WeightedWorld {
    pub state: GameState,
    pub weight: f64,
}

const WORLD_MAGIC: &[u8; 4] = b"RBWS";
const WORLD_VERSION: u8 = 1;

/// Write a weighted world set (determinized root states + weights).
///
/// Format: `"RBWS" u8 version`, `u32 count`, then per world
/// `f64 weight, u32 state_len, state (RMP)`.
pub fn write_world_set(path: &Path, worlds: &[WeightedWorld]) -> io::Result<()> {
    let mut w = BufWriter::new(File::create(path)?);
    w.write_all(WORLD_MAGIC)?;
    w.write_all(&[WORLD_VERSION])?;
    w.write_all(&(worlds.len() as u32).to_le_bytes())?;
    for world in worlds {
        w.write_all(&world.weight.to_le_bytes())?;
        let state = rmp_serde::to_vec(&world.state)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        w.write_all(&(state.len() as u32).to_le_bytes())?;
        w.write_all(&state)?;
    }
    w.flush()
}

/// Read a world set written by [`write_world_set`]. Weights are left as
/// written; callers that need a distribution should normalize.
pub fn read_world_set(path: &Path) -> io::Result<Vec<WeightedWorld>> {
    let mut r = BufReader::new(File::open(path)?);
    let mut magic = [0u8; 4];
    r.read_exact(&mut magic)?;
    if &magic != WORLD_MAGIC {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "not a world set (bad magic)",
        ));
    }
    let mut version = [0u8; 1];
    r.read_exact(&mut version)?;
    if version[0] != WORLD_VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unsupported world set version {}", version[0]),
        ));
    }
    let mut count = [0u8; 4];
    r.read_exact(&mut count)?;
    let count = u32::from_le_bytes(count) as usize;
    if count > 4096 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "world set count out of range",
        ));
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let mut weight = [0u8; 8];
        r.read_exact(&mut weight)?;
        let state_bytes = read_blob(&mut r)?.ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "truncated world state")
        })?;
        let state: GameState = rmp_serde::from_slice(&state_bytes)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        out.push(WeightedWorld {
            state,
            weight: f64::from_le_bytes(weight),
        });
    }
    Ok(out)
}

/// Sample `particles` worlds at one logged decision and weight each by the
/// one-step likelihood of the chosen action under `model`.
///
/// This is the local (one-decision) reach particle set: weights are
/// `pi(a_chosen | scores(world_k))`, normalized. The full-history reach is the
/// open problem documented in the module; this is the smallest world set the
/// DAG screen can consume.
pub fn world_set_at_decision(
    record: &DecisionRecord,
    particles: usize,
    seed: u64,
    db: &Arc<CardDatabase>,
    model: PolicyModel,
    temperature: f64,
) -> Vec<WeightedWorld> {
    if particles == 0 || record.actions.len() < 2 || record.chosen >= record.actions.len() {
        return Vec::new();
    }
    let rng_before = crate::rng::checkpoint();
    let own = own_card_numbers(&record.observation, db);
    let sampler = DeterminizationSampler::new_fair(Arc::clone(db), &own);
    let mut out = Vec::with_capacity(particles);
    for k in 0..particles {
        crate::rng::seed(world_seed(seed, 0, k as u64));
        let world = sampler.sample(&record.observation);
        let weight = match action_scores(&world, &record.actions, record.seat, model, db) {
            Some(scores) => softmax_likelihood(&scores, record.chosen, temperature),
            None => 0.0,
        };
        out.push(WeightedWorld {
            state: world,
            weight,
        });
    }
    crate::rng::restore(rng_before);
    let total: f64 = out.iter().map(|w| w.weight).sum();
    if total > 0.0 {
        for w in &mut out {
            w.weight /= total;
        }
    } else if !out.is_empty() {
        let uniform = 1.0 / out.len() as f64;
        for w in &mut out {
            w.weight = uniform;
        }
    }
    out
}

/// Weighted average of per-world `(action_index, value)` lists.
///
/// `per_world[w]` is one world's values and `weights[w]` its weight. Negative
/// weights are treated as zero; the result is divided by the total weight, so
/// it is the expected value under the normalized weights. This is the exact
/// operation behind an equal-k uniform-vs-weighted DAG comparison.
pub fn weighted_average(per_world: &[Vec<(usize, f64)>], weights: &[f64]) -> Vec<(usize, f64)> {
    let mut out: Vec<(usize, f64)> = Vec::new();
    let mut total = 0.0;
    for (world, values) in per_world.iter().enumerate() {
        let w = weights.get(world).copied().unwrap_or(0.0).max(0.0);
        if w <= 0.0 {
            continue;
        }
        total += w;
        for &(idx, value) in values {
            match out.iter_mut().find(|e| e.0 == idx) {
                Some(e) => e.1 += w * value,
                None => out.push((idx, w * value)),
            }
        }
    }
    if total > 0.0 {
        for e in &mut out {
            e.1 /= total;
        }
    }
    out
}

/// Per-game baseline for an AIVAT-style control variate: the sum, over the
/// seat's scored decisions, of the score of the action it actually chose.
///
/// A baseline must be measurable on the information set and must not peek at
/// the hidden world; the logged static scores satisfy both. It is a potential,
/// not a value, so [`control_variate_effect`] is a control variate rather than a
/// proof of AIVAT's optimal baseline - but the estimator stays unbiased for any
/// coefficient.
pub fn score_baseline(records: &[DecisionRecord], seat: u8) -> f64 {
    records
        .iter()
        .filter(|r| r.seat == seat)
        .filter(|r| r.chosen < r.scores.len())
        .map(|r| r.scores[r.chosen])
        .filter(|s| s.is_finite())
        .sum()
}

/// A paired control-variate estimate of an A/B effect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlVariateEstimate {
    /// Mean raw paired difference A - B.
    pub raw_effect: f64,
    /// Mean difference after removing the fitted baseline component.
    pub adjusted_effect: f64,
    /// Fitted coefficient `Cov(dR, dB) / Var(dB)`.
    pub coefficient: f64,
    /// Correlation between the outcome difference and the baseline difference.
    pub correlation: f64,
    /// Variance of the raw effect estimator (sample variance over n).
    pub raw_variance: f64,
    /// Variance of the adjusted effect estimator.
    pub adjusted_variance: f64,
}

/// Fit `c` on paired `(outcome, baseline)` samples and report how much of the
/// effect's variance it removes.
///
/// `a` and `b` are the two arms, paired by game (same index = same deal), each
/// entry `(outcome, baseline)`. The estimator is `mean(dR) - c * mean(dB)`; the
/// variance drops by `1 - rho^2`. Any `c` keeps it unbiased when `E[dB] = 0`,
/// which holds for an A/B whose arm order is swapped across games.
pub fn control_variate_effect(
    a: &[(f64, f64)],
    b: &[(f64, f64)],
) -> Option<ControlVariateEstimate> {
    let n = a.len().min(b.len());
    if n < 2 {
        return None;
    }
    let dr: Vec<f64> = (0..n).map(|i| a[i].0 - b[i].0).collect();
    let db: Vec<f64> = (0..n).map(|i| a[i].1 - b[i].1).collect();
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let mr = mean(&dr);
    let mb = mean(&db);
    let mut cov = 0.0;
    let mut var_b = 0.0;
    let mut var_r = 0.0;
    for i in 0..n {
        let xr = dr[i] - mr;
        let xb = db[i] - mb;
        cov += xr * xb;
        var_b += xb * xb;
        var_r += xr * xr;
    }
    let denom = (n - 1) as f64;
    cov /= denom;
    var_b /= denom;
    var_r /= denom;
    let c = if var_b > 1e-12 { cov / var_b } else { 0.0 };
    let adjusted: Vec<f64> = (0..n).map(|i| dr[i] - c * db[i]).collect();
    let mean_adj = mean(&adjusted);
    let mut var_adj = 0.0;
    for x in &adjusted {
        let d = x - mean_adj;
        var_adj += d * d;
    }
    var_adj /= denom;
    let rho = if var_b > 1e-12 && var_r > 1e-12 {
        cov / (var_b.sqrt() * var_r.sqrt())
    } else {
        0.0
    };
    Some(ControlVariateEstimate {
        raw_effect: mr,
        adjusted_effect: mean_adj,
        coefficient: c,
        correlation: rho,
        raw_variance: var_r / n as f64,
        adjusted_variance: var_adj / n as f64,
    })
}

/// The acting seat's card multiset from an information set.
///
/// This is the deck-list knowledge a bot has about itself, in the form
/// `DeterminizationSampler::new_fair` expects. Exposed so callers (the arena
/// reach filter) can build the same sampler the bot would.
pub fn information_set_card_numbers(
    obs: &PublicObservation,
    db: &CardDatabase,
) -> Vec<String> {
    own_card_numbers(obs, db)
}

/// Score every legal action in `world` for `seat` under `model`.
///
/// The raw vector that [`softmax_likelihood`] turns into a reach weight.
/// `None` when the model cannot price the action set (arity mismatch / no
/// playable action).
pub fn world_action_scores(
    world: &GameState,
    actions: &[Action],
    seat: u8,
    model: PolicyModel,
    db: &CardDatabase,
) -> Option<Vec<f64>> {
    action_scores(world, actions, seat, model, db)
}

/// The acting seat's own card multiset, read off the information set.
///
/// This is exactly what `DeterminizationSampler` needs as its base pool: the
/// seen zones plus the main-deck composition. The energy deck is not part of
/// the observation's composition and the sampler fills it separately, so it is
/// correctly absent.
fn own_card_numbers(obs: &PublicObservation, db: &CardDatabase) -> Vec<String> {
    let v = &obs.me;
    let mut out = Vec::new();
    let mut push = |cid: i16| {
        if cid >= 0 {
            if let Some(card) = db.get_card(cid) {
                out.push(card.card_no.to_string());
            }
        }
    };
    for &cid in v.hand.iter() {
        push(cid);
    }
    for &cid in v.stage.iter() {
        push(cid);
    }
    for under in v.under_cards.iter() {
        for &cid in under.iter() {
            push(cid);
        }
    }
    for &cid in v.energy_zone.iter() {
        push(cid);
    }
    for &cid in v.waitroom.iter() {
        push(cid);
    }
    for &cid in v.success_zone.iter() {
        push(cid);
    }
    for &cid in v.live_zone.iter() {
        push(cid);
    }
    for &cid in v.main_deck_composition.iter() {
        push(cid);
    }
    out
}

/// Deterministic per-(decision, particle) RNG seed. Splitmix-style mixing so
/// nearby inputs give unrelated streams; never 0 (the xorshift sentinel).
fn world_seed(seed: u64, decision: u64, particle: u64) -> u32 {
    let mut x = seed
        ^ decision.wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ particle.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((x ^ (x >> 31)) as u32).max(1)
}
