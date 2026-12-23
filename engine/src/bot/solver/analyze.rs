//! Read-only Quackle/Stockfish-style position & move evaluation + blunder review
//! for the web UI.
//!
//! Calls `v15`'s exact evaluators (`main_dag::ranked_main_candidates`,
//! `live_game::ranked_live_portfolios`, `mulligan::best_mulligan_mask`,
//! `macro_dp::MacroValueTable`) without mutating game state or RNG.

use crate::bot::v8_model;
use crate::card::{CardDatabase, CardType};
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
    /// Approximate win-probability swing vs the #1 move in percentage points (`<= 0.0`).
    pub win_pct_delta: f64,
    /// Plain-English explanation of why the bot ranks this move here.
    pub why: String,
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

#[derive(Clone, Debug)]
#[cfg_attr(feature = "serde_support", derive(serde::Serialize))]
pub struct MoveReviewEntry {
    pub move_no: usize,
    pub turn: u8,
    pub phase: String,
    pub player: u8,
    pub p1_win_pct: f64,
    pub played_label: String,
    pub played_rank: Option<usize>,
    pub best_label: String,
    pub best_why: String,
    pub delta: f64,
    pub win_pct_loss: f64,
    pub grade: &'static str,
    pub top3: Vec<MoveEval>,
}

#[derive(Clone, Debug)]
#[cfg_attr(feature = "serde_support", derive(serde::Serialize))]
pub struct ReviewCounts {
    pub best: usize,
    pub good: usize,
    pub inaccuracy: usize,
    pub mistake: usize,
    pub blunder: usize,
}

#[derive(Clone, Debug)]
#[cfg_attr(feature = "serde_support", derive(serde::Serialize))]
pub struct GameReviewSummary {
    pub total_moves: usize,
    pub accuracy_pct: f64,
    pub mean_ev_loss: f64,
    pub counts: ReviewCounts,
    pub entries: Vec<MoveReviewEntry>,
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
    let baton = if p.and_then(|x| x.use_baton_touch) == Some(true) {
        " [baton]"
    } else {
        ""
    };
    match (&act.action_type, card_name, area) {
        (ActionType::Pass, _, _) => "Pass (End Main)".to_string(),
        (ActionType::PlayMemberToStage, Some(n), Some(a)) => format!("Play {} -> {}{}", n, a, baton),
        (ActionType::PlayMemberToStage, Some(n), None) => format!("Play {}{}", n, baton),
        (ActionType::UseAbility, Some(n), _) => format!("Ability: {}", n),
        (t, Some(n), _) => format!("{:?}: {}", t, n),
        (t, None, _) => format!("{:?}", t),
    }
}

fn compute_p1_win_pct(gs: &GameState) -> (f64, f64, f64) {
    let db = &gs.card_database;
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
    (p1_win_pct, p1_power, p2_power)
}

fn explain_main_diff(
    is_best: bool,
    gap: f64,
    dl: f64,
    dd: f64,
    dh: f64,
) -> String {
    let mut drivers: Vec<String> = Vec::new();
    let mut parts = [
        ("live EV", dl),
        ("board dev", dd),
        ("hand value", dh),
    ];
    parts.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
    for (name, val) in parts {
        if val.abs() >= 0.008 && drivers.len() < 2 {
            drivers.push(format!("{} {:+.3}", name, val));
        }
    }
    if is_best {
        if gap.abs() < 0.006 {
            "Near-tie with #2 — either line is fine".to_string()
        } else if drivers.is_empty() {
            format!("Leads #2 by {:+.3} EV", gap)
        } else {
            format!("Beats #2 on {} ({:+.3} EV)", drivers.join(" & "), gap)
        }
    } else if gap.abs() < 0.006 {
        "Virtually tied with best move".to_string()
    } else if drivers.is_empty() {
        format!("{:.3} EV behind best", gap)
    } else {
        format!("Loses on {}", drivers.join(", "))
    }
}

fn format_portfolio_label(lives: &[usize], junk: &[usize], hand: &[i16], db: &CardDatabase) -> String {
    let live_names: Vec<String> = lives
        .iter()
        .filter_map(|&hi| hand.get(hi).copied())
        .filter_map(|cid| db.get_card(cid))
        .map(|c| format!("{}({}pt)", c.name, c.get_score()))
        .collect();
    if live_names.is_empty() {
        if junk.is_empty() {
            "Fold (0 cards)".to_string()
        } else {
            format!("Fold + {} junk cycle", junk.len())
        }
    } else if junk.is_empty() {
        live_names.join(" + ")
    } else {
        format!("{} + {} junk", live_names.join(" + "), junk.len())
    }
}

fn grade_from_delta(rank: Option<usize>, delta: f64) -> &'static str {
    let loss = (-delta).max(0.0);
    if rank == Some(1) || loss < 0.008 {
        "Best"
    } else if loss < 0.030 {
        "Good"
    } else if loss < 0.080 {
        "Inaccuracy"
    } else if loss < 0.160 {
        "Mistake"
    } else {
        "Blunder"
    }
}

/// Evaluate the current position from `v15`'s perspective (purely read-only).
pub fn analyze_position(gs: &GameState) -> PositionAnalysis {
    let db = &gs.card_database;
    let me = gs
        .mulligan_owner_index()
        .map(|i| i as u8)
        .unwrap_or_else(|| gs.active_player_index());

    let (p1_win_pct, p1_power, p2_power) = compute_p1_win_pct(gs);
    let p1_succ = gs.player1.success_live_card_zone.cards.len();
    let p2_succ = gs.player2.success_live_card_zone.cards.len();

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
            let best = ranked.first().copied();
            let second = ranked.get(1).copied();
            let best_score = best.map(|x| x.1).unwrap_or(0.0);

            for (rank, (idx, total, lv, dv, hv)) in ranked.into_iter().take(8).enumerate() {
                let delta = total - best_score;
                let why = if rank == 0 {
                    if let Some((_, s2, lv2, dv2, hv2)) = second {
                        explain_main_diff(true, total - s2, lv - lv2, dv - dv2, hv - hv2)
                    } else {
                        "Only legal line".to_string()
                    }
                } else if let Some((_, _, lv1, dv1, hv1)) = best {
                    explain_main_diff(false, delta, lv - lv1, dv - dv1, hv - hv1)
                } else {
                    String::new()
                };
                candidates.push(MoveEval {
                    rank: rank + 1,
                    label: format_action_label(&actions[idx], db),
                    score: total,
                    delta,
                    win_pct_delta: (delta * 50.0).clamp(-100.0, 0.0),
                    why,
                    detail: format!("live={:+.3}  dev={:+.3}  hand={:+.3}", lv, dv, hv),
                });
            }
        }
        Phase::LiveCardSetFirstAttacker | Phase::LiveCardSetSecondAttacker
            if !gs.has_pending_choice() =>
        {
            let hand = &gs.seat_player(me).hand.cards;
            let ranked = {
                let _quiet = crate::core::runtime_flags::SearchQuietGuard::enter();
                live_game::ranked_live_portfolios(gs, me, db)
            };
            let best = ranked.first().map(|x| x.total).unwrap_or(0.0);
            let second = ranked.get(1).map(|x| x.total);
            for (rank, p) in ranked.into_iter().take(8).enumerate() {
                let label = format_portfolio_label(&p.lives, &p.junk, hand, db);
                let delta = p.total - best;
                let mut why = if p.lives.is_empty() {
                    if p.junk.is_empty() {
                        "Saves hand & avoids a low-odds check".to_string()
                    } else {
                        format!("Folds check, cycles {} card(s) (cont {:+.3})", p.junk.len(), p.cont_adj)
                    }
                } else {
                    let mut s = format!("{:.0}% pass · {:.1} exp score", p.p_pass * 100.0, p.exp_score);
                    if !p.junk.is_empty() {
                        s.push_str(&format!(" · +{} junk", p.junk.len()));
                    }
                    s
                };
                if rank == 0 {
                    if let Some(s2) = second {
                        let lead = p.total - s2;
                        if lead < 0.008 {
                            why.push_str(" (near-tie with #2)");
                        } else {
                            why.push_str(&format!(" (leads #2 by {:+.3})", lead));
                        }
                    }
                }
                candidates.push(MoveEval {
                    rank: rank + 1,
                    label,
                    score: p.total,
                    delta,
                    win_pct_delta: (delta * 50.0).clamp(-100.0, 0.0),
                    why,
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
            let why = if redraw_names.is_empty() {
                "Opener already hits early curve & live balance".to_string()
            } else {
                format!(
                    "Redraws {} card(s) to improve T1–T2 playability & live mix",
                    redraw_names.len()
                )
            };
            candidates.push(MoveEval {
                rank: 1,
                label: if redraw_names.is_empty() {
                    "Keep all 6 cards".to_string()
                } else {
                    format!("Redraw {}: {}", redraw_names.len(), redraw_names.join(", "))
                },
                score: 0.0,
                delta: 0.0,
                win_pct_delta: 0.0,
                why,
                detail: format!("Keep: {}", keep_names.join(", ")),
            });
        }
        _ if gs.has_pending_choice() => {
            let actions = game_setup::generate_possible_actions(gs);
            if !actions.is_empty() {
                let chosen = {
                    let _quiet = crate::core::runtime_flags::SearchQuietGuard::enter();
                    super::choose_action_v15(gs, &actions, me)
                };
                let chosen_label = format_action_label(&chosen, db);
                candidates.push(MoveEval {
                    rank: 1,
                    label: chosen_label.clone(),
                    score: 0.0,
                    delta: 0.0,
                    win_pct_delta: 0.0,
                    why: "v15 continuation choice pick".to_string(),
                    detail: format!("{} legal choice(s)", actions.len()),
                });
                for act in actions.iter().take(5) {
                    let lbl = format_action_label(act, db);
                    if lbl == chosen_label {
                        continue;
                    }
                    candidates.push(MoveEval {
                        rank: candidates.len() + 1,
                        label: lbl,
                        score: -0.02,
                        delta: -0.02,
                        win_pct_delta: -1.0,
                        why: "Alternative choice option".to_string(),
                        detail: String::new(),
                    });
                }
            }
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

/// Grade a human action against `v15`'s pre-action evaluation for post-game review.
/// Returns `None` for non-gradable actions (e.g. RPS, individual LiveSet/Mulligan
/// card toggles before Confirm, forced 1-action states).
pub fn grade_move(
    pre_gs: &GameState,
    action_type: &ActionType,
    card_id: Option<i16>,
    stage_area: Option<&str>,
    use_baton_touch: Option<bool>,
    move_no: usize,
) -> Option<MoveReviewEntry> {
    let db = &pre_gs.card_database;
    let me = pre_gs
        .mulligan_owner_index()
        .map(|i| i as u8)
        .unwrap_or_else(|| pre_gs.active_player_index());
    let (p1_win_pct, _, _) = compute_p1_win_pct(pre_gs);

    match pre_gs.current_phase {
        Phase::Main if !pre_gs.has_pending_choice() => {
            let actions = game_setup::generate_possible_actions(pre_gs);
            if actions.len() < 2 {
                return None;
            }
            let ranked = {
                let _quiet = crate::core::runtime_flags::SearchQuietGuard::enter();
                main_dag::ranked_main_candidates(pre_gs, &actions, me)
            };
            let best = ranked.first().copied()?;
            let second = ranked.get(1).copied();
            let best_score = best.1;

            let want_area_idx = stage_area.and_then(|s| match s.to_ascii_lowercase().as_str() {
                "left" | "l" => Some(0usize),
                "center" | "c" => Some(1usize),
                "right" | "r" => Some(2usize),
                _ => None,
            });
            let matches_action = |a: &Action| -> bool {
                if &a.action_type != action_type {
                    return false;
                }
                let p = a.parameters.as_ref();
                if card_id.is_some() && p.and_then(|x| x.card_id) != card_id {
                    return false;
                }
                if let Some(wa) = want_area_idx {
                    let a_idx = p.and_then(|x| x.stage_area_index).or_else(|| {
                        p.and_then(|x| x.stage_area.as_deref()).and_then(|s| {
                            match s.to_ascii_lowercase().as_str() {
                                "left" | "l" => Some(0),
                                "center" | "c" => Some(1),
                                "right" | "r" => Some(2),
                                _ => None,
                            }
                        })
                    });
                    if a_idx.is_some_and(|a| usize::from(a) != wa) {
                        return false;
                    }
                }
                if let Some(wb) = use_baton_touch {
                    let ab = p.and_then(|x| x.use_baton_touch).unwrap_or(false);
                    if ab != wb {
                        return false;
                    }
                }
                true
            };

            let mut played_rank: Option<usize> = None;
            let mut played_score = best_score;
            let mut played_label = String::new();
            let mut ungraded = false;
            for (r, &(idx, total, _, _, _)) in ranked.iter().enumerate() {
                if matches_action(&actions[idx]) {
                    played_rank = Some(r + 1);
                    played_score = total;
                    played_label = format_action_label(&actions[idx], db);
                    break;
                }
            }
            if played_label.is_empty() {
                if let Some(a) = actions.iter().find(|a| matches_action(a)) {
                    played_label = format_action_label(a, db);
                    // Do NOT borrow the worst ranked score: it was never
                    // computed for this move, and the negative delta it
                    // produced graded a good pruned move as a Mistake or
                    // Blunder with a fabricated EV loss. The root ranking is
                    // not exhaustive (`narrow_dag_roots` truncates), so an
                    // unranked legal move is reported as ungraded instead.
                    ungraded = true;
                } else {
                    return None;
                }
            }

            let delta = if ungraded {
                0.0
            } else {
                (played_score - best_score).min(0.0)
            };
            let win_pct_loss = (-delta * 50.0).clamp(0.0, 100.0);
            let grade = if ungraded {
                "Ungraded"
            } else {
                grade_from_delta(played_rank, delta)
            };

            let top3: Vec<MoveEval> = ranked
                .iter()
                .take(3)
                .enumerate()
                .map(|(r, &(idx, total, lv, dv, hv))| {
                    let d = total - best_score;
                    let why = if r == 0 {
                        if let Some((_, s2, lv2, dv2, hv2)) = second {
                            explain_main_diff(true, total - s2, lv - lv2, dv - dv2, hv - hv2)
                        } else {
                            "Only legal line".to_string()
                        }
                    } else {
                        explain_main_diff(false, d, lv - best.2, dv - best.3, hv - best.4)
                    };
                    MoveEval {
                        rank: r + 1,
                        label: format_action_label(&actions[idx], db),
                        score: total,
                        delta: d,
                        win_pct_delta: (d * 50.0).clamp(-100.0, 0.0),
                        why,
                        detail: format!("live={:+.3}  dev={:+.3}  hand={:+.3}", lv, dv, hv),
                    }
                })
                .collect();

            let best_label = top3.first().map(|m| m.label.clone()).unwrap_or_default();
            let best_why = top3.first().map(|m| m.why.clone()).unwrap_or_default();

            Some(MoveReviewEntry {
                move_no,
                turn: pre_gs.turn_number,
                phase: "Main".to_string(),
                player: me,
                p1_win_pct,
                played_label,
                played_rank,
                best_label,
                best_why,
                delta,
                win_pct_loss,
                grade,
                top3,
            })
        }
        Phase::LiveCardSetFirstAttacker | Phase::LiveCardSetSecondAttacker
            if !pre_gs.has_pending_choice() && *action_type == ActionType::ConfirmLiveCardSet =>
        {
            let hand = &pre_gs.seat_player(me).hand.cards;
            let ranked = {
                let _quiet = crate::core::runtime_flags::SearchQuietGuard::enter();
                live_game::ranked_live_portfolios(pre_gs, me, db)
            };
            let best_p = ranked.first()?;
            let best_score = best_p.total;
            let second_score = ranked.get(1).map(|x| x.total);

            let mut played_lives: Vec<usize> = Vec::new();
            let mut played_junk: Vec<usize> = Vec::new();
            for &hi in &pre_gs.live_card_selected_indices {
                let is_live = hand
                    .get(hi as usize)
                    .and_then(|&cid| db.get_card(cid))
                    .is_some_and(|c| c.card_type == CardType::Live);
                if is_live {
                    played_lives.push(hi as usize);
                } else {
                    played_junk.push(hi as usize);
                }
            }
            played_lives.sort_unstable();
            played_junk.sort_unstable();
            let played_label = format_portfolio_label(&played_lives, &played_junk, hand, db);

            let mut played_rank: Option<usize> = None;
            let mut played_score = best_score;
            let mut ungraded = false;
            for (r, p) in ranked.iter().enumerate() {
                let mut pl = p.lives.clone();
                let mut pj = p.junk.clone();
                pl.sort_unstable();
                pj.sort_unstable();
                if pl == played_lives && pj == played_junk {
                    played_rank = Some(r + 1);
                    played_score = p.total;
                    break;
                }
            }
            if played_rank.is_none() {
                // Do NOT borrow the worst ranked score (the old
                // `ranked.last()`): it was never computed for this set, and the
                // negative delta it produced graded a good pruned set as a
                // Mistake or Blunder with a fabricated EV loss. The portfolio
                // list is a heuristic enumeration, not every legal set - an
                // unranked legal set is reported as ungraded, exactly as the
                // Main branch above does.
                ungraded = true;
            }

            let delta = if ungraded {
                0.0
            } else {
                (played_score - best_score).min(0.0)
            };
            let win_pct_loss = (-delta * 50.0).clamp(0.0, 100.0);
            let grade = if ungraded {
                "Ungraded"
            } else {
                grade_from_delta(played_rank, delta)
            };

            let top3: Vec<MoveEval> = ranked
                .iter()
                .take(3)
                .enumerate()
                .map(|(r, p)| {
                    let d = p.total - best_score;
                    let mut why = if p.lives.is_empty() {
                        if p.junk.is_empty() {
                            "Saves hand & avoids low-odds check".to_string()
                        } else {
                            format!("Folds check, cycles {} junk", p.junk.len())
                        }
                    } else {
                        format!("{:.0}% pass · {:.1} exp score", p.p_pass * 100.0, p.exp_score)
                    };
                    if r == 0 {
                        if let Some(s2) = second_score {
                            let lead = p.total - s2;
                            if lead >= 0.008 {
                                why.push_str(&format!(" (leads #2 by {:+.3})", lead));
                            }
                        }
                    }
                    MoveEval {
                        rank: r + 1,
                        label: format_portfolio_label(&p.lives, &p.junk, hand, db),
                        score: p.total,
                        delta: d,
                        win_pct_delta: (d * 50.0).clamp(-100.0, 0.0),
                        why,
                        detail: format!(
                            "pass={:.0}%  score={:.1}  ev={:+.3}  cont={:+.3}",
                            p.p_pass * 100.0,
                            p.exp_score,
                            p.base_ev,
                            p.cont_adj
                        ),
                    }
                })
                .collect();

            let best_label = top3.first().map(|m| m.label.clone()).unwrap_or_default();
            let best_why = top3.first().map(|m| m.why.clone()).unwrap_or_default();

            Some(MoveReviewEntry {
                move_no,
                turn: pre_gs.turn_number,
                phase: "LiveSet".to_string(),
                player: me,
                p1_win_pct,
                played_label,
                played_rank,
                best_label,
                best_why,
                delta,
                win_pct_loss,
                grade,
                top3,
            })
        }
        _ => None,
    }
}

/// Summarize a session's graded moves into accuracy % and grade counts.
pub fn summarize_review(entries: &[MoveReviewEntry]) -> GameReviewSummary {
    let mut counts = ReviewCounts {
        best: 0,
        good: 0,
        inaccuracy: 0,
        mistake: 0,
        blunder: 0,
    };
    let mut sum_loss = 0.0f64;
    let mut graded_moves = 0usize;
    for e in entries {
        match e.grade {
            // Not ranked, so no score exists for it: exclude it from the
            // mean instead of counting it as a zero-loss move.
            "Ungraded" => {}
            _ => {
                graded_moves += 1;
                sum_loss += (-e.delta).max(0.0);
            }
        }
        match e.grade {
            "Best" => counts.best += 1,
            "Good" => counts.good += 1,
            "Inaccuracy" => counts.inaccuracy += 1,
            "Mistake" => counts.mistake += 1,
            "Ungraded" => {}
            _ => counts.blunder += 1,
        }
    }
    let total_moves = entries.len();
    let mean_ev_loss = if graded_moves > 0 {
        sum_loss / graded_moves as f64
    } else {
        0.0
    };
    let accuracy_pct = if total_moves > 0 {
        (100.0 * (-mean_ev_loss / 0.18).exp()).clamp(0.0, 100.0)
    } else {
        100.0
    };
    GameReviewSummary {
        total_moves,
        accuracy_pct,
        mean_ev_loss,
        counts,
        entries: entries.to_vec(),
    }
}
