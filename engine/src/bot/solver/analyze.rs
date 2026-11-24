//! Read-only Stockfish-style position & move evaluation for the web UI.
//!
//! Calls `v15`'s exact evaluators (`main_dag::ranked_main_candidates`,
//! `live_game::ranked_live_portfolios`, `mulligan::best_mulligan_mask`,
//! `macro_dp::MacroValueTable`) without mutating game state or RNG.

use crate::bot::v8_model;
use crate::card::CardDatabase;
use crate::game_setup::{self, Action, ActionType};
use crate::game_state::{GameState, Phase};

use super::live_game;
use super::macro_dp::MacroValueTable;
use super::main_dag;
use super::mulligan;

#[derive(Clone, Debug)]
#[cfg_attr(feature = "serde_support", derive(serde::Serialize))]
pub struct MoveEval {
    pub rank: usize,
    pub label: String,
    pub score: f64,
    pub delta: f64,
    pub detail: String,
}

#[derive(Clone, Debug)]
#[cfg_attr(feature = "serde_support", derive(serde::Serialize))]
pub struct PositionAnalysis {
    pub bot: &'static str,
    pub turn: u8,
    pub phase: String,
    pub active_player: u8,
    /// P1 macro win probability in `0.0..=100.0` (from exact 18-state Bellman DP).
    pub p1_win_pct: f64,
    pub summary: String,
    pub candidates: Vec<MoveEval>,
}

fn format_action_label(act: &Action, db: &CardDatabase) -> String {
    if !act.description.is_empty() {
        return act.description.clone();
    }
    let p = act.parameters.as_ref();
    let card_name = p
        .and_then(|x| x.card_id)
        .and_then(|cid| db.get_card(cid))
        .map(|c| {
            if let Some(cost) = c.cost {
                format!("{}({}c)", c.name, cost)
            } else {
                c.name.to_string()
            }
        });
    let area = p
        .and_then(|x| x.stage_area.as_deref())
        .or_else(|| {
            p.and_then(|x| x.stage_area_index).map(|i| match i {
                0 => "L",
                1 => "C",
                2 => "R",
                _ => "?",
            })
        });
    match (&act.action_type, card_name, area) {
        (ActionType::Pass, _, _) => "Pass (End Main)".to_string(),
        (ActionType::PlayMemberToStage, Some(n), Some(a)) => format!("Play {} -> {}", n, a),
        (ActionType::PlayMemberToStage, Some(n), None) => format!("Play {}", n),
        (ActionType::UseAbility, Some(n), _) => format!("Ability: {}", n),
        (t, Some(n), _) => format!("{:?}: {}", t, n),
        (t, None, _) => format!("{:?}", t),
    }
}

/// Evaluate the current position from `v15`'s perspective (purely read-only).
pub fn analyze_position(gs: &GameState) -> PositionAnalysis {
    let db = &gs.card_database;
    let me = gs
        .mulligan_owner_index()
        .map(|i| i as u8)
        .unwrap_or_else(|| gs.active_player_index());

    // Exact P1 macro win% from 18-state Bellman table.
    let p1_power = v8_model::supply_hearts(gs, 0, db) as f64
        + 0.72 * v8_model::active_blades(gs, 0, db) as f64;
    let p2_power = v8_model::supply_hearts(gs, 1, db) as f64
        + 0.72 * v8_model::active_blades(gs, 1, db) as f64;
    let board_adv = ((p1_power - p2_power) / 24.0).clamp(-0.14, 0.14);
    let table = MacroValueTable::for_board_advantage(board_adv);
    let p1_succ = gs.player1.success_live_card_zone.cards.len();
    let p2_succ = gs.player2.success_live_card_zone.cards.len();
    let p1_macro = table.value(p1_succ, p2_succ, gs.player1.is_first_attacker);
    let p1_win_pct = ((p1_macro + 1.0) * 50.0).clamp(0.0, 100.0);

    let summary = format!(
        "T{} | Succ {}-{} | Power {:.1} vs {:.1} | P{} to act",
        gs.turn_number,
        p1_succ,
        p2_succ,
        p1_power,
        p2_power,
        me + 1
    );

    let mut candidates: Vec<MoveEval> = Vec::new();

    match gs.current_phase {
        Phase::Main if !gs.has_pending_choice() => {
            let actions = game_setup::generate_possible_actions(gs);
            let ranked = {
                let _quiet = crate::core::runtime_flags::SearchQuietGuard::enter();
                main_dag::ranked_main_candidates(gs, &actions, me)
            };
            let best = ranked.first().map(|x| x.1).unwrap_or(0.0);
            for (rank, (idx, total, lv, dv, hv)) in ranked.into_iter().take(8).enumerate() {
                candidates.push(MoveEval {
                    rank: rank + 1,
                    label: format_action_label(&actions[idx], db),
                    score: total,
                    delta: total - best,
                    detail: format!("live={:+.3}  dev={:+.3}  hand={:+.3}", lv, dv, hv),
                });
            }
        }
        Phase::LiveCardSetFirstAttacker | Phase::LiveCardSetSecondAttacker => {
            let hand = &gs.seat_player(me).hand.cards;
            let ranked = {
                let _quiet = crate::core::runtime_flags::SearchQuietGuard::enter();
                live_game::ranked_live_portfolios(gs, me, db)
            };
            let best = ranked.first().map(|x| x.total).unwrap_or(0.0);
            for (rank, p) in ranked.into_iter().take(8).enumerate() {
                let live_names: Vec<String> = p
                    .lives
                    .iter()
                    .filter_map(|&hi| hand.get(hi).copied())
                    .filter_map(|cid| db.get_card(cid))
                    .map(|c| format!("{}({}pt)", c.name, c.get_score()))
                    .collect();
                let label = if live_names.is_empty() {
                    if p.junk.is_empty() {
                        "Fold (0 cards)".to_string()
                    } else {
                        format!("Fold + {} junk cycle", p.junk.len())
                    }
                } else if p.junk.is_empty() {
                    live_names.join(" + ")
                } else {
                    format!("{} + {} junk", live_names.join(" + "), p.junk.len())
                };
                candidates.push(MoveEval {
                    rank: rank + 1,
                    label,
                    score: p.total,
                    delta: p.total - best,
                    detail: format!(
                        "pass={:.0}%  score={:.1}  ev={:+.3}  cont={:+.3}",
                        p.p_pass * 100.0,
                        p.exp_score,
                        p.base_ev,
                        p.cont_adj
                    ),
                });
            }
        }
        Phase::MulliganFirstAttacker | Phase::MulliganSecondAttacker => {
            let mask = mulligan::best_mulligan_mask(gs, me, db);
            let hand = &gs.seat_player(me).hand.cards;
            let mut keep_names = Vec::new();
            let mut redraw_names = Vec::new();
            for (i, &cid) in hand.iter().enumerate() {
                let name = db
                    .get_card(cid)
                    .map(|c| c.name.to_string())
                    .unwrap_or_else(|| format!("#{}", cid));
                if (mask & (1u32 << i)) != 0 {
                    redraw_names.push(name);
                } else {
                    keep_names.push(name);
                }
            }
            candidates.push(MoveEval {
                rank: 1,
                label: if redraw_names.is_empty() {
                    "Keep all 6 cards".to_string()
                } else {
                    format!("Redraw {}: {}", redraw_names.len(), redraw_names.join(", "))
                },
                score: 0.0,
                delta: 0.0,
                detail: format!("Keep: {}", keep_names.join(", ")),
            });
        }
        _ => {}
    }

    PositionAnalysis {
        bot: "v15",
        turn: gs.turn_number,
        phase: format!("{:?}", gs.current_phase),
        active_player: me,
        p1_win_pct,
        summary,
        candidates,
    }
}
