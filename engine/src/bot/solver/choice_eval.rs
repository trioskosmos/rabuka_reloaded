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

/// `V15_COST_COND_BONUS=1` (default OFF): price a hand-discard cost by whether
/// the discarded card satisfies the effect's `source: "preceding_moved"` gate.
///
/// bp8-004 起動 pays "discard any 1 hand card" and THEN checks whether that card
/// is a cost≤13 Hasunosora member to steal its 登場 ability. The cost prompt is
/// correctly unfiltered (the printed cost says 「手札を1枚」), so the bot may
/// legally discard a live card or an off-group member — but the flat end-state
/// evaluator cannot see the gained ability, so it keeps the qualifying member
/// and wastes the activation. Measured: 2 of 4 thefts in 10 BP08 games failed
/// this way. Rewarding a card that actually passes the printed gate makes the
/// paid cost realise its payoff.
pub(crate) fn cost_condition_bonus(gs: &GameState, action: &Action) -> f64 {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ON.get_or_init(|| super::variant::env_flag("V15_COST_COND_BONUS")) {
        return 0.0;
    }
    let Some(cond) = gs
        .ability_queue
        .current_entry()
        .and_then(|e| e.ability.effect.as_ref())
        .and_then(|e| e.condition.as_ref())
    else {
        return 0.0;
    };
    let Some(common) = cond.common() else {
        return 0.0;
    };
    if common.source.as_deref() != Some("preceding_moved")
        || (common.group_names.is_none()
            && common.cost_limit.is_none()
            && common.card_type.is_none())
    {
        return 0.0;
    }
    let Some(cid) = action.parameters.as_ref().and_then(|p| p.card_id) else {
        return 0.0;
    };
    let Some(card) = gs.card_database.get_card(cid) else {
        return 0.0;
    };
    let type_ok = common.card_type.as_ref().is_none_or(|t| match t.as_str() {
        "member_card" => card.is_member(),
        "live_card" => card.is_live(),
        "energy_card" => card.is_energy(),
        _ => true,
    });
    let group_ok = common.group_names.as_ref().is_none_or(|groups| {
        groups.iter().any(|g| {
            crate::ability::util::card_matches_group_str(&gs.card_database, cid, Some(g))
        })
    });
    let cost_ok = common.cost_limit.is_none_or(|lim| {
        let v = i32::from(card.cost.unwrap_or(0));
        let l = i32::from(lim);
        match common
            .cost_limit_operator
            .unwrap_or(crate::core::card::condition::Operator::Lte)
        {
            crate::core::card::condition::Operator::Lte => v <= l,
            crate::core::card::condition::Operator::Lt => v < l,
            crate::core::card::condition::Operator::Gte => v >= l,
            crate::core::card::condition::Operator::Gt => v > l,
            crate::core::card::condition::Operator::Eq => v == l,
        }
    });
    if type_ok && group_ok && cost_ok {
        0.4
    } else {
        0.0
    }
}

/// `V15_THEFT_TARGET_QUALITY=1` (default OFF): when resolving an ability that
/// steals another card's 登場 (`GainAbilityFromSource`), rank the steal-target
/// options by the PARSED quality of that card's own ability instead of deck
/// order. The V15VAL/game-reader trace showed bp8-004's theft selecting
/// `bp8-005-R`, whose 登場 is a `cannot_play` restriction plus a self-bounce —
/// the flat evaluator cannot tell it from a +2-energy 登場. Only positive
/// effects (energy/score/draw/gain-ability) earn the tiebreak credit.
fn effect_gains_from_source(e: &crate::card::AbilityEffect) -> bool {
    use crate::ability::enums::ActionType as A;
    fn walk(e: &crate::card::AbilityEffect, depth: u8) -> bool {
        if depth > 4 {
            return false;
        }
        if matches!(e.action, A::GainAbilityFromSource | A::GainAbility) {
            return true;
        }
        if let Some(steps) = &e.effect_steps {
            if steps.iter().any(|s| walk(s, depth + 1)) {
                return true;
            }
        }
        if let Some(c) = &e.compound {
            for x in [
                &c.look_action, &c.select_action, &c.primary_effect,
                &c.followup_action, &c.optional_action, &c.conditional_action,
            ] {
                if let Some(x) = x {
                    if walk(x, depth + 1) {
                        return true;
                    }
                }
            }
            if let Some(acts) = &c.actions {
                if acts.iter().any(|x| walk(x, depth + 1)) {
                    return true;
                }
            }
        }
        false
    }
    walk(e, 0)
}

pub(crate) fn theft_target_quality_bonus(gs: &GameState, action: &Action) -> f64 {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ON.get_or_init(|| super::variant::env_flag("V15_THEFT_TARGET_QUALITY")) {
        return 0.0;
    }
    static W: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    let w = *W.get_or_init(|| super::variant::env_f64("V15_THEFT_TARGET_W", 0.02, 0.0, 1.0));

    let current = gs
        .ability_queue
        .current_entry()
        .and_then(|e| e.ability.effect.as_deref());
    if super::variant::env_flag("V15_THEFT_DEBUG") {
        eprintln!("THEFTDBG current={:?} acts={}",
                  current.map(|e| &e.action),
                  gs.ability_queue.current_entry().is_some());
    }
    let steals = current.is_some_and(effect_gains_from_source);
    if !steals {
        return 0.0;
    }
    let Some(cid) = action.parameters.as_ref().and_then(|p| p.card_id) else {
        return 0.0;
    };
    let Some(card) = gs.card_database.get_card(cid) else {
        return 0.0;
    };
    let mut best = 0.0f64;
    for ar in &card.abilities {
        ar.with_ability(|a| {
            let q = main_dag::gained_ability_quality(&a.full_text);
            if q > best {
                best = q;
            }
        });
    }
    if super::variant::env_flag("V15_THEFT_DEBUG") {
        eprintln!("THEFTQ cid={cid} q={best:.1} bonus={:.4}", w * best.min(3.0));
    }
    w * best.min(3.0)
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
        let val = eval_performance_state(&sim, me, db)
            + cost_condition_bonus(gs, &actions[idx])
            + theft_target_quality_bonus(gs, &actions[idx]);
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
        let bonus = cost_condition_bonus(gs, &actions[idx])
            + theft_target_quality_bonus(gs, &actions[idx]);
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

        let scored = val + bonus;
        if scored > best_val {
            best_val = scored;
            best_idx = idx;
        }
    }

    actions[best_idx].clone()
}
