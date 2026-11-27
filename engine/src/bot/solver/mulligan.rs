//! Exact 64-Subset Hypergeometric Mulligan Optimizer (`docs/MATH_SOLVER_DESIGN.md` §3).
//!
//! Evaluates all `2^N` keep/mulligan subsets (for a 6-card opening hand, 64 subsets)
//! using exact closed-form hypergeometric hit probabilities over the player's own
//! known remaining deck — zero Monte-Carlo noise, adapting automatically to every
//! deck's actual cost curve and live distribution.

use crate::card::{CardDatabase, CardType, HeartColor};
use crate::game_setup::{Action, ActionType};
use crate::game_state::GameState;

/// `V15_MULLIGAN_FIX=1`: credit ability/starter quality and dual-2 openings,
/// and classify early lives by actual heart requirement instead of score.
fn guide_fixes() -> bool {
    static FIX: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FIX.get_or_init(|| crate::bot::solver::variant::env_flag("V15_MULLIGAN_FIX"))
}

/// Exact hypergeometric probability of drawing at least 1 success in `draws`
/// draws without replacement from a deck of size `n` containing `k` successes.
pub fn p_hit_at_least_one(n: usize, k: usize, draws: usize) -> f64 {
    if k == 0 || draws == 0 || n == 0 {
        return 0.0;
    }
    if k >= n || draws > n.saturating_sub(k) {
        return 1.0;
    }
    let mut p_miss = 1.0f64;
    let non_k = n - k;
    for i in 0..draws {
        p_miss *= (non_k - i) as f64 / (n - i) as f64;
    }
    (1.0 - p_miss).clamp(0.0, 1.0)
}

#[derive(Clone, Copy)]
struct CardRole {
    is_t1_member: bool,   // Member with cost <= 4 (playable on T1 with 3-4 energy)
    is_t2_member: bool,   // Member with cost 5..=10 (T2 baton target)
    is_t3_member: bool,   // Member with cost >= 11 (T3/T4 finisher)
    is_early_live: bool,  // Live with score <= 4 (passable on T1-T3)
    is_any_live: bool,    // Any Live card
    is_cannot_live: bool, // Member that blocks performing a Live on debut (e.g. PL!HS-bp2-014-N)
    cost: u8,             // Printed member cost (0 for non-members)
    colors: [u8; 6],      // Specific colors Heart01..Heart06 (provided for Member, required for Live)
    wild: u8,             // All/BAll wildcard hearts provided by Member
}

fn color_idx(c: HeartColor) -> Option<usize> {
    match c {
        HeartColor::Heart01 => Some(0),
        HeartColor::Heart02 => Some(1),
        HeartColor::Heart03 => Some(2),
        HeartColor::Heart04 => Some(3),
        HeartColor::Heart05 => Some(4),
        HeartColor::Heart06 => Some(5),
        _ => None,
    }
}

fn classify_card(cid: i16, db: &CardDatabase) -> CardRole {
    let empty = CardRole {
        is_t1_member: false,
        is_t2_member: false,
        is_t3_member: false,
        is_early_live: false,
        is_any_live: false,
        is_cannot_live: false,
        cost: 0,
        colors: [0; 6],
        wild: 0,
    };
    let Some(card) = db.get_card(cid) else {
        return empty;
    };
    match card.card_type {
        CardType::Member => {
            let cost = card.cost.unwrap_or(0);
            let txt: &str = &card.ability;
            let cannot_live = txt.contains("ライブできない");
            let mut colors = [0u8; 6];
            let mut wild = 0u8;
            if let Some(ref bh) = card.base_heart {
                for &(c, cnt) in &bh.hearts {
                    if let Some(idx) = color_idx(c) {
                        colors[idx] = colors[idx].saturating_add(cnt);
                    } else if matches!(c, HeartColor::All | HeartColor::BAll) {
                        wild = wild.saturating_add(cnt);
                    }
                }
            }
            CardRole {
                is_t1_member: cost <= 4 && !cannot_live,
                is_t2_member: (5..=10).contains(&cost),
                is_t3_member: cost >= 11,
                is_early_live: false,
                is_any_live: false,
                is_cannot_live: cannot_live,
                cost,
                colors,
                wild,
            }
        }
        CardType::Live => {
            let score = card.get_score();
            let mut colors = [0u8; 6];
            if let Some(ref nh) = card.need_heart {
                for &(c, cnt) in &nh.hearts {
                    if let Some(idx) = color_idx(c) {
                        colors[idx] = colors[idx].saturating_add(cnt);
                    }
                }
            }
            CardRole {
                is_t1_member: false,
                is_t2_member: false,
                is_t3_member: false,
                is_early_live: if guide_fixes() {
                    card.need_heart
                        .as_ref()
                        .map(|nh| {
                            nh.hearts
                                .iter()
                                .map(|&(_, cnt)| i32::from(cnt))
                                .sum::<i32>()
                                <= 6
                        })
                        .unwrap_or(score <= 4)
                } else {
                    score <= 4
                },
                is_any_live: true,
                is_cannot_live: false,
                cost: 0,
                colors,
                wild: 0,
            }
        }
        CardType::Energy => empty,
    }
}

/// Return the top-`k` distinct mulligan bitmasks `(mask, heuristic_score)` sorted
/// best-first, deduplicating masks that keep the exact same multiset of card IDs
/// (so identical copies in hand don't waste CRN candidate slots).
pub fn top_mulligan_masks(
    gs: &GameState,
    me: u8,
    db: &CardDatabase,
    k: usize,
) -> Vec<(u32, f64)> {
    let p = gs.seat_player(me);
    let hand = &p.hand.cards;
    let h_len = hand.len().min(10);
    if h_len == 0 || k == 0 {
        return vec![(0, 0.0)];
    }

    let hand_roles: Vec<CardRole> = hand[..h_len].iter().map(|&cid| classify_card(cid, db)).collect();

    // Count roles in remaining deck (fair: own decklist).
    let deck = &p.main_deck.cards;
    let deck_len = deck.len();
    let (mut dk_t1, mut dk_t2, mut dk_t3, mut dk_early_l, mut dk_any_l) = (0usize, 0, 0, 0, 0);
    for &cid in deck {
        let r = classify_card(cid, db);
        if r.is_t1_member { dk_t1 += 1; }
        if r.is_t2_member { dk_t2 += 1; }
        if r.is_t3_member { dk_t3 += 1; }
        if r.is_early_live { dk_early_l += 1; }
        if r.is_any_live { dk_any_l += 1; }
    }

    // `V15_MULL_PROFILE=1`: adapt Mulligan curve weights to `me`'s structural
    // `DeckProfile` (Aggro -> prioritize T1 + early Live; RampBig -> prioritize
    // energy-ramp cards, T2 Baton bridge, and T3 finisher).
    let mull_profile_on = crate::bot::solver::variant::env_once!(
        bool,
        crate::bot::solver::variant::env_flag("V15_MULL_PROFILE")
    );
    let deck_prof = if mull_profile_on {
        Some(super::deck_profile::profile_for_player(gs, me, db))
    } else {
        None
    };

    let total_masks = 1u32 << h_len;
    let mut scored: Vec<(u32, f64)> = Vec::with_capacity(total_masks as usize);

    // Enumerate all 2^h_len mulligan masks (bit i = 1 => mulligan card i).
    for mask in 0..total_masks {
        let mut kept_t1 = 0usize;
        let mut kept_t2 = 0usize;
        let mut kept_t3 = 0usize;
        let mut kept_early_l = 0usize;
        let mut kept_any_l = 0usize;
        let mut kept_cannot_live = 0usize;
        let mut m_cnt = 0usize;
        let mut kept_mem_colors = [0u8; 6];
        let mut kept_mem_wild = 0u8;
        let mut max_kept_t1_cost = 0u8;
        let mut min_kept_t2_cost = u8::MAX;

        let (mut ret_t1, mut ret_t2, mut ret_t3, mut ret_el, mut ret_al) = (0usize, 0, 0, 0, 0);
        for (i, r) in hand_roles.iter().enumerate() {
            if (mask & (1u32 << i)) != 0 {
                m_cnt += 1;
                if r.is_t1_member { ret_t1 += 1; }
                if r.is_t2_member { ret_t2 += 1; }
                if r.is_t3_member { ret_t3 += 1; }
                if r.is_early_live { ret_el += 1; }
                if r.is_any_live { ret_al += 1; }
            } else {
                if r.is_t1_member {
                    kept_t1 += 1;
                    max_kept_t1_cost = max_kept_t1_cost.max(r.cost);
                }
                if r.is_t2_member {
                    kept_t2 += 1;
                    min_kept_t2_cost = min_kept_t2_cost.min(r.cost);
                }
                if r.is_t3_member { kept_t3 += 1; }
                if r.is_early_live { kept_early_l += 1; }
                if r.is_any_live { kept_any_l += 1; }
                if r.is_cannot_live { kept_cannot_live += 1; }
                if r.is_t1_member || r.is_t2_member {
                    for c in 0..6 {
                        kept_mem_colors[c] = kept_mem_colors[c].saturating_add(r.colors[c]);
                    }
                    kept_mem_wild = kept_mem_wild.saturating_add(r.wild);
                }
            }
        }

        // Exact T1 -> T2 Baton bridge bonus: keeping a T1 anchor (e.g. 4-cost)
        // that actually reaches a kept T2 member (e.g. 7-cost Emma / 8-9 cost)
        // on T2 with 4 energy (`min_t2_cost <= 4 + max_t1_cost`).
        let baton_bridge_bonus = if kept_t1 > 0 && kept_t2 > 0 {
            if min_kept_t2_cost <= 4u8.saturating_add(max_kept_t1_cost) {
                0.35
            } else {
                0.0
            }
        } else if max_kept_t1_cost >= 4 && dk_t2 > 0 {
            0.12
        } else {
            0.0
        };

        // Color compatibility between kept early/any lives and kept T1/T2 members.
        let mut best_color_match = 0.0f64;
        if (kept_t1 + kept_t2) > 0 && kept_any_l > 0 {
            for (i, r) in hand_roles.iter().enumerate() {
                if (mask & (1u32 << i)) != 0 || !r.is_any_live {
                    continue;
                }
                let mut total_req = 0u32;
                let mut covered = 0u32;
                for c in 0..6 {
                    total_req += u32::from(r.colors[c]);
                    covered += u32::from(r.colors[c].min(kept_mem_colors[c]));
                }
                if total_req > 0 {
                    let rem = total_req.saturating_sub(covered);
                    covered += rem.min(u32::from(kept_mem_wild));
                    let ratio = covered as f64 / total_req as f64;
                    let w = if r.is_early_live { 1.0 } else { 0.65 };
                    best_color_match = best_color_match.max(ratio * w);
                }
            }
        }

        // Redraw `m_cnt` from `deck_len` (cards returned go back after/with shuffle: pool size = deck_len + m_cnt).
        let pool_n = deck_len + m_cnt;
        let draws_t1 = m_cnt + 1; // mulligan redraw + T1 Draw phase
        let draws_t2 = m_cnt + 2; // + T2 Draw phase
        let draws_t3 = m_cnt + 3; // + T3 Draw phase

        let p_t1 = if kept_t1 >= 1 {
            1.0
        } else {
            p_hit_at_least_one(pool_n, dk_t1 + ret_t1, draws_t1)
        };
        let p_t2 = if kept_t2 >= 1 {
            1.0
        } else if dk_t2 + ret_t2 > 0 {
            p_hit_at_least_one(pool_n, dk_t2 + ret_t2, draws_t2)
        } else {
            // Deck has no 5..10 members (e.g. double-2/4 into 11+); treat 2nd T1 member as curve.
            if kept_t1 >= 2 { 1.0 } else { p_hit_at_least_one(pool_n, dk_t1 + ret_t1, draws_t2) }
        };
        let p_t3 = if kept_t3 >= 1 {
            1.0
        } else {
            p_hit_at_least_one(pool_n, dk_t3 + ret_t3, draws_t3)
        };
        let p_live = if kept_early_l >= 1 {
            1.0
        } else if dk_early_l + ret_el > 0 {
            p_hit_at_least_one(pool_n, dk_early_l + ret_el, draws_t2)
        } else if kept_any_l >= 1 {
            0.85
        } else {
            0.85 * p_hit_at_least_one(pool_n, dk_any_l + ret_al, draws_t2)
        };

        // Penalize keeping duplicate/excess high-cost bricks or excess lives in opening hand.
        let excess_t3 = kept_t3.saturating_sub(1) as f64 * 0.35;
        let excess_live = kept_any_l.saturating_sub(2) as f64 * 0.30;
        let excess_t1 = kept_t1.saturating_sub(2) as f64 * 0.12;
        let cannot_live_pen = kept_cannot_live as f64 * 0.25;
        let guide_bonus = if guide_fixes() {
            let mut best_starter = 0.0f64;
            let mut kept_cost2 = 0usize;
            for (i, r) in hand_roles.iter().enumerate() {
                if (mask & (1u32 << i)) != 0 || !r.is_t1_member {
                    continue;
                }
                if r.cost <= 2 {
                    kept_cost2 += 1;
                }
                if let Some(card) = db.get_card(hand[i]) {
                    let ab: &str = &card.ability;
                    let mut q = 0.015 * f64::from(card.blade);
                    if ["手札に加える", "上から", "アクティブにする", "控え室から",
                        "エネルギーデッキから"]
                        .iter()
                        .any(|kw| ab.contains(kw))
                    {
                        q += 0.08;
                    }
                    if q > best_starter {
                        best_starter = q;
                    }
                }
            }
            // Genuine 2+2 opening: two members with cost <= 2 (playable together
            // on T1's 4 energy), NOT two 4-cost members!
            let dual2 = if kept_cost2 >= 2 { 0.14 } else { 0.0 };
            best_starter + dual2
        } else {
            0.0
        };

        // Curve-weighted objective: T1 play is essential (3.5), T2 baton/curve (2.0),
        // T2 passable live (1.8), T3 finisher (0.8), plus color synergy and T1->T2 Baton bridge.
        let (w_t1, w_t2, w_live, w_t3, ramp_bonus) = if let Some(prof) = deck_prof {
            let mut rb = 0.0f64;
            if prof.energy_ramp_count >= 4 {
                let kept_ramp = (0..h_len).any(|i| {
                    (mask & (1u32 << i)) == 0
                        && db.get_card(hand[i]).is_some_and(|c| {
                            let ab: &str = &c.ability;
                            ab.contains("エネルギーデッキから")
                                || (ab.contains("エネルギー") && ab.contains("アクティブ"))
                        })
                });
                if kept_ramp {
                    rb = 0.35;
                }
            }
            match prof.archetype {
                super::deck_profile::DeckArchetype::Aggro => (3.8, 1.8, 2.1, 0.4, rb),
                super::deck_profile::DeckArchetype::RampBig => (3.5, 2.3, 1.5, 1.1, rb),
                super::deck_profile::DeckArchetype::Midrange => (3.5, 2.0, 1.8, 0.8, rb),
            }
        } else {
            (3.5, 2.0, 1.8, 0.8, 0.0)
        };
        let score = w_t1 * p_t1 + w_t2 * p_t2 + w_live * p_live + w_t3 * p_t3
            + 0.22 * best_color_match
            + baton_bridge_bonus
            + guide_bonus
            + ramp_bonus
            - excess_t3
            - excess_live
            - excess_t1
            - cannot_live_pen;

        scored.push((mask, score));
    }

    // Sort descending by score (treating ties within 1e-9 in ascending mask order
    // so index 0 matches the original `score > best_score + 1e-9` winner).
    scored.sort_by(|a, b| {
        if (b.1 - a.1).abs() <= 1e-9 {
            a.0.cmp(&b.0)
        } else {
            b.1.total_cmp(&a.1)
        }
    });

    let mut out: Vec<(u32, f64)> = Vec::with_capacity(k);
    let mut seen_kept: Vec<Vec<i16>> = Vec::with_capacity(k);
    for (mask, sc) in scored {
        let mut kept: Vec<i16> = Vec::with_capacity(h_len);
        for (i, &cid) in hand[..h_len].iter().enumerate() {
            if (mask & (1u32 << i)) == 0 {
                kept.push(cid);
            }
        }
        kept.sort_unstable();
        if !seen_kept.contains(&kept) {
            seen_kept.push(kept);
            out.push((mask, sc));
            if out.len() >= k {
                break;
            }
        }
    }
    out
}

/// Compute the optimal bitmask of hand indices to MULLIGAN (return to deck and redraw).
pub fn best_mulligan_mask(gs: &GameState, me: u8, db: &CardDatabase) -> u32 {
    top_mulligan_masks(gs, me, db, 1)
        .first()
        .map(|&(m, _)| m)
        .unwrap_or(0)
}

/// Emit the next sequential `SelectMulligan` toggle or `ConfirmMulligan`/`SkipMulligan`
/// for a given `target_mask`.
pub fn emit_mulligan_mask(actions: &[Action], target_mask: u32) -> Action {
    for act in actions {
        if act.action_type != ActionType::SelectMulligan {
            continue;
        }
        let Some(idx) = act.parameters.as_ref().and_then(|p| p.card_index) else {
            continue;
        };
        let want_selected = idx < 32 && (target_mask & (1u32 << idx)) != 0;
        let is_selected = act.selected == Some(true);
        if want_selected != is_selected {
            return act.clone();
        }
    }

    actions
        .iter()
        .find(|a| {
            matches!(
                a.action_type,
                ActionType::ConfirmMulligan | ActionType::SkipMulligan
            )
        })
        .or_else(|| actions.first())
        .cloned()
        .unwrap_or(Action {
            description: "confirm_mulligan".into(),
            description_ja: None,
            action_type: ActionType::ConfirmMulligan,
            parameters: None,
            selected: None,
        })
}

/// Non-recursive heuristic mulligan (used inside CRN rollouts so opponent
/// mulligan never recurses into `choose_mulligan_mask_crn`).
pub fn choose_mulligan_heuristic(gs: &GameState, actions: &[Action], db: &CardDatabase) -> Action {
    let me = gs
        .mulligan_owner_index()
        .map(|i| i as u8)
        .unwrap_or_else(|| gs.active_player_index());
    emit_mulligan_mask(actions, best_mulligan_mask(gs, me, db))
}

/// Emit the next sequential `SelectMulligan` toggle or `ConfirmMulligan`/`SkipMulligan`.
pub fn choose_mulligan(gs: &GameState, actions: &[Action], db: &CardDatabase) -> Action {
    let me = gs
        .mulligan_owner_index()
        .map(|i| i as u8)
        .unwrap_or_else(|| gs.active_player_index());
    let use_crn = super::variant::env_once!(bool, super::variant::env_flag("V15_MULL_CRN"));
    let target_mask = if use_crn {
        super::pimc::choose_mulligan_mask_crn(gs, me, db)
    } else {
        best_mulligan_mask(gs, me, db)
    };
    emit_mulligan_mask(actions, target_mask)
}
