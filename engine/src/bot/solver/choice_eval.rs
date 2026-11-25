//! Exact Check-DP Choice Evaluator for `Performance` / `LiveStart` choice prompts.
//!
//! Evaluates `ChoiceDecision`, `ChoiceSelect`, `ChoiceOption`, `ChoicePosition`,
//! and `ChoiceSkip` prompts during `LiveStart` / `Performance` by cloning the
//! state, executing each distinct legal choice through the engine, and scoring
//! the post-choice check with the exact hypergeometric DP + 18-state Bellman table.

use std::collections::HashSet;

use crate::bot::strategy_common::Acc;
use crate::bot::v8_model::{self, RngGuard};
use crate::card::{CardDatabase, CardType};
use crate::game_setup::{self, Action, ActionType};
use crate::game_state::{GameState, Phase};

use super::{belief, live_solver, macro_dp::MacroValueTable, main_dag};

pub fn is_choice_prompt(gs: &GameState, actions: &[Action]) -> bool {
    if gs.has_pending_choice() {
        return true;
    }
    actions.iter().any(|a| {
        matches!(
            a.action_type,
            ActionType::ChoiceDecision
                | ActionType::ChoiceSelect
                | ActionType::ChoiceOption
                | ActionType::ChoicePosition
                | ActionType::ChoiceSkip
        )
    })
}

fn eval_performance_state(sim: &GameState, me: u8, db: &CardDatabase) -> f64 {
    let p = sim.seat_player(me);
    let opp = sim.seat_player(1 - me);
    let my_succ = p.success_live_card_zone.cards.len();
    let opp_succ = opp.success_live_card_zone.cards.len();

    if my_succ >= 3 && opp_succ < 3 {
        return 10.0;
    }
    if opp_succ >= 3 && my_succ < 3 {
        return -10.0;
    }

    let my_power = v8_model::supply_hearts(sim, me, db) as f64
        + 0.75 * v8_model::active_blades(sim, me, db) as f64;
    let opp_power = v8_model::supply_hearts(sim, 1 - me, db) as f64
        + 0.75 * v8_model::active_blades(sim, 1 - me, db) as f64;
    let board_adv = ((my_power - opp_power) / 24.0).clamp(-0.20, 0.20);
    let table = MacroValueTable::for_board_advantage(board_adv);
    let live_ids: Vec<i16> = p
        .live_card_zone
        .cards
        .iter()
        .copied()
        .filter(|&cid| db.get_card(cid).is_some_and(|c| c.card_type == CardType::Live))
        .collect();

    let macro_val = if live_ids.is_empty()
        || sim.current_phase == crate::game_state::Phase::LiveVictoryDetermination
    {
        table.value(my_succ, opp_succ, p.is_first_attacker)
    } else {
        let board = v8_model::board_pool(sim, me, db);
        let mut need: Acc = [0i16; 11];
        let mut total_score: i32 = 0;
        for &cid in &live_ids {
            let one = v8_model::life_need(sim, cid);
            for (dst, src) in need.iter_mut().zip(one.iter()) {
                *dst = dst.saturating_add(*src);
            }
            if let Some(card) = db.get_card(cid) {
                let set_score = sim.mods.get_score_set_modifier(cid);
                let additive = sim.mods.get_score_modifier(cid) - set_score;
                let s = if set_score != 0 {
                    i32::from(crate::constants::overridden_stat(set_score, additive))
                } else {
                    i32::from(crate::constants::effective_stat(card.get_score(), additive))
                };
                total_score += s;
            }
        }
        let blades = v8_model::active_blades(sim, me, db);
        let score_dist = live_solver::yell_score_distribution(sim, me, db, total_score, blades);
        let p_pass = live_solver::exact_pass_probability_with_refresh(
            sim, me, db, &board, &need, blades,
        );
        let opp_model = belief::build_calibrated_opp_model(sim, me, db);
        table.expected_check_value_dist(
            p_pass,
            &score_dist,
            my_succ,
            p.is_first_attacker,
            &opp_model,
        )
    };

    // A flat per-card value made recovering a 15-cost finisher identical to
    // recovering a dead 2-cost vanilla. Price the actual cards instead.
    let hand_val: f64 = p
        .hand
        .cards
        .iter()
        .filter_map(|cid| db.get_card(*cid))
        .map(|c| match c.card_type {
            CardType::Live => 0.06,
            CardType::Energy => 0.02,
            CardType::Member => {
                0.015 + 0.0005 * f64::from(c.cost.unwrap_or(0))
                    + if c.ability.trim().is_empty() { 0.0 } else { 0.01 }
            }
        })
        .sum();
    let energy_val = p.energy_zone.active_count() as f64 * 0.015;
    let opp_blades_pen = v8_model::active_blades(sim, 1 - me, db) as f64 * 0.015;
    macro_val + hand_val + energy_val - opp_blades_pen
}

pub fn choose_choice_action(gs: &GameState, actions: &[Action], me: u8) -> Action {
    if actions.len() <= 1 {
        return actions.first().cloned().unwrap_or(Action {
            description: "pass".into(),
            description_ja: None,
            action_type: ActionType::Pass,
            parameters: None,
            selected: None,
        });
    }

    let _rng = RngGuard::new();
    let db = &gs.card_database;

    // Modal ChoiceOption prompts carry card_id=None, so (type, card_id, area)
    // collapsed distinct choices into one. Include every decision-bearing field.
    let mut seen: HashSet<(
        u8,
        Option<i16>,
        Option<u8>,
        Option<usize>,
        Option<Vec<usize>>,
        Option<usize>,
        Option<bool>,
    )> = HashSet::with_capacity(actions.len());
    let mut candidates: Vec<usize> = Vec::with_capacity(actions.len().min(12));
    for (idx, act) in actions.iter().enumerate() {
        let p = act.parameters.as_ref();
        let key = (
            crate::bot::encoding::action_type_index(&act.action_type),
            p.and_then(|x| x.card_id),
            p.and_then(|x| x.stage_area_index),
            p.and_then(|x| x.card_index),
            p.and_then(|x| x.card_indices.as_ref()).map(|v| v.to_vec()),
            p.and_then(|x| x.ability_index),
            p.and_then(|x| x.use_baton_touch),
        );
        if !seen.insert(key) {
            continue;
        }
        candidates.push(idx);
        if candidates.len() >= 12 {
            break;
        }
    }

    if candidates.len() == 1 {
        return actions[candidates[0]].clone();
    }

    let mut best_idx = candidates[0];
    let mut best_val = f64::NEG_INFINITY;

    for &idx in &candidates {
        // Fair-shuffled root: a look/draw choice must not peek at the real
        // deck order. main_dag uses the same root for its search.
        let mut sim = main_dag::make_fair_search_root(gs, me);
        let _ = crate::bin_common::execute_and_settle(&mut sim, &actions[idx]);
        let val = eval_performance_state(&sim, me, db);
        if val > best_val {
            best_val = val;
            best_idx = idx;
        }
    }

    actions[best_idx].clone()
}

/// Top-level `Phase::Main` choice evaluator (`look top N add 1`, `recover from
/// waitroom`, `discard 1`, `select target`, optional yes/no).
///
/// Evaluates each distinct legal choice on a fair-shuffled search clone via
/// `main_dag::evaluate_end_of_main`, so card selection optimizes exact live-check
/// EV + Baton-ladder reachability + heart color match rather than `v8` heuristics.
pub fn choose_main_choice_action(gs: &GameState, actions: &[Action], me: u8) -> Action {
    if actions.len() <= 1 {
        return actions.first().cloned().unwrap_or(Action {
            description: "pass".into(),
            description_ja: None,
            action_type: ActionType::Pass,
            parameters: None,
            selected: None,
        });
    }

    let _rng = RngGuard::new();
    let db = &gs.card_database;
    let fair_root = main_dag::make_fair_search_root(gs, me);
    let root_deck = fair_root.seat_player(me).main_deck.cards.clone();
    let root_refreshed = fair_root.seat_player(me).deck_refreshed_this_turn;

    let mut seen: HashSet<(u8, Option<i16>, Option<u8>, Option<usize>)> =
        HashSet::with_capacity(actions.len());
    let mut candidates: Vec<usize> = Vec::with_capacity(actions.len().min(12));
    for (idx, act) in actions.iter().enumerate() {
        let p = act.parameters.as_ref();
        let key = (
            crate::bot::encoding::action_type_index(&act.action_type),
            p.and_then(|x| x.card_id),
            p.and_then(|x| x.stage_area_index),
            p.and_then(|x| x.card_index),
        );
        if !seen.insert(key) {
            continue;
        }
        candidates.push(idx);
        if candidates.len() >= 12 {
            break;
        }
    }

    if candidates.len() == 1 {
        return actions[candidates[0]].clone();
    }

    let mut best_idx = candidates[0];
    let mut best_val = f64::NEG_INFINITY;

    for &idx in &candidates {
        let mut sim = fair_root.clone();
        let _ = crate::bin_common::execute_and_settle(&mut sim, &actions[idx]);
        main_dag::settle_main_clone(&mut sim, me);
        let mut val =
            main_dag::evaluate_end_of_main(&sim, Some(&root_deck), root_refreshed, me, db);

        // Continuation-aware 1-ply playout: if we still have Main-phase energy
        // left after this choice (e.g. Debut look-top-5 finding a Baton target),
        // evaluate the best affordable immediate follow-up play (up to 6).
        if sim.current_phase == Phase::Main
            && !sim.has_pending_choice()
            && sim.seat_player(me).energy_zone.active_count() > 0
        {
            let next_acts = game_setup::generate_possible_actions(&sim);
            let mut next_seen: Vec<(u8, Option<i16>, Option<u8>)> = Vec::new();
            let mut ranked: Vec<(usize, i32)> = Vec::new();
            for (n_i, n_act) in next_acts.iter().enumerate() {
                if n_act.action_type == ActionType::Pass {
                    continue;
                }
                let p = n_act.parameters.as_ref();
                let k = (
                    crate::bot::encoding::action_type_index(&n_act.action_type),
                    p.and_then(|x| x.card_id),
                    p.and_then(|x| x.stage_area_index),
                );
                if next_seen.contains(&k) {
                    continue;
                }
                next_seen.push(k);
                let prio = p
                    .and_then(|x| x.card_id)
                    .and_then(|cid| db.get_card(cid))
                    .map(|c| i32::from(c.cost.unwrap_or(0)) + i32::from(c.blade) * 2)
                    .unwrap_or(0);
                ranked.push((n_i, prio));
            }
            ranked.sort_unstable_by(|a, b| b.1.cmp(&a.1));
            ranked.truncate(6);
            for (n_i, _) in ranked {
                let mut follow = sim.clone();
                let _ = crate::bin_common::execute_and_settle(&mut follow, &next_acts[n_i]);
                main_dag::settle_main_clone(&mut follow, me);
                let f_val = main_dag::evaluate_end_of_main(
                    &follow,
                    Some(&root_deck),
                    root_refreshed,
                    me,
                    db,
                );
                if f_val > val {
                    val = f_val;
                }
            }
        }

        if val > best_val {
            best_val = val;
            best_idx = idx;
        }
    }

    actions[best_idx].clone()
}
