//! Pure-neural Gumbel-PUCT / ISMCTS search over determinized worlds.
//!
//! Uses ONLY `PolicyNet` (raw policy logits/priors over admissible actions,
//! greedy neural rollout to the turn boundary so every simulation resolves
//! the current turn's `Performance` + `LiveVictoryDetermination`, and the
//! neural value head at the turn boundary) with zero heuristic evaluation.

use rand::{Rng, SeedableRng};

use crate::game_setup::{self, Action, ActionType};
use crate::game_state::{GameResult, GameState, Phase};
use crate::turn::TurnEngine;

use crate::bot::determinization::DeterminizationSampler;
use crate::card::CardType;
use crate::core::constants::CountCast;
use crate::rng::Lcg;

use super::encoding::ActionEncoding;
use super::neural::PolicyNet;
use super::observation::PublicObservation;

/// S7 gate: pooled rollout clones (`take_pooled_raw` — full-value
/// clone reusing pooled allocations, NO bookkeeping clearing, so
/// rollout semantics are bit-identical) instead of raw
/// `GameState::clone()` at the two world-clone sites. Opt-in only
/// (`RABUKA_AB_NEURAL_POOL` set; `sim_bench --ab neural_pool`
/// toggles it in-process) until the interleaved A/B proves
/// identical games and a speed delta beyond noise.
fn neural_pool_enabled() -> bool {
    #[cfg(not(feature = "no_std"))]
    {
        crate::core::runtime_flags::ab_flag("neural_pool")
            && std::env::var("RABUKA_AB_NEURAL_POOL").is_ok()
    }
    #[cfg(feature = "no_std")]
    {
        false
    }
}

#[derive(Clone, Copy, Debug)]
pub struct NeuralSearchConfig {
    pub worlds: usize,
    pub sims: usize,
    pub max_considered: usize,
    pub c_puct: f32,
    pub c_visit: f32,
    pub c_scale: f32,
    pub fpu_reduction: f32,
    pub max_depth: usize,
    pub own_pool: bool,
    pub add_gumbel: bool,
    pub target_temp: f32,
}

impl Default for NeuralSearchConfig {
    fn default() -> Self {
        Self {
            worlds: 4,
            sims: 16,
            max_considered: 4,
            c_puct: 1.5,
            c_visit: 24.0,
            c_scale: 0.18,
            fpu_reduction: 0.15,
            max_depth: 14,
            own_pool: true,
            add_gumbel: false,
            target_temp: 1.0,
        }
    }
}

impl NeuralSearchConfig {
    pub fn from_env() -> Self {
        let mut cfg = Self::default();
        if let Some(w) = env_usize("NEURAL_WORLDS") {
            cfg.worlds = w;
        }
        if let Some(s) = env_usize("NEURAL_SIMS") {
            cfg.sims = s;
        }
        if let Some(k) = env_usize("NEURAL_TOPK") {
            cfg.max_considered = k;
        }
        if let Some(c) = env_pos_f32("NEURAL_CPUC") {
            cfg.c_puct = c;
        }
        if let Some(cv) = env_pos_f32("NEURAL_CVISIT") {
            cfg.c_visit = cv;
        }
        if let Some(cs) = env_pos_f32("NEURAL_CSCALE") {
            cfg.c_scale = cs;
        }
        if let Some(d) = env_usize("NEURAL_MAX_DEPTH") {
            cfg.max_depth = d;
        }
        if let Some(t) = env_pos_f32("NEURAL_TARGET_TEMP") {
            cfg.target_temp = t;
        }
        if let Ok(pool) = std::env::var("NEURAL_OWN_POOL") {
            cfg.own_pool = pool != "0";
        }
        cfg
    }
}

#[derive(Clone, Debug)]
pub struct SearchResult {
    pub chosen_idx: usize,
    pub target_policy: Vec<f32>,
    pub root_value: f32,
    pub raw_value: f32,
}

fn env_usize(name: &str) -> Option<usize> {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|&v| v > 0)
}

fn env_pos_f32(name: &str) -> Option<f32> {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|v| v.is_finite() && *v > 0.0)
}

struct RngGuard(u32);

impl Drop for RngGuard {
    fn drop(&mut self) {
        crate::rng::restore(self.0);
    }
}

fn splitmix64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut x = z;
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// SplitMix64 finalizer: a bijection on 64 bits with good avalanche, so
/// adjacent `(action, world, sim)` triples land far apart in seed space.
/// (Transplanted from `v7_ismcts` in B2; only `sample_world` survives there.)
fn mix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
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
/// (Transplanted from `v7_ismcts::sample_world` in B2; the `Config` narrowed
/// to its only used field, `own_pool`.)
fn sample_world(gs: &GameState, me: u8, own_pool: bool, index: usize) -> GameState {
    let pool = if own_pool {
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
        if own_pool { Some(&pool[..]) } else { None },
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

/// Sample a determinized world and repair any face-down `opp.live_card_zone`
/// slots that `sample_world` wiped to `-1` (when the opponent
/// committed face-down lives before performance).
fn sample_clean_world(
    gs: &GameState,
    me: u8,
    own_pool: bool,
    world_idx: usize,
) -> GameState {
    let mut ws = sample_world(gs, me, own_pool, world_idx);
    let db = crate::Arc::clone(&ws.card_database);
    let opp = if me == 0 {
        &mut ws.player2
    } else {
        &mut ws.player1
    };
    for slot in opp.live_card_zone.cards.iter_mut() {
        if *slot < 0 {
            if let Some(pos) = opp
                .main_deck
                .cards
                .iter()
                .position(|&cid| db.get_card(cid).is_some_and(|c| c.is_live()))
            {
                *slot = opp.main_deck.swap_remove_at(pos);
            } else if let Some(cid) = opp.main_deck.pop_back() {
                *slot = cid;
            }
        }
    }
    ws.bound_sim_bookkeeping();
    ws
}

/// Filter deselect toggles (`selected == Some(true)`) whenever a toggle window
/// offers a terminating action so search never wastes visits cycling toggles.
pub fn admissible_indices(actions: &[Action]) -> Vec<usize> {
    let has_terminal = actions.iter().any(|a| {
        matches!(
            a.action_type,
            ActionType::ConfirmMulligan
                | ActionType::SkipMulligan
                | ActionType::ConfirmLiveCardSet
                | ActionType::FinishLiveCardSet
                | ActionType::SkipLiveCardSet
        )
    });
    if !has_terminal {
        return (0..actions.len()).collect();
    }
    let keep: Vec<usize> = actions
        .iter()
        .enumerate()
        .filter(|(_, a)| {
            !(matches!(
                a.action_type,
                ActionType::SelectMulligan | ActionType::SelectLiveCard
            ) && a.selected == Some(true))
        })
        .map(|(i, _)| i)
        .collect();
    if keep.is_empty() {
        (0..actions.len()).collect()
    } else {
        keep
    }
}

fn acting_seat(gs: &GameState) -> u8 {
    if gs.can_player_act(0) {
        0
    } else if gs.can_player_act(1) {
        1
    } else {
        u8::from(gs.active_player().id != gs.player1.id)
    }
}

fn terminal_value_for_seat(gs: &GameState, seat: u8) -> Option<f32> {
    let p1z = gs.player1.success_live_card_zone.cards.len();
    let p2z = gs.player2.success_live_card_zone.cards.len();
    if p1z >= 3 && p2z <= 2 {
        return Some(if seat == 0 { 1.0 } else { -1.0 });
    }
    if p2z >= 3 && p1z <= 2 {
        return Some(if seat == 1 { 1.0 } else { -1.0 });
    }
    if p1z >= 3 && p2z >= 3 {
        return Some(0.0);
    }
    match gs.game_result {
        GameResult::Ongoing => None,
        GameResult::Draw => Some(0.0),
        GameResult::FirstAttackerWins => {
            let p1_won = gs.player1.is_first_attacker;
            Some(if (seat == 0) == p1_won { 1.0 } else { -1.0 })
        }
        GameResult::SecondAttackerWins => {
            let p1_won = !gs.player1.is_first_attacker;
            Some(if (seat == 0) == p1_won { 1.0 } else { -1.0 })
        }
    }
}

fn softmax_slice(logits: &[f32]) -> Vec<f32> {
    if logits.is_empty() {
        return Vec::new();
    }
    let max = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    if !max.is_finite() {
        let u = 1.0 / logits.len() as f32;
        return vec![u; logits.len()];
    }
    let exps: Vec<f32> = logits.iter().map(|&l| (l - max).exp()).collect();
    let sum: f32 = exps.iter().sum();
    if sum <= 0.0 || !sum.is_finite() {
        let u = 1.0 / logits.len() as f32;
        return vec![u; logits.len()];
    }
    exps.into_iter().map(|e| e / sum).collect()
}

fn evaluate_admissible(
    net: &PolicyNet,
    gs: &GameState,
    actions: &[Action],
    adm: &[usize],
    seat: u8,
) -> (Vec<f32>, Vec<f32>, f32) {
    let obs = PublicObservation::from_state(gs, seat);
    let enc_state = net.encode_state(&obs);
    let action_encs: Vec<ActionEncoding> = actions
        .iter()
        .map(|a| ActionEncoding::from_action(a, &obs))
        .collect();
    let (logits, value) = net.evaluate_actions(&enc_state, &action_encs);
    let adm_logits: Vec<f32> = adm
        .iter()
        .map(|&i| {
            let l = logits[i];
            if l.is_finite() { l } else { 0.0 }
        })
        .collect();
    let priors = softmax_slice(&adm_logits);
    let safe_val = if value.is_finite() {
        value.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    (adm_logits, priors, safe_val)
}

fn evaluate_value_only(net: &PolicyNet, gs: &GameState, seat: u8) -> f32 {
    let obs = PublicObservation::from_state(gs, seat);
    let val = net.evaluate_state_value(&net.encode_state(&obs));
    if val.is_finite() {
        val.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

fn choose_greedy_neural_action<'a>(
    net: &PolicyNet,
    gs: &GameState,
    actions: &'a [Action],
    adm: &[usize],
    seat: u8,
) -> &'a Action {
    if adm.is_empty() {
        // No admissible action (should not happen — Pass is always
        // admissible in generated sets): explicit last-resort fallback
        // instead of a blind index (C5). Callers guarantee `actions`
        // is non-empty (rollout loops check `is_empty` first).
        debug_assert!(!actions.is_empty());
        return &actions[0];
    }
    if adm.len() == 1 {
        return &actions[adm[0]];
    }
    let obs = PublicObservation::from_state(gs, seat);
    let enc_state = net.encode_state(&obs);
    let action_encs: Vec<ActionEncoding> = actions
        .iter()
        .map(|a| ActionEncoding::from_action(a, &obs))
        .collect();
    let (logits, _) = net.evaluate_actions(&enc_state, &action_encs);
    let best = adm
        .iter()
        .copied()
        .max_by(|&a, &b| logits[a].total_cmp(&logits[b]))
        .expect("adm checked non-empty above");
    &actions[best]
}

fn settle_to_decision(sim: &mut GameState) {
    for _ in 0..32 {
        TurnEngine::check_victory_condition(sim);
        if sim.game_result != GameResult::Ongoing
            || sim.player1.success_live_card_zone.cards.len() >= 3
            || sim.player2.success_live_card_zone.cards.len() >= 3
        {
            break;
        }
        if game_setup::auto_advance_one(sim) {
            continue;
        }
        let acts = game_setup::generate_possible_actions(sim);
        if acts.is_empty() {
            TurnEngine::advance_phase(sim);
            continue;
        }
        if matches!(
            sim.current_phase,
            Phase::RockPaperScissors | Phase::ChooseFirstAttacker
        ) {
            let seat = acting_seat(sim);
            let chosen = if sim.current_phase == Phase::RockPaperScissors {
                let wanted = if seat == 0 {
                    ActionType::RockChoice
                } else {
                    ActionType::PaperChoice
                };
                acts.iter()
                    .find(|a| a.action_type == wanted)
                    .unwrap_or(&acts[0])
            } else {
                let won = sim.rps_winner == Some(if seat == 0 { 1 } else { 2 });
                let wanted = if won {
                    ActionType::ChooseSecondAttacker
                } else {
                    ActionType::ChooseFirstAttacker
                };
                acts.iter()
                    .find(|a| a.action_type == wanted)
                    .unwrap_or(&acts[0])
            };
            // A refused action leaves the state unchanged; the loop would then
            // keep picking actions for a decision that cannot advance. Stop.
            if let Err(e) = crate::bin_common::execute_and_settle(sim, chosen) {
                log::debug!("[NEURAL_SEARCH] settle action refused: {e} - stopping settle");
                break;
            }
            continue;
        }
        let adm = admissible_indices(&acts);
        if adm.len() == 1 {
            if let Err(e) = crate::bin_common::execute_and_settle(sim, &acts[adm[0]]) {
                log::debug!("[NEURAL_SEARCH] settle action refused: {e} - stopping settle");
                break;
            }
            continue;
        }
        break;
    }
}

/// Pure-neural greedy rollout from `sim` until the current turn's
/// `Performance` and `LiveVictoryDetermination` have resolved (`turn_number >
/// start_turn`) or `max_steps` decisions have been taken, then evaluates the
/// resulting position with `PolicyNet`'s value head (returned from `target_seat`'s
/// perspective).
fn rollout_to_turn_boundary(
    net: &PolicyNet,
    sim: &mut GameState,
    target_seat: u8,
    start_turn: u8,
    max_steps: usize,
) -> f32 {
    for _ in 0..max_steps {
        if let Some(term_v) = terminal_value_for_seat(sim, target_seat) {
            return term_v;
        }
        if sim.turn_number > start_turn {
            break;
        }
        let acts = game_setup::generate_possible_actions(sim);
        if acts.is_empty() {
            TurnEngine::advance_phase(sim);
            settle_to_decision(sim);
            continue;
        }
        let adm = admissible_indices(&acts);
        let s = acting_seat(sim);
        let chosen = choose_greedy_neural_action(net, sim, &acts, &adm, s).clone();
        // A refused action must not be credited with the outcome of doing
        // nothing: abort the rollout with the neutral value instead.
        if let Err(e) = crate::bin_common::execute_and_settle(sim, &chosen) {
            log::debug!("[NEURAL_SEARCH] rollout action refused: {e} - neutral value");
            return 0.0;
        }
        settle_to_decision(sim);
    }
    if let Some(term_v) = terminal_value_for_seat(sim, target_seat) {
        return term_v;
    }
    let s = acting_seat(sim);
    let v = evaluate_value_only(net, sim, s);
    if s == target_seat {
        v
    } else {
        -v
    }
}

struct Node {
    seat: u8,
    node_value: f32,
    actions: Vec<Action>,
    priors: Vec<f32>,
    visits: Vec<u32>,
    value_sum: Vec<f32>,
    children: Vec<Option<usize>>,
    total_visits: u32,
}

impl Node {
    fn new(seat: u8, node_value: f32, actions: Vec<Action>, priors: Vec<f32>) -> Self {
        let n = actions.len();
        Self {
            seat,
            node_value,
            actions,
            priors,
            visits: vec![0; n],
            value_sum: vec![0.0; n],
            children: vec![None; n],
            total_visits: 0,
        }
    }

    fn select_edge(&self, c_puct: f32, fpu_reduction: f32) -> usize {
        let sqrt_parent = (self.total_visits.max(1) as f32).sqrt();
        let fpu = (self.node_value - fpu_reduction).clamp(-1.0, 1.0);
        let mut best_idx = 0usize;
        let mut best_score = f32::NEG_INFINITY;
        for i in 0..self.actions.len() {
            let n = self.visits[i];
            let q = if n > 0 {
                self.value_sum[i] / n as f32
            } else {
                fpu
            };
            let u = c_puct * self.priors[i] * sqrt_parent / (1.0 + n as f32);
            let score = q + u;
            if score > best_score {
                best_score = score;
                best_idx = i;
            }
        }
        best_idx
    }
}

#[inline]
fn sigma_transform(q: f32, max_n: u32, c_visit: f32, c_scale: f32) -> f32 {
    (c_visit + max_n as f32) * c_scale * 0.5 * (q.clamp(-1.0, 1.0) + 1.0)
}

/// Pure-neural CRN-paired portfolio search for `LiveCardSetFirstAttacker` and
/// `LiveCardSetSecondAttacker`.
///
/// Instead of forcing combinatorial 0..=3-card live-set decisions through
/// `AZ_TOPK`-pruned 2-rollout sequential toggle search, this enumerates the
/// legal 0..=rem_slots portfolio completions (deduplicated by `card_id` for
/// 1-card additions, plus all 2..=3-card Live combos and top hand-cycle combos),
/// simulates each portfolio through `Performance` + `LiveVictoryDetermination`
/// on the exact same CRN-paired worlds and yell-flip RNG streams, evaluates
/// the post-live state with `PolicyNet`'s value head (zero heuristics), and
/// backs up the Bellman-max Q-values onto the sequential toggle actions.
fn search_live_card_set(
    net: &PolicyNet,
    gs: &GameState,
    actions: &[Action],
    root_adm: &[usize],
    root_actions: &[Action],
    adm_logits: &[f32],
    raw_value: f32,
    me: u8,
    cfg: &NeuralSearchConfig,
    seed: u64,
    gumbel: &[f32],
) -> Option<SearchResult> {
    let k = root_adm.len();
    let confirm_rel = root_actions
        .iter()
        .position(|a| a.action_type == ActionType::ConfirmLiveCardSet)?;

    let db = &gs.card_database;
    let max_live_cards = 3i32 - i32::from(gs.active_player().live_card_set_limit_reduction);
    let max_allowed = max_live_cards.max(0) as usize;
    let already = gs.live_card_selected_indices.len();
    let rem_slots = max_allowed.saturating_sub(already);

    // Collect unselected SelectLiveCard candidates in root_adm.
    // (rel_idx, card_id, is_live, prior_logit)
    let mut selects: Vec<(usize, i16, bool, f32)> = Vec::new();
    for (rel_i, act) in root_actions.iter().enumerate() {
        if act.action_type == ActionType::SelectLiveCard && act.selected != Some(true) {
            let cid = act.parameters.as_ref().and_then(|p| p.card_id).unwrap_or(-1);
            let is_live = cid >= 0 && db.get_card(cid).is_some_and(|c| c.is_live());
            selects.push((rel_i, cid, is_live, adm_logits[rel_i]));
        }
    }
    if selects.is_empty() {
        return None;
    }

    // Sort candidates by (is_live desc, prior_logit desc) for deterministic truncation.
    selects.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| b.3.total_cmp(&a.3)));

    let mut portfolios: Vec<Vec<usize>> = Vec::with_capacity(20);
    // 0) Confirm current selection immediately.
    portfolios.push(Vec::new());

    if rem_slots >= 1 {
        // 1) All 1-card additions (deduplicated by card_id).
        let mut seen_1: Vec<i16> = Vec::new();
        for &(rel_i, cid, _, _) in &selects {
            if cid >= 0 && seen_1.contains(&cid) {
                continue;
            }
            if cid >= 0 {
                seen_1.push(cid);
            }
            portfolios.push(vec![rel_i]);
        }
    }

    if rem_slots >= 2 {
        // 2a) All 2-card Live combinations (deduplicated by unordered (cid_a, cid_b)).
        let live_sels: Vec<(usize, i16, f32)> = selects
            .iter()
            .filter(|x| x.2)
            .map(|x| (x.0, x.1, x.3))
            .collect();
        let mut seen_2: Vec<(i16, i16)> = Vec::new();
        for i in 0..live_sels.len() {
            for j in (i + 1)..live_sels.len() {
                if portfolios.len() >= 16 {
                    break;
                }
                let (c1, c2) = if live_sels[i].1 <= live_sels[j].1 {
                    (live_sels[i].1, live_sels[j].1)
                } else {
                    (live_sels[j].1, live_sels[i].1)
                };
                if seen_2.contains(&(c1, c2)) {
                    continue;
                }
                seen_2.push((c1, c2));
                portfolios.push(vec![live_sels[i].0, live_sels[j].0]);
            }
        }
        // 2b) Top-2 prior-ranked pairs (allows 1-live+1-cycle or 2-card hand cycle).
        let mut by_prior = selects.clone();
        by_prior.sort_by(|a, b| b.3.total_cmp(&a.3));
        let mut added_mixed = 0usize;
        for i in 0..by_prior.len().min(4) {
            for j in (i + 1)..by_prior.len().min(4) {
                if added_mixed >= 2 || portfolios.len() >= 18 {
                    break;
                }
                let (c1, c2) = if by_prior[i].1 <= by_prior[j].1 {
                    (by_prior[i].1, by_prior[j].1)
                } else {
                    (by_prior[j].1, by_prior[i].1)
                };
                if seen_2.contains(&(c1, c2)) {
                    continue;
                }
                seen_2.push((c1, c2));
                portfolios.push(vec![by_prior[i].0, by_prior[j].0]);
                added_mixed += 1;
            }
        }
    }

    if rem_slots >= 3 {
        // 3a) Top 3-card Live combination if >= 3 lives in hand.
        let live_sels: Vec<usize> = selects.iter().filter(|x| x.2).map(|x| x.0).collect();
        if live_sels.len() >= 3 && portfolios.len() < 20 {
            portfolios.push(vec![live_sels[0], live_sels[1], live_sels[2]]);
        }
        // 3b) Top 3-card prior combination (enables 3-card hand cycling when holding 0 lives).
        let mut by_prior = selects.clone();
        by_prior.sort_by(|a, b| b.3.total_cmp(&a.3));
        if by_prior.len() >= 3 && portfolios.len() < 20 {
            let p3 = vec![by_prior[0].0, by_prior[1].0, by_prior[2].0];
            if !portfolios.contains(&p3) {
                portfolios.push(p3);
            }
        }
    }

    let w_eval = (cfg.worlds * 2).clamp(4, 8);

    let mut worlds = Vec::with_capacity(w_eval);
    let mut world_rng_seeds = Vec::with_capacity(w_eval);
    for w in 0..w_eval {
        let w_mix = splitmix64(seed ^ (w as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        worlds.push(sample_clean_world(gs, me, cfg.own_pool, w_mix as usize));
        let r_seed = ((splitmix64(w_mix ^ 0xA5A5_5A5A_1234_5678) % u64::from(u32::MAX)) as u32) + 1;
        world_rng_seeds.push(r_seed);
    }

    let start_turn = gs.turn_number;
    let pooled = neural_pool_enabled();
    let mut port_qs = Vec::with_capacity(portfolios.len());
    for port in &portfolios {
        let mut v_sum = 0.0f32;
        let mut n_eval = 0usize;
        for w in 0..w_eval {
            crate::rng::seed(world_rng_seeds[w]);
            let mut sim = if pooled {
                crate::bot::solver::main_dag::take_pooled_raw(&worlds[w])
            } else {
                worlds[w].clone()
            };
            // A refused root action makes this world's value unattributable:
            // skip the world instead of scoring the unchanged state.
            let mut executed = true;
            for &rel_i in port {
                if let Err(e) = crate::bin_common::execute_and_settle(&mut sim, &root_actions[rel_i])
                {
                    log::debug!("[NEURAL_SEARCH] portfolio root action refused: {e} - skip world");
                    executed = false;
                    break;
                }
            }
            if executed
                && crate::bin_common::execute_and_settle(&mut sim, &root_actions[confirm_rel]).is_err()
            {
                executed = false;
            }
            if executed {
                settle_to_decision(&mut sim);
                let v = rollout_to_turn_boundary(net, &mut sim, me, start_turn, 4);
                v_sum += v;
                n_eval += 1;
            }
            if pooled {
                crate::bot::solver::main_dag::recycle_sim(sim);
            }
        }
        let q = if n_eval > 0 {
            v_sum / n_eval as f32
        } else {
            0.0 // no world executed: neutral
        };
        port_qs.push(q.clamp(-1.0, 1.0));
    }

    // Bellman-max backup from portfolios to each root action.
    let mut action_q = vec![f32::NEG_INFINITY; k];
    action_q[confirm_rel] = port_qs[0];
    for (p_idx, port) in portfolios.iter().enumerate() {
        let q = port_qs[p_idx];
        for &rel_i in port {
            if q > action_q[rel_i] {
                action_q[rel_i] = q;
            }
        }
    }
    // Propagate backed-up Q across identical card_id copies in hand.
    for &(rel_i, cid_i, _, _) in &selects {
        if cid_i < 0 {
            continue;
        }
        let mut best_cid_q = action_q[rel_i];
        for &(rel_j, cid_j, _, _) in &selects {
            if cid_j == cid_i && action_q[rel_j] > best_cid_q {
                best_cid_q = action_q[rel_j];
            }
        }
        action_q[rel_i] = best_cid_q;
    }
    for q in &mut action_q {
        if !q.is_finite() {
            *q = raw_value;
        }
    }

    let q_mean = action_q.iter().sum::<f32>() / k as f32;
    let live_q_scale = 5.0f32;
    let improved_logits: Vec<f32> = (0..k)
        .map(|i| adm_logits[i] + live_q_scale * (action_q[i] - q_mean))
        .collect();
    let adm_target = softmax_slice(&improved_logits);

    let mut target_policy = vec![0.0f32; actions.len()];
    for (rel_i, &act_idx) in root_adm.iter().enumerate() {
        target_policy[act_idx] = adm_target[rel_i];
    }

    let root_value = (0..k)
        .map(|i| adm_target[i] * action_q[i])
        .sum::<f32>()
        .clamp(-1.0, 1.0);

    let best_rel = if cfg.add_gumbel {
        (0..k)
            .max_by(|&a, &b| {
                (improved_logits[a] + gumbel[a]).total_cmp(&(improved_logits[b] + gumbel[b]))
            })
            .unwrap_or(0)
    } else {
        (0..k)
            .max_by(|&a, &b| {
                let sa = action_q[a] + 0.05 * adm_logits[a];
                let sb = action_q[b] + 0.05 * adm_logits[b];
                sa.total_cmp(&sb)
            })
            .unwrap_or(0)
    };

    log::debug!(
        "live_portfolio_search: turn={} phase={:?} ports={} w_eval={} q_range=[{:.3},{:.3}] best_rel={} confirm_q={:.3}",
        start_turn,
        gs.current_phase,
        portfolios.len(),
        w_eval,
        action_q.iter().copied().fold(f32::INFINITY, f32::min),
        action_q.iter().copied().fold(f32::NEG_INFINITY, f32::max),
        best_rel,
        action_q[confirm_rel],
    );

    Some(SearchResult {
        chosen_idx: root_adm[best_rel],
        target_policy,
        root_value,
        raw_value,
    })
}

/// Run Gumbel-PUCT determinized search from `gs` for seat `me`, returning the
/// chosen action index (in `actions`), improved target distribution
/// (`target_policy`), search root value, and raw network value.
pub fn search_decision(
    net: &PolicyNet,
    gs: &GameState,
    actions: &[Action],
    me: u8,
    cfg: &NeuralSearchConfig,
    seed: u64,
) -> SearchResult {
    let root_adm = admissible_indices(actions);
    let k = root_adm.len();
    if k <= 1 {
        let chosen_idx = root_adm.first().copied().unwrap_or(0);
        let mut target_policy = vec![0.0f32; actions.len()];
        if !actions.is_empty() {
            target_policy[chosen_idx.min(actions.len() - 1)] = 1.0;
        }
        return SearchResult {
            chosen_idx,
            target_policy,
            root_value: 0.0,
            raw_value: 0.0,
        };
    }

    let _rng_guard = RngGuard(crate::rng::checkpoint());
    let start_turn = gs.turn_number;

    let root_actions: Vec<Action> = root_adm.iter().map(|&i| actions[i].clone()).collect();
    let (adm_logits, adm_priors, raw_value) = evaluate_admissible(net, gs, actions, &root_adm, me);

    let is_mulligan = matches!(
        gs.current_phase,
        Phase::MulliganFirstAttacker | Phase::MulliganSecondAttacker
    );
    let gumbel: Vec<f32> = if cfg.add_gumbel {
        let mut g_rng = rand::rngs::StdRng::seed_from_u64(seed);
        (0..k)
            .map(|_| {
                let u: f32 = g_rng.gen::<f32>().clamp(1e-7, 1.0 - 1e-7);
                -0.35 * (-u.ln()).ln()
            })
            .collect()
    } else {
        vec![0.0f32; k]
    };

    if matches!(
        gs.current_phase,
        Phase::LiveCardSetFirstAttacker | Phase::LiveCardSetSecondAttacker
    ) {
        if let Some(res) = search_live_card_set(
            net,
            gs,
            actions,
            &root_adm,
            &root_actions,
            &adm_logits,
            raw_value,
            me,
            cfg,
            seed,
            &gumbel,
        ) {
            return res;
        }
    }

    let w_count = cfg.worlds.max(1);
    let pooled = neural_pool_enabled();

    let mut worlds = Vec::with_capacity(w_count);
    let mut trees = Vec::with_capacity(w_count);
    let mut world_rng_seeds = Vec::with_capacity(w_count);
    for w in 0..w_count {
        let w_mix = splitmix64(seed ^ (w as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let ws = sample_clean_world(gs, me, cfg.own_pool, w_mix as usize);
        let r_seed = ((splitmix64(w_mix ^ 0xA5A5_5A5A_1234_5678) % u64::from(u32::MAX)) as u32) + 1;
        world_rng_seeds.push(r_seed);
        worlds.push(ws);
        trees.push(vec![Node::new(
            me,
            raw_value,
            root_actions.clone(),
            adm_priors.clone(),
        )]);
    }

    let m = cfg.max_considered.min(k).max(1);
    let mut cur_active: Vec<usize> = (0..k).collect();
    cur_active.sort_unstable_by(|&a, &b| {
        (adm_logits[b] + gumbel[b]).total_cmp(&(adm_logits[a] + gumbel[a]))
    });
    cur_active.truncate(m);

    let mut root_visits = vec![0u32; k];
    let mut root_vsum = vec![0.0f32; k];
    let mut rem_budget = cfg.sims.max(1);
    let num_phases = if m <= 1 {
        1
    } else {
        (usize::BITS - (m - 1).leading_zeros()) as usize
    };
    let mut world_cursor = 0usize;

    for p in 0..num_phases {
        let phases_left = num_phases - p;
        let phase_target = if phases_left == 1 {
            rem_budget
        } else {
            (rem_budget / phases_left).max(cur_active.len())
        };
        let rounds = (phase_target / cur_active.len().max(1)).max(1);
        for _ in 0..rounds {
            let w = world_cursor % w_count;
            world_cursor += 1;
            let tree = &mut trees[w];
            let base_world = &worlds[w];
            let r_seed = world_rng_seeds[w];

            // CRN-pair every surviving candidate against the same world and RNG stream.
            for &edge in &cur_active {
                crate::rng::seed(r_seed);
                let mut sim = if pooled {
                    crate::bot::solver::main_dag::take_pooled_raw(base_world)
                } else {
                    base_world.clone()
                };
                let mut path: Vec<(usize, usize, u8)> = Vec::with_capacity(cfg.max_depth + 1);

                let act0 = tree[0].actions[edge].clone();
                let next0 = tree[0].children[edge];
                path.push((0, edge, me));
                // A refused action leaves the state untouched; crediting the
                // path with the resulting value would attribute an outcome to
                // an action that never happened. Discard the simulation.
                if let Err(e) = crate::bin_common::execute_and_settle(&mut sim, &act0) {
                    log::debug!("[NEURAL_SEARCH] root action refused: {e} - discard simulation");
                    if pooled {
                        crate::bot::solver::main_dag::recycle_sim(sim);
                    }
                    continue;
                }
                settle_to_decision(&mut sim);

                let v_for_me: f32 = if let Some(term_v) = terminal_value_for_seat(&sim, me) {
                    term_v
                } else {
                    let mut depth = 1usize;
                    let mut next_child = next0;
                    let mut term_hit: Option<f32> = None;
                    loop {
                        if let Some(child_idx) = next_child {
                            let seat = tree[child_idx].seat;
                            let e = tree[child_idx].select_edge(cfg.c_puct, cfg.fpu_reduction);
                            let act = tree[child_idx].actions[e].clone();
                            next_child = tree[child_idx].children[e];
                            path.push((child_idx, e, seat));
                            // Same rule one level down: a refused action is
                            // backed up as the neutral value, not as the value
                            // of the unchanged state.
                            if let Err(err) = crate::bin_common::execute_and_settle(&mut sim, &act) {
                                log::debug!("[NEURAL_SEARCH] tree action refused: {err} - neutral");
                                term_hit = Some(0.0);
                                break;
                            }
                            settle_to_decision(&mut sim);
                            depth += 1;
                            if let Some(term_v) = terminal_value_for_seat(&sim, me) {
                                term_hit = Some(term_v);
                                break;
                            }
                            continue;
                        }

                        if sim.turn_number <= start_turn && depth < cfg.max_depth {
                            let child_acts = game_setup::generate_possible_actions(&sim);
                            if !child_acts.is_empty() {
                                let child_adm = admissible_indices(&child_acts);
                                if child_adm.len() > 1 {
                                    let child_seat = acting_seat(&sim);
                                    let (_, priors, val) = evaluate_admissible(
                                        net,
                                        &sim,
                                        &child_acts,
                                        &child_adm,
                                        child_seat,
                                    );
                                    let kept_acts: Vec<Action> =
                                        child_adm.iter().map(|&i| child_acts[i].clone()).collect();
                                    let new_idx = tree.len();
                                    tree.push(Node::new(child_seat, val, kept_acts, priors));
                                    let (pn, pe, _) = *path.last().unwrap();
                                    tree[pn].children[pe] = Some(new_idx);
                                }
                            }
                        }
                        break;
                    }
                    if let Some(tv) = term_hit {
                        tv
                    } else {
                        let rem_steps = if is_mulligan {
                            0
                        } else {
                            cfg.max_depth.saturating_sub(depth).clamp(1, 5)
                        };
                        rollout_to_turn_boundary(net, &mut sim, me, start_turn, rem_steps)
                    }
                };

                for &(n_idx, e_idx, n_seat) in &path {
                    let v = if n_seat == me { v_for_me } else { -v_for_me };
                    tree[n_idx].visits[e_idx] += 1;
                    tree[n_idx].value_sum[e_idx] += v;
                    tree[n_idx].total_visits += 1;
                }
                root_visits[edge] += 1;
                root_vsum[edge] += v_for_me;
                if pooled {
                    crate::bot::solver::main_dag::recycle_sim(sim);
                }
            }
            rem_budget = rem_budget.saturating_sub(cur_active.len());
        }

        if cur_active.len() > 1 && p + 1 < num_phases {
            let max_n = root_visits.iter().copied().max().unwrap_or(1);
            cur_active.sort_unstable_by(|&a, &b| {
                let qa = if root_visits[a] > 0 {
                    root_vsum[a] / root_visits[a] as f32
                } else {
                    raw_value
                };
                let qb = if root_visits[b] > 0 {
                    root_vsum[b] / root_visits[b] as f32
                } else {
                    raw_value
                };
                let sa = adm_logits[a] + gumbel[a] + sigma_transform(qa, max_n, cfg.c_visit, cfg.c_scale);
                let sb = adm_logits[b] + gumbel[b] + sigma_transform(qb, max_n, cfg.c_visit, cfg.c_scale);
                sb.total_cmp(&sa)
            });
            cur_active.truncate((cur_active.len() / 2).max(1));
        }
    }

    let sum_visits: u32 = root_visits.iter().sum();
    let mut pi_vis_sum = 0.0f32;
    let mut weighted_q_sum = 0.0f32;
    for i in 0..k {
        if root_visits[i] > 0 {
            pi_vis_sum += adm_priors[i];
            weighted_q_sum += adm_priors[i] * (root_vsum[i] / root_visits[i] as f32);
        }
    }
    let v_mix = if sum_visits > 0 && pi_vis_sum > 1e-8 {
        let q_vis = weighted_q_sum / pi_vis_sum;
        ((raw_value + sum_visits as f32 * q_vis) / (1.0 + sum_visits as f32)).clamp(-1.0, 1.0)
    } else {
        raw_value
    };

    let completed_q: Vec<f32> = (0..k)
        .map(|i| {
            if root_visits[i] > 0 {
                (root_vsum[i] / root_visits[i] as f32).clamp(-1.0, 1.0)
            } else {
                v_mix
            }
        })
        .collect();

    let max_n = root_visits.iter().copied().max().unwrap_or(1);
    let improved_logits: Vec<f32> = (0..k)
        .map(|i| adm_logits[i] + sigma_transform(completed_q[i], max_n, cfg.c_visit, cfg.c_scale))
        .collect();
    let adm_target: Vec<f32> = if cfg.target_temp < 0.999 {
        let inv_t = 1.0 / cfg.target_temp.max(0.05);
        let weights: Vec<f32> = root_visits.iter().map(|&n| (n as f32).powf(inv_t)).collect();
        let wsum: f32 = weights.iter().sum();
        if wsum > 1e-12 {
            let w = weights.iter().map(|x| x / wsum).collect::<Vec<_>>();
            log::debug!(
                "search visit target: temp={} visits={:?} target={:?}",
                cfg.target_temp, root_visits, w
            );
            w
        } else {
            softmax_slice(&improved_logits)
        }
    } else {
        softmax_slice(&improved_logits)
    };

    let mut target_policy = vec![0.0f32; actions.len()];
    for (rel_i, &act_idx) in root_adm.iter().enumerate() {
        target_policy[act_idx] = adm_target[rel_i];
    }

    let root_value = (0..k)
        .map(|i| adm_target[i] * completed_q[i])
        .sum::<f32>()
        .clamp(-1.0, 1.0);

    let best_rel = cur_active
        .iter()
        .copied()
        .max_by(|&a, &b| {
            let sa = adm_logits[a] + gumbel[a] + sigma_transform(completed_q[a], max_n, cfg.c_visit, cfg.c_scale);
            let sb = adm_logits[b] + gumbel[b] + sigma_transform(completed_q[b], max_n, cfg.c_visit, cfg.c_scale);
            sa.total_cmp(&sb)
        })
        .unwrap_or(0);

    SearchResult {
        chosen_idx: root_adm[best_rel],
        target_policy,
        root_value,
        raw_value,
    }
}

/// Deterministic eval wrapper for `bot_arena`: derives a per-decision seed and
/// runs `search_decision` without Gumbel exploration noise.
pub fn choose_action(
    net: &PolicyNet,
    gs: &GameState,
    actions: &[Action],
    me: u8,
    cfg: &NeuralSearchConfig,
) -> Action {
    let mut eval_cfg = *cfg;
    eval_cfg.add_gumbel = false;
    let packed = u64::from(gs.turn_number)
        | (u64::from(gs.current_phase as u8) << 8)
        | (u64::from(me) << 16)
        | ((gs.action_history.len() as u64) << 24)
        | ((actions.len() as u64) << 48);
    let seed = splitmix64(packed);
    let res = search_decision(net, gs, actions, me, &eval_cfg, seed);
    actions
        .get(res.chosen_idx)
        .cloned()
        .unwrap_or_else(|| Action {
            description: "pass".into(),
            description_ja: None,
            action_type: ActionType::Pass,
            parameters: None,
            selected: None,
        })
}
