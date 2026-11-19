//! V10 live-set solver — exact own-check pass probability, v8 everywhere else.
//!
//! The v8 outcome model samples yell flips with 192 shared realisations. At
//! `p_pass ≈ 0.05` that is a standard error of ~0.016, the same order as the
//! gap between competing portfolios, so part of the argmax reads sample noise.
//! This seat replaces only that estimate with an exact DP over the multiset of
//! own-deck yell vectors, drawing without replacement.
//!
//! It deliberately does NOT change:
//! - candidate enumeration or the opponent model (`v8_live::score_candidates`);
//! - the score comparison, tie rule or placement credit (`v8_model`);
//! - the Main phase or mulligan (v8/v7);
//! - any process-global switch. A named bot seat is required for a clean A/B.
//!
//! The DP is exact only while its memo stays under `MAX_DP_STATES`. If a deck
//! blows past that, it falls back to v8's shared Monte-Carlo pools and logs the
//! fallback. No silent claim of exactness.

use std::collections::HashMap;

use crate::card::CardDatabase;
use crate::game_setup::Action;
use crate::game_state::GameState;

use super::strategy_common::{emit_live_set, Acc, Pool};
use super::v8_live::{self, LiveCfg};
use super::v8_model::{self, FlipSampler, RngGuard, PLACEMENT_CREDIT};

/// Memo ceiling. Small enough to bound one decision, large enough that the
/// normal 60-card / 1-8 blade case never reaches it.
const MAX_DP_STATES: usize = 200_000;

/// `C(n, k)` as f64. Counts are deck multiplicities (small), so the product
/// form is exact enough for a probability and cannot overflow u64.
fn choose_f64(n: u32, k: u32) -> f64 {
    if k > n {
        return 0.0;
    }
    let k = k.min(n - k);
    let mut out = 1.0f64;
    for i in 1..=k {
        out = out * f64::from(n - k + i) / f64::from(i);
    }
    out
}

fn add_scaled(pool: &Pool, vector: &Pool, k: u32) -> Pool {
    let mut out = *pool;
    for (dst, &src) in out.iter_mut().zip(vector.iter()) {
        let delta = i32::from(src) * i32::try_from(k).unwrap_or(i32::MAX);
        let clamped = delta.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        *dst = dst.saturating_add(clamped);
    }
    out
}

/// Exact multivariate-hypergeometric pass probability.
///
/// `cats` is the distinct-vector multiset from `FlipSampler`; `board` is the
/// already-available heart pool; `need` is the pooled requirement. The
/// recursion sums `C(count_i, k_i)` over every composition of `draws` and
/// divides by `C(deck_len, draws)`, so every unordered sample of `draws` cards
/// has equal weight — exactly what `sample_pools` approximates.
pub fn exact_pass_probability_from_categories(
    cats: &[(Pool, u32)],
    deck_len: usize,
    draws: usize,
    board: &Pool,
    need: &Acc,
) -> Option<f64> {
    let deck_len = u32::try_from(deck_len).ok()?;
    let draws = u32::try_from(draws).ok()?;
    if draws > deck_len {
        return None;
    }
    if draws == 0 {
        return Some(f64::from(v8_model::feasible(board, need)));
    }
    let mut memo: HashMap<(usize, u32, Pool), f64> = HashMap::new();
    let total = choose_f64(deck_len, draws);
    if total <= 0.0 {
        return None;
    }
    let p = suffix(0, draws, *board, cats, need, &mut memo)?;
    Some((p / total).clamp(0.0, 1.0))
}

fn suffix(
    i: usize,
    remaining: u32,
    acc: Pool,
    cats: &[(Pool, u32)],
    need: &Acc,
    memo: &mut HashMap<(usize, u32, Pool), f64>,
) -> Option<f64> {
    if memo.len() > MAX_DP_STATES {
        return None;
    }
    let key = (i, remaining, acc);
    if let Some(&v) = memo.get(&key) {
        return Some(v);
    }
    let value = if i == cats.len() {
        if remaining == 0 {
            f64::from(v8_model::feasible(&acc, need))
        } else {
            0.0
        }
    } else {
        let (vector, count) = cats[i];
        let mut sum = 0.0f64;
        for k in 0..=remaining.min(count) {
            let w = choose_f64(count, k);
            if w == 0.0 {
                continue;
            }
            let sub = suffix(
                i + 1,
                remaining - k,
                add_scaled(&acc, &vector, k),
                cats,
                need,
                memo,
            )?;
            sum += w * sub;
        }
        sum
    };
    memo.insert(key, value);
    Some(value)
}

/// Exact pass probability for one sampler, with the documented MC fallback.
pub fn exact_pass_probability(sampler: &FlipSampler, board: &Pool, need: &Acc) -> f64 {
    let draws = sampler.draws.min(sampler.deck_len);
    match exact_pass_probability_from_categories(
        &sampler.cats,
        sampler.deck_len,
        draws,
        board,
        need,
    ) {
        Some(p) => p,
        None => {
            log::debug!("v10 exact pass DP cap hit; using v8 shared MC pools");
            v8_model::pass_probability(&sampler.sample_pools(board, v8_model::flip_samples()), need)
        }
    }
}

/// The life-burn term v8 already prices, kept in one place so the v10 reprice
/// changes only the pass probability and not the burn convention.
fn burn_term(p_pass: f64, holds_life: bool) -> f64 {
    if !holds_life {
        return 0.0;
    }
    if std::env::var("V8_LIFE_BURN").as_deref() == Ok("stationary") {
        (1.0 - p_pass) * p_pass * PLACEMENT_CREDIT
    } else {
        (1.0 - p_pass) * v8_live::life_resale_value() * PLACEMENT_CREDIT
    }
}

fn pooled_need(gs: &GameState, hand_indices: &[usize]) -> Acc {
    let me = gs.active_player_index();
    let hand = &gs.seat_player(me).hand.cards;
    let mut need: Acc = [0i16; 11];
    for &hi in hand_indices {
        let Some(&cid) = hand.get(hi) else { continue };
        let one = v8_model::life_need(gs, cid);
        for (dst, src) in need.iter_mut().zip(one.iter()) {
            *dst = dst.saturating_add(*src);
        }
    }
    need
}

/// Live-card-set entry for the `v10` seat: v8's candidates and opponent model,
/// re-scored with an exact own-pass probability.
pub fn choose_live_set(gs: &GameState, actions: &[Action], db: &CardDatabase) -> Action {
    let _rng = RngGuard::new();
    let me = gs.active_player_index();
    let p = gs.seat_player(me);

    if p.live_card_set_limit_reduction >= 3 || gs.cannot_live_players.contains(&p.id) {
        return emit_live_set(gs, actions, &[]);
    }

    let (mut candidates, opp) = v8_live::score_candidates(gs, me, db, LiveCfg::default());
    let board = v8_model::board_pool(gs, me, db);
    let sampler = FlipSampler::build(gs, me, db);
    let my_success = p.success_live_card_zone.cards.len();

    for cand in candidates.iter_mut() {
        if cand.lives.is_empty() {
            continue;
        }
        let need = pooled_need(gs, &cand.lives);
        let p_pass = exact_pass_probability(&sampler, &board, &need);
        let new_outcome: super::v8_model::CheckOutcome = v8_model::check_outcome(
            p_pass,
            cand.score,
            cand.lives.len().max(1),
            my_success,
            &opp,
        );
        let old = cand.outcome;
        let delta_value = new_outcome.value - old.value;
        let delta_burn = burn_term(p_pass, true) - burn_term(old.p_pass, true);
        cand.value += delta_value - delta_burn;
        cand.outcome = new_outcome;
    }

    let best = candidates
        .iter()
        .enumerate()
        .fold(None::<(usize, &v8_live::Candidate)>, |acc, (i, cand)| {
            match acc {
                None => Some((i, cand)),
                Some((_, current)) if v8_live::better(cand, current) => Some((i, cand)),
                keep => keep,
            }
        });
    let Some((_, best)) = best else {
        return emit_live_set(gs, actions, &[]);
    };

    let mut desired = best.lives.clone();
    desired.extend(best.junk.iter().copied());
    log::debug!(
        "v10 live t{} me{} pass={:.3} value={:.3} lives={}",
        gs.turn_number,
        me,
        best.outcome.p_pass,
        best.value,
        best.lives.len(),
    );
    emit_live_set(gs, actions, &desired)
}
