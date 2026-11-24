//! Exact 18-state outer Bellman DP over `(my_successes, opp_successes, is_first_attacker)`.
//!
//! Encodes rules `1.2.1.1` (race to 3), `1.2.1.2` (simultaneous 3-3 draw),
//! `8.4.6.2` & `8.4.7.1` (tie places for both, EXCEPT a player at 2 successes
//! cannot place on a tie), and `8.4.13` (sole placer becomes first attacker).

use crate::bot::v8_model::{OppModel, SCORE_SLOTS};

/// Exact win-probability value table `V[s1][s2][first]` in `[-1.0, 1.0]`,
/// where `s1` = my successes (`0..=2`), `s2` = opp successes (`0..=2`),
/// `first` = `1` if I am first attacker next turn else `0`.
#[derive(Clone, Copy, Debug)]
pub struct MacroValueTable {
    pub v: [[[f64; 2]; 3]; 3],
}

impl MacroValueTable {
    /// Solve the 18-state Bellman equation via exact value iteration under a
    /// balanced baseline per-turn transition distribution `(p_win, p_lose, p_tie, p_none)`
    /// with slight second-attacker information advantage `second_edge`.
    pub fn solve(p_win: f64, p_tie: f64, p_none: f64, second_edge: f64) -> Self {
        let mut v = [[[0.0f64; 2]; 3]; 3];
        let p_lose_base = (1.0 - p_win - p_tie - p_none).max(0.0);
        let discount = 0.985;

        for _ in 0..80 {
            let prev = v;
            for s1 in 0..3usize {
                for s2 in 0..3usize {
                    for first in 0..2usize {
                        // Second attacker (`first == 0`) sees first attacker's set count (8.2.2).
                        let delta = if first == 1 { -second_edge } else { second_edge };
                        let pw = (p_win + delta).clamp(0.05, 0.85);
                        let pl = (p_lose_base - delta).clamp(0.05, 0.85);
                        let pt = p_tie.clamp(0.0, 1.0 - pw - pl);
                        let pn = (1.0 - pw - pl - pt).max(0.0);

                        let v_win = Self::lookup(&prev, s1 + 1, s2, true);
                        let v_lose = Self::lookup(&prev, s1, s2 + 1, false);
                        let (ts1, ts2) = tie_next_scores(s1, s2);
                        let v_tie = Self::lookup(&prev, ts1, ts2, first == 1);
                        let v_none = prev[s1][s2][first];

                        v[s1][s2][first] =
                            discount * (pw * v_win + pl * v_lose + pt * v_tie + pn * v_none);
                    }
                }
            }
        }
        Self { v }
    }

    /// Default calibrated table matching measured Rabuka check rates
    /// (`p_win ≈ 0.36`, `p_lose ≈ 0.36`, `p_tie ≈ 0.14`, `p_none ≈ 0.14`, `second_edge = 0.02`).
    pub fn default_table() -> Self {
        Self::solve(0.36, 0.14, 0.14, 0.02)
    }

    /// Board-lead-conditioned table: `board_adv` in `[-0.14, 0.14]` shifts
    /// future-turn win/loss expectations so being ahead on stage induces
    /// risk-aversion while being behind induces risk-seeking.
    pub fn for_board_advantage(board_adv: f64) -> Self {
        let adv = board_adv.clamp(-0.14, 0.14);
        let key = adv.to_bits();
        // `board_adv` is derived from small integer heart/blade counts, so a
        // decision sees only a few dozen distinct values. Direct-map the exact
        // f64 bits into 256 slots: O(1) lookup AND no eviction before reuse, so
        // the 80-iteration value iteration runs once per distinct board lead
        // instead of once per DAG leaf. The key check keeps values bit-identical.
        thread_local! {
            static CACHE: std::cell::RefCell<[(u64, MacroValueTable); 256]> =
                std::cell::RefCell::new([(u64::MAX, MacroValueTable { v: [[[0.0; 2]; 3]; 3] }); 256]);
        }
        let slot = (key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 56) as usize & 255;
        CACHE.with(|c| {
            let mut entries = c.borrow_mut();
            let (cached_key, cached) = entries[slot];
            if cached_key == key {
                return cached;
            }
            let tbl = Self::solve(0.36 + adv, 0.14, 0.14, 0.02);
            entries[slot] = (key, tbl);
            tbl
        })
    }

    #[inline]
    pub fn lookup(v: &[[[f64; 2]; 3]; 3], s1: usize, s2: usize, i_am_first: bool) -> f64 {
        if s1 >= 3 && s2 >= 3 {
            return 0.0;
        }
        if s1 >= 3 {
            return 1.0;
        }
        if s2 >= 3 {
            return -1.0;
        }
        v[s1][s2][usize::from(i_am_first)]
    }

    #[inline]
    pub fn value(&self, s1: usize, s2: usize, i_am_first: bool) -> f64 {
        Self::lookup(&self.v, s1, s2, i_am_first)
    }

    /// Expected post-check macro value `E[V(s1', s2', tau')]` for a live check
    /// with own pass probability `p_pass`, exact own final-score distribution
    /// `my_score_dist: &[(score, prob)]` (incorporating binomial `スコア+1` yell
    /// flips), and opponent distribution `opp`.
    pub fn expected_check_value_dist(
        &self,
        p_pass: f64,
        my_score_dist: &[(i32, f64)],
        my_success: usize,
        i_am_first_now: bool,
        opp: &OppModel,
    ) -> f64 {
        let opp_success = opp.success;
        let p_opp = opp.pass_prob.clamp(0.0, 1.0);
        let p_me = p_pass.clamp(0.0, 1.0);

        let opp_sum: f64 = opp
            .score_dist
            .iter()
            .take(SCORE_SLOTS)
            .copied()
            .filter(|&x| x > 0.0)
            .sum();

        let mut p_beat = 0.0f64;
        let mut p_tie_score = 0.0f64;
        let mut p_lose_score = 0.0f64;

        if opp_sum > 1e-12 && !my_score_dist.is_empty() {
            let my_sum: f64 = my_score_dist.iter().map(|&(_, pr)| pr.max(0.0)).sum();
            let my_norm = if my_sum > 1e-12 { my_sum } else { 1.0 };
            for &(ms, mp) in my_score_dist {
                if mp <= 0.0 {
                    continue;
                }
                let pm = mp / my_norm;
                for (os_idx, &op) in opp.score_dist.iter().enumerate().take(SCORE_SLOTS) {
                    if op <= 0.0 {
                        continue;
                    }
                    let joint = pm * (op / opp_sum);
                    let opp_s = os_idx as i32;
                    if ms > opp_s {
                        p_beat += joint;
                    } else if ms == opp_s {
                        p_tie_score += joint;
                    } else {
                        p_lose_score += joint;
                    }
                }
            }
        } else {
            p_tie_score = 1.0;
        }

        let p_me_alone = p_me * (1.0 - p_opp) + p_me * p_opp * p_beat;
        let p_opp_alone = (1.0 - p_me) * p_opp + p_me * p_opp * p_lose_score;
        let p_tie = p_me * p_opp * p_tie_score;
        let p_none = (1.0 - p_me) * (1.0 - p_opp);

        let v_me_alone = self.value(my_success + 1, opp_success, true);
        let v_opp_alone = self.value(my_success, opp_success + 1, false);
        let (ts1, ts2) = tie_next_scores(my_success, opp_success);
        let v_tie = self.value(ts1, ts2, i_am_first_now);
        let v_none = self.value(my_success, opp_success, i_am_first_now);

        p_me_alone * v_me_alone
            + p_opp_alone * v_opp_alone
            + p_tie * v_tie
            + p_none * v_none
    }

    /// Scalar-score convenience wrapper around `expected_check_value_dist`.
    pub fn expected_check_value(
        &self,
        p_pass: f64,
        my_score: i32,
        my_success: usize,
        i_am_first_now: bool,
        opp: &OppModel,
    ) -> f64 {
        self.expected_check_value_dist(p_pass, &[(my_score, 1.0)], my_success, i_am_first_now, opp)
    }

    /// Exact zero-sum payoff `(E[V(sigma')], P(game continues))` between two
    /// arbitrary `(p_pass, score_dist)` distributions. Used by the adversarial
    /// sealed-bid live-phase matrix solver (`live_game.rs`).
    #[allow(clippy::too_many_arguments)]
    pub fn check_payoff_pair(
        &self,
        p_me: f64,
        my_score_dist: &[(i32, f64)],
        p_opp: f64,
        opp_score_dist: &[(i32, f64)],
        my_success: usize,
        opp_success: usize,
        i_am_first_now: bool,
    ) -> (f64, f64) {
        let (ev, p_cont, _) = self.check_payoff_pair_ext(
            p_me,
            my_score_dist,
            p_opp,
            opp_score_dist,
            my_success,
            opp_success,
            i_am_first_now,
        );
        (ev, p_cont)
    }

    /// Extended zero-sum payoff returning `(E[V(sigma')], P(game continues), P(me places))`.
    /// `p_place` counts both sole wins (`p_me_alone`) and ties where `my_success < 2`
    /// (Rule 8.4.7.1: a player at 2 successes cannot place on a tie).
    #[allow(clippy::too_many_arguments)]
    pub fn check_payoff_pair_ext(
        &self,
        p_me: f64,
        my_score_dist: &[(i32, f64)],
        p_opp: f64,
        opp_score_dist: &[(i32, f64)],
        my_success: usize,
        opp_success: usize,
        i_am_first_now: bool,
    ) -> (f64, f64, f64) {
        let pm = p_me.clamp(0.0, 1.0);
        let po = p_opp.clamp(0.0, 1.0);

        let mut p_beat = 0.0f64;
        let mut p_tie_score = 0.0f64;
        let mut p_lose_score = 0.0f64;

        if !my_score_dist.is_empty() && !opp_score_dist.is_empty() {
            let my_sum: f64 = my_score_dist.iter().map(|&(_, pr)| pr.max(0.0)).sum();
            let opp_sum: f64 = opp_score_dist.iter().map(|&(_, pr)| pr.max(0.0)).sum();
            let my_norm = if my_sum > 1e-12 { my_sum } else { 1.0 };
            let opp_norm = if opp_sum > 1e-12 { opp_sum } else { 1.0 };
            for &(ms, mp) in my_score_dist {
                if mp <= 0.0 {
                    continue;
                }
                let qm = mp / my_norm;
                for &(os, op) in opp_score_dist {
                    if op <= 0.0 {
                        continue;
                    }
                    let joint = qm * (op / opp_norm);
                    if ms > os {
                        p_beat += joint;
                    } else if ms == os {
                        p_tie_score += joint;
                    } else {
                        p_lose_score += joint;
                    }
                }
            }
        } else {
            p_tie_score = 1.0;
        }

        let p_me_alone = pm * (1.0 - po) + pm * po * p_beat;
        let p_opp_alone = (1.0 - pm) * po + pm * po * p_lose_score;
        let p_tie = pm * po * p_tie_score;
        let p_none = (1.0 - pm) * (1.0 - po);

        let v_me_alone = self.value(my_success + 1, opp_success, true);
        let v_opp_alone = self.value(my_success, opp_success + 1, false);
        let (ts1, ts2) = tie_next_scores(my_success, opp_success);
        let v_tie = self.value(ts1, ts2, i_am_first_now);
        let v_none = self.value(my_success, opp_success, i_am_first_now);

        let ev = p_me_alone * v_me_alone
            + p_opp_alone * v_opp_alone
            + p_tie * v_tie
            + p_none * v_none;

        let cont_me_alone = if my_success + 1 >= 3 { 0.0 } else { 1.0 };
        let cont_opp_alone = if opp_success + 1 >= 3 { 0.0 } else { 1.0 };
        let cont_tie = if ts1 >= 3 || ts2 >= 3 { 0.0 } else { 1.0 };
        let p_cont = (p_me_alone * cont_me_alone
            + p_opp_alone * cont_opp_alone
            + p_tie * cont_tie
            + p_none)
            .clamp(0.0, 1.0);

        let p_place = (p_me_alone + if my_success < 2 { p_tie } else { 0.0 }).clamp(0.0, 1.0);

        (ev, p_cont, p_place)
    }

    /// Exact Bellman win-probability cost of being forced to fold on a turn
    /// from `(s1, s2, i_am_first)` against an opponent passing with `p_opp`.
    #[inline]
    pub fn fold_penalty(&self, s1: usize, s2: usize, i_am_first: bool, p_opp: f64) -> f64 {
        let v_cur = self.value(s1, s2, i_am_first);
        let v_opp_win = self.value(s1, s2 + 1, false);
        (p_opp.clamp(0.0, 1.0) * (v_cur - v_opp_win)).max(0.0)
    }
}

/// Rule `8.4.6.2` & `8.4.7.1`: on a tie, both players place a success card
/// UNLESS they already have 2 successes (cannot win on a tie alone).
#[inline]
pub fn tie_next_scores(s1: usize, s2: usize) -> (usize, usize) {
    let n1 = if s1 < 2 { s1 + 1 } else { s1 };
    let n2 = if s2 < 2 { s2 + 1 } else { s2 };
    (n1, n2)
}
