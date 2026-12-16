//! Rollout-priced live-set decision (v7).
//!
//! Prices full live portfolios by playing them out: for each candidate
//! portfolio, clone the real state, apply the selection + confirm through
//! engine actions, then let BOTH sides continue with the proven v4/v5
//! policies until the end of the next turn (or game end). Average outcome
//! over N rollouts picks the winner.
//!
//! Fairness: policies never read the opponent's hidden zones, so rolling out
//! on clones of the true state leaks nothing; trajectory variance comes from
//! engine RNG (yell shuffles) across rollouts.
//!
//! Cost control: pricing runs only for CONTESTED checks (opponent zone
//! non-empty or opponent at match point); uncontested checks fall back to
//! the cheap heuristic path, which already plays them correctly.

use crate::bot::strategy_v4::{alloc, flip_stats, hand_lives, heart_pool};
use crate::core::constants::CountCast;
use crate::card::{CardDatabase, CardType};
use crate::game_setup::{self, Action};
use crate::game_state::{GameResult, GameState};

use super::determinization::DeterminizationSampler;
use super::observation::PublicObservation;
use super::strategy_v5::{binom_ge, nearest_miss_life};

/// Number of candidate portfolios priced per contested decision.
const TOP_K: usize = 5;
/// Rollouts per candidate.
const SIMS_PER_CANDIDATE: usize = 3;
/// Play out only the current live check.
const HORIZON_TURNS: u8 = 0;
/// Hard iteration cap per rollout.
const MAX_ITERS: usize = 100;

struct RngGuard(u32);

impl Drop for RngGuard {
    fn drop(&mut self) {
        crate::rng::restore(self.0);
    }
}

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
        .map(|card| card.card_no.to_string())
        .collect()
}

fn first_live_id(db: &CardDatabase) -> i16 {
    // `min_by_key`, not `find`: the table is iterated in id order, so
    // `find` would pick the lowest-id live card — but `min_by_key`
    // states the actual intent (the deterministically smallest
    // card_no) and stays correct if the storage ever changes again.
    db.iter_cards()
        .map(|(_, card)| card)
        .filter(|card| card.card_type == CardType::Live)
        .min_by_key(|card| card.card_no.as_ref())
        .and_then(|card| db.get_card_id(card.card_no.as_ref()))
        .unwrap_or(-1)
}

fn take_live_cards(
    source: &mut Vec<i16>,
    selected: &mut Vec<i16>,
    limit: usize,
    db: &CardDatabase,
) {
    let mut keep = Vec::with_capacity(source.len());
    for &cid in source.iter() {
        if selected.len() < limit
            && db
                .get_card(cid)
                .is_some_and(|card| card.card_type == CardType::Live)
        {
            selected.push(cid);
        } else {
            keep.push(cid);
        }
    }
    *source = keep;
}

fn fair_rollout_state(gs: &GameState, me: u8, seed: u64) -> GameState {
    let observation = PublicObservation::from_state(gs, me);
    let own_pool = own_visible_pool(gs, me);
    let sampler = DeterminizationSampler::new_fair(crate::Arc::clone(&gs.card_database), &own_pool);
    let sampled = sampler.sample(&observation);
    let sampled_opp = sampled.seat_player(1 - me);
    let mut sim = gs.clone();
    let (own, opp) = if me == 0 {
        (&mut sim.player1, &mut sim.player2)
    } else {
        (&mut sim.player2, &mut sim.player1)
    };

    let mut deck_rng = crate::rng::Lcg::new(seed);
    for i in (1..own.main_deck.cards.len()).rev() {
        own.main_deck.cards.swap(i, deck_rng.range(i + 1));
    }
    opp.hand.cards = sampled_opp.hand.cards.clone();
    opp.main_deck.cards = sampled_opp.main_deck.cards.clone();
    opp.energy_deck.cards = sampled_opp.energy_deck.cards.clone();

    let live_count = opp.live_card_zone.cards.len();
    if live_count > 0 {
        let mut live_cards = Vec::with_capacity(live_count);
        let mut hand_cards = opp.hand.cards.to_vec();
        let mut deck_cards = opp.main_deck.cards.to_vec();
        take_live_cards(
            &mut hand_cards,
            &mut live_cards,
            live_count,
            &gs.card_database,
        );
        take_live_cards(
            &mut deck_cards,
            &mut live_cards,
            live_count,
            &gs.card_database,
        );
        opp.hand.cards = hand_cards.into();
        opp.main_deck.cards = deck_cards.into();
        let fallback = first_live_id(&gs.card_database);
        while live_cards.len() < live_count {
            live_cards.push(fallback);
        }
        opp.live_card_zone.cards = live_cards.into();
    }
    if !gs.opponent_has_performed(me as usize) {
        opp.last_resolution_cards.clear();
    }
    sim
}

fn value_outcome(gs: &GameState, me: u8, start_succ: (i32, i32)) -> f64 {
    let (my, opp) = gs.seated_pair(me);
    match gs.game_result {
        GameResult::FirstAttackerWins => {
            if gs.player1.is_first_attacker == (me == 0) {
                10000.0
            } else {
                -10000.0
            }
        }
        GameResult::SecondAttackerWins => {
            if gs.player1.is_first_attacker == (me == 0) {
                -10000.0
            } else {
                10000.0
            }
        }
        GameResult::Draw => 0.0,
        GameResult::Ongoing => {
            let my_now = my.success_live_card_zone.cards.len().i32_count();
            let opp_now = opp.success_live_card_zone.cards.len().i32_count();
            100.0 * ((my_now - start_succ.0) - (opp_now - start_succ.1)) as f64
        }
    }
}

/// Apply a full portfolio (select toggles + confirm) in `sim` using the
/// currently offered action list shape. Returns false if execution failed.
fn apply_portfolio(sim: &mut GameState, desired: &[usize]) -> bool {
    // Deselect everything first so indices map cleanly onto our list.
    loop {
        let acts = game_setup::generate_possible_actions(sim);
        let deselect = acts.iter().find(|a| {
            a.action_type == game_setup::ActionType::SelectLiveCard && a.selected == Some(true)
        });
        match deselect {
            Some(a) => {
                if game_setup::execute_action(sim, a).is_err() {
                    return false;
                }
                game_setup::settle_single_player_state(sim);
            }
            None => break,
        }
    }
    for &hi in desired {
        let acts = game_setup::generate_possible_actions(sim);
        let Some(a) = acts.iter().find(|a| {
            a.action_type == game_setup::ActionType::SelectLiveCard
                && a.selected == Some(false)
                && a.parameters.as_ref().and_then(|p| p.card_index) == Some(hi)
        }) else {
            return false;
        };
        if game_setup::execute_action(sim, a).is_err() {
            return false;
        }
        game_setup::settle_single_player_state(sim);
    }
    let acts = game_setup::generate_possible_actions(sim);
    match acts
        .iter()
        .find(|a| a.action_type == game_setup::ActionType::ConfirmLiveCardSet)
    {
        Some(a) => game_setup::execute_action(sim, a).is_ok(),
        None => false,
    }
}

fn rollout_value(
    sim: &mut GameState,
    me: u8,
    start_turn: u8,
    start_succ: (i32, i32),
    horizon_end: u8,
) -> f64 {
    let mut iters = 0usize;
    while iters < MAX_ITERS {
        iters += 1;
        crate::turn::TurnEngine::check_victory_condition(sim);
        if sim.game_result != GameResult::Ongoing {
            break;
        }
        let turn_done = sim.turn_number > horizon_end
            || sim.turn_number.wrapping_sub(start_turn) > HORIZON_TURNS;
        if turn_done {
            break;
        }
        if game_setup::auto_advance_one(sim) {
            continue;
        }
        let actions = game_setup::generate_possible_actions(sim);
        if actions.is_empty() {
            crate::turn::TurnEngine::advance_phase(sim);
            continue;
        }
        let active_is_p1 = sim.active_player().id == "p1";
        let side_me = if active_is_p1 { 0u8 } else { 1u8 };

        let action = match sim.current_phase {
            crate::game_state::Phase::RockPaperScissors
            | crate::game_state::Phase::ChooseFirstAttacker => actions[0].clone(),
            crate::game_state::Phase::MulliganFirstAttacker
            | crate::game_state::Phase::MulliganSecondAttacker => {
                super::strategy_v4::choose_mulligan_v4(sim, &actions, &sim.card_database)
            }
            crate::game_state::Phase::LiveCardSetFirstAttacker
            | crate::game_state::Phase::LiveCardSetSecondAttacker => {
                super::strategy_v7::choose_live_set_experiment(sim, &actions, &sim.card_database)
            }
            _ => {
                if side_me == me {
                    super::strategy_v5::choose_action_v6(sim, &actions, side_me)
                } else {
                    super::strategy_v4::choose_action_v4(sim, &actions, side_me)
                }
            }
        };
        if game_setup::execute_action(sim, &action).is_err() {
            // Illegal offer under rollout state  -- drop it and move on.
            crate::turn::TurnEngine::advance_phase(sim);
            continue;
        }
        game_setup::settle_single_player_state(sim);
    }
    crate::turn::TurnEngine::check_victory_condition(sim);
    value_outcome(sim, me, start_succ)
}

pub fn price_main_actions_at_horizons(
    gs: &GameState,
    me: u8,
    actions: &[Action],
    simulations: usize,
    horizons: &[u8],
) -> Vec<Vec<f64>> {
    let start_turn = gs.turn_number;
    let start_succ = (
        gs.player1.success_live_card_zone.cards.len().i32_count(),
        gs.player2.success_live_card_zone.cards.len().i32_count(),
    );
    let _guard = RngGuard(crate::rng::checkpoint());
    // One fair determinization per simulation seed, built once and
    // cloned per (action, horizon): the seed depends only on the
    // simulation index, so the sampler + observation rebuild was
    // being repeated identically for every candidate.
    let n_sims = simulations.max(1);
    let bases: Vec<GameState> = (0..n_sims)
        .map(|simulation| {
            crate::rng::seed(0x51A7 + simulation.u32_count());
            fair_rollout_state(gs, me, 0x51A7 + simulation as u64)
        })
        .collect();
    let mut values = vec![vec![0.0; actions.len()]; horizons.len()];
    for (action_index, action) in actions.iter().enumerate() {
        for horizon_index in 0..horizons.len() {
            for simulation in 0..n_sims {
                crate::rng::seed(0x51A7 + simulation.u32_count());
                let mut sim = bases[simulation].clone();
                if game_setup::execute_action(&mut sim, action).is_err() {
                    values[horizon_index][action_index] -= 500.0;
                    continue;
                }
                game_setup::settle_single_player_state(&mut sim);
                values[horizon_index][action_index] += rollout_value(
                    &mut sim,
                    me,
                    start_turn,
                    start_succ,
                    start_turn.saturating_add(horizons[horizon_index]),
                );
            }
            values[horizon_index][action_index] /= simulations.max(1) as f64;
        }
    }
    values
}

pub fn price_main_actions(
    gs: &GameState,
    me: u8,
    actions: &[Action],
    simulations: usize,
    horizon_turns: u8,
) -> Vec<f64> {
    let start_turn = gs.turn_number;
    let start_succ = (
        gs.player1.success_live_card_zone.cards.len().i32_count(),
        gs.player2.success_live_card_zone.cards.len().i32_count(),
    );
    let horizon_end = start_turn.saturating_add(horizon_turns);
    let _guard = RngGuard(crate::rng::checkpoint());
    // Determinizations precomputed per simulation seed (see
    // `price_main_actions_at_horizons`): identical seeded samples,
    // built once instead of per candidate.
    let n_sims = simulations.max(1);
    let bases: Vec<GameState> = (0..n_sims)
        .map(|simulation| {
            crate::rng::seed(0x51A7 + simulation.u32_count());
            fair_rollout_state(gs, me, 0x51A7 + simulation as u64)
        })
        .collect();
    let mut totals = vec![0.0; actions.len()];
    for (index, action) in actions.iter().enumerate() {
        for simulation in 0..n_sims {
            crate::rng::seed(0x51A7 + simulation.u32_count());
            let mut sim = bases[simulation].clone();
            if game_setup::execute_action(&mut sim, action).is_err() {
                totals[index] -= 500.0;
                continue;
            }
            game_setup::settle_single_player_state(&mut sim);
            totals[index] += rollout_value(&mut sim, me, start_turn, start_succ, horizon_end);
        }
        totals[index] /= simulations.max(1) as f64;
    }
    totals
}

/// Price candidate portfolios by rollout. Returns the index into
/// `candidates` of the highest-average-value portfolio.
pub fn price_portfolios(
    gs: &GameState,
    me: u8,
    candidates: &[Vec<usize>],
    offered: &[Action],
) -> usize {
    let start_turn = gs.turn_number;
    let start_succ = (
        gs.player1.success_live_card_zone.cards.len().i32_count(),
        gs.player2.success_live_card_zone.cards.len().i32_count(),
    );
    let simulations = std::env::var("V7_LIVE_SIMS")
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|value: &usize| *value > 0)
        .unwrap_or(SIMS_PER_CANDIDATE);
    let horizon_turns = std::env::var("V7_LIVE_HORIZON")
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|value: &u8| *value <= 3)
        .unwrap_or(HORIZON_TURNS);
    let horizon_end = start_turn.saturating_add(horizon_turns);
    let world_seed = plan_key(gs, me).2;
    let _rng = RngGuard(crate::rng::checkpoint());
    // world_seed is constant across candidates and simulations, so the
    // fair determinization was rebuilt identically on every iteration;
    // build it once and clone. The per-iteration reseed below keeps the
    // rollout RNG sequence exactly as before.
    crate::rng::seed(u32::try_from(world_seed).unwrap_or(u32::MAX));
    let fair_base = fair_rollout_state(gs, me, world_seed);
    let mut totals = vec![0.0f64; candidates.len()];
    for (ci, cand) in candidates.iter().enumerate() {
        for _ in 0..simulations {
            crate::rng::seed(u32::try_from(world_seed).unwrap_or(u32::MAX));
            let mut sim = fair_base.clone();
            if !apply_portfolio(&mut sim, cand) {
                totals[ci] -= 500.0 / simulations as f64;
                continue;
            }
            // Re-generate offers post-application; confirm may already have
            // advanced the phase, in which case the rollout continues below.
            if sim.current_phase == gs.current_phase {
                let acts = game_setup::generate_possible_actions(&sim);
                if let Some(a) = acts
                    .iter()
                    .find(|a| a.action_type == game_setup::ActionType::ConfirmLiveCardSet)
                {
                    let _ = game_setup::execute_action(&mut sim, a);
                    game_setup::settle_single_player_state(&mut sim);
                }
            }
            let v = rollout_value(&mut sim, me, start_turn, start_succ, horizon_end);
            totals[ci] += v;
        }
        totals[ci] /= simulations as f64;
    }
    let mut best = 0usize;
    for (i, &t) in totals.iter().enumerate() {
        if t > totals[best] {
            best = i;
        }
    }
    let _ = offered;
    best
}

/// Enumerate candidate portfolios for rollout pricing: every mask that
/// allocs against the MEAN pool, ranked by quick EV (P(pass) ﾃ・score),
/// capped at TOP_K; plus the empty (junk-dig) baseline; plus the best
/// probability-gated gamble life when nothing deterministic passes.
pub fn enumerate_candidates(gs: &GameState, me: u8, db: &CardDatabase) -> Vec<Vec<usize>> {
    let (my, _) = gs.seated_pair(me);
    let pool = heart_pool(gs, me, db);
    let lives = hand_lives(my, db);
    let max_slots = (3i32 - i32::from(my.live_card_set_limit_reduction)).max(0).usize_count();
    let (blades, density) = flip_stats(gs, me, db);

    let mut scored: Vec<(f64, Vec<usize>)> = Vec::new();
    if !lives.is_empty() && max_slots > 0 {
        let n = lives.len().min(8);
        for mask in 1..(1u32 << n) {
            let cnt = mask.count_ones() as usize;
            if cnt > max_slots {
                continue;
            }
            let mut p = pool;
            let mut score = 0i32;
            let mut total_req = 0i32;
            let mut idxs = Vec::with_capacity(cnt);
            let mut ok = true;
            for (bit, live) in lives.iter().enumerate().take(n) {
                if mask & (1 << bit) != 0 {
                    let (hi, cid, ref need) = *live;
                    match alloc(&p, need) {
                        Some(next) => {
                            p = next;
                            score += db.get_card(cid).and_then(|c| c.score).unwrap_or(0) as i32;
                            total_req += (0..=7)
                                .chain(std::iter::once(10))
                                .map(|i| i32::from(need[i]))
                                .sum::<i32>();
                            idxs.push(hi);
                        }
                        None => {
                            ok = false;
                            break;
                        }
                    }
                }
            }
            if !ok {
                continue;
            }
            let ev = score as f64 * binom_ge(blades, total_req.max(0), density);
            scored.push((ev, idxs));
        }
    }
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    scored.truncate(TOP_K);

    let any_passing = !scored.is_empty();
    let mut candidates: Vec<Vec<usize>> = scored.into_iter().map(|(_, idxs)| idxs).collect();
    // NOTE: no empty/junk-dig baseline here -- measured pathology (2026-08-22):
    // with a 2-turn horizon the rollout valued immediate hand-refresh over
    // committing lives (junk-dig won argmax -> placement starvation -> losses).
    // Set-vs-dig stays the heuristic path's job; rollouts only choose among
    // portfolios that pass.
    if !any_passing {
        if let Some((_p, _deficit, hi)) = nearest_miss_life(gs, me, db) {
            candidates.push(vec![hi]);
        }
        candidates.push(Vec::new());
    }
    candidates
}

// ・ｽE・ｽ・ｽE・ｽ・ｽE・ｽ・ｽE・ｽ v7 entry point: plan-cache keeps multi-tick commitments stable ・ｽE・ｽ・ｽE・ｽ・ｽE・ｽ・ｽE・ｽ
//
// Live-set decisions resolve over several action ticks (select, select,
// confirm) while `choose_live_set_*` is called statelessly each tick.
// Rollout pricing is stochastic and expensive, so the chosen plan is cached
// per (turn, phase-side, hand fingerprint) and replayed until confirmed.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

thread_local! {
    static PLAN_CACHE: RefCell<HashMap<(u8, u8, u64), Vec<usize>>> =
            RefCell::new(HashMap::new());
}

fn plan_key(gs: &GameState, me: u8) -> (u8, u8, u64) {
    let (my, opp) = gs.seated_pair(me);
    let side = if matches!(
        gs.current_phase,
        crate::game_state::Phase::LiveCardSetFirstAttacker
    ) {
        0u8
    } else {
        1u8
    };
    let mut h = std::collections::hash_map::DefaultHasher::new();
    my.hand.cards.hash(&mut h);
    my.stage.stage.hash(&mut h);
    for under in &my.stage.under_cards {
        under.hash(&mut h);
    }
    my.energy_zone.cards.hash(&mut h);
    my.energy_zone.active_count().hash(&mut h);
    my.waitroom.cards.hash(&mut h);
    my.success_live_card_zone.cards.hash(&mut h);
    my.live_card_zone.cards.hash(&mut h);
    let mut own_deck = my.main_deck.cards.clone();
    own_deck.sort_unstable();
    own_deck.hash(&mut h);
    opp.stage.stage.hash(&mut h);
    for under in &opp.stage.under_cards {
        under.hash(&mut h);
    }
    opp.energy_zone.cards.hash(&mut h);
    opp.energy_zone.active_count().hash(&mut h);
    opp.waitroom.cards.hash(&mut h);
    opp.success_live_card_zone.cards.hash(&mut h);
    opp.live_card_zone.cards.len().hash(&mut h);
    opp.hand.cards.len().hash(&mut h);
    gs.turn_number.hash(&mut h);
    (side, gs.turn_number, h.finish())
}

/// Rollout-priced live-set decision. Contested checks are priced by playing
/// candidate portfolios out with both sides on proven policies; uncontested
/// checks delegate to the cheap heuristic path (v5 logic).
pub fn choose_live_set_v7(gs: &GameState, actions: &[Action], db: &CardDatabase) -> Action {
    let me = gs.active_player_index();
    let (_, opp) = gs.seated_pair(me);
    let opp_succ = opp.success_live_card_zone.cards.len().i32_count();
    let contested = !opp.live_card_zone.cards.is_empty() || opp_succ >= 2;

    let key = plan_key(gs, me);
    let cached = PLAN_CACHE.with(|c| c.borrow().get(&key).cloned());
    if let Some(plan) = cached {
        return super::strategy_v5::emit(gs, actions, &plan);
    }

    let desired: Vec<usize> = if contested {
        let candidates = enumerate_candidates(gs, me, db);
        let idx = price_portfolios(gs, me, &candidates, actions);
        let mut plan = candidates[idx].clone();
        // Fill spare slots with junk draws exactly like the heuristic path,
        // so the priced comparison matches what will actually be set.
        let (my, _) = gs.seated_pair(me);
        let max_slots =
            (3i32 - i32::from(my.live_card_set_limit_reduction).max(0)).usize_count();
        let deck_lives = my
            .main_deck
            .cards
            .iter()
            .filter(|&&cid| {
                db.get_card(cid)
                    .is_some_and(|c| c.card_type == crate::card::CardType::Live)
            })
            .count();
        if !plan.is_empty() && plan.len() < max_slots && deck_lives > 0 {
            let mut junk: Vec<usize> = my
                .hand
                .cards
                .iter()
                .enumerate()
                .filter(|&(i, &cid)| {
                    !plan.contains(&i)
                        && db
                            .get_card(cid)
                            .is_some_and(|c| c.card_type != crate::card::CardType::Live)
                })
                .map(|(i, _)| i)
                .collect();
            junk.sort_by_key(|&i| {
                std::cmp::Reverse(
                    db.get_card(my.hand.cards[i])
                        .and_then(|c| c.cost)
                        .unwrap_or(0),
                )
            });
            for hi in junk {
                if plan.len() >= max_slots {
                    break;
                }
                plan.push(hi);
            }
        } else if plan.is_empty() && deck_lives > 0 {
            let mut junk: Vec<usize> = my
                .hand
                .cards
                .iter()
                .enumerate()
                .filter(|&(_, &cid)| {
                    db.get_card(cid)
                        .is_some_and(|c| c.card_type != crate::card::CardType::Live)
                })
                .map(|(i, _)| i)
                .collect();
            junk.sort_by_key(|&i| {
                std::cmp::Reverse(
                    db.get_card(my.hand.cards[i])
                        .and_then(|c| c.cost)
                        .unwrap_or(0),
                )
            });
            for hi in junk {
                if plan.len() >= max_slots.min(3) {
                    break;
                }
                plan.push(hi);
            }
        }
        PLAN_CACHE.with(|c| {
            let mut m = c.borrow_mut();
            if m.len() > 4096 {
                m.clear();
            }
            m.insert(key, plan.clone());
        });
        plan
    } else {
        // Uncontested: the stateless heuristic path is already correct and
        // cheap  -- no cache needed since it is deterministic tick-to-tick.
        return super::strategy_v5::choose_live_set_v5(gs, actions, db);
    };
    super::strategy_v5::emit(gs, actions, &desired)
}
