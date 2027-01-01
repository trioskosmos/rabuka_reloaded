//! Exact Check-DP Choice Evaluator for `Performance` / `LiveStart` choice prompts.
//!
//! Evaluates `ChoiceDecision`, `ChoiceSelect`, `ChoiceOption`, `ChoicePosition`,
//! and `ChoiceSkip` prompts during `LiveStart` / `Performance` by cloning the
//! state, executing each distinct legal choice through the engine, and scoring
//! the post-choice check with the exact hypergeometric DP + 18-state Bellman table.

use crate::bot::strategy_common::Acc;
use crate::bot::v8_model::{self, RngGuard};
use crate::card::{CardDatabase, CardType};
use crate::game_setup::{self, Action, ActionType};
use crate::game_state::{GameState, Phase};

use super::{belief, live_solver, macro_dp::MacroValueTable, main_dag};

/// Score Performance/LiveStart candidates on the post-choice state BEFORE
/// `settle_single_player_state` advances the clone through yell →
/// LiveVictoryDetermination → next-turn Main. The settled clone has every
/// transient live-end effect (heart conversion / gain, blade gain, need
/// rewrite, score modifier) erased or replaced by one fair-shuffled realized
/// yell, so conversion-style choices tie-break to the first candidate
/// (measured on `PL!HS-bp5-021-L`: both targets scored val=1.0361 and the
/// bot converted an already-all-pink member, gain 0, over a gain-+2-pink
/// member; in 100 mirror audits 35% of conversion picks were suboptimal,
/// 30/161 choosing a zero-gain target).
///
/// DEFAULT ON (shipped 2026-12-10): paired A/B `v15 vs v8` pooled
/// **+91/−53 discordant** across the mira decks (`ZF7R6`, `D5V7A`), core
/// decks (`aqours_cup`, `hasunosora_cup`, `5CP3Z idou`), holdout seed 23
/// and a randomly drawn deck (`9Q6T2`), zero speed cost; conversion
/// suboptimality in traces dropped 56 → 16 of 162. `V15_OLD_PERF_SETTLE=1`
/// restores the legacy settle-through-everything execution.
fn perf_no_overshoot() -> bool {
    !super::variant::env_once!(bool, super::variant::env_flag("V15_OLD_PERF_SETTLE"))
}

fn proj_need() -> bool {
    super::variant::env_once!(bool, super::variant::env_flag("V15_PROJ_NEED"))
}

/// Execute one candidate on a speculative clone. With `no_overshoot`, run the
/// action and drain queued auto abilities but do NOT advance automatic
/// phases, so transient LiveStart effects are still on the board when the
/// evaluator reads it. Without it, the legacy settle-through-everything path.
fn exec_candidate(
    sim: &mut GameState,
    action: &Action,
    me: u8,
    no_overshoot: bool,
) -> Result<(), String> {
    if !no_overshoot {
        return crate::bin_common::execute_and_settle(sim, action);
    }
    let res = game_setup::execute_action(sim, action);
    if res.is_ok() {
        let pid = sim.seat_player(me).id.clone();
        for _ in 0..4 {
            if sim.has_pending_choice() {
                break;
            }
            let before = sim.ability_queue.len();
            sim.process_pending_auto_abilities(&pid);
            if sim.ability_queue.len() == before {
                break;
            }
        }
    }
    res
}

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

/// A pay-or-discard LiveStart prompt (e.g. `PL!SP-pb1-001` 「E E 支払わないかぎり、
/// 自分の手札を2枚控え室に置く」) leaves a *forced* hand-discard SelectCard pending
/// on the declining branch. `eval_performance_state` only sees the energy the
/// bot kept, so declining always wins by exactly the energy saved and the bot
/// throws away Lives to avoid paying. Price the cheapest legal discards a
/// rational player would make so the two branches are compared on equal terms.
fn forced_hand_discard_cost(sim: &GameState, me: u8, db: &CardDatabase) -> f64 {
    use crate::ability::enums::ZoneId;
    use crate::ability::types::Choice;
    let Some(Choice::SelectCard {
        zone,
        count,
        allow_skip,
        ..
    }) = sim.get_pending_choice()
    else {
        return 0.0;
    };
    if *allow_skip || *count == 0 || ZoneId::from_str(zone) != Some(ZoneId::Hand) {
        return 0.0;
    }
    let mut values: Vec<f64> = sim
        .seat_player(me)
        .hand
        .cards
        .iter()
        .filter_map(|&cid| db.get_card(cid))
        .map(|c| match c.card_type {
            CardType::Live => 0.06,
            CardType::Energy => 0.02,
            CardType::Member => {
                0.015 + 0.0005 * f64::from(c.cost.unwrap_or(0))
                    + if c.ability.trim().is_empty() { 0.0 } else { 0.01 }
            }
        })
        .collect();
    values.sort_unstable_by(|a, b| a.total_cmp(b));
    values.into_iter().take(*count).sum()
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

    let live_ids: Vec<i16> = p
        .live_card_zone
        .cards
        .iter()
        .copied()
        .filter(|&cid| db.get_card(cid).is_some_and(|c| c.card_type == CardType::Live))
        .collect();
    // `V15_PERF_SAT_CAP=1`: past the point where the stage pool already
    // covers every set live's summed need, extra supply hearts cannot
    // change the check outcome, but `board_adv` kept rewarding them — the
    // bot paid real hand discards for hearts it did not need (perf-lvd
    // game reads: guaranteed-pass discards 9Q dec46/58/80). Cap each
    // side's supply at its own summed need before computing advantage.
    let sat_cap = super::variant::env_once!(bool, super::variant::env_flag("V15_PERF_SAT_CAP"));
    let capped_supply = |who: u8, ids: &[i16]| -> f64 {
        let s = v8_model::supply_hearts(sim, who, db) as f64;
        if sat_cap && !ids.is_empty() {
            let mut need_tot = 0i32;
            for &cid in ids {
                let one = v8_model::life_need(sim, cid);
                for c in 0..=7usize {
                    need_tot += i32::from(one[c].max(0));
                }
            }
            if need_tot > 0 {
                return s.min(need_tot as f64);
            }
        }
        s
    };
    let opp_live_ids: Vec<i16> = opp
        .live_card_zone
        .cards
        .iter()
        .copied()
        .filter(|&cid| db.get_card(cid).is_some_and(|c| c.card_type == CardType::Live))
        .collect();
    let my_power = capped_supply(me, &live_ids)
        + 0.75 * v8_model::active_blades(sim, me, db) as f64;
    let opp_power = capped_supply(1 - me, &opp_live_ids)
        + 0.75 * v8_model::active_blades(sim, 1 - me, db) as f64;
    let board_adv = ((my_power - opp_power) / 24.0).clamp(-0.20, 0.20);
    let table = MacroValueTable::for_board_advantage(board_adv);

    let live_zone_score = |st: &GameState| -> i32 {
        let mut s_tot = 0i32;
        for &cid in &live_ids {
            if let Some(card) = db.get_card(cid) {
                let set_score = st.mods.get_score_set_modifier(cid);
                let additive = st.mods.get_score_modifier(cid) - set_score;
                let s = if set_score != 0 {
                    i32::from(crate::constants::overridden_stat(set_score, additive))
                } else {
                    i32::from(crate::constants::effective_stat(card.get_score(), additive))
                };
                s_tot += s;
            }
        }
        s_tot
    };

    let macro_val = if live_ids.is_empty() {
        table.value(my_succ, opp_succ, p.is_first_attacker)
    } else if sim.current_phase == crate::game_state::Phase::LiveVictoryDetermination {
        // When resolving the LAST `LiveStart`/`Performance` choice,
        // `execute_and_settle` auto-advances `sim` into `LiveVictoryDetermination`.
        // Include `live_zone_score` so +1/+2 score buffs on the final LiveStart
        // choice (e.g. `SUKI` picking a 6-blade member) are never blind-tied!
        let total_score = live_zone_score(sim);
        let opp_score: i32 = opp
            .live_card_zone
            .cards
            .iter()
            .filter_map(|&cid| {
                let card = db.get_card(cid)?;
                if card.card_type != CardType::Live {
                    return None;
                }
                let set_score = sim.mods.get_score_set_modifier(cid);
                let additive = sim.mods.get_score_modifier(cid) - set_score;
                Some(if set_score != 0 {
                    i32::from(crate::constants::overridden_stat(set_score, additive))
                } else {
                    i32::from(crate::constants::effective_stat(card.get_score(), additive))
                })
            })
            .sum();
        // Exact determination outcome for the VISIBLE state. At LVD the yell has
        // already happened and hearts are public, so each side's pass/fail is
        // decidable from the board without the performance snapshots the search
        // clone deliberately drops (`main_dag::clone_for_search`: "no evaluator
        // reads them" - and they carry hidden yell/deck information a fair root
        // must not expose). Re-entering `execute_live_victory_determination` on
        // the clone therefore fails both lives (measured: snap_totals=[] while
        // the real game logs 6/7/8), so the outcome is computed here instead.
        // The winner rule mirrors `TurnEngine::determine_winners`: a lone passer
        // wins, both passing compare scores (tie -> both win), neither -> none.
        let side_need = |who: u8| -> Acc {
            let pl = sim.seat_player(who);
            let mut need: Acc = [0i16; 11];
            for &cid in &pl.live_card_zone.cards {
                if db.get_card(cid).is_some_and(|c| c.card_type == CardType::Live) {
                    let one = v8_model::life_need(sim, cid);
                    for (dst, src) in need.iter_mut().zip(one.iter()) {
                        *dst = dst.saturating_add(*src);
                    }
                }
            }
            need
        };
        let me_passes = !live_ids.is_empty()
            && v8_model::feasible(&v8_model::board_pool(sim, me, db), &side_need(me));
        let opp_passes = !opp_live_ids.is_empty()
            && v8_model::feasible(&v8_model::board_pool(sim, 1 - me, db), &side_need(1 - me));
        let (me_won, opp_won) = match (me_passes, opp_passes) {
            (false, false) => (false, false),
            (true, false) => (true, false),
            (false, true) => (false, true),
            (true, true) if total_score > opp_score => (true, false),
            (true, true) if opp_score > total_score => (false, true),
            (true, true) => (true, true),
        };
        log::debug!(
            "choice_eval lvd_outcome t{} me{} my_succ={} opp_succ={} total_score={} opp_score={} me_pass={} opp_pass={} me_won={} opp_won={} live_zone={:?} opp_live_zone={:?}",
            sim.turn_number, me, my_succ, opp_succ, total_score, opp_score,
            me_passes, opp_passes, me_won, opp_won,
            p.live_card_zone.cards, opp.live_card_zone.cards
        );
        table.value(
            my_succ + usize::from(me_won),
            opp_succ + usize::from(opp_won),
            p.is_first_attacker,
        ) + 0.008 * f64::from(total_score)
    } else {
        let board = v8_model::board_pool(sim, me, db);
        let mut need: Acc = [0i16; 11];
        for &cid in &live_ids {
            let one = v8_model::life_need(sim, cid);
            for (dst, src) in need.iter_mut().zip(one.iter()) {
                *dst = dst.saturating_add(*src);
            }
        }
        let total_score = live_zone_score(sim);
        let blades = v8_model::active_blades(sim, me, db);
        let score_dist = live_solver::yell_score_distribution(sim, me, db, total_score, blades);
        let p_pass = live_solver::exact_pass_probability_with_refresh(
            sim, me, db, &board, &need, blades,
        );
        let opp_model = belief::build_calibrated_opp_model(sim, me, db);
        let base_ev = table.expected_check_value_dist(
            p_pass,
            &score_dist,
            my_succ,
            p.is_first_attacker,
            &opp_model,
        );
        // `opp_model.score_dist` saturates at `SCORE_SLOTS` (7+): on 2-live /
        // 3-live turns where `total_score >= 8`, a +1/+2 score buff (e.g.
        // `SUKI for you, DREAM for you!` picking a 6-blade member over a 3-blade
        // member) otherwise ties to 16 decimal places and picks index 0 blindly.
        let score_tiebreak = 0.008 * f64::from(total_score) * p_pass.max(0.05)
            + 0.002 * p_pass
            + 0.0005 * f64::from(blades);
        // `V15_PERF_COVER_TIE=1`: when p_pass/score/blades saturate equal,
        // strict-`>` kept the first offered candidate — including
        // conversion targets that gain zero needed hearts while a
        // covering target sat later in the list (perf-lvd reads: gain-0
        // picks with a +2-cover alternative offered). Break ties by
        // covered need (same quantity the fast-proj path prices).
        let cover_tiebreak =
            if super::variant::env_once!(bool, super::variant::env_flag("V15_PERF_COVER_TIE")) {
                let mut covered = 0i64;
                for c in 1..=7usize {
                    covered += i64::from(board[c].max(0)).min(i64::from(need[c].max(0)));
                }
                0.0005 * covered as f64
            } else {
                0.0
            };
        base_ev + score_tiebreak + cover_tiebreak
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
    // `V15_PERF_ENERGY_FREE=1`: energy paid during Performance/LiveStart
    // reactivates at the next Active phase, so its opportunity cost inside
    // Performance choices is ~0; pricing active energy at 0.015/card made
    // the bot decline free +2-blade payoffs (measured ZF paid 7/12
    // condition-met prompts, chained/perf game reads).
    let energy_val = p.energy_zone.active_count() as f64
        * if super::variant::env_once!(bool, super::variant::env_flag("V15_PERF_ENERGY_FREE")) {
            0.0
        } else {
            0.015
        };
    let opp_blades_pen = v8_model::active_blades(sim, 1 - me, db) as f64 * 0.015;
    // During LiveVictoryDetermination (choosing which passed Live to lock
    // permanently into `success_live_card_zone` vs send to `waitroom` for
    // recovery/refresh), prefer locking lower-score Lives and keeping
    // higher-score closers in the waitroom/deck cycle.
    // Gated OFF via `V15_MULTI_PERF_CHOICE=1` (2000g paired A/B: -6 net, 1.11x slower).
    let waitroom_live_tiebreak = if sim.current_phase == Phase::LiveVictoryDetermination
        && super::variant::env_once!(bool, super::variant::env_flag("V15_MULTI_PERF_CHOICE"))
    {
        p.waitroom
            .cards
            .iter()
            .filter_map(|cid| db.get_card(*cid))
            .filter(|c| c.card_type == CardType::Live)
            .map(|c| 0.002 * f64::from(c.get_score().max(0)))
            .sum::<f64>()
    } else {
        0.0
    };
    macro_val + hand_val + energy_val - opp_blades_pen + waitroom_live_tiebreak
}

pub fn choose_choice_action(gs: &GameState, actions: &[Action], me: u8) -> Action {
    choose_choice_action_inner(gs, actions, me, 0)
}

/// `V15_PROJ_NEED=1` Stage-target picker for the fast projection chooser:
/// clone-execute each candidate WITHOUT settling past the live check and
/// score by post-effect heart coverage of the live zone's summed need
/// (`Σ min(pool, need)`), then blades. This sees heart-type conversion
/// (`PL!HS-bp5-021-L` ab#0), where the zero-clone heuristic
/// (active + blades*20 + total hearts) cannot distinguish a gain-0 target
/// from a gain-+2-pink target. Returns `None` (caller keeps the heuristic)
/// unless every candidate targets a member of `me`'s own stage.
fn proj_stage_need_pick(
    gs: &GameState,
    actions: &[Action],
    me: u8,
    db: &CardDatabase,
) -> Option<usize> {
    let my_stage = &gs.seat_player(me).stage.stage;
    let mut cand_idx: Vec<usize> = Vec::new();
    for (i, a) in actions.iter().enumerate() {
        if a.action_type != ActionType::ChoiceSelect {
            continue;
        }
        let p = a.parameters.as_ref()?;
        if p.disabled == Some(true) {
            continue;
        }
        let cid = p.card_id?;
        if !my_stage.contains(&cid) {
            return None;
        }
        cand_idx.push(i);
    }
    if cand_idx.len() <= 1 {
        return None;
    }
    let mut need: Acc = [0; 11];
    for &cid in &gs.seat_player(me).live_card_zone.cards {
        if db.get_card(cid).is_some_and(|c| c.card_type == CardType::Live) {
            let one = v8_model::life_need(gs, cid);
            for (dst, src) in need.iter_mut().zip(one.iter()) {
                *dst = dst.saturating_add(*src);
            }
        }
    }
    let _rng = RngGuard::new();
    let mut best: Option<(usize, f64)> = None;
    for &i in &cand_idx {
        let mut sim = main_dag::take_pooled_sim(gs);
        let ok = exec_candidate(&mut sim, &actions[i], me, true).is_ok();
        let sc = if ok {
            let pool = v8_model::board_pool(&sim, me, db);
            let covered: i32 = (1..=6)
                .map(|c| pool[c].min(need[c]).max(0) as i32)
                .sum();
            let pool_sum: i32 = (1..=6).map(|c| pool[c].max(0) as i32).sum();
            let blades = v8_model::active_blades(&sim, me, db);
            covered as f64 * 100.0 + blades as f64 * 20.0 + pool_sum as f64
        } else {
            f64::NEG_INFINITY
        };
        let cid = actions[i].parameters.as_ref().and_then(|p| p.card_id);
        log::debug!(
            "choice_eval proj_stage_need t{} me{} cand_idx={} card_id={:?} exec_ok={} sc={:.1}",
            gs.turn_number, me, i, cid, ok, sc
        );
        main_dag::recycle_sim(sim);
        if best.is_none_or(|(_, bs)| sc > bs) {
            best = Some((i, sc));
        }
    }
    best.map(|(i, _)| i)
}

/// Fast choice evaluator specifically for inner `proj::sim` speculative
/// projections (`live_solver.rs`).
///
/// `proj::sim` only needs post-`LiveStart` `(board_hearts, active_blades,
/// live_need, live_score)` before running its own exact hypergeometric DP once.
/// Running full `eval_performance_state` (6× `sim_clone` + 6× hypergeometric DP)
/// inside `proj::sim` accounted for ~50% of total `v18` runtime on `LiveStart`-
/// heavy decks (`aqours_cup`). This fast path answers `ZoneId::Stage` / `ZoneId::Hand`
/// prompts in O(1) with 0 clones, and scores modal/ordering prompts using pooled
/// `take_pooled_sim` + O(1) board/score math (no inner DP).
/// `V15_OLD_PROJ_CHOICE=1` restores full `choose_choice_action_1step`.
pub fn choose_choice_action_fast_proj(gs: &GameState, actions: &[Action], me: u8) -> Action {
    // Speculative evaluation runs engine actions on pooled clones; mark the
    // whole search scope quiet so `execute_action` skips the Rule 12-1
    // boundary hash and the trace hooks never record a simulation op.
    let _quiet = crate::core::runtime_flags::SearchQuietGuard::enter();
    if actions.len() <= 1 {
        return actions.first().cloned().unwrap_or(Action {
            description: "pass".into(),
            description_ja: None,
            action_type: ActionType::Pass,
            parameters: None,
            selected: None,
        });
    }
    if super::variant::env_once!(bool, super::variant::env_flag("V15_OLD_PROJ_CHOICE")) {
        return choose_choice_action_inner(gs, actions, me, 1);
    }

    let db = &gs.card_database;
    // O(1) zero-clone fast paths for Stage target & Hand discard LiveStart prompts.
    if let Some(crate::ability::types::Choice::SelectCard { zone, .. }) = gs.get_pending_choice() {
        use crate::ability::enums::ZoneId;
        match ZoneId::from_str(zone) {
            Some(ZoneId::Stage) => {
                if proj_need() {
                    if let Some(i) = proj_stage_need_pick(gs, actions, me, db) {
                        return actions[i].clone();
                    }
                }
                let mut best_i: Option<usize> = None;
                let mut best_sc = i32::MIN;
                for (i, a) in actions.iter().enumerate() {
                    if a.action_type != ActionType::ChoiceSelect {
                        continue;
                    }
                    let Some(p) = a.parameters.as_ref() else {
                        continue;
                    };
                    if p.disabled == Some(true) {
                        continue;
                    }
                    let Some(cid) = p.card_id else { continue };
                    let active = gs.mods.get_orientation_modifier(cid) != Some("wait");
                    let blades = db
                        .get_card(cid)
                        .map(|c| {
                            i32::from(crate::constants::effective_stat(
                                c.blade,
                                gs.mods.get_blade_modifier(cid),
                            ))
                        })
                        .unwrap_or(0);
                    let hearts = db
                        .get_card(cid)
                        .and_then(|c| c.base_heart.as_ref())
                        .map(|h| h.hearts.values().map(|&v| i32::from(v)).sum::<i32>())
                        .unwrap_or(0);
                    let sc = if active { 1000 } else { 0 } + blades * 20 + hearts;
                    if sc > best_sc {
                        best_sc = sc;
                        best_i = Some(i);
                    }
                }
                if let Some(i) = best_i {
                    return actions[i].clone();
                }
            }
            Some(ZoneId::Hand) => {
                let skip_i = actions
                    .iter()
                    .position(|a| a.action_type == ActionType::ChoiceSkip);
                let mut best_i: Option<usize> = None;
                let mut best_keep = i32::MAX;
                for (i, a) in actions.iter().enumerate() {
                    if a.action_type != ActionType::ChoiceSelect {
                        continue;
                    }
                    let Some(p) = a.parameters.as_ref() else {
                        continue;
                    };
                    if p.disabled == Some(true) {
                        continue;
                    }
                    let Some(cid) = p.card_id else { continue };
                    let keep = match db.get_card(cid) {
                        Some(c) if c.card_type == CardType::Live => {
                            100 + i32::from(c.get_score().max(0))
                        }
                        Some(c) if c.card_type == CardType::Member => {
                            i32::from(c.cost.unwrap_or(0))
                        }
                        _ => 50,
                    };
                    if keep < best_keep {
                        best_keep = keep;
                        best_i = Some(i);
                    }
                }
                // Don't discard a Live card if skipping is legal.
                if best_keep >= 100 {
                    if let Some(si) = skip_i {
                        return actions[si].clone();
                    }
                }
                if let Some(i) = best_i {
                    return actions[i].clone();
                }
                if let Some(si) = skip_i {
                    return actions[si].clone();
                }
            }
            _ => {}
        }
    }

    // Modal / ability-ordering / recovery fallback: pooled clone + O(1) board/score eval.
    let _rng = RngGuard::new();
    let cand_cap = 4usize;
    let candidates = main_dag::dedup_action_indices_capped(actions, cand_cap);
    if candidates.len() <= 1 {
        return actions[candidates.first().copied().unwrap_or(0)].clone();
    }

    let mut best_idx = candidates[0];
    let mut best_val = f64::NEG_INFINITY;
    for &idx in &candidates {
        let mut sim = main_dag::take_pooled_sim(gs);
        // Execute-only (like every other proj-internal execution): passing
        // `proj_need()` here forced full phase settlement per candidate
        // whenever the need-coverage flag was off (the default).
        let _ = exec_candidate(&mut sim, &actions[idx], me, perf_no_overshoot());
        let p = sim.seat_player(me);
        let hearts = v8_model::supply_hearts(&sim, me, db) as f64;
        let blades = v8_model::active_blades(&sim, me, db) as f64;
        let opp_blades = v8_model::active_blades(&sim, 1 - me, db) as f64;
        let mut live_score = 0.0f64;
        let mut need_sum = 0.0f64;
        let mut need_acc: Acc = [0; 11];
        for &cid in &p.live_card_zone.cards {
            if let Some(c) = db.get_card(cid) {
                if c.card_type == CardType::Live {
                    let set_score = sim.mods.get_score_set_modifier(cid);
                    let additive = sim.mods.get_score_modifier(cid) - set_score;
                    let s = if set_score != 0 {
                        i32::from(crate::constants::overridden_stat(set_score, additive))
                    } else {
                        i32::from(crate::constants::effective_stat(c.get_score(), additive))
                    };
                    live_score += f64::from(s.max(0));
                    let need = v8_model::life_need(&sim, cid);
                    need_sum += need.iter().map(|&x| f64::from(x.max(0))).sum::<f64>();
                    for (dst, src) in need_acc.iter_mut().zip(need.iter()) {
                        *dst = dst.saturating_add(*src);
                    }
                }
            }
        }
        // `V15_PROJ_NEED=1`: with the no-overshoot execution the clone still
        // holds the live zone, so per-colour coverage of the (possibly just
        // rewritten) need is visible — e.g. Bloom's mono-colour rewrite
        // (`PL!HS-bp2-019-L`) ties on every total-count term.
        let covered_bonus = if proj_need() {
            let pool = v8_model::board_pool(&sim, me, db);
            let covered: i32 = (1..=6).map(|c| pool[c].min(need_acc[c]).max(0) as i32).sum();
            log::debug!(
                "choice_eval proj_modal_need t{} me{} cand_idx={} covered={} need_sum={:.1}",
                gs.turn_number, me, idx, covered, need_sum
            );
            covered as f64 * 1.5
        } else {
            0.0
        };
        let val = hearts
            + 0.72 * blades
            + 2.5 * live_score
            - 0.5 * need_sum
            + covered_bonus
            + 0.15 * (p.hand.cards.len() as f64)
            + 0.15 * (p.energy_zone.active_count() as f64)
            - 0.5 * opp_blades;
        main_dag::recycle_sim(sim);
        if val > best_val + 1e-9 {
            best_val = val;
            best_idx = idx;
        }
    }
    actions[best_idx].clone()
}

/// Fast 1-step choice evaluator for inner `proj::sim` speculative projections
/// (avoids multiplying leaf-projection work while real Performance / LiveStart
/// decisions use full multi-step [`choose_choice_action`]).
pub fn choose_choice_action_1step(gs: &GameState, actions: &[Action], me: u8) -> Action {
    choose_choice_action_inner(gs, actions, me, 1)
}

/// Any-number (`count == 0`) `SelectCard` prompts are ONE logical decision:
/// the chain re-prompts after every answer and the payoff is granted only
/// when it ends. A per-card candidate is therefore priced as pure cost (the
/// energy paid / hand card lost) with none of the reward, so the chooser
/// always answers "Done". Measured on `PL!SP-bp5-025-L` (常夏☆サンシャイン:
/// pay any number of energy, +1 score per four paid): with 8 energy available
/// and the +2 score deciding the live, the bot declined every prompt.
///
/// Return the whole chain answered in one selection for every possible k
/// (2..=n, as merged multi-card actions) so the evaluator can price each
/// complete outcome and pick the best k - not just "all" (which is wrong for
/// a discard) or "none". `k = 1` is already covered by the single-card
/// candidates. Empty when the prompt is not any-number.
fn any_number_candidates(gs: &GameState, actions: &[Action]) -> Vec<Action> {
    if !matches!(
        gs.get_pending_choice(),
        Some(crate::ability::types::Choice::SelectCard { count: 0, .. })
    ) {
        return Vec::new();
    }
    let mut base: Option<Action> = None;
    let mut all: Option<smallvec::SmallVec<[usize; 2]>> = None;
    for a in actions {
        if a.action_type != ActionType::ChoiceSelect {
            continue;
        }
        let Some(p) = a.parameters.as_ref() else {
            continue;
        };
        if p.disabled == Some(true) {
            continue;
        }
        let Some(idxs) = p.card_indices.as_ref() else {
            continue;
        };
        if idxs.is_empty() {
            continue;
        }
        match all.as_mut() {
            Some(acc) => acc.extend(idxs.iter().copied()),
            None => {
                all = Some(idxs.clone());
                base = Some(a.clone());
            }
        }
    }
    let (mut all, Some(base)) = (all.unwrap_or_default(), base) else {
        return Vec::new();
    };
    all.sort_unstable();
    all.dedup();
    let mut out = Vec::new();
    // Always include the full chain (k = n): it is the only answer that is
    // guaranteed to CLOSE the chain, and the payoff is granted only when the
    // chain closes. Paying 4 of 8 energy leaves a re-prompt, so the k=4
    // candidate is priced without the score it would eventually buy.
    // Intermediate k values are capped so a huge hand cannot multiply clones.
    let mut ks: Vec<usize> = (2..=all.len().min(6)).collect();
    if all.len() > 1 && all.len() > 6 {
        ks.push(all.len());
    }
    for k in ks {
        let mut a = base.clone();
        if let Some(p) = a.parameters.as_mut() {
            p.card_indices = Some(all[..k].iter().copied().collect());
        }
        out.push(a);
    }
    out
}

/// Any-number chains re-prompt after every selection and grant their payoff
/// only when the chain ends, so a candidate that selects k < n cards leaves
/// the chain OPEN: the evaluator would price it as pure cost (the payoff has
/// not been granted yet) while "Done" is priced WITH the payoff - an
/// apples-to-oranges comparison that made the bot overpay (measured on
/// `PL!SP-bp5-025-L`: 2-3 energy paid from a 3-energy pool where no
/// four-energy block was complete). Close the chain on the clone after the
/// candidate so every candidate is priced as a complete "take exactly this,
/// then stop" strategy. Only answers the SAME any-number prompt; a different
/// prompt triggered by the selection is left for the normal evaluation.
fn close_any_number_chain(sim: &mut GameState, me: u8) {
    for _ in 0..20 {
        let Some(choice) = sim.get_pending_choice() else {
            break;
        };
        if !matches!(
            choice,
            crate::ability::types::Choice::SelectCard { count: 0, .. }
        ) {
            break;
        }
        let next_acts = game_setup::generate_possible_actions(sim);
        let selectable = |a: &Action| -> Option<smallvec::SmallVec<[usize; 2]>> {
            if a.action_type != ActionType::ChoiceSelect {
                return None;
            }
            let p = a.parameters.as_ref()?;
            if p.disabled == Some(true) {
                return None;
            }
            p.card_indices.clone()
        };
        // Prefer Done so the candidate means "take this selection, then stop";
        // a mandatory chain (no skip offered) takes one card at a time instead.
        let chosen = next_acts
            .iter()
            .find(|a| selectable(a).is_some_and(|i| i.is_empty()))
            .or_else(|| {
                next_acts
                    .iter()
                    .find(|a| selectable(a).is_some_and(|i| !i.is_empty()))
            })
            .cloned();
        let Some(chosen) = chosen else {
            break;
        };
        if exec_candidate(sim, &chosen, me, perf_no_overshoot()).is_err() {
            break;
        }
    }
}

fn choose_choice_action_inner(gs: &GameState, actions: &[Action], me: u8, depth: u8) -> Action {
    let _quiet = crate::core::runtime_flags::SearchQuietGuard::enter();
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
    let multi_step =
        super::variant::env_once!(bool, super::variant::env_flag("V15_MULTI_PERF_CHOICE"));
    // `V15_LVD_CHAIN=1`: scoped chaining for skippable SelectCard prompts
    // in LiveVictoryDetermination (Honoka dig class). 1-step pricing
    // charges the discard and sees none of the looked-at payoff, so the
    // dig was taken only when the 12-candidate cap accidentally dropped
    // ChoiceSkip (chained-cost audit: 0/153 at hand ≤11 vs 23/23 at
    // hand ≥12). Performance-scoped chaining measured neutral-negative
    // before; the LVD scope is the untested, mechanism-proven one.
    let lvd_chain = super::variant::env_once!(bool, super::variant::env_flag("V15_LVD_CHAIN"))
        && gs.current_phase == Phase::LiveVictoryDetermination
        && matches!(
            gs.get_pending_choice(),
            Some(crate::ability::types::Choice::SelectCard {
                allow_skip: true,
                ..
            })
        );
    let do_chain = multi_step || lvd_chain;
    let cand_cap = if depth == 0 { 12 } else { 6 };

    // Modal ChoiceOption prompts carry card_id=None, so (type, card_id, area)
    // collapsed distinct choices into one. Include every decision-bearing field.
    let candidates = main_dag::dedup_action_indices_capped(actions, cand_cap);

    if candidates.len() == 1 {
        return actions[candidates[0]].clone();
    }

    // Any-number prompts get whole-chain candidates for every k: the payoff
    // is only granted when the chain ends (see `any_number_candidates`).
    let any_number_prompt = matches!(
        gs.get_pending_choice(),
        Some(crate::ability::types::Choice::SelectCard { count: 0, .. })
    );
    let mut cand: Vec<Action> = candidates.iter().map(|&i| actions[i].clone()).collect();
    cand.extend(any_number_candidates(gs, actions));

    let mut best_action: Option<Action> = None;
    let mut best_val = f64::NEG_INFINITY;

    for action in &cand {
        // Fair-shuffled root at depth 0: a look/draw choice must not peek at
        // the real deck order. Recursive depths already operate on the fair root.
        let mut sim = if depth == 0 {
            main_dag::make_fair_search_root(gs, me)
        } else {
            main_dag::take_pooled_sim(gs)
        };
        // An unpayable cost option (e.g. 「E E 支払う OR 手札を2枚控え室に置く」
        // with zero active energy) looks identical to a legal option in the
        // action list. The old `let _ = …` discarded the failure and scored the
        // untouched simulation as if the option had worked, so the bot could
        // pick an option that the real engine then refused. Audit_b12 found
        // exactly that shape (1K9K0Q g1 d71).
        if let Err(error) = exec_candidate(&mut sim, action, me, perf_no_overshoot()) {
            log::debug!(
                "choice_eval skip unexecutable candidate t{} me{} act={:?} card_id={:?} err={}",
                gs.turn_number,
                me,
                action.action_type,
                action.parameters.as_ref().and_then(|x| x.card_id),
                error
            );
            main_dag::recycle_sim(sim);
            continue;
        }
        // Resolve chained Performance / LiveStart choices (ability ordering,
        // pay-cost -> target-select, simultaneous LiveStart triggers) before
        // scoring so e.g. heart-conversion / blade-boost resolves BEFORE
        // dependent score-check triggers! Capped at `depth == 0` (linear, no
        // exponential blowup inside `proj::sim`).
        if do_chain && depth == 0 {
            let mut steps = 0u8;
            while steps < 3
                && sim.has_pending_choice()
                && sim.current_phase == gs.current_phase
                && sim.active_player_index() == me
            {
                let next_acts = game_setup::generate_possible_actions(&sim);
                if next_acts.is_empty() {
                    break;
                }
                let next_chosen = if next_acts.len() == 1 {
                    next_acts[0].clone()
                } else {
                    choose_choice_action_inner(&sim, &next_acts, me, 1)
                };
                if exec_candidate(&mut sim, &next_chosen, me, perf_no_overshoot()).is_err() {
                    break;
                }
                steps += 1;
            }
        }
        // Any-number chains: a k-selection is one answer in a chain whose
        // payoff arrives only at the end, so close the chain (see
        // `close_any_number_chain`) to price every candidate as a complete
        // strategy. The LVD payoff itself is priced by the exact winner
        // computation in `eval_performance_state`.
        if any_number_prompt {
            close_any_number_chain(&mut sim, me);
        }
        let val = eval_performance_state(&sim, me, db)
            + cost_condition_bonus(gs, action)
            - forced_hand_discard_cost(&sim, me, db);
        let a = action;
        log::debug!(
            "choice_eval perf_candidate t{} me{} phase={:?} act={:?} card_id={:?} selected={:?} val={:.4} best={:.4}",
            gs.turn_number,
            me,
            gs.current_phase,
            a.action_type,
            a.parameters.as_ref().and_then(|x| x.card_id),
            a.selected,
            val,
            best_val
        );
        if val > best_val {
            best_val = val;
            best_action = Some(action.clone());
        }
        main_dag::recycle_sim(sim);
    }

    // If every candidate failed to execute the real action will fail too, but
    // the caller still needs one; keep the old first-candidate fallback rather
    // than panicking on an empty set.
    best_action.unwrap_or_else(|| actions[candidates[0]].clone())
}

/// Scry / top-of-deck price for one executed candidate: when a `LookedAt`
/// choice grew `me`'s deck (a card was put on top), the known top card's
/// yell icons/draw/score icons are worth real EV that the unordered-deck
/// evaluator cannot see. Shared by the ranked root and the PIMC rollout
/// chooser — the rollout path previously lacked it, so the Kasumi
/// dump-hits failure recurred downstream of the root fix.
fn scry_top_bonus(
    gs: &GameState,
    action: &Action,
    sim: &GameState,
    me: u8,
    db: &CardDatabase,
    is_looked_at_choice: bool,
    base_deck_len: usize,
) -> f64 {
    if !(is_looked_at_choice
        && action.action_type == ActionType::ChoiceSelect
        && sim.seat_player(me).main_deck.cards.len() > base_deck_len)
    {
        return 0.0;
    }
    let cid_opt = action.parameters.as_ref().and_then(|p| {
        p.card_id
            .or_else(|| p.card_index.and_then(|ci| gs.looked_at_cards.get(ci).copied()))
    });
    let Some(card) = cid_opt.and_then(|cid| db.get_card(cid)) else {
        return 0.0;
    };
    let (icons, _) = v8_model::card_yell_icons_fast(card, None);
    let bh_colored: i32 = icons[1..=6].iter().map(|&x| i32::from(x.max(0))).sum();
    let bh_all = i32::from(icons[7].max(0));
    let has_draw = card.blade_heart.as_ref().is_some_and(|m| {
        m.hearts.get(&crate::card::HeartColor::Draw).copied().unwrap_or(0) > 0
    });
    let has_score = card.blade_heart.as_ref().is_some_and(|m| {
        m.hearts.get(&crate::card::HeartColor::Score).copied().unwrap_or(0) > 0
    });
    if bh_colored + bh_all > 0 || has_draw || has_score {
        let b = 0.025 * f64::from(bh_colored + bh_all)
            + if bh_all > 0 { 0.010 } else { 0.0 }
            + if has_score { 0.025 } else { 0.0 }
            + if has_draw { 0.015 } else { 0.0 };
        log::debug!(
            "choice_eval scry_top KEEP t{} me{} card={} bh={} all={} score={} draw={} bonus={:+.4}",
            gs.turn_number, me, card.card_no, bh_colored, bh_all, has_score, has_draw, b
        );
        b
    } else {
        log::debug!(
            "choice_eval scry_top MILL-WHIFF t{} me{} card={} bonus=-0.020",
            gs.turn_number, me, card.card_no
        );
        -0.020
    }
}

/// Rank distinct legal `Phase::Main` choice actions best-first as
/// `(action_idx, score)` using `main_dag::evaluate_end_of_main` + a 1-ply
/// remaining-energy playout on a fair-shuffled search root.
pub fn ranked_main_choice_candidates(
    gs: &GameState,
    actions: &[Action],
    me: u8,
) -> Vec<(usize, f64)> {
    ranked_main_choice_candidates_with(gs, actions, me, 6)
}

/// [`ranked_main_choice_candidates`] with the continuation follow-up budget
/// supplied. `followup_cap` 0 disables the 1-ply playout entirely; the shipped
/// path uses 6. Exposed so a speed arm can trade the playout for wall clock
/// without touching `v15`'s identical search.
pub fn ranked_main_choice_candidates_with(
    gs: &GameState,
    actions: &[Action],
    me: u8,
    followup_cap: usize,
) -> Vec<(usize, f64)> {
    let _quiet = crate::core::runtime_flags::SearchQuietGuard::enter();
    if actions.is_empty() {
        return Vec::new();
    }
    if actions.len() == 1 {
        return vec![(0, 0.0)];
    }

    let _rng = RngGuard::new();
    // Simulation scope: every state below is a pooled clone of a fair root,
    // and determinized decks alias one id across copies, so the conservation
    // probe must stay quiet here (see `zones::SimGuard`). Found by the
    // [HAND_DUP] backtrace: draw_card inside project_live_start duplicating an
    // id in a sim hand.
    let _sim = crate::core::zones::SimGuard::enter();
    let db = &gs.card_database;
    let fair_root = main_dag::make_fair_search_root(gs, me);
    let root_deck = fair_root.seat_player(me).main_deck.cards.clone();
    let root_refreshed = fair_root.seat_player(me).deck_refreshed_this_turn;

    let candidates = main_dag::dedup_action_indices_capped(actions, 12);

    if candidates.len() <= 1 {
        return candidates.into_iter().map(|i| (i, 0.0)).collect();
    }

    let is_looked_at_choice = matches!(
        gs.get_pending_choice(),
        Some(crate::ability::types::Choice::SelectCard { zone, .. })
            if crate::ability::enums::ZoneId::from_str(zone)
                == Some(crate::ability::enums::ZoneId::LookedAt)
    );
    let base_deck_len = fair_root.seat_player(me).main_deck.cards.len();

    let mut out: Vec<(usize, f64)> = Vec::with_capacity(candidates.len());
    for &idx in &candidates {
        let mut sim = main_dag::take_pooled_sim(&fair_root);
        let exec_result = crate::bin_common::execute_and_settle(&mut sim, &actions[idx]);
        if let Err(error) = &exec_result {
            // Same rule as `choose_choice_action_inner`: a candidate that the
            // engine refuses must not win on the strength of its unmodified
            // pre-action board. Logged by the existing `exec=` field below.
            log::debug!(
                "choice_eval skip unexecutable main candidate t{} me{} act={:?} card_id={:?} err={}",
                gs.turn_number,
                me,
                actions[idx].action_type,
                actions[idx].parameters.as_ref().and_then(|x| x.card_id),
                error
            );
            main_dag::recycle_sim(sim);
            continue;
        }
        let hand_after_exec = sim.seat_player(me).hand.cards.len();
        // Scry / top-of-deck evaluation (`ZoneId::LookedAt` -> deck top, rest to
        // waitroom, e.g. 中須かすみ Scry 3): `evaluate_end_of_main` evaluates
        // yell against an unordered deck multiset (and resets to `root_deck`),
        // so placing a guaranteed blade-heart / `[スコア+1]` / `[ドロー]` hit
        // on top of the deck otherwise earns 0 and loses to `ChoiceSkip` dumping
        // everything into waitroom. Price the known top-of-deck card directly.
        let scry_top_bonus = scry_top_bonus(
            gs,
            &actions[idx],
            &sim,
            me,
            db,
            is_looked_at_choice,
            base_deck_len,
        );
        main_dag::settle_main_clone(&mut sim, me);
        let bonus = cost_condition_bonus(gs, &actions[idx]) + scry_top_bonus;
        let mut val =
            main_dag::evaluate_end_of_main(&sim, Some(&root_deck), root_refreshed, me, db);

        // Continuation-aware 1-ply playout: if we still have Main-phase energy
        // left after this choice (e.g. Debut look-top-5 finding a Baton target),
        // evaluate the best affordable immediate follow-up play (up to 6).
        if followup_cap > 0
            && sim.current_phase == Phase::Main
            && !sim.has_pending_choice()
            && sim.seat_player(me).energy_zone.active_count() > 0
        {
            let next_acts = game_setup::generate_possible_actions(&sim);
            let mut next_seen: Vec<(Option<u8>, Option<i16>, Option<u8>)> = Vec::new();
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
            ranked.truncate(followup_cap);
            for (n_i, _) in ranked {
                let mut follow = main_dag::take_pooled_sim(&sim);
                // A refused follow-up must not win on its unmodified board -
                // the same rule the root and the rollout evaluator apply. The
                // old `let _` settled and evaluated the untouched clone, so an
                // action that never happened could raise the candidate's value.
                if let Err(e) =
                    crate::bin_common::execute_and_settle(&mut follow, &next_acts[n_i])
                {
                    log::debug!(
                        "[CHOICE_EVAL] follow-up {} refused ({e}); skipping",
                        next_acts[n_i].action_type
                    );
                    main_dag::recycle_sim(follow);
                    continue;
                }
                main_dag::settle_main_clone(&mut follow, me);
                let f_val = main_dag::evaluate_end_of_main(
                    &follow,
                    Some(&root_deck),
                    root_refreshed,
                    me,
                    db,
                );
                main_dag::recycle_sim(follow);
                if f_val > val {
                    val = f_val;
                }
            }
        }

        let a = &actions[idx];
        let p = a.parameters.as_ref();
        log::debug!(
            "choice_eval main_candidate t{} me{} act={:?} card_id={:?} card_index={:?} exec={:?} hand={} val={:.4} bonus={:.4} total={:.4}",
            gs.turn_number,
            me,
            a.action_type,
            p.and_then(|x| x.card_id),
            p.and_then(|x| x.card_index),
            exec_result.as_ref().err(),
            hand_after_exec,
            val,
            bonus,
            val + bonus
        );
        main_dag::recycle_sim(sim);
        out.push((idx, val + bonus));
    }

    main_dag::recycle_sim(fair_root);
    if out.is_empty() {
        // Nothing executable — the caller still needs a ranking so it does not
        // index into an empty slice. Preserve candidate order.
        return candidates.into_iter().map(|idx| (idx, f64::NEG_INFINITY)).collect();
    }
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out
}

/// Lightweight `Phase::Main` choice evaluator for inside `v18` rollouts:
/// evaluates up to 6 distinct candidates with `evaluate_end_of_main` using
/// pooled clones, skipping the 6× inner follow-up expansion (up to 14× fewer
/// leaf evaluations than `choose_main_choice_action`).
pub fn choose_main_choice_rollout(gs: &GameState, actions: &[Action], me: u8) -> Action {
    let _quiet = crate::core::runtime_flags::SearchQuietGuard::enter();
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

    let candidates = main_dag::dedup_action_indices_capped(actions, 6);
    if candidates.len() <= 1 {
        main_dag::recycle_sim(fair_root);
        return actions[candidates.first().copied().unwrap_or(0)].clone();
    }

    let is_looked_at_choice = matches!(
        gs.get_pending_choice(),
        Some(crate::ability::types::Choice::SelectCard { zone, .. })
            if crate::ability::enums::ZoneId::from_str(zone)
                == Some(crate::ability::enums::ZoneId::LookedAt)
    );
    let base_deck_len = fair_root.seat_player(me).main_deck.cards.len();

    let mut best_idx = candidates[0];
    let mut best_val = f64::NEG_INFINITY;
    for &idx in &candidates {
        let mut sim = main_dag::take_pooled_sim(&fair_root);
        // Same rule as the ranked root: an unexecutable candidate must not
        // win on its unmodified pre-action board.
        if let Err(error) = crate::bin_common::execute_and_settle(&mut sim, &actions[idx]) {
            log::debug!(
                "choice_eval skip unexecutable rollout candidate t{} me{} act={:?} card_id={:?} err={}",
                gs.turn_number,
                me,
                actions[idx].action_type,
                actions[idx].parameters.as_ref().and_then(|x| x.card_id),
                error
            );
            main_dag::recycle_sim(sim);
            continue;
        }
        let scry_bonus = scry_top_bonus(
            gs,
            &actions[idx],
            &sim,
            me,
            db,
            is_looked_at_choice,
            base_deck_len,
        );
        main_dag::settle_main_clone_fast(&mut sim, me);
        let bonus = cost_condition_bonus(gs, &actions[idx]) + scry_bonus;
        let val = main_dag::evaluate_end_of_main(&sim, Some(&root_deck), root_refreshed, me, db)
            + bonus;
        main_dag::recycle_sim(sim);
        if val > best_val {
            best_val = val;
            best_idx = idx;
        }
    }
    main_dag::recycle_sim(fair_root);
    actions[best_idx].clone()
}

/// Top-level `Phase::Main` choice evaluator (`look top N add 1`, `recover from
/// waitroom`, `discard 1`, `select target`, optional yes/no).
///
/// Evaluates each distinct legal choice on a fair-shuffled search clone via
/// `main_dag::evaluate_end_of_main`, so card selection optimizes exact live-check
/// EV + Baton-ladder reachability + heart color match rather than `v8` heuristics.
pub fn choose_main_choice_action(gs: &GameState, actions: &[Action], me: u8) -> Action {
    choose_main_choice_action_with(gs, actions, me, 6)
}

/// [`choose_main_choice_action`] with the continuation follow-up budget
/// supplied (see [`ranked_main_choice_candidates_with`]).
pub fn choose_main_choice_action_with(
    gs: &GameState,
    actions: &[Action],
    me: u8,
    followup_cap: usize,
) -> Action {
    if actions.len() <= 1 {
        return actions.first().cloned().unwrap_or(Action {
            description: "pass".into(),
            description_ja: None,
            action_type: ActionType::Pass,
            parameters: None,
            selected: None,
        });
    }
    let ranked = ranked_main_choice_candidates_with(gs, actions, me, followup_cap);
    actions[ranked.first().map(|r| r.0).unwrap_or(0)].clone()
}
