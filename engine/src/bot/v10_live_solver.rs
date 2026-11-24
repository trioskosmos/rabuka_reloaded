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

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::OnceLock;

#[derive(Default)]
struct FxHasher(u64);
impl Hasher for FxHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0.rotate_left(5) ^ u64::from(b)).wrapping_mul(0x517cc1b727220a95);
        }
    }
    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.0 = (self.0.rotate_left(5) ^ u64::from(i)).wrapping_mul(0x517cc1b727220a95);
    }
    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.0 = (self.0.rotate_left(5) ^ (i as u64)).wrapping_mul(0x517cc1b727220a95);
    }
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
}
type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<FxHasher>>;

use crate::card::CardDatabase;
use crate::game_setup::Action;
use crate::game_state::GameState;

use super::solver::variant;
use super::strategy_common::{emit_live_set, Acc, Pool};
use super::v8_live::{self, LiveCfg};
use super::v8_model::{self, FlipSampler, RngGuard, PLACEMENT_CREDIT};

/// Memo ceiling. With exact deficit canonicalization, unused-color folding, and
/// early feasible/infeasible pruning, normal 60-card decks finish in <500
/// states; 8,000 bounds exotic 6-color 20-blade queries to <1ms before falling
/// back to shared MC pools instead of burning 200,000 HashMap inserts.
const MAX_DP_STATES: usize = 8_000;

/// Precomputed `C(n, k)` table for `n <= 64, k <= 32` — O(1) lookup inside
/// the hot DP loop instead of repeated floating-point multiply/divide loops.
const CHOOSE_MAX_N: usize = 64;
const CHOOSE_MAX_K: usize = 32;

fn choose_table() -> &'static [[f64; CHOOSE_MAX_K + 1]; CHOOSE_MAX_N + 1] {
    static TABLE: OnceLock<[[f64; CHOOSE_MAX_K + 1]; CHOOSE_MAX_N + 1]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = [[0.0f64; CHOOSE_MAX_K + 1]; CHOOSE_MAX_N + 1];
        for n in 0..=CHOOSE_MAX_N {
            t[n][0] = 1.0;
            let lim = n.min(CHOOSE_MAX_K);
            for k in 1..=lim {
                let kk = k.min(n - k);
                let mut out = 1.0f64;
                for i in 1..=kk {
                    out = out * ((n - kk + i) as f64) / (i as f64);
                }
                t[n][k] = out;
            }
        }
        t
    })
}

/// `C(n, k)` as f64. Counts are deck multiplicities (small), so the product
/// form is exact enough for a probability and cannot overflow u64.
#[inline]
fn choose_f64(n: u32, k: u32) -> f64 {
    if k > n {
        return 0.0;
    }
    let k = k.min(n - k);
    if (n as usize) <= CHOOSE_MAX_N && (k as usize) <= CHOOSE_MAX_K {
        return choose_table()[n as usize][k as usize];
    }
    let mut out = 1.0f64;
    for i in 1..=k {
        out = out * f64::from(n - k + i) / f64::from(i);
    }
    out
}

thread_local! {
    /// Reusable memo table for `exact_pass_probability_from_categories`.
    /// `.clear()` retains the allocated bucket array across calls instead of
    /// malloc+freeing a 256-entry HashMap on every portfolio check.
    static DP_MEMO: RefCell<FastMap<(usize, u32, Pool), f64>> =
        RefCell::new(HashMap::with_capacity_and_hasher(512, BuildHasherDefault::default()));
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

/// Canonicalize `pool` with respect to `need`: excess hearts in any specific
/// color only contribute to the colorless `Heart00` bucket (rules 2.11.3 / 2.1),
/// the bucket never needs to exceed `bucket_need`, and wildcards never need to
/// exceed the total remaining deficit. Preserves `feasible(pool + delta, need)`
/// identically for every non-negative future `delta`.
#[inline]
fn canonicalize(mut pool: Pool, need: &Acc, bucket_need: i16) -> Pool {
    let mut excess = 0i16;
    for c in 1..=6 {
        let want = need[c].max(0);
        if pool[c] > want {
            excess = excess.saturating_add(pool[c] - want);
            pool[c] = want;
        }
    }
    pool[0] = pool[0].saturating_add(excess).min(bucket_need);
    let mut total_def = bucket_need.saturating_sub(pool[0]).max(0);
    for c in 1..=6 {
        total_def = total_def.saturating_add(need[c].saturating_sub(pool[c]).max(0));
    }
    pool[7] = pool[7].min(total_def);
    pool
}

/// Minimum total additional hearts required from `pool` (already canonicalized)
/// to satisfy `need`. Any single drawn card with `h` total hearts can reduce
/// this by at most `h`.
#[inline]
fn min_hearts_needed(pool: &Pool, need: &Acc, bucket_need: i16) -> i32 {
    let mut def = i32::from(bucket_need.saturating_sub(pool[0]).max(0));
    for c in 1..=6 {
        def += i32::from(need[c].saturating_sub(pool[c]).max(0));
    }
    (def - i32::from(pool[7].max(0))).max(0)
}

#[inline]
fn pool_heart_sum(v: &Pool) -> i32 {
    v.iter().map(|&x| i32::from(x.max(0))).sum()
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
    if v8_model::feasible(board, need) {
        return Some(1.0);
    }
    if draws == 0 {
        return Some(0.0);
    }

    let bucket_need = need[0]
        .saturating_add(need[7])
        .saturating_add(need[10])
        .max(0);
    let init = canonicalize(*board, need, bucket_need);

    // Exact category folding: any color `c` with `need[c] == 0` can only ever
    // fill the colorless bucket `pool[0]`, so fold it into `v[0]` and merge
    // identical folded vectors. Collapses 6-color rainbow decks from ~9-10
    // categories down to 3-4 for a typical 1-2 color live requirement.
    // Stack-allocated via SmallVec (zero heap alloc for all <=16-category decks).
    let mut folded: smallvec::SmallVec<[(Pool, u32); 16]> =
        smallvec::SmallVec::with_capacity(cats.len());
    for &(orig, count) in cats {
        if count == 0 {
            continue;
        }
        let mut v = orig;
        for c in 1..=6 {
            if need[c] <= 0 && v[c] > 0 {
                v[0] = v[0].saturating_add(v[c]);
                v[c] = 0;
            }
        }
        if let Some(entry) = folded.iter_mut().find(|(p, _)| *p == v) {
            entry.1 = entry.1.saturating_add(count);
        } else {
            folded.push((v, count));
        }
    }
    // Order informative (higher-heart / specific-color) categories first so
    // feasible states trigger early O(1) suffix collapse, leaving 0-heart cards
    // at the tail where `k` is uniquely forced.
    folded.sort_unstable_by(|a, b| {
        let ha = pool_heart_sum(&a.0);
        let hb = pool_heart_sum(&b.0);
        hb.cmp(&ha).then_with(|| a.1.cmp(&b.1))
    });

    let n = folded.len();
    let mut rem_cards: smallvec::SmallVec<[u32; 17]> = smallvec::smallvec![0u32; n + 1];
    let mut rem_max_per_card: smallvec::SmallVec<[i32; 17]> = smallvec::smallvec![0i32; n + 1];
    for i in (0..n).rev() {
        rem_cards[i] = rem_cards[i + 1].saturating_add(folded[i].1);
        rem_max_per_card[i] = rem_max_per_card[i + 1].max(pool_heart_sum(&folded[i].0));
    }

    if min_hearts_needed(&init, need, bucket_need) > i32::try_from(draws).unwrap_or(i32::MAX) * rem_max_per_card[0] {
        return Some(0.0);
    }

    let total = choose_f64(deck_len, draws);
    if total <= 0.0 {
        return None;
    }
    let p = DP_MEMO.with(|cell| {
        let mut memo = cell.borrow_mut();
        memo.clear();
        suffix(
            0,
            draws,
            init,
            &folded,
            &rem_cards,
            &rem_max_per_card,
            need,
            bucket_need,
            &mut memo,
        )
    })?;
    Some((p / total).clamp(0.0, 1.0))
}

#[allow(clippy::too_many_arguments)]
fn suffix(
    i: usize,
    remaining: u32,
    acc: Pool,
    cats: &[(Pool, u32)],
    rem_cards: &[u32],
    rem_max_per_card: &[i32],
    need: &Acc,
    bucket_need: i16,
    memo: &mut FastMap<(usize, u32, Pool), f64>,
) -> Option<f64> {
    if remaining > rem_cards[i] {
        return Some(0.0);
    }
    if v8_model::feasible(&acc, need) {
        return Some(choose_f64(rem_cards[i], remaining));
    }
    if remaining == 0 || i == cats.len() {
        return Some(0.0);
    }
    let min_need = min_hearts_needed(&acc, need, bucket_need);
    if min_need > i32::try_from(remaining).unwrap_or(i32::MAX) * rem_max_per_card[i] {
        return Some(0.0);
    }
    if memo.len() > MAX_DP_STATES {
        return None;
    }
    let key = (i, remaining, acc);
    if let Some(&v) = memo.get(&key) {
        return Some(v);
    }
    let (vector, count) = cats[i];
    let k_min = remaining.saturating_sub(rem_cards[i + 1]);
    let k_max = remaining.min(count);
    let mut sum = 0.0f64;
    for k in k_min..=k_max {
        let w = choose_f64(count, k);
        if w == 0.0 {
            continue;
        }
        let next_acc = if k == 0 {
            acc
        } else {
            canonicalize(add_scaled(&acc, &vector, k), need, bucket_need)
        };
        let sub = suffix(
            i + 1,
            remaining - k,
            next_acc,
            cats,
            rem_cards,
            rem_max_per_card,
            need,
            bucket_need,
            memo,
        )?;
        sum += w * sub;
    }
    memo.insert(key, sum);
    Some(sum)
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
    if variant::env_once!(bool, std::env::var("V8_LIFE_BURN").as_deref() == Ok("stationary")) {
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
