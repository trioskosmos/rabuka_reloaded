//! Fair online Bayesian opponent belief estimator (`docs/MATH_SOLVER_DESIGN.md` §2.3).
//!
//! Reads ONLY the opponent's revealed public zones (`stage`, `waitroom`,
//! `success_live_card_zone`) — never `opp.hand` or `opp.main_deck` — and
//! updates a Beta-Binomial posterior over their deck's blade-heart yield
//! (prior mean 0.70, strength 10.0) to calibrate `OppModel`.
//!
//! `V15_OPP_LIVE_DEPLETE=1` (default OFF) adds a true 控え室カウント correction:
//! the opponent's publicly spent Lives (`waitroom` + `success`) are removed
//! from the mirror score pool by printed `card_no`, not by instance id. The
//! surviving count also scales `pass_prob` by the hypergeometric chance that
//! their public hand still holds a Live, so a live-starved opponent is no
//! longer priced as able to show up.

use std::collections::HashMap;

use crate::bot::v8_model::{self, OppModel, SCORE_SLOTS};
use crate::card::{CardDatabase, CardType};
use crate::game_state::GameState;
use crate::types::ArcStr;

use super::variant;

/// Whether the opponent-public live-depletion arm is enabled.
#[inline]
fn opp_live_depletion_enabled() -> bool {
    variant::env_once!(bool, variant::env_flag("V15_OPP_LIVE_DEPLETE"))
}

/// Record one publicly spent Live by its BASE card number (print-independent
/// identity: `-R` / `-P` / `-SEC` printings of one number are one card).
/// Instance ids cannot be used here: the two seats own different copies of
/// the same print.
fn note_spent_live(out: &mut HashMap<ArcStr, usize>, db: &CardDatabase, cid: i16) {
    let Some(card) = db.get_card(cid) else { return };
    if card.card_type != CardType::Live {
        return;
    }
    *out.entry(ArcStr::from(card.base_card_no())).or_insert(0) += 1;
}

/// Live card numbers the opponent has publicly spent, with multiplicity.
///
/// Reads only `waitroom` and `success_live_card_zone`. Face-up committed lives
/// are deliberately excluded: callers condition on the committed count `k`,
/// so subtracting them here would double-count the same information.
pub fn opponent_public_spent_live_numbers(
    gs: &GameState,
    me: u8,
    db: &CardDatabase,
) -> HashMap<ArcStr, usize> {
    let opp = gs.seat_player(1 - me);
    let mut out = HashMap::new();
    for &cid in &opp.waitroom.cards {
        note_spent_live(&mut out, db, cid);
    }
    for &cid in &opp.success_live_card_zone.cards {
        note_spent_live(&mut out, db, cid);
    }
    out
}

/// Live card numbers the opponent is KNOWN to hold in hand: cards watched
/// entering their hand from a public zone (waitroom recovery, revealed
/// pool). Unlike spent lives these cards are still in the hidden pool —
/// but their identity is certain, so the mirror histogram removes them by
/// the same mechanism, and a known Live in hand makes "holds a live"
/// certain instead of a hypergeometric estimate. Reads only the recorder's
/// public-observation list, never the hand itself.
pub fn opponent_known_hand_live_numbers(
    gs: &GameState,
    me: u8,
    db: &CardDatabase,
) -> HashMap<ArcStr, usize> {
    let mut out = HashMap::new();
    for &cid in gs.publicly_seen_hand_cards_for((1 - me) as usize) {
        note_spent_live(&mut out, db, cid);
    }
    out
}

/// Add one mirror-pool Live to the score histogram, unless it is cancelled by
/// a publicly spent card number of the opponent's.
fn note_mirror_live(
    hist: &mut [f64; 8],
    total: &mut f64,
    removed: &mut usize,
    spent: &mut HashMap<ArcStr, usize>,
    db: &CardDatabase,
    cid: i16,
) {
    let Some(card) = db.get_card(cid) else { return };
    if card.card_type != CardType::Live {
        return;
    }
    // Base number, not printing: the opponent may have spent a `-SD` copy of a
    // card mirrored here as `-SRL` (same card, AGENTS.md identity rule).
    if let Some(n) = spent.get_mut(card.base_card_no().as_str()) {
        if *n > 0 {
            *n -= 1;
            *removed += 1;
            return;
        }
    }
    let s = v8_model::printed_score(db, cid).clamp(0, 7);
    hist[s as usize] += 1.0;
    *total += 1.0;
}

/// Pure form of the mirror pool build: `spent` is consumed (decremented) as
/// matching card numbers are found in `me`'s zones. Exposed for tests so the
/// correction can be verified without setting process-wide env flags.
pub fn live_score_histogram_with_spent(
    gs: &GameState,
    me: u8,
    db: &CardDatabase,
    spent: &mut HashMap<ArcStr, usize>,
) -> ([f64; 8], f64, usize) {
    let p = gs.seat_player(me);
    let mut hist = [0.0f64; 8];
    let mut total = 0.0f64;
    let mut removed = 0usize;
    for &cid in p
        .main_deck
        .cards
        .iter()
        .chain(&p.hand.cards)
        .chain(&p.waitroom.cards)
        .chain(&p.success_live_card_zone.cards)
        .chain(&p.live_card_zone.cards)
    {
        note_mirror_live(&mut hist, &mut total, &mut removed, spent, db, cid);
    }
    (hist, total, removed)
}

/// Distribution of a single Live card's PRINTED score over `me`'s known card
/// pool (deck, hand, waitroom, success zone, live zone), plus the number of
/// lives removed by the opponent-public depletion arm.
///
/// Mirror assumption, stated rather than hidden: the opponent's decklist is
/// hidden, and this project measures mirror matchups, so `me`'s own list is the
/// best available stand-in — exactly the substitution `v8_model` already makes
/// for the opponent's yell yield and `FlipSampler`.
pub fn live_score_histogram(
    gs: &GameState,
    me: u8,
    db: &CardDatabase,
) -> ([f64; 8], f64, usize) {
    let deplete = opp_live_depletion_enabled();
    let mut spent = if deplete {
        opponent_public_spent_live_numbers(gs, me, db)
    } else {
        HashMap::new()
    };
    // Known-hand lives are certain information, not an estimate gated by
    // the depletion arm: fold them into the same mirror-pool removal.
    for (no, n) in opponent_known_hand_live_numbers(gs, me, db) {
        *spent.entry(no).or_insert(0) += n;
    }
    let (hist, total, removed) = live_score_histogram_with_spent(gs, me, db, &mut spent);
    log::debug!(
        "v15 belief live pool t{} me{} deplete={} removed={} total={:.1} hist={:?}",
        gs.turn_number,
        me,
        deplete,
        removed,
        total,
        &hist[..],
    );
    (hist, total, removed)
}

/// `P(opponent's committed set totals exactly s)` given that they committed
/// `k` face-down Live cards and that their decklist mirrors ours.
///
/// This is the piece `OppModel` was missing: its `score_dist` is derived from
/// the opponent's BOARD SUPPLY (can they reach band `s`), which ignores the one
/// number rule 8.2.2 makes public — how many cards they set. A one-card set can
/// only score what one Live prints; a three-card set cannot score 1. The score
/// comparison decides the majority of live phases and the deciding margin is a
/// single point, so conditioning the shape on `k` is worth real equity.
///
/// Returns `None` when `k == 0` (they did not commit — nothing to condition) or
/// when no Live card is known, so the caller keeps the shipped distribution.
pub fn opp_score_dist_by_count(
    gs: &GameState,
    me: u8,
    db: &CardDatabase,
    k: usize,
    blades: i32,
) -> Option<[f64; SCORE_SLOTS]> {
    if k == 0 {
        return None;
    }
    let (hist, total, removed) = live_score_histogram(gs, me, db);
    log::debug!(
        "v15 belief count dist t{} me{} k={} removed={} total={:.1}",
        gs.turn_number,
        me,
        k,
        removed,
        total,
    );
    convolve_live_scores(&hist, total, k, blades)
}

/// The pure part of [`opp_score_dist_by_count`]: `k`-fold convolution of a
/// single-Live printed-score histogram, then the yell `[スコア+1]` icon spread.
///
/// Split out so the distribution itself is testable without a `GameState`.
pub fn convolve_live_scores(
    hist: &[f64; 8],
    total: f64,
    k: usize,
    blades: i32,
) -> Option<[f64; SCORE_SLOTS]> {
    if k == 0 || total <= 0.0 {
        return None;
    }
    let mut single = [0.0f64; 8];
    for (s, w) in hist.iter().enumerate() {
        single[s] = *w / total;
    }

    // k-fold convolution of the single-card printed score (k <= 3 by rule
    // 8.2.1, but the loop is written generally and saturates at the top slot).
    let mut sum = [0.0f64; SCORE_SLOTS];
    sum[0] = 1.0;
    for _ in 0..k {
        let mut next = [0.0f64; SCORE_SLOTS];
        for (a, &pa) in sum.iter().enumerate() {
            if pa <= 0.0 {
                continue;
            }
            for (b, &pb) in single.iter().enumerate() {
                if pb <= 0.0 {
                    continue;
                }
                let dst = (a + b).min(SCORE_SLOTS - 1);
                next[dst] += pa * pb;
            }
        }
        sum = next;
    }

    // Yell `[スコア+1]` icons: the same binomial the own-check score
    // distribution uses (~14% of cards carry the icon), so both sides of the
    // comparison price icons the same way.
    let n = blades.max(0) as usize;
    if n > 0 {
        const P_ICON: f64 = 0.14;
        let max_k = n.min(3);
        let mut icon = [0.0f64; 4];
        let mut comb = 1.0f64;
        for (k2, slot) in icon.iter_mut().enumerate().take(max_k + 1) {
            if k2 > 0 {
                comb = comb * (n - k2 + 1) as f64 / k2 as f64;
            }
            *slot = comb * P_ICON.powi(k2 as i32) * (1.0 - P_ICON).powi((n - k2) as i32);
        }
        let mut shifted = [0.0f64; SCORE_SLOTS];
        for (a, &pa) in sum.iter().enumerate() {
            if pa <= 0.0 {
                continue;
            }
            for (b, &pb) in icon.iter().enumerate() {
                if pb <= 0.0 {
                    continue;
                }
                let dst = (a + b).min(SCORE_SLOTS - 1);
                shifted[dst] += pa * pb;
            }
        }
        sum = shifted;
    }

    let norm: f64 = sum.iter().sum();
    if norm <= 1e-12 {
        return None;
    }
    for w in &mut sum {
        *w /= norm;
    }
    Some(sum)
}

/// Distribution of the score a RATIONAL opponent reaches by selecting the
/// best `k` live cards from a hidden hand of `hand_size` cards drawn from a
/// known mirror pool.
///
/// This is the piece `OppModel::score_dist` is missing. The shipped shape is
/// derived from board SUPPLY plus a yield prior, i.e. it prices a RANDOM set.
/// The documented measurement (1,324 decisions, `V8_CAL2`) is that the model's
/// expected opponent score is 1.67 against a realised 2.60, and the error
/// GROWS with the turn. A rational opponent does not draw a random set: they
/// keep the highest-scoring lives their hand offers. Constant score bias and
/// sampled yield were both measured negative, which is consistent with a
/// SELECTION error rather than a level error.
///
/// `hist[s]` counts mirror-pool live cards printing score `s`; `pool_n` is the
/// size of the whole mirror pool (lives and non-lives). Hand composition is
/// hypergeometric; for a hand holding `m` lives the opponent keeps the top
/// `min(k, m)` printed scores, and the yell `[スコア+1]` icons are applied by
/// reusing [`convolve_live_scores`] on the selected point mass.
///
/// `m` is capped at 3 because a set cannot hold more than three lives; the
/// tail is renormalised away. Returns `None` on degenerate inputs.
pub fn hidden_hand_score_dist(
    hist: &[f64; 8],
    pool_n: usize,
    hand_size: usize,
    k: usize,
    blades: i32,
) -> Option<[f64; SCORE_SLOTS]> {
    let lives: f64 = hist.iter().sum();
    if k == 0 || hand_size == 0 || lives <= 0.0 || pool_n < hand_size {
        return None;
    }
    let n = pool_n as f64;
    let choose = |a: f64, b: usize| -> f64 {
        (0..b).fold(1.0f64, |acc, i| acc * (a - i as f64) / (i as f64 + 1.0))
    };
    let denom = choose(n, hand_size);
    if denom <= 0.0 {
        return None;
    }

    let mut out = [0.0f64; SCORE_SLOTS];
    let mut weight_sum = 0.0f64;
    let max_m = hand_size.min(lives.ceil() as usize).min(3);
    for m in 0..=max_m {
        let mass = choose(lives, m) * choose(n - lives, hand_size - m) / denom;
        if mass <= 0.0 {
            continue;
        }
        weight_sum += mass;
        if m == 0 {
            out[0] += mass;
            continue;
        }
        let p: [f64; 8] = std::array::from_fn(|s| hist[s] / lives);
        // Enumerate ordered score tuples; each tuple's product is its
        // probability, and the top-k sum is invariant to ordering.
        let mut idx = [0usize; 3];
        'tuples: loop {
            let mut prob = 1.0f64;
            let mut scores = [0usize; 3];
            for j in 0..m {
                let s = idx[j];
                prob *= p[s];
                scores[j] = s;
            }
            if prob > 0.0 {
                scores[..m].sort_unstable();
                let selected: usize = scores[m - k.min(m)..m].iter().sum();
                // Yell `[スコア+1]` icons: the same ~14% binomial the own-check
                // distribution uses, applied to the SELECTED score directly so
                // a three-life set can reach the top score slot (clamped).
                let n_icons = blades.max(0) as usize;
                let mut comb = 1.0f64;
                for b in 0..=n_icons.min(3) {
                    if b > 0 {
                        comb = comb * (n_icons - b + 1) as f64 / b as f64;
                    }
                    let icon_p = comb * 0.14f64.powi(b as i32) * 0.86f64.powi((n_icons - b) as i32);
                    let dst = (selected + b).min(SCORE_SLOTS - 1);
                    out[dst] += mass * prob * icon_p;
                }
            }
            let mut j = m;
            while j > 0 {
                j -= 1;
                idx[j] += 1;
                if idx[j] < 8 {
                    continue 'tuples;
                }
                idx[j] = 0;
            }
            break;
        }
    }
    if weight_sum <= 0.0 {
        return None;
    }
    let total: f64 = out.iter().sum();
    if total <= 1e-12 {
        return None;
    }
    for w in &mut out {
        *w /= total;
    }
    Some(out)
}

/// `P(a hand of `hand` cards from `pool_n` cards holds >= 1 of `lives` lives)`.
///
/// This is the pass-side counterpart of the score histogram: once the
/// opponent's publicly spent Lives are removed from the mirror pool, a
/// public hand size is enough to know they cannot commit at all. Uses only
/// counts, so it can never read a hidden card identity.
pub fn chance_hand_holds_a_live(pool_n: usize, lives: usize, hand: usize) -> Option<f64> {
    if hand > pool_n || lives > pool_n {
        return None;
    }
    if hand == 0 || lives == 0 {
        return Some(0.0);
    }
    if lives == pool_n {
        return Some(1.0);
    }
    let mut p_none = 1.0f64;
    for i in 0..hand {
        let num = (pool_n - lives) as i64 - i as i64;
        let den = pool_n as i64 - i as i64;
        if num <= 0 {
            p_none = 0.0;
            break;
        }
        p_none *= num as f64 / den as f64;
    }
    Some((1.0 - p_none).clamp(0.0, 1.0))
}

/// Blend `into` toward `other` with weight `w`, then renormalise.
fn blend_into(into: &mut [f64; SCORE_SLOTS], other: &[f64; SCORE_SLOTS], w: f64) {
    let w = w.clamp(0.0, 1.0);
    for (dst, src) in into.iter_mut().zip(other.iter()) {
        *dst = (1.0 - w) * *dst + w * *src;
    }
    let total: f64 = into.iter().sum();
    if total > 1e-12 {
        for v in into.iter_mut() {
            *v /= total;
        }
    }
}

/// Compute the posterior expected blade-heart yield per yell flip for `opp`
/// using only revealed public cards.
pub fn opponent_blade_yield_posterior(gs: &GameState, me: u8, db: &CardDatabase) -> (f64, usize) {
    let opp = gs.seat_player(1 - me);
    let mut n_obs = 0usize;
    let mut total_bh = 0.0f64;

    let mut inspect = |cid: i16| {
        if cid < 0 {
            return;
        }
        let Some(card) = db.get_card(cid) else { return };
        n_obs += 1;
        let (total, _) = v8_model::card_yell_icons_fast(card, None);
        let bh_sum: i32 = total.iter().map(|&x| i32::from(x.max(0))).sum();
        total_bh += bh_sum as f64;
    };

    for &cid in &opp.stage.stage {
        inspect(cid);
    }
    for &cid in &opp.waitroom.cards {
        inspect(cid);
    }
    for &cid in &opp.success_live_card_zone.cards {
        inspect(cid);
    }

    const PRIOR_MEAN: f64 = 0.70;
    const PRIOR_STRENGTH: f64 = 10.0;
    let post = (PRIOR_STRENGTH * PRIOR_MEAN + total_bh) / (PRIOR_STRENGTH + n_obs as f64);
    (post, n_obs)
}

/// Build an `OppModel` calibrated with:
/// 1. Fair public-zone posterior blade-heart yield (`stage`, `waitroom`, `success`).
/// 2. Visible opponent stage `LiveStart` score-buff threat (`ライブ開始時` + `スコアを＋`)
///    shifted gently onto `opp.score_dist` so `v11` is not blindsided by +1/+2 buffs.
pub fn build_calibrated_opp_model(gs: &GameState, me: u8, db: &CardDatabase) -> OppModel {
    let mut opp = OppModel::build_for_solver(gs, me, db);
    let (post_yield, n_obs) = opponent_blade_yield_posterior(gs, me, db);
    if n_obs >= 4 && opp.pass_prob > 0.0 && opp.pass_prob < 1.0 {
        // Gently shift opponent pass probability by posterior yield ratio relative to 0.70 baseline.
        let ratio = (post_yield / 0.70).clamp(0.75, 1.30);
        let logit = (opp.pass_prob / (1.0 - opp.pass_prob)).ln();
        let adj_logit = logit + 0.60 * ratio.ln();
        opp.pass_prob = (1.0 / (1.0 + (-adj_logit).exp())).clamp(0.01, 0.99);
    }

    // Account for opponent's public hand size and visible active stage `LiveStart`
    // score / blade / heart / requirement buffs.
    let opp_player = gs.seat_player(1 - me);
    let opp_hand_len = opp_player.hand.cards.len();
    let opp_zone_len = opp_player.live_card_zone.cards.len();

    // If opponent has 0 cards in hand and nothing set, they cannot perform a live.
    if opp_hand_len == 0 && opp_zone_len == 0 {
        opp.pass_prob = 0.0;
        return opp;
    }

    // If opponent has only 1 card in hand and nothing set yet, they cannot play
    // a 2-live 7+pt combo; gently trim the high-score tail and renormalize.
    if opp_hand_len == 1 && opp_zone_len == 0 {
        let mut sum = 0.0f64;
        for (s, p) in opp.score_dist.iter_mut().enumerate() {
            if s >= 7 {
                *p *= 0.25;
            }
            sum += *p;
        }
        if sum > 1e-9 {
            for p in &mut opp.score_dist {
                *p /= sum;
            }
        }
    }

    // True 控え室カウント on the PASS side. Uses only public zone counts (never
    // reads hidden card identities):
    // - True remaining hidden pool = `opp.hand + opp.main_deck (+ face-down live_zone)`
    //   (subtracting ALL public opponent cards, not just spent Lives).
    // - Scales `opp.pass_prob` by the *relative* ratio `p_post / p_prior` so
    //   undepleted turns have zero double-counting bias, live-starved opponents
    //   drop toward 0 (hard 0 when `remaining_lives == 0`), and live-loaded
    //   remaining decks boost `pass_prob`.
    // - Guarded to after opponent's Main phase (or non-Main phases) so waitroom
    //   recovery in Main does not cause false starvation.
    let opp_main_done = gs.current_phase != crate::game_state::Phase::Main
        || opp_player.is_first_attacker;
    let opp_face_down_len = if !opp_player.live_card_zone.face_up {
        opp_zone_len
    } else {
        0
    };
    let opp_draw_n = opp_hand_len + opp_face_down_len;
    if opp_live_depletion_enabled() && opp_main_done && opp_draw_n > 0 {
        let (_, remaining_f, removed) = live_score_histogram(gs, me, db);
        let remaining_lives = remaining_f.round().max(0.0) as usize;
        let total_lives = remaining_lives + removed;
        let opp_hidden_n = opp_hand_len + opp_player.main_deck.cards.len() + opp_face_down_len;
        let me_player = gs.seat_player(me);
        let full_deck_n = me_player.main_deck.cards.len()
            + me_player.hand.cards.len()
            + me_player.waitroom.cards.len()
            + me_player.success_live_card_zone.cards.len()
            + me_player.live_card_zone.cards.len()
            + me_player.stage.stage.iter().filter(|&&c| c >= 0).count();
        let before = opp.pass_prob;
        // A Live publicly watched into the opponent's hand is certainly
        // held: "holds a live" is 1.0, never a starvation-zero.
        let known_hand_lives: usize =
            opponent_known_hand_live_numbers(gs, me, db).values().sum();
        if remaining_lives == 0 && total_lives > 0 && known_hand_lives == 0 {
            opp.pass_prob = 0.0;
            log::debug!(
                "v15 belief starvation-zero t{} me{} removed={} hidden_n={} draw_n={} pass {:.4}->0.0000",
                gs.turn_number,
                me,
                removed,
                opp_hidden_n,
                opp_draw_n,
                before,
            );
        } else if let (Some(p_post_raw), Some(p_prior)) = (
            chance_hand_holds_a_live(opp_hidden_n, remaining_lives.min(opp_hidden_n), opp_draw_n.min(opp_hidden_n)),
            chance_hand_holds_a_live(full_deck_n, total_lives.min(full_deck_n), opp_draw_n.min(full_deck_n)),
        ) {
            let p_post = if known_hand_lives > 0 { 1.0 } else { p_post_raw };
            if p_prior > 1e-6 {
                let ratio = (p_post / p_prior).clamp(0.35, 1.35);
                opp.pass_prob = (opp.pass_prob * ratio).clamp(0.0, 0.99);
                log::debug!(
                    "v15 belief starvation-ratio t{} me{} removed={} lives={}/{} hidden_n={} draw_n={} p_post={:.4} p_prior={:.4} ratio={:.3} pass {:.4}->{:.4}",
                    gs.turn_number,
                    me,
                    removed,
                    remaining_lives,
                    total_lives,
                    opp_hidden_n,
                    opp_draw_n,
                    p_post,
                    p_prior,
                    ratio,
                    before,
                    opp.pass_prob,
                );
            }
        }
    }

    let mut visible_score_buff_count = 0usize;
    let mut visible_check_buff_count = 0usize;
    for &cid in &opp_player.stage.stage {
        if cid < 0 {
            continue;
        }
        if gs.mods.get_orientation_modifier(cid) == Some("wait") {
            continue;
        }
        if let Some(card) = db.get_card(cid) {
            let txt: &str = &card.ability;
            if txt.contains("ライブ開始時") {
                if txt.contains("スコアを＋") || txt.contains("スコアを+") {
                    visible_score_buff_count += 1;
                }
                if txt.contains("ブレードを＋")
                    || txt.contains("ブレードを+")
                    || txt.contains("ハートを＋")
                    || txt.contains("ハートを+")
                    || txt.contains("必要ハート")
                {
                    visible_check_buff_count += 1;
                }
            }
        }
    }
    if visible_check_buff_count > 0 && opp.pass_prob > 0.0 && opp.pass_prob < 1.0 {
        let boost = (0.20 * visible_check_buff_count as f64).min(0.45);
        let logit = (opp.pass_prob / (1.0 - opp.pass_prob)).ln();
        opp.pass_prob = (1.0 / (1.0 + (-(logit + boost)).exp())).clamp(0.01, 0.99);
    }
    if visible_score_buff_count > 0 {
        let shift_prob = (0.45 * visible_score_buff_count as f64).min(0.80);
        let n = opp.score_dist.len();
        let mut shifted = vec![0.0f64; n];
        for s in 0..n {
            let p = opp.score_dist[s];
            if p <= 0.0 {
                continue;
            }
            shifted[s] += p * (1.0 - shift_prob);
            shifted[(s + 1).min(n - 1)] += p * shift_prob;
        }
        for (dst, src) in opp.score_dist.iter_mut().zip(shifted.iter()) {
            *dst = *src;
        }
    }

    // Condition the score distribution on the PUBLIC committed count (8.2.2).
    //
    // MEASURED NEGATIVE, default OFF: at `count_w = 0.55` this cost 0.75pp on
    // `aqours_cup` (301-99 vs 304-96), and raising the opponent's score centre
    // (`V8_OPP_SCORE_BIAS=1/2`) also lost (298/297). The count is real public
    // information, but the supply-derived shape is better calibrated than the
    // unconditional printed-score convolution, which ignores that a rational
    // opponent CHOOSES high-scoring lives. Kept as a re-runnable ablation.
    let count_w = variant::env_once!(f64, variant::env_f64("V15_COUNT_SCORE_W", 0.0, 0.0, 1.0));
    if count_w > 0.0 && opp_zone_len > 0 {
        let blades = v8_model::active_blades(gs, 1 - me, db);
        if let Some(counted) = opp_score_dist_by_count(gs, me, db, opp_zone_len, blades) {
            blend_into(&mut opp.score_dist, &counted, count_w);
            log::debug!(
                "v15 belief t{} me{} zone={} count_w={:.2} score_dist={:?}",
                gs.turn_number,
                me,
                opp_zone_len,
                count_w,
                &opp.score_dist[..8],
            );
        }
    }

    // `V15_HIDDEN_HAND_W`: price the opponent as SELECTING the best lives from
    // a hidden hand, not as holding a random set. The supply-derived shape
    // under-predicts by ~0.93 points and the error grows with the turn; a
    // constant bias and sampled yield both measured negative, so the missing
    // piece is selection. Default OFF until the paired gate clears.
    let hidden_w = variant::env_once!(f64, variant::env_f64("V15_HIDDEN_HAND_W", 0.0, 0.0, 1.0));
    if hidden_w > 0.0 {
        let (hist, _, removed) = live_score_histogram(gs, me, db);
        let me_player = gs.seat_player(me);
        // The depleted lives left the mirror pool entirely, so the
        // hypergeometric denominator must shrink by the same count.
        let pool_n = (me_player.main_deck.cards.len()
            + me_player.hand.cards.len()
            + me_player.waitroom.cards.len()
            + me_player.success_live_card_zone.cards.len()
            + me_player.live_card_zone.cards.len()
            + me_player.stage.stage.iter().filter(|&&c| c >= 0).count())
        .saturating_sub(removed);
        log::debug!(
            "v15 belief hidden pool t{} me{} deplete={} removed={} pool_n={}",
            gs.turn_number,
            me,
            opp_live_depletion_enabled(),
            removed,
            pool_n,
        );
        let hand_size = opp_player.hand.cards.len();
        let k = variant::env_once!(f64, variant::env_f64("V15_HIDDEN_HAND_K", 1.0, 1.0, 3.0)) as usize;
        let blades = v8_model::active_blades(gs, 1 - me, db);
        if let Some(selected) = hidden_hand_score_dist(&hist, pool_n, hand_size, k, blades) {
            blend_into(&mut opp.score_dist, &selected, hidden_w);
            log::debug!(
                "v15 belief hidden t{} me{} hand={} k={} w={:.2} dist={:?}",
                gs.turn_number,
                me,
                hand_size,
                k,
                hidden_w,
                &opp.score_dist[..8],
            );
        }
    }

    opp
}
