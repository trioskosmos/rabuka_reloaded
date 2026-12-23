//! Heuristic evaluation + rollout policy.
//!
//! B2: this file now hosts the former `strategy.rs` (v1 heuristic) verbatim —
//! `ismcts::Bot` rollouts still play it — plus `pick_rollout_action`. The v1
//! bot kind itself is deleted; the evaluation machinery stays for search.

use crate::card::{CardDatabase, CardType};
use crate::game_setup::{self, Action};
use crate::game_state::{GameResult, GameState};
use crate::player::Player;

/// Weights for the heuristic evaluation. Tuned by hand to start; a tuning
/// harness (self-play vs random / vs flat MC) should refine these later.
#[derive(Debug, Clone)]
pub struct StrategyWeights {
    /// Terminal: won the game.
    pub win: f64,
    /// Terminal: lost the game.
    pub loss: f64,
    /// Per success-live-card advantage (scaled by urgency when opp at 2).
    pub success_card: f64,
    /// Extra multiplier on success terms when the opponent has 2 success
    /// cards and we have fewer (千秋楽 — must contest or lose).
    pub urgency_mult: f64,
    /// Per point of stage total-cost difference (S1).
    pub stage_cost: f64,
    /// Per heart on stage difference (S2).
    pub heart: f64,
    /// Per blade difference (S5).
    pub blade: f64,
    /// Per active energy difference (S1 efficiency).
    pub active_energy: f64,
    /// Per card of hand-size difference.
    pub hand_size: f64,
    /// Bonus per live card held in hand (S3 discipline — lives are ammo).
    pub hand_live_card: f64,
    /// Bonus for being first attacker (S6).
    pub first_attacker: f64,
}

impl Default for StrategyWeights {
    fn default() -> Self {
        Self {
            win: 10_000.0,
            loss: -10_000.0,
            success_card: 300.0,
            urgency_mult: 3.0,
            stage_cost: 8.0,
            heart: 12.0,
            blade: 6.0,
            active_energy: 3.0,
            hand_size: 4.0,
            hand_live_card: 15.0,
            first_attacker: 20.0,
        }
    }
}

impl StrategyWeights {
    pub const fn fair() -> Self {
        Self {
            win: 10_000.0,
            loss: -10_000.0,
            success_card: 300.0,
            urgency_mult: 3.0,
            stage_cost: 8.0,
            heart: 12.0,
            blade: 6.0,
            active_energy: 3.0,
            hand_size: 4.0,
            hand_live_card: 15.0,
            first_attacker: 20.0,
        }
    }
}

/// Public-ish view of one side used by the evaluator. Only fields a real
/// player may see are populated from the opponent.
///
/// **48 bytes → 12.** `view_of` builds two of these on every call to
/// `evaluate_state`, the most-called function in the bot, so the size of this
/// struct is on the hottest allocation path in search.
///
/// The three counts are `u8` rather than `usize`: a deck is 60 cards and the
/// success zone holds at most 8, so three `usize` fields were carrying 24 bytes
/// of pointer-width padding around values that fit in one. The three stage
/// totals are sums over at most 3 slots, comfortably inside `i16`.
pub struct SideView {
    pub success_count: u8,
    pub stage_total_cost: i16,
    pub stage_hearts: i16,
    pub stage_blades: i16,
    pub active_energy: u8,
    pub hand_size: u8,
    pub hand_live_cards: u8,
    pub is_first_attacker: bool,
}

fn view_of(p: &Player, db: &CardDatabase, public_only: bool) -> SideView {
    let mut stage_total_cost = 0i16;
    let mut stage_hearts = 0i16;
    let mut stage_blades = 0i16;
    for &cid in p.stage.stage.iter() {
        if cid < 0 {
            continue;
        }
        if let Some(card) = db.get_card(cid) {
            stage_total_cost += i16::from(card.cost.unwrap_or(0));
            stage_blades += i16::from(card.blade);
            if let Some(bh) = &card.base_heart {
                stage_hearts += i16::from(bh.hearts.values_sum());
            }
        }
    }

    // Hand contents are only visible for our own side.
    let mut hand_live_cards = 0u8;
    if !public_only {
        for &cid in p.hand.cards.iter() {
            if let Some(card) = db.get_card(cid) {
                if matches!(card.card_type, CardType::Live) {
                    hand_live_cards = hand_live_cards.saturating_add(1);
                }
            }
        }
    }

    SideView {
        success_count: u8_count(p.success_live_card_zone.cards.len()),
        stage_total_cost,
        stage_hearts,
        stage_blades,
        active_energy: p.energy_zone.active_count(),
        hand_size: u8_count(p.hand.cards.len()),
        hand_live_cards,
        is_first_attacker: p.is_first_attacker,
    }
}

/// A count that is bounded by the deck. `saturating_add` rather than a plain
/// increment, so a pathological state clamps at 255 instead of wrapping the
/// `u8` count to zero and reporting an empty hand.
#[inline]
fn u8_count(n: usize) -> u8 {
    u8::try_from(n).unwrap_or(u8::MAX)
}

/// Heuristic evaluation of the position from `me`'s perspective (0 or 1).
/// Opponent info is restricted to public data.
pub fn evaluate_state(gs: &GameState, me: u8, w: &StrategyWeights) -> f64 {
    match &gs.game_result {
        GameResult::Ongoing => {}
        GameResult::Draw => return 0.0,
        GameResult::FirstAttackerWins => {
            let i_am_first = if me == 0 {
                gs.player1.is_first_attacker
            } else {
                gs.player2.is_first_attacker
            };
            return if i_am_first { w.win } else { w.loss };
        }
        GameResult::SecondAttackerWins => {
            let i_am_first = if me == 0 {
                gs.player1.is_first_attacker
            } else {
                gs.player2.is_first_attacker
            };
            return if i_am_first { w.loss } else { w.win };
        }
    }

    let db = &gs.card_database;
    let (my, opp) = if me == 0 {
        (
            view_of(&gs.player1, db, false),
            view_of(&gs.player2, db, true),
        )
    } else {
        (
            view_of(&gs.player2, db, false),
            view_of(&gs.player1, db, true),
        )
    };

    // S4: urgency — opponent at 2 success cards while we have fewer means the
    // next live check is effectively decisive.
    let urgency = if opp.success_count >= 2 && my.success_count < opp.success_count {
        w.urgency_mult
    } else {
        1.0
    };

    let success_diff = my.success_count as f64 - opp.success_count as f64;
    combine(
        &my,
        &opp,
        w,
        urgency,
        success_diff,
    )
}

/// The linear board-score combination, split out of [`evaluate_state`] so the
/// arithmetic is reachable without building a `GameState` and a `CardDatabase`.
///
/// EVERY difference below is cast to `f64` BEFORE subtracting, not after.
/// `(a - b) as f64` evaluates `a - b` in the integer type first, and
/// `active_energy`/`hand_size`/`success_count`/`hand_live_cards` are `u8`: any
/// state where the opponent had more of one of those underflowed. Debug builds
/// panicked outright ("attempt to subtract with overflow"); release wrapped, so
/// the energy term contributed e.g. `(0 - 3) as f64 * 3.0 == +759` instead of
/// `-9` — a swing larger than the entire `success_card` weight, which made the
/// policy prefer having LESS energy.
pub fn combine(
    my: &SideView,
    opp: &SideView,
    w: &StrategyWeights,
    urgency: f64,
    success_diff: f64,
) -> f64 {
    (success_diff * w.success_card) * urgency
        + (my.stage_total_cost as f64 - opp.stage_total_cost as f64) * w.stage_cost
        + (my.stage_hearts as f64 - opp.stage_hearts as f64) * w.heart
        + (my.stage_blades as f64 - opp.stage_blades as f64) * w.blade
        + (my.active_energy as f64 - opp.active_energy as f64) * w.active_energy
        + (my.hand_size as f64 - opp.hand_size as f64) * w.hand_size
        + (my.hand_live_cards as f64) * w.hand_live_card
        + if my.is_first_attacker { w.first_attacker } else { 0.0 }
}

/// Live Card Set phase policy (S3): select up to 3 live cards, highest score
/// first, then confirm. Never deselects; confirms immediately once no
/// unselected live cards remain (or the limit is reached).
pub fn choose_live_set_action(
    gs: &GameState,
    actions: &[Action],
    db: &CardDatabase,
) -> Action {
    let selected_count = gs.live_card_selected_indices.len();
    let mut best_select: Option<(usize, u8)> = None; // (action idx, score)

    for (i, a) in actions.iter().enumerate() {
        if a.action_type != game_setup::ActionType::SelectLiveCard {
            continue;
        }
        if a.selected == Some(true) {
            continue; // already selected; never deselect
        }
        let cid = match a.parameters.as_ref().and_then(|p| p.card_id) {
            Some(cid) => cid,
            None => continue,
        };
        let score = db.get_card(cid).and_then(|c| c.score).unwrap_or(0);
        if best_select.is_none_or(|(_, s)| score > s) {
            best_select = Some((i, score));
        }
    }

    match best_select {
        Some((i, _)) if selected_count < 3 => actions[i].clone(),
        _ => crate::bot::strategy_common::confirm_live_set(actions),
    }
}

/// One-ply greedy action choice: clone-and-eval each legal action with the
/// heuristic. Used both as the rollout policy inside search and as a cheap
/// standalone "strategy bot". Ties keep the earlier action; if the engine
/// rejects EVERY action it returns a Pass rather than an action just proved
/// unexecutable.
pub fn choose_action_heuristic(gs: &GameState, actions: &[Action], me: u8) -> Action {
    if actions.len() == 1 {
        return actions[0].clone();
    }

    let mut best: Option<(usize, f64)> = None;

    for (i, a) in actions.iter().enumerate() {
        let mut sim = gs.clone();
        let result = game_setup::execute_action(&mut sim, a);
        if result.is_err() {
            continue;
        }
        game_setup::settle_single_player_state(&mut sim);
        let val = evaluate_state(&sim, me, &StrategyWeights::fair());
        if best.is_none_or(|(_, best_val)| val > best_val) {
            best = Some((i, val));
        }
    }

    match best {
        Some((i, _)) => actions[i].clone(),
        // Every action was rejected. `best_idx` used to stay 0, so this returned
        // actions[0] - the action the engine had just refused - and the rollout
        // replayed it. The search treats an unexecutable root as a hard skip
        // ("that would let the bot vote for an action the engine refuses",
        // audit_1SMJT2 g3 d42). A Pass ends the phase legally; only a list with
        // no Pass at all falls back to the first action.
        None => actions
            .iter()
            .find(|a| a.action_type == game_setup::ActionType::Pass)
            .cloned()
            .unwrap_or_else(|| actions[0].clone()),
    }
}

/// Rollout policy: one-ply greedy heuristic choice.
/// In determinized rollout states, player1 is always the bot's perspective.
pub fn pick_rollout_action(actions: &[Action], state: &GameState) -> Action {
    if actions.len() <= 1 {
        return actions[0].clone();
    }
    choose_action_heuristic(state, actions, 0)
}
