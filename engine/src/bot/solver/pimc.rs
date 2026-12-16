//! Fair Determinized Multi-Turn Rollout Solver (`v12` / `BotKind::V12`).
//!
//! Upgrades `v11` from 1-turn DAG + heuristic next-turn proxy to **2-turn-ahead
//! full-game determinized rollouts (PIMC with Common Random Numbers)** powered
//! by fast `v11` as the rollout policy for both seats:
//!
//! 1. Generates top-3 distinct root Main actions via `main_dag::top_root_candidates`.
//! 2. When the top candidates are contested (`gap <= 0.22`), samples `D = 4`
//!    (configurable via `V12_DETS`) **100% fair determinizations** — shuffling
//!    own `main_deck` and pooling+shuffling opponent's hidden `hand + main_deck`
//!    (plus face-down `live_card_zone` if any) so zero hidden information leaks.
//! 3. Rolls out each candidate on the SAME `D` determinizations (CRN) for up to
//!    2 full turns (or terminal game end) using fast `v11` on both seats.
//! 4. Evaluates terminal win/loss (`+1 / -1`) or horizon state via the exact
//!    18-state `MacroValueTable::for_board_advantage`.

use crate::bot::v8_model::{self, RngGuard};
use crate::card::CardDatabase;
use crate::game_setup::{self, Action};
use crate::game_state::{GameResult, GameState, Phase};

use super::choice_eval;
use super::live_solver;
use super::macro_dp::MacroValueTable;
use super::main_dag;

#[inline]
fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut x = *state;
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

fn shuffle_slice<T>(slice: &mut [T], rng: &mut u64) {
    for i in (1..slice.len()).rev() {
        let j = (splitmix64(rng) as usize) % (i + 1);
        slice.swap(i, j);
    }
}

/// Build a 100% fair determinization of `gs` from `me`'s perspective:
/// - Shuffles `me.main_deck` (known multiset, hidden order).
/// - Pools and shuffles `opp.hand + opp.main_deck` (and face-down
///   `opp.live_card_zone` if non-empty), then re-deals exact zone sizes.
fn determinize_fair(gs: &GameState, me: u8, det_idx: u64) -> GameState {
    determinize_fair_opts(gs, me, det_idx, false)
}

/// Optional Bayesian opponent-hand weighting (`V18_BAYES_DET=1`): when `opp`
/// already finished their Main phase this turn (`opp.is_first_attacker` while
/// `me` is in `Phase::Main`) leaving empty stage slots and active energy,
/// downweight affordable playable Members in `opp.hand` via exact
/// Efraimidis-Spirakis weighted sampling without replacement.
fn determinize_fair_opts(gs: &GameState, me: u8, det_idx: u64, bayes_det: bool) -> GameState {
    let mut sim = main_dag::take_pooled_sim(gs);

    let mut rng = (u64::from(gs.turn_number) << 40)
        ^ (u64::from(me) << 32)
        ^ (gs.action_history.len() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ det_idx.wrapping_mul(0xD1B5_4A32_D192_ED03)
        ^ 0xA076_1D64_78BD_642F;

    shuffle_slice(&mut sim.seat_player_mut(me).main_deck.cards, &mut rng);

    let opp_idx = 1 - me;
    let db = gs.card_database.clone();
    let opp = sim.seat_player_mut(opp_idx);
    let hand_len = opp.hand.cards.len();
    let hide_live = !opp.live_card_zone.face_up && !opp.live_card_zone.cards.is_empty();
    let live_len = if hide_live {
        opp.live_card_zone.cards.len()
    } else {
        0
    };

    let mut hidden: Vec<i16> = Vec::with_capacity(hand_len + opp.main_deck.cards.len() + live_len);
    hidden.extend_from_slice(&opp.hand.cards);
    hidden.extend_from_slice(&opp.main_deck.cards);
    if hide_live {
        hidden.extend_from_slice(&opp.live_card_zone.cards);
    }

    let opp_active_e = opp.energy_zone.active_count();
    let opp_empty_slots = opp.stage.stage.iter().filter(|&&c| c < 0).count();
    let use_bayes = bayes_det
        && gs.current_phase == Phase::Main
        && opp.is_first_attacker
        && !hide_live
        && hand_len > 0
        && opp_empty_slots > 0
        && opp_active_e >= 2;

    if use_bayes {
        let mut keyed: Vec<(f64, i16)> = hidden
            .iter()
            .map(|&cid| {
                let u = ((splitmix64(&mut rng) >> 11) as f64 + 0.5) / ((1u64 << 53) as f64);
                let playable_member = db.get_card(cid).is_some_and(|c| {
                    c.card_type == crate::card::CardType::Member
                        && c.cost.is_some_and(|cost| cost <= opp_active_e)
                });
                let w = if playable_member { 0.25 } else { 1.0 };
                (u.powf(1.0 / w), cid)
            })
            .collect();
        keyed.sort_by(|a, b| b.0.total_cmp(&a.0));
        opp.hand.clear();
        opp.hand
            .cards
            .extend(keyed[..hand_len].iter().map(|&(_, cid)| cid));
        opp.main_deck.clear();
        opp.main_deck
            .cards
            .extend(keyed[hand_len..].iter().map(|&(_, cid)| cid));
        shuffle_slice(&mut opp.main_deck.cards, &mut rng);
        return sim;
    }

    shuffle_slice(&mut hidden, &mut rng);

    let mut cursor = 0usize;
    opp.hand.clear();
    opp.hand
        .cards
        .extend_from_slice(&hidden[cursor..cursor + hand_len]);
    cursor += hand_len;

    if hide_live {
        opp.live_card_zone.clear();
        opp.live_card_zone
            .cards
            .extend_from_slice(&hidden[cursor..cursor + live_len]);
        cursor += live_len;
    }

    opp.main_deck.clear();
    opp.main_deck.cards.extend_from_slice(&hidden[cursor..]);
    sim
}

fn rollout_action(sim: &GameState, actions: &[Action], db: &CardDatabase) -> Action {
    if actions.len() <= 1 {
        return actions[0].clone();
    }
    let actor = sim.active_player_index();
    match sim.current_phase {
        Phase::LiveCardSetFirstAttacker | Phase::LiveCardSetSecondAttacker => {
            live_solver::choose_live_set_fast(sim, actions, db)
        }
        Phase::Main if !sim.has_pending_choice() => {
            main_dag::choose_main_action_fast(sim, actions, actor)
        }
        Phase::FirstAttackerPerformance
        | Phase::SecondAttackerPerformance
        | Phase::LiveVictoryDetermination
            if choice_eval::is_choice_prompt(sim, actions) =>
        {
            choice_eval::choose_choice_action(sim, actions, actor)
        }
        _ => crate::bot::strategy_v8::choose_action(sim, actions, actor),
    }
}

fn eval_rollout_leaf(sim: &GameState, me: u8, db: &CardDatabase) -> f64 {
    let p = sim.seat_player(me);
    let opp = sim.seat_player(1 - me);
    match sim.game_result {
        GameResult::FirstAttackerWins => return if p.is_first_attacker { 1.0 } else { -1.0 },
        GameResult::SecondAttackerWins => return if !p.is_first_attacker { 1.0 } else { -1.0 },
        GameResult::Draw => return 0.0,
        GameResult::Ongoing => {}
    }

    let my_succ = p.success_live_card_zone.cards.len();
    let opp_succ = opp.success_live_card_zone.cards.len();
    if my_succ >= 3 && opp_succ < 3 {
        return 1.0;
    }
    if opp_succ >= 3 && my_succ < 3 {
        return -1.0;
    }
    if my_succ >= 3 && opp_succ >= 3 {
        return 0.0;
    }

    let my_power = v8_model::supply_hearts(sim, me, db) as f64
        + 0.72 * v8_model::active_blades(sim, me, db) as f64;
    let opp_power = v8_model::supply_hearts(sim, 1 - me, db) as f64
        + 0.72 * v8_model::active_blades(sim, 1 - me, db) as f64;
    let board_adv = ((my_power - opp_power) / 24.0).clamp(-0.14, 0.14);
    let table = MacroValueTable::for_board_advantage(board_adv);
    let v = table.value(my_succ, opp_succ, p.is_first_attacker);

    let sc_diff = (v8_model::stage_cost(sim, me, db) - v8_model::stage_cost(sim, 1 - me, db)) as f64;
    let hand_diff = (p.hand.cards.len() as i32 - opp.hand.cards.len() as i32) as f64;
    v + 0.012 * sc_diff + 0.008 * hand_diff
}

fn rollout_from_state(sim: &mut GameState, me: u8, start_turn: u8, max_turns_ahead: u8) -> f64 {
    let db = sim.card_database.clone();
    let target_turn = start_turn.saturating_add(max_turns_ahead);
    for _ in 0..100 {
        if sim.game_result != GameResult::Ongoing || sim.turn_number >= target_turn {
            break;
        }
        let acts = game_setup::generate_possible_actions(sim);
        if acts.is_empty() {
            break;
        }
        let chosen = rollout_action(sim, &acts, &db);
        if crate::bin_common::execute_and_settle(sim, &chosen).is_err() {
            break;
        }
    }
    eval_rollout_leaf(sim, me, &db)
}

fn det_count() -> usize {
    std::env::var("V12_DETS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n: &usize| (1..=32).contains(&n))
        .unwrap_or(4)
}

/// `BotKind::V12` action entry point: PIMC 2-turn CRN rollouts for contested
/// Main-phase decisions, `v11` everywhere else.
pub fn choose_action(gs: &GameState, actions: &[Action], me: u8) -> Action {
    if gs.current_phase != Phase::Main || gs.has_pending_choice() || actions.len() <= 1 {
        return super::choose_action(gs, actions, me);
    }

    let cands = main_dag::top_root_candidates(gs, actions, me, 3);
    if cands.len() <= 1 || (cands[0].1 - cands[1].1) > 0.22 {
        return actions[cands[0].0].clone();
    }

    let _rng = RngGuard::new();
    let n_dets = det_count();
    let start_turn = gs.turn_number;

    // Pre-build `n_dets` fair determinizations so every candidate is evaluated
    // on the EXACT SAME hidden worlds (Common Random Numbers).
    let dets: Vec<GameState> = (0..n_dets)
        .map(|d| determinize_fair(gs, me, d as u64 + 1))
        .collect();

    let mut best_idx = cands[0].0;
    let mut best_score = f64::NEG_INFINITY;

    for &(act_idx, prior_v) in &cands {
        let mut sum_v = 0.0f64;
        for (d_i, det_base) in dets.iter().enumerate() {
            // Reset engine RNG identically per determinization across candidates.
            crate::rng::seed(
                ((start_turn as u32).wrapping_mul(1009))
                    ^ ((d_i as u32).wrapping_mul(65537))
                    ^ (me as u32).wrapping_mul(131),
            );
            let mut sim = main_dag::take_pooled_sim(det_base);
            if crate::bin_common::execute_and_settle(&mut sim, &actions[act_idx]).is_ok() {
                sum_v += rollout_from_state(&mut sim, me, start_turn, 2);
            } else {
                sum_v -= 1.0;
            }
            main_dag::recycle_sim(sim);
        }
        let mean_v = sum_v / (n_dets as f64);
        let blended = 0.80 * mean_v + 0.20 * prior_v;
        if blended > best_score {
            best_score = blended;
            best_idx = act_idx;
        }
    }

    actions[best_idx].clone()
}

fn rollout_action_v15(sim: &GameState, actions: &[Action], db: &CardDatabase) -> Action {
    if actions.len() <= 1 {
        return actions[0].clone();
    }
    let actor = sim.active_player_index();
    match sim.current_phase {
        Phase::LiveCardSetFirstAttacker | Phase::LiveCardSetSecondAttacker => {
            super::live_game::choose_live_set_v15(sim, actions, db)
        }
        Phase::Main if !sim.has_pending_choice() => {
            main_dag::choose_main_action_fast(sim, actions, actor)
        }
        Phase::FirstAttackerPerformance
        | Phase::SecondAttackerPerformance
        | Phase::LiveVictoryDetermination
            if choice_eval::is_choice_prompt(sim, actions) =>
        {
            choice_eval::choose_choice_action(sim, actions, actor)
        }
        _ => crate::bot::strategy_v8::choose_action(sim, actions, actor),
    }
}

fn rollout_full_game_v15(sim: &mut GameState, me: u8, start_turn: u8, max_turns_ahead: u8) -> f64 {
    let db = sim.card_database.clone();
    let target_turn = start_turn.saturating_add(max_turns_ahead);
    for _ in 0..400 {
        if sim.game_result != GameResult::Ongoing || sim.turn_number >= target_turn {
            break;
        }
        let acts = game_setup::generate_possible_actions(sim);
        if acts.is_empty() {
            break;
        }
        let chosen = rollout_action_v15(sim, &acts, &db);
        if crate::bin_common::execute_and_settle(sim, &chosen).is_err() {
            break;
        }
    }
    eval_rollout_leaf(sim, me, &db)
}

/// Main-phase full-game rollout ceiling probe (`BotKind::V15Probe`, CLI `v15probe`).
///
/// Exact same Mulligan, Live-Set, and Choice evaluators as `v15`, but reranks
/// `v15`'s top-`K` Main-phase root actions by **full-game terminal rollouts**
/// (CRN over `D` fair determinizations, or true hidden state if `V15_PROBE_OMNISCIENT=1`).
///
/// Knobs:
/// - `V15_PROBE_DETS` (default 8): number of CRN determinizations
/// - `V15_PROBE_TOPK` (default 4): top `v15` Main candidates to evaluate
/// - `V15_PROBE_GAP` (default 0.25): skip rollouts when top-1 leads top-2 by > gap
/// - `V15_PROBE_HORIZON` (default 12): turns ahead (12 ≈ full game to terminal win/loss)
/// - `V15_PROBE_OMNISCIENT` (default 0): `1` uses true hidden state (Main-phase `vbr15`)
pub fn choose_action_v15_probe(gs: &GameState, actions: &[Action], me: u8) -> Action {
    if gs.current_phase != Phase::Main || gs.has_pending_choice() || actions.len() <= 1 {
        return super::choose_action_v15(gs, actions, me);
    }

    let topk: usize = super::variant::env_once!(
        usize,
        std::env::var("V15_PROBE_TOPK")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|&n: &usize| (2..=8).contains(&n))
            .unwrap_or(4)
    );
    let gap: f64 = super::variant::env_once!(
        f64,
        super::variant::env_f64("V15_PROBE_GAP", 0.25, 0.0, 10.0)
    );
    let n_dets: usize = super::variant::env_once!(
        usize,
        std::env::var("V15_PROBE_DETS")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|&n: &usize| (1..=64).contains(&n))
            .unwrap_or(8)
    );
    let horizon: u8 = super::variant::env_once!(
        u8,
        std::env::var("V15_PROBE_HORIZON")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|&n: &u8| (1..=20).contains(&n))
            .unwrap_or(12)
    );
    let omniscient: bool =
        super::variant::env_once!(bool, super::variant::env_flag("V15_PROBE_OMNISCIENT"));

    let ranked = main_dag::ranked_main_candidates(gs, actions, me);
    if ranked.len() <= 1 || (ranked[0].1 - ranked[1].1) > gap {
        return actions[ranked.first().map(|r| r.0).unwrap_or(0)].clone();
    }
    let cands: Vec<(usize, f64)> = ranked.into_iter().take(topk).map(|r| (r.0, r.1)).collect();

    let _rng = RngGuard::new();
    let start_turn = gs.turn_number;
    let dets: Vec<GameState> = if omniscient {
        vec![main_dag::take_pooled_sim(gs)]
    } else {
        (0..n_dets)
            .map(|d| determinize_fair(gs, me, d as u64 + 1))
            .collect()
    };

    let mut best_idx = cands[0].0;
    let mut best_mean = f64::NEG_INFINITY;
    let mut best_prior = cands[0].1;

    for &(act_idx, prior_v) in &cands {
        let mut sum_v = 0.0f64;
        for (d_i, det_base) in dets.iter().enumerate() {
            crate::rng::seed(
                ((start_turn as u32).wrapping_mul(1009))
                    ^ ((d_i as u32).wrapping_mul(65537))
                    ^ (me as u32).wrapping_mul(131),
            );
            let mut sim = main_dag::take_pooled_sim(det_base);
            if crate::bin_common::execute_and_settle(&mut sim, &actions[act_idx]).is_ok() {
                sum_v += rollout_full_game_v15(&mut sim, me, start_turn, horizon);
            } else {
                sum_v -= 1.0;
            }
            main_dag::recycle_sim(sim);
        }
        let mean_v = sum_v / (dets.len() as f64);
        if mean_v > best_mean + 1e-9 || ((mean_v - best_mean).abs() <= 1e-9 && prior_v > best_prior)
        {
            best_mean = mean_v;
            best_prior = prior_v;
            best_idx = act_idx;
        }
    }

    actions[best_idx].clone()
}

fn rollout_action_v17(sim: &GameState, actions: &[Action], db: &CardDatabase, live_mode: u8) -> Action {
    if actions.len() <= 1 {
        return actions[0].clone();
    }
    let actor = sim.active_player_index();
    match sim.current_phase {
        Phase::MulliganFirstAttacker | Phase::MulliganSecondAttacker => {
            super::mulligan::choose_mulligan_heuristic(sim, actions, db)
        }
        Phase::LiveCardSetFirstAttacker | Phase::LiveCardSetSecondAttacker => match live_mode {
            0 => super::live_game::choose_live_set_v15(sim, actions, db),
            2 => crate::bot::strategy_v8::choose_live_set(sim, actions, db),
            3 => live_solver::choose_live_set_fast_synergy(sim, actions, db),
            4 => live_solver::choose_live_set_fast_gated(sim, actions, db, true),
            _ => live_solver::choose_live_set_fast(sim, actions, db),
        },
        Phase::Main if !sim.has_pending_choice() => {
            main_dag::choose_main_action_fast(sim, actions, actor)
        }
        Phase::FirstAttackerPerformance
        | Phase::SecondAttackerPerformance
        | Phase::LiveVictoryDetermination
            if choice_eval::is_choice_prompt(sim, actions) =>
        {
            choice_eval::choose_choice_action(sim, actions, actor)
        }
        _ => main_dag::choose_fast_in_dag_choice(sim, actions, actor),
    }
}

fn rollout_full_game_v17(
    sim: &mut GameState,
    me: u8,
    start_turn: u8,
    max_turns_ahead: u8,
    live_mode: u8,
) -> f64 {
    let db = sim.card_database.clone();
    let target_turn = start_turn.saturating_add(max_turns_ahead);
    for _ in 0..400 {
        if sim.game_result != GameResult::Ongoing || sim.turn_number >= target_turn {
            break;
        }
        let acts = game_setup::generate_possible_actions(sim);
        if acts.is_empty() {
            break;
        }
        let chosen = rollout_action_v17(sim, &acts, &db, live_mode);
        if crate::bin_common::execute_and_settle(sim, &chosen).is_err() {
            break;
        }
    }
    eval_rollout_leaf(sim, me, &db)
}

/// **`v17` (`BotKind::V17`) — Fast Selective Full-Game CRN Rollout Solver.**
///
/// Uses `v15`'s exact Mulligan, Live-Set, and Choice evaluators, plus `v15`'s
/// 3-pass Main DAG as the prior, and triggers **100% fair full-game CRN
/// terminal rollouts** ONLY on contested Main-phase candidates within `V17_GAP`
/// of the top DAG action (using fast `choose_live_set_fast` + O(1) choice
/// rollouts for ~25-40x speedup over `v15probe`).
pub fn choose_action_v17(gs: &GameState, actions: &[Action], me: u8) -> Action {
    let choice_crn: bool = super::variant::env_once!(
        bool,
        super::variant::env_flag("V17_CHOICE_CRN")
    );
    let is_main_choice = gs.current_phase == Phase::Main
        && gs.has_pending_choice()
        && choice_eval::is_choice_prompt(gs, actions);
    if gs.current_phase != Phase::Main
        || (gs.has_pending_choice() && !(choice_crn && is_main_choice))
        || actions.len() <= 1
    {
        return super::choose_action_v15(gs, actions, me);
    }

    let topk: usize = super::variant::env_once!(
        usize,
        std::env::var("V17_TOPK")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|&n: &usize| (2..=6).contains(&n))
            .unwrap_or(3)
    );
    let gap: f64 = super::variant::env_once!(
        f64,
        super::variant::env_f64("V17_GAP", 0.15, 0.0, 2.0)
    );
    let n_dets: usize = super::variant::env_once!(
        usize,
        std::env::var("V17_DETS")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|&n: &usize| (1..=64).contains(&n))
            .unwrap_or(12)
    );
    let prior_w: f64 = super::variant::env_once!(
        f64,
        super::variant::env_f64("V17_PRIOR_W", 0.15, 0.0, 2.0)
    );
    let live_mode: u8 = super::variant::env_once!(
        u8,
        std::env::var("V17_LIVE_MODE")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|&m: &u8| m <= 4)
            .unwrap_or(1)
    );
    let use_halving: bool = super::variant::env_once!(
        bool,
        super::variant::env_flag("V17_HALVING")
    );

    let ranked: Vec<(usize, f64)> = if is_main_choice {
        let _v15 = main_dag::V15LiveGuard::enter();
        choice_eval::ranked_main_choice_candidates(gs, actions, me)
    } else {
        main_dag::ranked_main_candidates(gs, actions, me)
            .into_iter()
            .map(|r| (r.0, r.1))
            .collect()
    };
    if ranked.len() <= 1 {
        return actions[ranked.first().map(|r| r.0).unwrap_or(0)].clone();
    }
    let top_prior = ranked[0].1;
    let mut cands: Vec<(usize, f64)> = ranked
        .iter()
        .copied()
        .filter(|r| (top_prior - r.1) <= gap)
        .take(topk)
        .collect();
    // `V18_RESCUE=1`: on decks with structural combo/recovery/LiveStart-energy
    // engines (detected 100% ID-free by `DeckProfile::has_combo_engine`), rescue
    // the best `UseAbility` and best `Pass` within `0.35` of `top_prior` so
    // full-game CRN rollouts can evaluate lines that `v15`'s 1-turn leaf prunes.
    let rescue_mode: u8 = super::variant::env_once!(
        u8,
        std::env::var("V18_RESCUE")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0)
    );
    if rescue_mode > 0 && !is_main_choice {
        let do_rescue = rescue_mode >= 2
            || super::deck_profile::profile_for_player(gs, me, &gs.card_database)
                .has_combo_engine();
        if do_rescue {
            for target_ty in [
                crate::game_setup::ActionType::UseAbility,
                crate::game_setup::ActionType::Pass,
            ] {
                if cands.len() >= topk + 1 {
                    break;
                }
                if let Some(&(idx, v)) = ranked.iter().find(|&&(i, v)| {
                    (top_prior - v) <= 0.35
                        && actions[i].action_type == target_ty
                        && !cands.iter().any(|&(ci, _)| ci == i)
                }) {
                    cands.push((idx, v));
                }
            }
        }
    }
    if cands.len() <= 1 {
        return actions[cands[0].0].clone();
    }

    let _rng = RngGuard::new();
    let start_turn = gs.turn_number;
    let dets: Vec<GameState> = (0..n_dets)
        .map(|d| determinize_fair(gs, me, d as u64 + 1))
        .collect();

    let eval_slice = |act_idx: usize, range: std::ops::Range<usize>| -> f64 {
        let mut sum_v = 0.0f64;
        for d_i in range {
            crate::rng::seed(
                ((start_turn as u32).wrapping_mul(1009))
                    ^ ((d_i as u32).wrapping_mul(65537))
                    ^ (me as u32).wrapping_mul(131),
            );
            let mut sim = main_dag::take_pooled_sim(&dets[d_i]);
            if crate::bin_common::execute_and_settle(&mut sim, &actions[act_idx]).is_ok() {
                sum_v += rollout_full_game_v17(&mut sim, me, start_turn, 12, live_mode);
            } else {
                sum_v -= 1.0;
            }
            main_dag::recycle_sim(sim);
        }
        sum_v
    };

    // Successive halving when >= 3 candidates and >= 8 dets: evaluate half the
    // worlds on all candidates, keep the top 2, and spend the second half of
    // the CRN budget only on the finalists.
    let (stage1, do_halve) = if use_halving && cands.len() >= 3 && n_dets >= 8 {
        (n_dets / 2, true)
    } else {
        (n_dets, false)
    };

    let mut stage1_scores: Vec<(usize, f64, f64)> = cands
        .iter()
        .map(|&(act_idx, prior_v)| {
            let s1 = eval_slice(act_idx, 0..stage1);
            let sc = (s1 / stage1 as f64) + prior_w * (prior_v - top_prior);
            (act_idx, prior_v, sc)
        })
        .collect();

    if do_halve {
        stage1_scores.sort_by(|a, b| b.2.total_cmp(&a.2));
        let top2 = &stage1_scores[..2];
        let mut best_idx = top2[0].0;
        let mut best_score = f64::NEG_INFINITY;
        let mut best_prior = top2[0].1;
        for &(act_idx, prior_v, s1_sc) in top2 {
            let s1_sum = (s1_sc - prior_w * (prior_v - top_prior)) * (stage1 as f64);
            let s2_sum = eval_slice(act_idx, stage1..n_dets);
            let mean_v = (s1_sum + s2_sum) / (n_dets as f64);
            let score = mean_v + prior_w * (prior_v - top_prior);
            if score > best_score + 1e-9
                || ((score - best_score).abs() <= 1e-9 && prior_v > best_prior)
            {
                best_score = score;
                best_prior = prior_v;
                best_idx = act_idx;
            }
        }
        return actions[best_idx].clone();
    }

    let mut best_idx = stage1_scores[0].0;
    let mut best_score = stage1_scores[0].2;
    let mut best_prior = stage1_scores[0].1;
    for &(act_idx, prior_v, score) in &stage1_scores[1..] {
        if score > best_score + 1e-9
            || ((score - best_score).abs() <= 1e-9 && prior_v > best_prior)
        {
            best_score = score;
            best_prior = prior_v;
            best_idx = act_idx;
        }
    }

    actions[best_idx].clone()
}

// ---------------------------------------------------------------------------
// v18 — policy-consistent realized-outcome rollout
// ---------------------------------------------------------------------------
//
// `v17` reranked near-tie roots with a rollout whose actor was the *same*
// biased fast leaf as the root (`choose_main_action_fast`), so extra rollouts
// only replayed the root's own mistake. `v18` keeps the v17 prior, candidate
// filter, determinizations and prior weight, but spends its continuation
// budget on the FIRST subsequent Main action and the FIRST pending Main choice
// with the full v15 evaluators, then falls back to the fast actors. The leaf
// prices realized facts (settled successes, remaining deck depth, abilities
// that actually fired) instead of the cheap stage-cost/hand proxy.
//
// `full_main` / `full_choice` are per-rollout, not per-game: exactly one
// faithful Main action and one faithful Main choice are consumed per
// determinization, which bounds the cost at a small constant over v17.

#[derive(Clone, Copy)]
struct V18RolloutCfg {
    live_mode: u8,
    rollout_v15: bool,
    per_seat_full: bool,
    narrow_full: bool,
    tail_fast_live: bool,
}

fn rollout_action_v18(
    sim: &GameState,
    actions: &[Action],
    db: &CardDatabase,
    start_turn: u8,
    full_main: &mut [bool; 2],
    full_choice: &mut [bool; 2],
    cfg: V18RolloutCfg,
) -> Action {
    if actions.len() <= 1 {
        return actions[0].clone();
    }
    let actor = sim.active_player_index();
    let seat_slot = if cfg.per_seat_full {
        usize::from(actor & 1)
    } else {
        0
    };
    match sim.current_phase {
        Phase::MulliganFirstAttacker | Phase::MulliganSecondAttacker => {
            super::mulligan::choose_mulligan_heuristic(sim, actions, db)
        }
        Phase::LiveCardSetFirstAttacker | Phase::LiveCardSetSecondAttacker => {
            let _t = crate::timer::Timer::start("v18::act_live");
            if cfg.tail_fast_live && sim.turn_number > start_turn {
                live_solver::choose_live_set_fast_nosim(sim, actions, db)
            } else {
                match cfg.live_mode {
                    1 => live_solver::choose_live_set_fast(sim, actions, db),
                    3 => live_solver::choose_live_set_fast_synergy(sim, actions, db),
                    _ => super::live_game::choose_live_set_v15(sim, actions, db),
                }
            }
        }
        Phase::Main => {
            if sim.has_pending_choice() {
                let _t = crate::timer::Timer::start("v18::act_main_choice");
                let rcm: u8 = super::variant::env_once!(
                    u8,
                    std::env::var("V18_ROLLOUT_CHOICE_MODE")
                        .ok()
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(2)
                );
                if rcm < 2 && choice_eval::is_choice_prompt(sim, actions) && full_choice[seat_slot] {
                    full_choice[seat_slot] = false;
                    if rcm == 1 {
                        choice_eval::choose_main_choice_rollout(sim, actions, actor)
                    } else {
                        choice_eval::choose_main_choice_action(sim, actions, actor)
                    }
                } else {
                    main_dag::choose_fast_in_dag_choice(sim, actions, actor)
                }
            } else if full_main[seat_slot] {
                let _t = crate::timer::Timer::start("v18::act_full_main");
                full_main[seat_slot] = false;
                if cfg.narrow_full {
                    main_dag::choose_main_action_narrow(sim, actions, actor)
                } else {
                    main_dag::choose_main_action(sim, actions, actor)
                }
            } else if cfg.rollout_v15 {
                let _t = crate::timer::Timer::start("v18::act_1ply_v15");
                main_dag::choose_main_action_1ply_v15(sim, actions, actor)
            } else {
                let _t = crate::timer::Timer::start("v18::act_fast_main");
                main_dag::choose_main_action_fast(sim, actions, actor)
            }
        }
        Phase::FirstAttackerPerformance
        | Phase::SecondAttackerPerformance
        | Phase::LiveVictoryDetermination
            if choice_eval::is_choice_prompt(sim, actions) =>
        {
            let _t = crate::timer::Timer::start("v18::act_perf_choice");
            choice_eval::choose_choice_action(sim, actions, actor)
        }
        _ => main_dag::choose_fast_in_dag_choice(sim, actions, actor),
    }
}

/// Terminal leaf for `v18`. On a decisive terminal result the ±1 from
/// [`eval_rollout_leaf`] is kept verbatim. At the 12-turn horizon the cheap
/// `stage_cost_diff`/`hand_diff` terms are removed and replaced with facts the
/// rollout actually realized.
fn eval_rollout_leaf_v18(sim: &GameState, me: u8, db: &CardDatabase) -> f64 {
    let base = eval_rollout_leaf(sim, me, db);
    if sim.game_result != GameResult::Ongoing {
        return base;
    }
    let p = sim.seat_player(me);
    let opp = sim.seat_player(1 - me);
    let sc_diff = (v8_model::stage_cost(sim, me, db) - v8_model::stage_cost(sim, 1 - me, db)) as f64;
    let hand_diff = (p.hand.cards.len() as i32 - opp.hand.cards.len() as i32) as f64;
    let succ_diff = (p.success_live_card_zone.cards.len() as i32
        - opp.success_live_card_zone.cards.len() as i32) as f64;
    let deck_diff = (p.main_deck.cards.len() as i32 - opp.main_deck.cards.len() as i32) as f64;

    // Abilities that actually fired on the settled board: a gained ability or
    // a stage member re-entered by a bounce is real state, not printed-text
    // guesswork. Only stage cards are credited so unplayed hand cards cannot
    // earn a phantom bonus.
    let mut fired = 0.0f64;
    for &cid in p.stage.stage.iter().filter(|&&c| c >= 0) {
        if sim
            .gained_abilities
            .get(&cid)
            .is_some_and(|texts| !texts.is_empty())
        {
            fired += 1.0;
        }
        if sim.recently_moved_cards().is_some_and(|m| m.contains(&cid)) {
            fired += 0.5;
        }
    }

    base - 0.012 * sc_diff - 0.008 * hand_diff
        + 0.03 * succ_diff
        + 0.004 * deck_diff.clamp(-40.0, 40.0)
        + 0.04 * fired
}

fn rollout_full_game_v18(
    sim: &mut GameState,
    me: u8,
    start_turn: u8,
    max_turns_ahead: u8,
    cfg: V18RolloutCfg,
) -> f64 {
    let db = sim.card_database.clone();
    let target_turn = start_turn.saturating_add(max_turns_ahead);
    let mut full_main = [true, true];
    let mut full_choice = [true, true];
    for _ in 0..400 {
        if sim.game_result != GameResult::Ongoing || sim.turn_number >= target_turn {
            break;
        }
        let acts = {
            let _t = crate::timer::Timer::start("v18::rollout_gen");
            game_setup::generate_possible_actions(sim)
        };
        if acts.is_empty() {
            break;
        }
        let chosen = rollout_action_v18(
            sim,
            &acts,
            &db,
            start_turn,
            &mut full_main,
            &mut full_choice,
            cfg,
        );
        let ok = {
            let _t = crate::timer::Timer::start("v18::rollout_exec");
            crate::bin_common::execute_and_settle(sim, &chosen).is_ok()
        };
        if !ok {
            break;
        }
    }
    eval_rollout_leaf_v18(sim, me, &db)
}

/// **`v18` (`BotKind::V18`) — policy-consistent realized-outcome rollout.**
///
/// Single-variable arm against `v17`: identical prior (`V18_TOPK` default 3,
/// `V18_GAP` default 0.15, `V18_DETS` default 12, `V18_PRIOR_W` default 0.15)
/// and identical fair-CRN determinizations, but the rollout continuation and
/// terminal leaf are faithful rather than fast/biased.
pub fn choose_action_v18(gs: &GameState, actions: &[Action], me: u8) -> Action {
    // `V18_ABLATION_V17=1` makes this seat play mathematically identical `v17`
    // (same prior, candidates, determinizations, fast actors, fast leaf), so a
    // `--vs` paired run of v18-off vs v18-on is a single-variable measurement
    // of the faithful continuation and realized leaf.
    if super::variant::env_flag("V18_ABLATION_V17") {
        return choose_action_v17(gs, actions, me);
    }
    let choice_crn: bool = super::variant::env_once!(
        bool,
        super::variant::env_flag("V18_CHOICE_CRN")
    );
    let is_main_choice = gs.current_phase == Phase::Main
        && gs.has_pending_choice()
        && choice_eval::is_choice_prompt(gs, actions);
    if gs.current_phase != Phase::Main
        || (gs.has_pending_choice() && !(choice_crn && is_main_choice))
        || actions.len() <= 1
    {
        return super::choose_action_v15(gs, actions, me);
    }

    let topk: usize = super::variant::env_once!(
        usize,
        std::env::var("V18_TOPK")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|&n: &usize| (2..=6).contains(&n))
            .unwrap_or(3)
    );
    let gap: f64 = super::variant::env_once!(
        f64,
        super::variant::env_f64("V18_GAP", 0.15, 0.0, 2.0)
    );
    let base_dets: usize = super::variant::env_once!(
        usize,
        std::env::var("V18_DETS")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|&n: &usize| (1..=32).contains(&n))
            .unwrap_or(12)
    );
    // `V18_ADAPTIVE_DETS=1`: reallocate CRN determinizations by game leverage
    // and rollout length — 8 dets on noisy/long early T1-T2 0-0 turns, 12 mid-game,
    // and 20 dets on short, game-deciding match-point turns (`succ >= 2`).
    let adaptive_dets: bool =
        super::variant::env_once!(bool, super::variant::env_flag("V18_ADAPTIVE_DETS"));
    let n_dets: usize = if adaptive_dets {
        let my_succ = gs.seat_player(me).success_live_card_zone.cards.len();
        let opp_succ = gs.seat_player(1 - me).success_live_card_zone.cards.len();
        if my_succ >= 2 || opp_succ >= 2 {
            (base_dets + 8).min(24)
        } else if my_succ == 0 && opp_succ == 0 && gs.turn_number <= 2 {
            base_dets.min(8)
        } else {
            base_dets
        }
    } else {
        base_dets
    };
    let prior_w: f64 = super::variant::env_once!(
        f64,
        super::variant::env_f64("V18_PRIOR_W", 0.15, 0.0, 2.0)
    );
    let live_mode: u8 = super::variant::env_once!(
        u8,
        std::env::var("V18_LIVE_MODE")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|&m: &u8| m <= 3)
            .unwrap_or(0)
    );
    let rollout_v15: bool =
        super::variant::env_once!(bool, super::variant::env_flag("V18_ROLLOUT_V15"));
    let per_seat_full: bool =
        super::variant::env_once!(bool, super::variant::env_flag("V18_PER_SEAT_FULL"));
    let narrow_full: bool =
        super::variant::env_once!(bool, super::variant::env_flag("V18_NARROW_FULL"));
    let bayes_det: bool =
        super::variant::env_once!(bool, super::variant::env_flag("V18_BAYES_DET"));
    let tail_fast_live: bool = super::variant::env_once!(
        bool,
        std::env::var("V18_TAIL_FAST_LIVE").as_deref() != Ok("0")
    );
    let rcfg = V18RolloutCfg {
        live_mode,
        rollout_v15,
        per_seat_full,
        narrow_full,
        tail_fast_live,
    };
    let use_race: bool = super::variant::env_once!(bool, super::variant::env_flag("V18_RACE"));
    let race_min: usize = super::variant::env_once!(
        usize,
        std::env::var("V18_RACE_MIN")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|&n: &usize| (2..=32).contains(&n))
            .unwrap_or(6)
    );
    let race_max: usize = super::variant::env_once!(
        usize,
        std::env::var("V18_RACE_MAX")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|&n: &usize| (4..=64).contains(&n))
            .unwrap_or(20)
    );
    let race_z: f64 = super::variant::env_once!(
        f64,
        super::variant::env_f64("V18_RACE_Z", 1.75, 0.5, 5.0)
    );

    let log_pairs = !is_main_choice && super::pair_residual::logging_enabled();
    let mut feat_map: Vec<(usize, [f32; super::pair_residual::FEAT_DIM])> = Vec::new();
    let ranked: Vec<(usize, f64)> = if is_main_choice {
        let _v15 = main_dag::V15LiveGuard::enter();
        choice_eval::ranked_main_choice_candidates(gs, actions, me)
    } else if log_pairs {
        let full = main_dag::ranked_main_candidates_with_feats(gs, actions, me);
        feat_map = full.iter().map(|&(idx, _, f)| (idx, f)).collect();
        full.into_iter().map(|(idx, total, _)| (idx, total)).collect()
    } else {
        main_dag::ranked_main_candidates(gs, actions, me)
            .into_iter()
            .map(|r| (r.0, r.1))
            .collect()
    };
    if ranked.len() <= 1 {
        return actions[ranked.first().map(|r| r.0).unwrap_or(0)].clone();
    }
    let top_prior = ranked[0].1;
    let mut cands: Vec<(usize, f64)> = ranked
        .iter()
        .copied()
        .filter(|r| (top_prior - r.1) <= gap)
        .take(topk)
        .collect();
    // `V18_RESCUE=1`: on decks with structural combo/recovery/LiveStart-energy
    // engines (detected 100% ID-free by `DeckProfile::has_combo_engine`), rescue
    // the best `UseAbility` and best `Pass` within `0.35` of `top_prior` so
    // full-game CRN rollouts can evaluate lines that `v15`'s 1-turn leaf prunes.
    let rescue_mode: u8 = super::variant::env_once!(
        u8,
        std::env::var("V18_RESCUE")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0)
    );
    if rescue_mode > 0 && !is_main_choice {
        let do_rescue = rescue_mode >= 2
            || super::deck_profile::profile_for_player(gs, me, &gs.card_database)
                .has_combo_engine();
        if do_rescue {
            for target_ty in [
                crate::game_setup::ActionType::UseAbility,
                crate::game_setup::ActionType::Pass,
            ] {
                if cands.len() >= topk + 1 {
                    break;
                }
                if let Some(&(idx, v)) = ranked.iter().find(|&&(i, v)| {
                    (top_prior - v) <= 0.35
                        && actions[i].action_type == target_ty
                        && !cands.iter().any(|&(ci, _)| ci == i)
                }) {
                    cands.push((idx, v));
                }
            }
        }
    }
    if cands.len() <= 1 {
        return actions[cands[0].0].clone();
    }

    let _rng = RngGuard::new();
    let start_turn = gs.turn_number;

    if use_race && !log_pairs {
        let n_cands = cands.len();
        let max_d = race_max.max(race_min);
        let mut samples: Vec<Vec<f64>> = vec![Vec::with_capacity(max_d); n_cands];
        let mut alive: Vec<bool> = vec![true; n_cands];
        let mut alive_cnt = n_cands;

        for d_i in 0..max_d {
            if alive_cnt <= 1 {
                break;
            }
            let det_base = determinize_fair_opts(gs, me, d_i as u64 + 1, bayes_det);
            for c_i in 0..n_cands {
                if !alive[c_i] {
                    continue;
                }
                crate::rng::seed(
                    ((start_turn as u32).wrapping_mul(1009))
                        ^ ((d_i as u32).wrapping_mul(65537))
                        ^ (me as u32).wrapping_mul(131),
                );
                let mut sim = main_dag::take_pooled_raw(&det_base);
                let v = if crate::bin_common::execute_and_settle(&mut sim, &actions[cands[c_i].0])
                    .is_ok()
                {
                    rollout_full_game_v18(&mut sim, me, start_turn, 12, rcfg)
                } else {
                    -1.0
                };
                main_dag::recycle_sim(sim);
                samples[c_i].push(v);
            }
            let n_seen = d_i + 1;
            if n_seen >= race_min && (n_seen % 2 == 0) {
                let mut leader = 0usize;
                let mut leader_sc = f64::NEG_INFINITY;
                for c_i in 0..n_cands {
                    if !alive[c_i] {
                        continue;
                    }
                    let mean = samples[c_i].iter().sum::<f64>() / (n_seen as f64);
                    let sc = mean + prior_w * (cands[c_i].1 - top_prior);
                    if sc > leader_sc {
                        leader_sc = sc;
                        leader = c_i;
                    }
                }
                for c_i in 0..n_cands {
                    if !alive[c_i] || c_i == leader {
                        continue;
                    }
                    let prior_adj = prior_w * (cands[leader].1 - cands[c_i].1);
                    let mut sum_diff = 0.0f64;
                    for k in 0..n_seen {
                        sum_diff += (samples[leader][k] - samples[c_i][k]) + prior_adj;
                    }
                    let mean_diff = sum_diff / (n_seen as f64);
                    if mean_diff <= 0.0 {
                        continue;
                    }
                    let mut sum_sq = 0.0f64;
                    for k in 0..n_seen {
                        let dk = (samples[leader][k] - samples[c_i][k]) + prior_adj - mean_diff;
                        sum_sq += dk * dk;
                    }
                    let se = (sum_sq / ((n_seen * (n_seen - 1)) as f64)).sqrt();
                    if (se < 1e-9 && mean_diff > 0.01) || (se >= 1e-9 && mean_diff > race_z * se) {
                        alive[c_i] = false;
                        alive_cnt -= 1;
                    }
                }
            }
        }

        let mut best_idx = cands[0].0;
        let mut best_score = f64::NEG_INFINITY;
        let mut best_prior = cands[0].1;
        for c_i in 0..n_cands {
            if !alive[c_i] || samples[c_i].is_empty() {
                continue;
            }
            let mean = samples[c_i].iter().sum::<f64>() / (samples[c_i].len() as f64);
            let sc = mean + prior_w * (cands[c_i].1 - top_prior);
            if sc > best_score + 1e-9
                || ((sc - best_score).abs() <= 1e-9 && cands[c_i].1 > best_prior)
            {
                best_score = sc;
                best_prior = cands[c_i].1;
                best_idx = cands[c_i].0;
            }
        }
        return actions[best_idx].clone();
    }

    let dets: Vec<GameState> = (0..n_dets)
        .map(|d| determinize_fair_opts(gs, me, d as u64 + 1, bayes_det))
        .collect();

    // Parallel rollout execution (`V18_JOBS`, default up to 8 cores for single-game
    // interactive play; `bot_arena` pins `V18_JOBS=1` when running multi-lane).
    // Results are stored in fixed `(c_i, d_i)` index order and summed identically
    // to sequential execution, so multi-threading is 100% bit-identical.
    let v18_jobs: usize = std::env::var("V18_JOBS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n: &usize| n >= 1)
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(|n| n.get().min(8))
                .unwrap_or(1)
        });
    let total_tasks = cands.len() * n_dets;
    let mut results = vec![0.0f64; total_tasks];
    let n_workers = v18_jobs.min(total_tasks).max(1);
    if n_workers <= 1 {
        for (c_i, &(act_idx, _)) in cands.iter().enumerate() {
            for (d_i, det_base) in dets.iter().enumerate() {
                crate::rng::seed(
                    ((start_turn as u32).wrapping_mul(1009))
                        ^ ((d_i as u32).wrapping_mul(65537))
                        ^ (me as u32).wrapping_mul(131),
                );
                let mut sim = main_dag::take_pooled_raw(det_base);
                results[c_i * n_dets + d_i] = if crate::bin_common::execute_and_settle(
                    &mut sim,
                    &actions[act_idx],
                )
                .is_ok()
                {
                    rollout_full_game_v18(&mut sim, me, start_turn, 12, rcfg)
                } else {
                    -1.0
                };
                main_dag::recycle_sim(sim);
            }
        }
    } else {
        let next_task = std::sync::atomic::AtomicUsize::new(0);
        let cands_ref = &cands;
        let dets_ref = &dets;
        let out_mutex = std::sync::Mutex::new(&mut results);
        std::thread::scope(|s| {
            for _ in 0..n_workers {
                s.spawn(|| {
                    let _w_rng = RngGuard::new();
                    let mut local: Vec<(usize, f64)> = Vec::new();
                    loop {
                        let t = next_task.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if t >= total_tasks {
                            break;
                        }
                        let c_i = t / n_dets;
                        let d_i = t % n_dets;
                        let act_idx = cands_ref[c_i].0;
                        crate::rng::seed(
                            ((start_turn as u32).wrapping_mul(1009))
                                ^ ((d_i as u32).wrapping_mul(65537))
                                ^ (me as u32).wrapping_mul(131),
                        );
                        let mut sim = main_dag::take_pooled_raw(&dets_ref[d_i]);
                        let v = if crate::bin_common::execute_and_settle(
                            &mut sim,
                            &actions[act_idx],
                        )
                        .is_ok()
                        {
                            rollout_full_game_v18(&mut sim, me, start_turn, 12, rcfg)
                        } else {
                            -1.0
                        };
                        main_dag::recycle_sim(sim);
                        local.push((t, v));
                    }
                    if let Ok(mut guard) = out_mutex.lock() {
                        for (t, v) in local {
                            guard[t] = v;
                        }
                    }
                });
            }
        });
    }

    let mut best_idx = cands[0].0;
    let mut best_score = f64::NEG_INFINITY;
    let mut best_prior = cands[0].1;
    let mut log_items: Vec<([f32; super::pair_residual::FEAT_DIM], f64, f64)> =
        if log_pairs { Vec::with_capacity(cands.len()) } else { Vec::new() };
    for (c_i, &(act_idx, prior_v)) in cands.iter().enumerate() {
        let mut sum_v = 0.0f64;
        for d_i in 0..n_dets {
            sum_v += results[c_i * n_dets + d_i];
        }
        let mean_v = sum_v / (n_dets as f64);
        if log_pairs {
            if let Some(&(_, feat)) = feat_map.iter().find(|&&(i, _)| i == act_idx) {
                log_items.push((feat, prior_v, mean_v));
            }
        }
        let score = mean_v + prior_w * (prior_v - top_prior);
        if score > best_score + 1e-9
            || ((score - best_score).abs() <= 1e-9 && prior_v > best_prior)
        {
            best_score = score;
            best_prior = prior_v;
            best_idx = act_idx;
        }
    }
    if log_pairs && log_items.len() >= 2 {
        // u32 atomics exist on every target we ship (ARM11 has no 64-bit
        // atomics); the group id is only a log label, so wraparound is fine.
        static NEXT_GROUP: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
        let gid = NEXT_GROUP.fetch_add(1, std::sync::atomic::Ordering::Relaxed) as u64;
        super::pair_residual::log_decision_group(gid, start_turn, me, &log_items);
    }

    actions[best_idx].clone()
}

/// Fair determinization for `LiveCardSet` CRN rollouts (`V18_LIVE_CRN=1`).
///
/// Pools only `opp`'s hidden cards (`hand + main_deck + face-down live_card_zone`),
/// preserving `opp`'s public `waitroom`, `stage`, and `success_live_card_zone`
/// verbatim (exact `控え室カウント`). When `opp` already committed `k > 0`
/// face-down cards as First Attacker, selects a realistic `k`-card live set from
/// `opp`'s sampled `hand_len + k` cards (passable Lives first by printed score,
/// then lowest-value junk/bluff cards) rather than dealing `k` random cards.
fn determinize_fair_live(gs: &GameState, me: u8, det_idx: u64) -> GameState {
    let mut sim = main_dag::take_pooled_sim(gs);
    let mut rng = (u64::from(gs.turn_number) << 40)
        ^ (u64::from(me) << 32)
        ^ (gs.action_history.len() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ det_idx.wrapping_mul(0xD1B5_4A32_D192_ED03)
        ^ 0x517C_C1B7_2722_0A95;

    shuffle_slice(&mut sim.seat_player_mut(me).main_deck.cards, &mut rng);

    let opp_idx = 1 - me;
    let db = gs.card_database.clone();
    let hide_live = {
        let opp = sim.seat_player(opp_idx);
        !opp.live_card_zone.face_up && !opp.live_card_zone.cards.is_empty()
    };
    let (hand_len, live_len) = {
        let opp = sim.seat_player(opp_idx);
        (
            opp.hand.cards.len(),
            if hide_live {
                opp.live_card_zone.cards.len()
            } else {
                0
            },
        )
    };

    let mut hidden: Vec<i16> = {
        let opp = sim.seat_player(opp_idx);
        let mut h = Vec::with_capacity(hand_len + opp.main_deck.cards.len() + live_len);
        h.extend_from_slice(&opp.hand.cards);
        h.extend_from_slice(&opp.main_deck.cards);
        if hide_live {
            h.extend_from_slice(&opp.live_card_zone.cards);
        }
        h
    };
    shuffle_slice(&mut hidden, &mut rng);

    if !hide_live || live_len == 0 {
        let opp = sim.seat_player_mut(opp_idx);
        opp.hand.clear();
        opp.hand.cards.extend_from_slice(&hidden[..hand_len]);
        opp.main_deck.clear();
        opp.main_deck.cards.extend_from_slice(&hidden[hand_len..]);
        return sim;
    }

    // `opp` already committed `live_len` face-down cards: deal `hand_len + live_len`
    // cards into a virtual pre-commit hand and pick a realistic `live_len`-card set.
    let pre_hand_n = (hand_len + live_len).min(hidden.len());
    let mut pre_hand: Vec<i16> = hidden[..pre_hand_n].to_vec();
    let deck_rest: Vec<i16> = hidden[pre_hand_n..].to_vec();

    let opp_hearts = v8_model::supply_hearts(&sim, opp_idx, &db);
    let opp_blades = v8_model::active_blades(&sim, opp_idx, &db);
    let opp_budget = opp_hearts + opp_blades;
    let opp_max_stage_cost = sim
        .seat_player(opp_idx)
        .stage
        .stage
        .iter()
        .filter(|&&c| c >= 0)
        .filter_map(|&c| db.get_card(c).and_then(|card| card.cost))
        .map(i32::from)
        .max()
        .unwrap_or(0);
    let opp_next_budget =
        sim.seat_player(opp_idx).energy_zone.cards.len() as i32 + 1 + opp_max_stage_cost;

    let mut chosen_mask = vec![false; pre_hand.len()];
    let mut picked: Vec<i16> = Vec::with_capacity(live_len);

    // 1. Collect plausibly passable Lives in `pre_hand`, sorted by printed score desc.
    let mut passable_lives: Vec<(usize, i32, i32)> = Vec::new();
    for (i, &cid) in pre_hand.iter().enumerate() {
        let Some(card) = db.get_card(cid) else { continue };
        if card.card_type != crate::card::CardType::Live {
            continue;
        }
        let need = v8_model::life_need(&sim, cid);
        if v8_model::has_unpassable_icon(&need) {
            continue;
        }
        let req_sum: i32 = need.iter().map(|&x| i32::from(x.max(0))).sum();
        if req_sum <= opp_budget + 1 {
            let sc = v8_model::printed_score(&db, cid);
            passable_lives.push((i, sc, req_sum));
        }
    }
    passable_lives.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.2.cmp(&b.2)));

    let mut cum_req = 0i32;
    for (i, _sc, req_sum) in passable_lives {
        if picked.len() >= live_len {
            break;
        }
        if picked.is_empty() || cum_req + req_sum <= opp_budget + 2 {
            chosen_mask[i] = true;
            picked.push(pre_hand[i]);
            cum_req += req_sum;
        }
    }

    // 2. Fill remaining `live_len - picked.len()` slots with lowest-value junk/bluff cards.
    if picked.len() < live_len {
        let mut junk_cands: Vec<(usize, i32)> = Vec::new();
        for (i, &cid) in pre_hand.iter().enumerate() {
            if chosen_mask[i] {
                continue;
            }
            let keep_val = match db.get_card(cid) {
                Some(c) if c.card_type == crate::card::CardType::Live => 80,
                Some(c) if c.card_type == crate::card::CardType::Member => {
                    let cost = i32::from(c.cost.unwrap_or(0));
                    if cost > opp_next_budget {
                        10 // unplayable next turn -> prime bluff/cycle target
                    } else {
                        30 + cost
                    }
                }
                _ => 50,
            };
            junk_cands.push((i, keep_val));
        }
        junk_cands.sort_by_key(|&(_, v)| v);
        for (i, _) in junk_cands {
            if picked.len() >= live_len {
                break;
            }
            chosen_mask[i] = true;
            picked.push(pre_hand[i]);
        }
    }

    let opp = sim.seat_player_mut(opp_idx);
    opp.live_card_zone.clear();
    opp.live_card_zone.cards.extend_from_slice(&picked);
    opp.live_card_zone.set_face_up(false);
    opp.hand.clear();
    for (i, cid) in pre_hand.drain(..).enumerate() {
        if !chosen_mask[i] {
            opp.hand.add_card(cid);
        }
    }
    opp.main_deck.clear();
    opp.main_deck.cards.extend_from_slice(&deck_rest);
    sim
}

/// Fair CRN full-game rollout Live-Set optimizer for `BotKind::V18` (`V18_LIVE_CRN=1`).
///
/// Evaluates the top-`K` contested `v15` Live-Set portfolios (Fold / 1-live / 2-live)
/// across `D` fair CRN determinizations using `rollout_full_game_v18` (parallelized
/// via `V18_JOBS`), and caches the winning portfolio per turn so sequential
/// `SelectLiveCard` / `ConfirmLiveCardSet` clicks run the rollouts literally once.
pub fn choose_live_set_v18(gs: &GameState, actions: &[Action], db: &CardDatabase) -> Action {
    if !super::variant::env_once!(bool, super::variant::env_flag("V18_LIVE_CRN")) {
        return super::live_game::choose_live_set_v15(gs, actions, db);
    }
    let me = gs.active_player_index();
    let p = gs.seat_player(me);
    let opp_zone_len = gs.seat_player(1 - me).live_card_zone.cards.len();
    let cache_key = (
        gs.turn_number,
        me,
        p.is_first_attacker,
        p.hand.cards.to_vec(),
        opp_zone_len,
    );

    thread_local! {
        static LIVE_CRN_CACHE: std::cell::RefCell<
            Option<((u8, u8, bool, Vec<i16>, usize), Vec<usize>)>,
        > = const { std::cell::RefCell::new(None) };
    }

    if let Some(desired) = LIVE_CRN_CACHE.with(|c| {
        c.borrow()
            .as_ref()
            .filter(|(k, _)| *k == cache_key)
            .map(|(_, v)| v.clone())
    }) {
        return crate::bot::strategy_common::emit_live_set(gs, actions, &desired);
    }

    let ranked = super::live_game::ranked_live_portfolios(gs, me, db);
    if ranked.is_empty() {
        return super::live_game::choose_live_set_v15(gs, actions, db);
    }

    let topk: usize = super::variant::env_once!(
        usize,
        std::env::var("V18_LIVE_TOPK")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|&n: &usize| (2..=6).contains(&n))
            .unwrap_or(3)
    );
    let gap: f64 = super::variant::env_once!(
        f64,
        super::variant::env_f64("V18_LIVE_GAP", 0.12, 0.0, 2.0)
    );
    let n_dets: usize = super::variant::env_once!(
        usize,
        std::env::var("V18_LIVE_DETS")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|&n: &usize| (1..=32).contains(&n))
            .unwrap_or(12)
    );
    let prior_w: f64 = super::variant::env_once!(
        f64,
        super::variant::env_f64("V18_LIVE_PRIOR_W", 0.15, 0.0, 2.0)
    );

    let top_prior = ranked[0].total;
    let mut cands: Vec<(Vec<usize>, f64)> = Vec::with_capacity(topk);
    let mut seen_sets: Vec<Vec<i16>> = Vec::with_capacity(topk);
    for port in &ranked {
        if (top_prior - port.total) > gap {
            break;
        }
        let mut desired = port.lives.clone();
        desired.extend_from_slice(&port.junk);
        let mut card_sig: Vec<i16> = desired
            .iter()
            .filter_map(|&hi| p.hand.cards.get(hi).copied())
            .collect();
        card_sig.sort_unstable();
        if seen_sets.contains(&card_sig) {
            continue;
        }
        seen_sets.push(card_sig);
        cands.push((desired, port.total));
        if cands.len() >= topk {
            break;
        }
    }

    let winning_desired = if cands.len() <= 1 {
        cands
            .into_iter()
            .next()
            .map(|(d, _)| d)
            .unwrap_or_default()
    } else {
        let _rng = RngGuard::new();
        let start_turn = gs.turn_number;
        let rcfg = V18RolloutCfg {
            live_mode: super::variant::env_once!(
                u8,
                std::env::var("V18_LIVE_MODE")
                    .ok()
                    .and_then(|s| s.parse().ok())
                    .filter(|&m: &u8| m <= 3)
                    .unwrap_or(0)
            ),
            rollout_v15: super::variant::env_once!(
                bool,
                super::variant::env_flag("V18_ROLLOUT_V15")
            ),
            per_seat_full: super::variant::env_once!(
                bool,
                super::variant::env_flag("V18_PER_SEAT_FULL")
            ),
            narrow_full: super::variant::env_once!(
                bool,
                super::variant::env_flag("V18_NARROW_FULL")
            ),
            tail_fast_live: super::variant::env_once!(
                bool,
                super::variant::env_flag("V18_TAIL_FAST_LIVE")
            ),
        };
        let dets: Vec<GameState> = (0..n_dets)
            .map(|d| determinize_fair_live(gs, me, d as u64 + 1))
            .collect();

        let apply_portfolio = |sim: &mut GameState, desired: &[usize]| -> bool {
            let phase = gs.current_phase;
            for _ in 0..8 {
                if sim.current_phase != phase || sim.active_player_index() != me {
                    return true;
                }
                let acts = game_setup::generate_possible_actions(sim);
                if acts.is_empty() {
                    return false;
                }
                let act = crate::bot::strategy_common::emit_live_set(sim, &acts, desired);
                if crate::bin_common::execute_and_settle(sim, &act).is_err() {
                    return false;
                }
            }
            sim.current_phase != phase || sim.active_player_index() != me
        };

        let v18_jobs: usize = std::env::var("V18_JOBS")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|&n: &usize| n >= 1)
            .unwrap_or_else(|| {
                std::thread::available_parallelism()
                    .map(|n| n.get().min(8))
                    .unwrap_or(1)
            });
        let total_tasks = cands.len() * n_dets;
        let mut results = vec![0.0f64; total_tasks];
        let n_workers = v18_jobs.min(total_tasks).max(1);
        if n_workers <= 1 {
            for (c_i, (desired, _)) in cands.iter().enumerate() {
                for (d_i, det_base) in dets.iter().enumerate() {
                    crate::rng::seed(
                        ((start_turn as u32).wrapping_mul(1009))
                            ^ ((d_i as u32).wrapping_mul(65537))
                            ^ (me as u32).wrapping_mul(131)
                            ^ 0x5A5A_1234,
                    );
                    let mut sim = main_dag::take_pooled_raw(det_base);
                    results[c_i * n_dets + d_i] = if apply_portfolio(&mut sim, desired) {
                        rollout_full_game_v18(&mut sim, me, start_turn, 12, rcfg)
                    } else {
                        -1.0
                    };
                    main_dag::recycle_sim(sim);
                }
            }
        } else {
            let next_task = std::sync::atomic::AtomicUsize::new(0);
            let cands_ref = &cands;
            let dets_ref = &dets;
            let out_mutex = std::sync::Mutex::new(&mut results);
            std::thread::scope(|s| {
                for _ in 0..n_workers {
                    s.spawn(|| {
                        let _w_rng = RngGuard::new();
                        let mut local: Vec<(usize, f64)> = Vec::new();
                        loop {
                            let t = next_task.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            if t >= total_tasks {
                                break;
                            }
                            let c_i = t / n_dets;
                            let d_i = t % n_dets;
                            crate::rng::seed(
                                ((start_turn as u32).wrapping_mul(1009))
                                    ^ ((d_i as u32).wrapping_mul(65537))
                                    ^ (me as u32).wrapping_mul(131)
                                    ^ 0x5A5A_1234,
                            );
                            let mut sim = main_dag::take_pooled_raw(&dets_ref[d_i]);
                            let v = if apply_portfolio(&mut sim, &cands_ref[c_i].0) {
                                rollout_full_game_v18(&mut sim, me, start_turn, 12, rcfg)
                            } else {
                                -1.0
                            };
                            main_dag::recycle_sim(sim);
                            local.push((t, v));
                        }
                        if let Ok(mut guard) = out_mutex.lock() {
                            for (t, v) in local {
                                guard[t] = v;
                            }
                        }
                    });
                }
            });
        }

        let mut best_i = 0usize;
        let mut best_sc = f64::NEG_INFINITY;
        let mut best_prior = cands[0].1;
        for (c_i, (_, prior_v)) in cands.iter().enumerate() {
            let sum: f64 = results[c_i * n_dets..(c_i + 1) * n_dets].iter().sum();
            let mean = sum / (n_dets as f64);
            let sc = mean + prior_w * (*prior_v - top_prior);
            if sc > best_sc + 1e-9 || ((sc - best_sc).abs() <= 1e-9 && *prior_v > best_prior) {
                best_sc = sc;
                best_prior = *prior_v;
                best_i = c_i;
            }
        }
        cands[best_i].0.clone()
    };

    LIVE_CRN_CACHE.with(|c| {
        *c.borrow_mut() = Some((cache_key, winning_desired.clone()));
    });
    crate::bot::strategy_common::emit_live_set(gs, actions, &winning_desired)
}

/// Fair CRN full-game rollout Mulligan optimizer (`V15_MULL_CRN=1`).
///
/// Deck-agnostic and seat-aware (`先攻`/`後攻`): evaluates the top-`K` distinct
/// mulligan masks from `mulligan::top_mulligan_masks` across `D` fair CRN
/// determinizations using fast synergy-aware rollouts, and caches the result
/// per `(me, is_first, hand, deck_len)` so sequential `SelectMulligan` toggles
/// run the rollouts literally once per game.
pub fn choose_mulligan_mask_crn(gs: &GameState, me: u8, db: &CardDatabase) -> u32 {
    let p = gs.seat_player(me);
    let cache_key = (
        me,
        p.is_first_attacker,
        p.hand.cards.to_vec(),
        p.main_deck.cards.len(),
    );

    thread_local! {
        static MULL_CACHE: std::cell::RefCell<Option<((u8, bool, Vec<i16>, usize), u32)>> =
            const { std::cell::RefCell::new(None) };
    }
    if let Some(cached) = MULL_CACHE.with(|c| {
        c.borrow()
            .as_ref()
            .and_then(|(k, v)| if *k == cache_key { Some(*v) } else { None })
    }) {
        return cached;
    }

    let topk: usize = super::variant::env_once!(
        usize,
        std::env::var("MULL_CRN_TOPK")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|&n: &usize| (2..=8).contains(&n))
            .unwrap_or(4)
    );
    let n_dets: usize = super::variant::env_once!(
        usize,
        std::env::var("MULL_CRN_DETS")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|&n: &usize| (1..=64).contains(&n))
            .unwrap_or(12)
    );
    let prior_w: f64 = super::variant::env_once!(
        f64,
        super::variant::env_f64("MULL_CRN_PRIOR_W", 0.04, 0.0, 2.0)
    );
    let horizon: u8 = super::variant::env_once!(
        u8,
        std::env::var("MULL_CRN_HORIZON")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|&n: &u8| (2..=12).contains(&n))
            .unwrap_or(12)
    );

    let cands = super::mulligan::top_mulligan_masks(gs, me, db, topk);
    if cands.len() <= 1 {
        let m = cands.first().map(|&(m, _)| m).unwrap_or(0);
        MULL_CACHE.with(|c| *c.borrow_mut() = Some((cache_key, m)));
        return m;
    }

    let _rng = RngGuard::new();
    let start_turn = gs.turn_number;
    let dets: Vec<GameState> = (0..n_dets)
        .map(|d| determinize_fair(gs, me, d as u64 + 101))
        .collect();

    let top_prior = cands[0].1;
    let mut best_mask = cands[0].0;
    let mut best_score = f64::NEG_INFINITY;
    let mut best_prior = top_prior;

    for &(mask, prior_v) in &cands {
        let mut sum_v = 0.0f64;
        for (d_i, det_base) in dets.iter().enumerate() {
            crate::rng::seed(
                ((start_turn as u32).wrapping_mul(1009))
                    ^ ((d_i as u32).wrapping_mul(65537))
                    ^ (me as u32).wrapping_mul(131)
                    ^ 0x51A7,
            );
            let mut sim = main_dag::take_pooled_raw(det_base);
            // Apply all toggles for `mask` + confirm/skip for `me`'s mulligan phase.
            let mut ok = true;
            for _ in 0..16 {
                let in_my_mull = matches!(
                    sim.current_phase,
                    Phase::MulliganFirstAttacker | Phase::MulliganSecondAttacker
                ) && sim
                    .mulligan_owner_index()
                    .map(|i| i as u8)
                    == Some(me);
                if !in_my_mull {
                    break;
                }
                let acts = game_setup::generate_possible_actions(&sim);
                if acts.is_empty() {
                    ok = false;
                    break;
                }
                let act = super::mulligan::emit_mulligan_mask(&acts, mask);
                if crate::bin_common::execute_and_settle(&mut sim, &act).is_err() {
                    ok = false;
                    break;
                }
            }
            if ok {
                sum_v += rollout_full_game_v17(&mut sim, me, start_turn, horizon, 3);
            } else {
                sum_v -= 1.0;
            }
            main_dag::recycle_sim(sim);
        }
        let score = (sum_v / (n_dets as f64)) + prior_w * (prior_v - top_prior);
        if score > best_score + 1e-9
            || ((score - best_score).abs() <= 1e-9 && prior_v > best_prior)
        {
            best_score = score;
            best_prior = prior_v;
            best_mask = mask;
        }
    }

    MULL_CACHE.with(|c| *c.borrow_mut() = Some((cache_key, best_mask)));
    best_mask
}

// ---------------------------------------------------------------------------
// v19 — Exact Paired-CRN Adaptive Engine Search
// ---------------------------------------------------------------------------
//
// Purely mathematical multi-turn search through the real engine (zero card-ID
// hardcoding, zero neural weights):
// 1. Unbiased candidate set: top-K DAG roots within `V19_GAP` PLUS rescue
//    inclusion of the best `UseAbility` and `Pass` within `V19_RESCUE_GAP` so
//    the 1-turn heuristic `dev_v` cannot prune away combos or conservation
//    lines before the engine actually plays them out.
// 2. Faithful multi-turn engine playout: `V19_FULL_MAIN` full `v15` Main-DAG
//    steps + `V19_FULL_CHOICE` full Main-choice steps + exact `v15` Live-Set
//    on every Live phase up to `V19_HORIZON` turns (default 12 = full game).
// 3. Adaptive paired-CRN statistical racing (`V19_MIN_DETS`..`V19_MAX_DETS`):
//    evaluates surviving candidates on identical fair worlds and eliminates
//    any candidate whose paired t-statistic against the leader exceeds `V19_Z`,
//    spending more worlds on knife-edge decisions and exiting early on clear
//    winners.

fn rollout_action_v19(
    sim: &GameState,
    actions: &[Action],
    db: &CardDatabase,
    full_main_rem: &mut u8,
    full_choice_rem: &mut u8,
    use_2ply: bool,
) -> Action {
    if actions.len() <= 1 {
        return actions[0].clone();
    }
    let actor = sim.active_player_index();
    match sim.current_phase {
        Phase::MulliganFirstAttacker | Phase::MulliganSecondAttacker => {
            super::mulligan::choose_mulligan_heuristic(sim, actions, db)
        }
        Phase::LiveCardSetFirstAttacker | Phase::LiveCardSetSecondAttacker => {
            super::live_game::choose_live_set_v15(sim, actions, db)
        }
        Phase::Main => {
            if sim.has_pending_choice() {
                if choice_eval::is_choice_prompt(sim, actions) && *full_choice_rem > 0 {
                    *full_choice_rem -= 1;
                    choice_eval::choose_main_choice_action(sim, actions, actor)
                } else {
                    main_dag::choose_fast_in_dag_choice(sim, actions, actor)
                }
            } else if *full_main_rem > 0 {
                *full_main_rem -= 1;
                main_dag::choose_main_action(sim, actions, actor)
            } else if use_2ply {
                main_dag::choose_main_action_2ply(sim, actions, actor)
            } else {
                main_dag::choose_main_action_fast(sim, actions, actor)
            }
        }
        Phase::FirstAttackerPerformance
        | Phase::SecondAttackerPerformance
        | Phase::LiveVictoryDetermination
            if choice_eval::is_choice_prompt(sim, actions) =>
        {
            choice_eval::choose_choice_action(sim, actions, actor)
        }
        _ => main_dag::choose_fast_in_dag_choice(sim, actions, actor),
    }
}

/// Pure Rao-Blackwellized Bellman horizon leaf (`V19_RB_LEAF=1`):
/// - Terminal win/loss/draw: exact ±1 / 0.
/// - Non-terminal: exact 18-state `MacroValueTable::for_board_advantage` (with
///   energy lead folded into board advantage, ZERO double-counting of `succ_diff`)
///   minus exact hypergeometric next-turn live-starvation risk when holding 0
///   lives in hand (symmetric for opponent's public hand size = 0).
fn eval_rollout_leaf_rb(sim: &GameState, me: u8, db: &CardDatabase) -> f64 {
    let p = sim.seat_player(me);
    let opp = sim.seat_player(1 - me);
    match sim.game_result {
        GameResult::FirstAttackerWins => return if p.is_first_attacker { 1.0 } else { -1.0 },
        GameResult::SecondAttackerWins => return if !p.is_first_attacker { 1.0 } else { -1.0 },
        GameResult::Draw => return 0.0,
        GameResult::Ongoing => {}
    }

    let my_succ = p.success_live_card_zone.cards.len();
    let opp_succ = opp.success_live_card_zone.cards.len();
    if my_succ >= 3 && opp_succ < 3 {
        return 1.0;
    }
    if opp_succ >= 3 && my_succ < 3 {
        return -1.0;
    }
    if my_succ >= 3 && opp_succ >= 3 {
        return 0.0;
    }

    let my_power = v8_model::supply_hearts(sim, me, db) as f64
        + 0.72 * v8_model::active_blades(sim, me, db) as f64;
    let opp_power = v8_model::supply_hearts(sim, 1 - me, db) as f64
        + 0.72 * v8_model::active_blades(sim, 1 - me, db) as f64;
    let e_diff = (p.energy_zone.cards.len() as i32 - opp.energy_zone.cards.len() as i32) as f64;
    let board_adv = ((my_power - opp_power + 1.2 * e_diff) / 24.0).clamp(-0.14, 0.14);
    let table = MacroValueTable::for_board_advantage(board_adv);
    let v = table.value(my_succ, opp_succ, p.is_first_attacker);

    // Exact hypergeometric live-starvation risk: if we hold 0 lives in hand,
    // price the probability of failing to draw a live before next check.
    let my_hand_lives = p
        .hand
        .cards
        .iter()
        .filter(|&&cid| {
            db.get_card(cid)
                .is_some_and(|c| c.card_type == crate::card::CardType::Live)
        })
        .count();
    let starve_pen = if my_hand_lives == 0 {
        let dk_n = p.main_deck.cards.len();
        let dk_lives = p
            .main_deck
            .cards
            .iter()
            .filter(|&&cid| {
                db.get_card(cid)
                    .is_some_and(|c| c.card_type == crate::card::CardType::Live)
            })
            .count();
        let p_draw_live = super::mulligan::p_hit_at_least_one(dk_n, dk_lives, 2);
        // Fold penalty in Bellman win-prob units (~0.18 when forced to fold).
        (1.0 - p_draw_live) * 0.14
    } else {
        0.0
    };

    let hand_diff = (p.hand.cards.len() as i32 - opp.hand.cards.len() as i32).clamp(-4, 4) as f64;
    v - starve_pen + 0.006 * hand_diff
}

fn rollout_v19(
    sim: &mut GameState,
    me: u8,
    start_turn: u8,
    horizon: u8,
    full_main_budget: u8,
    full_choice_budget: u8,
    use_2ply: bool,
    use_rb_leaf: bool,
) -> f64 {
    let db = sim.card_database.clone();
    let target_turn = start_turn.saturating_add(horizon);
    let mut full_main_rem = full_main_budget;
    let mut full_choice_rem = full_choice_budget;
    for _ in 0..400 {
        if sim.game_result != GameResult::Ongoing || sim.turn_number >= target_turn {
            break;
        }
        let acts = game_setup::generate_possible_actions(sim);
        if acts.is_empty() {
            break;
        }
        let chosen = rollout_action_v19(
            sim,
            &acts,
            &db,
            &mut full_main_rem,
            &mut full_choice_rem,
            use_2ply,
        );
        if crate::bin_common::execute_and_settle(sim, &chosen).is_err() {
            break;
        }
    }
    if use_rb_leaf {
        eval_rollout_leaf_rb(sim, me, &db)
    } else {
        eval_rollout_leaf_v18(sim, me, &db)
    }
}

/// **`v19` (`BotKind::V19`) — Exact Paired-CRN Adaptive Engine Search.**
pub fn choose_action_v19(gs: &GameState, actions: &[Action], me: u8) -> Action {
    let choice_crn: bool = super::variant::env_once!(
        bool,
        super::variant::env_flag("V19_CHOICE_CRN")
    );
    let is_main_choice = gs.current_phase == Phase::Main
        && gs.has_pending_choice()
        && choice_eval::is_choice_prompt(gs, actions);
    if gs.current_phase != Phase::Main
        || (gs.has_pending_choice() && !(choice_crn && is_main_choice))
        || actions.len() <= 1
    {
        return super::choose_action_v15(gs, actions, me);
    }

    let topk: usize = super::variant::env_once!(
        usize,
        std::env::var("V19_TOPK")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|&n: &usize| (2..=8).contains(&n))
            .unwrap_or(3)
    );
    let gap: f64 = super::variant::env_once!(
        f64,
        super::variant::env_f64("V19_GAP", 0.20, 0.0, 2.0)
    );
    let rescue_gap: f64 = super::variant::env_once!(
        f64,
        super::variant::env_f64("V19_RESCUE_GAP", 0.35, 0.0, 2.0)
    );
    let min_dets: usize = super::variant::env_once!(
        usize,
        std::env::var("V19_MIN_DETS")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|&n: &usize| (2..=32).contains(&n))
            .unwrap_or(6)
    );
    let max_dets: usize = super::variant::env_once!(
        usize,
        std::env::var("V19_MAX_DETS")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|&n: &usize| (4..=64).contains(&n))
            .unwrap_or(16)
    );
    let z_elim: f64 = super::variant::env_once!(
        f64,
        super::variant::env_f64("V19_Z", 1.75, 0.5, 5.0)
    );
    let prior_w: f64 = super::variant::env_once!(
        f64,
        super::variant::env_f64("V19_PRIOR_W", 0.12, 0.0, 2.0)
    );
    let horizon: u8 = super::variant::env_once!(
        u8,
        std::env::var("V19_HORIZON")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|&n: &u8| (1..=16).contains(&n))
            .unwrap_or(3)
    );
    let full_main_budget: u8 = super::variant::env_once!(
        u8,
        std::env::var("V19_FULL_MAIN")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|&n: &u8| n <= 12)
            .unwrap_or(2)
    );
    let full_choice_budget: u8 = super::variant::env_once!(
        u8,
        std::env::var("V19_FULL_CHOICE")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|&n: &u8| n <= 8)
            .unwrap_or(1)
    );
    let use_2ply: bool = super::variant::env_once!(bool, super::variant::env_flag("V19_2PLY"));
    let use_rb_leaf: bool =
        super::variant::env_once!(bool, super::variant::env_flag("V19_RB_LEAF"));
    let whole_turn: bool =
        super::variant::env_once!(bool, super::variant::env_flag("V19_WHOLE_TURN"));

    let mut end_states: Vec<(usize, GameState)> = Vec::new();
    let ranked: Vec<(usize, f64)> = if is_main_choice {
        let _v15 = main_dag::V15LiveGuard::enter();
        choice_eval::ranked_main_choice_candidates(gs, actions, me)
    } else if whole_turn {
        let full = main_dag::ranked_main_candidates_with_end_state(gs, actions, me);
        let mut r = Vec::with_capacity(full.len());
        for (idx, total, st) in full {
            r.push((idx, total));
            end_states.push((idx, st));
        }
        r
    } else {
        main_dag::ranked_main_candidates(gs, actions, me)
            .into_iter()
            .map(|r| (r.0, r.1))
            .collect()
    };
    if ranked.len() <= 1 {
        return actions[ranked.first().map(|r| r.0).unwrap_or(0)].clone();
    }
    let top_prior = ranked[0].1;
    let mut cands: Vec<(usize, f64)> = ranked
        .iter()
        .copied()
        .filter(|r| (top_prior - r.1) <= gap)
        .take(topk)
        .collect();

    // Rescue inclusion: never let the 1-turn heuristic `dev_v` prune away the
    // best `UseAbility` or `Pass` before the engine simulates it.
    if !is_main_choice && rescue_gap > 0.0 {
        for want_ty in [game_setup::ActionType::UseAbility, game_setup::ActionType::Pass] {
            if !cands.iter().any(|&(idx, _)| actions[idx].action_type == want_ty) {
                if let Some(&(idx, p)) = ranked.iter().find(|&&(idx, p)| {
                    actions[idx].action_type == want_ty && (top_prior - p) <= rescue_gap
                }) {
                    cands.push((idx, p));
                }
            }
        }
    }

    if cands.len() <= 1 {
        return actions[cands[0].0].clone();
    }

    let _rng = RngGuard::new();
    let start_turn = gs.turn_number;
    let n_cands = cands.len();
    let max_d = max_dets.max(min_dets);

    // Per-candidate CRN sample history for exact paired variance calculation.
    let mut samples: Vec<Vec<f64>> = vec![Vec::with_capacity(max_d); n_cands];
    let mut alive: Vec<bool> = vec![true; n_cands];
    let mut alive_cnt = n_cands;

    // Pre-build end-of-Main states (with `Pass` applied so `me`'s Main phase is
    // finished) for `V19_WHOLE_TURN=1`.
    let cand_end_states: Vec<Option<GameState>> = if whole_turn && !is_main_choice {
        cands
            .iter()
            .map(|&(act_idx, _)| {
                let base = &end_states.iter().find(|(i, _)| *i == act_idx)?.1;
                let mut st = main_dag::take_pooled_sim(base);
                if st.current_phase == Phase::Main && !st.has_pending_choice() {
                    let pass_act = game_setup::generate_possible_actions(&st)
                        .into_iter()
                        .find(|a| a.action_type == game_setup::ActionType::Pass);
                    if let Some(pa) = pass_act {
                        let _ = crate::bin_common::execute_and_settle(&mut st, &pa);
                    }
                }
                Some(st)
            })
            .collect()
    } else {
        Vec::new()
    };

    for d_i in 0..max_d {
        if alive_cnt <= 1 {
            break;
        }
        let det_base = if whole_turn && !is_main_choice {
            None
        } else {
            Some(determinize_fair(gs, me, d_i as u64 + 1))
        };
        for c_i in 0..n_cands {
            if !alive[c_i] {
                continue;
            }
            crate::rng::seed(
                ((start_turn as u32).wrapping_mul(1009))
                    ^ ((d_i as u32).wrapping_mul(65537))
                    ^ (me as u32).wrapping_mul(131),
            );
            let v = if whole_turn && !is_main_choice {
                if let Some(ref end_st) = cand_end_states[c_i] {
                    let mut sim = determinize_fair(end_st, me, d_i as u64 + 1);
                    rollout_v19(
                        &mut sim,
                        me,
                        start_turn,
                        horizon,
                        full_main_budget,
                        full_choice_budget,
                        use_2ply,
                        use_rb_leaf,
                    )
                } else {
                    -1.0
                }
            } else {
                let mut sim = det_base.as_ref().unwrap().clone();
                if crate::bin_common::execute_and_settle(&mut sim, &actions[cands[c_i].0]).is_ok() {
                    rollout_v19(
                        &mut sim,
                        me,
                        start_turn,
                        horizon,
                        full_main_budget,
                        full_choice_budget,
                        use_2ply,
                        use_rb_leaf,
                    )
                } else {
                    -1.0
                }
            };
            samples[c_i].push(v);
        }

        let n_seen = d_i + 1;
        if n_seen >= min_dets && (n_seen % 2 == 0) {
            // Find current leader among alive candidates.
            let mut leader = 0usize;
            let mut leader_sc = f64::NEG_INFINITY;
            for c_i in 0..n_cands {
                if !alive[c_i] {
                    continue;
                }
                let mean = samples[c_i].iter().sum::<f64>() / (n_seen as f64);
                let sc = mean + prior_w * (cands[c_i].1 - top_prior);
                if sc > leader_sc {
                    leader_sc = sc;
                    leader = c_i;
                }
            }
            // Paired t-elimination against leader on identical CRN worlds.
            for c_i in 0..n_cands {
                if !alive[c_i] || c_i == leader {
                    continue;
                }
                let prior_adj = prior_w * (cands[leader].1 - cands[c_i].1);
                let mut sum_diff = 0.0f64;
                for k in 0..n_seen {
                    sum_diff += (samples[leader][k] - samples[c_i][k]) + prior_adj;
                }
                let mean_diff = sum_diff / (n_seen as f64);
                if mean_diff <= 0.0 {
                    continue;
                }
                let mut sum_sq = 0.0f64;
                for k in 0..n_seen {
                    let dk = (samples[leader][k] - samples[c_i][k]) + prior_adj - mean_diff;
                    sum_sq += dk * dk;
                }
                let se = (sum_sq / ((n_seen * (n_seen - 1)) as f64)).sqrt();
                if (se < 1e-9 && mean_diff > 0.01) || (se >= 1e-9 && mean_diff > z_elim * se) {
                    alive[c_i] = false;
                    alive_cnt -= 1;
                }
            }
        }
    }

    let mut best_idx = cands[0].0;
    let mut best_score = f64::NEG_INFINITY;
    let mut best_prior = cands[0].1;
    for c_i in 0..n_cands {
        if !alive[c_i] || samples[c_i].is_empty() {
            continue;
        }
        let mean = samples[c_i].iter().sum::<f64>() / (samples[c_i].len() as f64);
        let sc = mean + prior_w * (cands[c_i].1 - top_prior);
        if sc > best_score + 1e-9
            || ((sc - best_score).abs() <= 1e-9 && cands[c_i].1 > best_prior)
        {
            best_score = sc;
            best_prior = cands[c_i].1;
            best_idx = cands[c_i].0;
        }
    }

    actions[best_idx].clone()
}
