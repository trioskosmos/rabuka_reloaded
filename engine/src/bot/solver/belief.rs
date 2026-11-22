//! Fair online Bayesian opponent belief estimator (`docs/MATH_SOLVER_DESIGN.md` §2.3).
//!
//! Reads ONLY the opponent's revealed public zones (`stage`, `waitroom`,
//! `success_live_card_zone`) — never `opp.hand` or `opp.main_deck` — and
//! updates a Beta-Binomial posterior over their deck's blade-heart yield
//! (prior mean 0.70, strength 10.0) to calibrate `OppModel`.

use crate::bot::v8_model::OppModel;
use crate::card::CardDatabase;
use crate::game_state::GameState;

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
        let mut hearts = crate::card::BaseHeart {
            hearts: crate::card::HeartMap::new(),
        };
        let mut total = [0u8; 8];
        let mut cheer = 0;
        crate::turn::live::process_yell_revealed_card_icons(
            card,
            None,
            &mut hearts,
            &mut total,
            &mut cheer,
        );
        let bh_sum: u32 = total.iter().map(|&x| u32::from(x)).sum();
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
    let mut opp = OppModel::build(gs, me, db);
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

    opp
}
