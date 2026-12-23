//! Small zero-sum matrix-game utilities shared by the bot solvers.
//!
//! The live-set commitment is the one decision shape in this game that is
//! genuinely simultaneous and imperfect-information: both players choose what
//! to set before the check resolves. That makes it a matrix game, and it is the
//! natural home for equilibrium reasoning instead of a heuristic ranking.
//!
//! Everything here is tabular and explicit. **No model is trained and no
//! weights exist**: CFR+ converges a strategy table, and [`nash_gap`] reports
//! how far that table is from an equilibrium. The same math is the standard
//! test bed for regret methods in poker, so a correct, measured matrix solver
//! is the foundation for any later CFR work in this engine.
//!
//! Conventions: the row player maximizes, the column player minimizes, and
//! `m[i][j]` is the row player's payoff. Matrices are expected to be
//! rectangular; degenerate shapes (0 or 1 rows/columns) are handled.

/// Expected payoff for each row action against the column strategy `col`.
pub fn row_values(m: &[Vec<f64>], col: &[f64]) -> Vec<f64> {
    m.iter()
        .map(|row| row.iter().zip(col).map(|(p, q)| p * q).sum())
        .collect()
}

/// Expected payoff for each column action against the row strategy `row`.
pub fn col_values(m: &[Vec<f64>], row: &[f64]) -> Vec<f64> {
    let cols = m.first().map_or(0, Vec::len);
    let mut out = vec![0.0; cols];
    for (i, r) in row.iter().enumerate() {
        if i >= m.len() {
            break;
        }
        for (j, p) in m[i].iter().enumerate() {
            if j < cols {
                out[j] += r * p;
            }
        }
    }
    out
}

/// Expected payoff of the profile `(row, col)`.
pub fn expected_value(m: &[Vec<f64>], row: &[f64], col: &[f64]) -> f64 {
    row_values(m, col)
        .iter()
        .zip(row)
        .map(|(v, p)| v * p)
        .sum()
}

/// Value of the best response to `strategy`.
///
/// `maximizing = true` is the row player answering a column strategy;
/// `maximizing = false` is the column player answering a row strategy (whose
/// payoff is the minimum row payoff it can force).
pub fn best_response_value(m: &[Vec<f64>], strategy: &[f64], maximizing: bool) -> f64 {
    if m.is_empty() || m[0].is_empty() {
        return 0.0;
    }
    if maximizing {
        row_values(m, strategy)
            .into_iter()
            .fold(f64::NEG_INFINITY, f64::max)
    } else {
        col_values(m, strategy)
            .into_iter()
            .fold(f64::INFINITY, f64::min)
    }
}

/// The Nash gap of a profile: the sum of both players' improvements from
/// best-responding. In a zero-sum game the profile value cancels, leaving
/// `BR_row(col) - BR_col(row)`. It is non-negative and exactly zero iff the
/// profile is a Nash equilibrium.
pub fn nash_gap(m: &[Vec<f64>], row: &[f64], col: &[f64]) -> f64 {
    best_response_value(m, col, true) - best_response_value(m, row, false)
}

/// [`nash_gap`] halved - the average per-player exploitability, the convention
/// used for poker agents. Zero iff the profile is an equilibrium.
pub fn exploitability(m: &[Vec<f64>], row: &[f64], col: &[f64]) -> f64 {
    nash_gap(m, row, col) / 2.0
}

/// Regret-matching policy target from exact per-action values.
///
/// `current` is the strategy the values were evaluated against, so the
/// baseline is its expected value `sum(current[a] * values[a])` - the same
/// baseline CFR uses. Each action's regret is `max(value - baseline, 0)`;
/// the target is the normalized positive regrets. When no action has positive
/// regret the current strategy is already optimal against these values and is
/// returned unchanged.
///
/// This is the P5 teacher: the exact one-turn DAG root values become a policy
/// target without any gradient step.
pub fn regret_matching_target(values: &[f64], current: &[f64]) -> Vec<f64> {
    if values.is_empty() {
        return Vec::new();
    }
    let n = values.len();
    let cur = |a: usize| current.get(a).copied().unwrap_or(1.0 / n as f64);
    let baseline: f64 = (0..n)
        .map(|a| cur(a) * if values[a].is_finite() { values[a] } else { 0.0 })
        .sum();
    let regrets: Vec<f64> = (0..n)
        .map(|a| {
            if values[a].is_finite() {
                (values[a] - baseline).max(0.0)
            } else {
                0.0
            }
        })
        .collect();
    let total: f64 = regrets.iter().sum();
    if total > 1e-12 {
        regrets.into_iter().map(|r| r / total).collect()
    } else {
        let cur_total: f64 = (0..n).map(cur).sum();
        if cur_total > 1e-12 {
            (0..n).map(|a| cur(a) / cur_total).collect()
        } else {
            vec![1.0 / n as f64; n]
        }
    }
}

/// Result of a tabular regret-matching solve.
#[derive(Clone, Debug, PartialEq)]
pub struct CfrSolution {
    /// Average row (maximizing) strategy.
    pub row: Vec<f64>,
    /// Average column (minimizing) strategy.
    pub col: Vec<f64>,
    /// [`nash_gap`] of the average profile.
    pub gap: f64,
    /// Expected payoff of the average profile.
    pub value: f64,
}

/// Solve a zero-sum matrix game with CFR+.
///
/// Regret matching+ (regrets clamp at zero), alternating updates (the column
/// regrets are computed against the already-updated row strategy), and linear
/// averaging (iteration `t` weighs `t`). This is the tabular core the poker
/// literature converges with; `iters` is the only budget.
pub fn solve_cfr_plus(m: &[Vec<f64>], iters: usize) -> CfrSolution {
    let rows = m.len();
    let cols = m.first().map_or(0, Vec::len);
    if rows == 0 || cols == 0 {
        return CfrSolution {
            row: Vec::new(),
            col: Vec::new(),
            gap: 0.0,
            value: 0.0,
        };
    }

    let mut reg_r = vec![0.0f64; rows];
    let mut reg_c = vec![0.0f64; cols];
    let mut strat_r = vec![1.0 / rows as f64; rows];
    let mut strat_c = vec![1.0 / cols as f64; cols];
    let mut avg_r = vec![0.0f64; rows];
    let mut avg_c = vec![0.0f64; cols];

    for t in 1..=iters.max(1) {
        // Row player: regret for each action vs the current column strategy.
        let u_r = row_values(m, &strat_c);
        let v_r: f64 = u_r.iter().zip(&strat_r).map(|(u, p)| u * p).sum();
        let mut sum_r = 0.0;
        for i in 0..rows {
            reg_r[i] = (reg_r[i] + u_r[i] - v_r).max(0.0);
            sum_r += reg_r[i];
        }
        if sum_r > 1e-12 {
            for i in 0..rows {
                strat_r[i] = reg_r[i] / sum_r;
            }
        }

        // Column player: regret vs the already-updated row strategy.
        let u_c = col_values(m, &strat_r);
        let v_c: f64 = u_c.iter().zip(&strat_c).map(|(u, p)| u * p).sum();
        let mut sum_c = 0.0;
        for j in 0..cols {
            reg_c[j] = (reg_c[j] + v_c - u_c[j]).max(0.0);
            sum_c += reg_c[j];
        }
        if sum_c > 1e-12 {
            for j in 0..cols {
                strat_c[j] = reg_c[j] / sum_c;
            }
        }

        let w = t as f64;
        for i in 0..rows {
            avg_r[i] += w * strat_r[i];
        }
        for j in 0..cols {
            avg_c[j] += w * strat_c[j];
        }
    }

    normalize(&mut avg_r);
    normalize(&mut avg_c);
    let gap = nash_gap(m, &avg_r, &avg_c);
    let value = expected_value(m, &avg_r, &avg_c);
    CfrSolution {
        row: avg_r,
        col: avg_c,
        gap,
        value,
    }
}

/// Result of an optimistic smooth fictitious play (OSFP) run.
#[derive(Clone, Debug, PartialEq)]
pub struct OsfpSolution {
    /// Average row (maximizing) strategy.
    pub row: Vec<f64>,
    /// Average column (minimizing) strategy.
    pub col: Vec<f64>,
    /// [`nash_gap`] of the average profile.
    pub gap: f64,
    /// Expected payoff of the average profile.
    pub value: f64,
}

/// Numerically stable softmax of `scores` (largest first is irrelevant here).
fn softmax_scores(scores: &[f64]) -> Vec<f64> {
    if scores.is_empty() {
        return Vec::new();
    }
    let max = scores.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let exps: Vec<f64> = scores.iter().map(|s| (s - max).exp()).collect();
    let total: f64 = exps.iter().sum();
    if !(total > 0.0) || !total.is_finite() {
        return vec![1.0 / scores.len() as f64; scores.len()];
    }
    exps.into_iter().map(|e| e / total).collect()
}

/// Solve a zero-sum matrix game with optimistic smooth fictitious play.
///
/// Each player best-responds smoothly (a softmax at temperature `temp`) to the
/// opponent's AVERAGE strategy, and the payoff vector it responds to is
/// extrapolated one step ahead (`u_t + (u_t - u_{t-1})`) - the "optimistic"
/// variant, which converges in games where plain fictitious play cycles
/// (matching pennies) instead of oscillating forever. The returned strategies
/// are plain running averages, and [`nash_gap`] reports how close they are to
/// an equilibrium, so a caller never has to trust a convergence claim.
pub fn solve_osfp(m: &[Vec<f64>], iters: usize, temp: f64) -> OsfpSolution {
    let rows = m.len();
    let cols = m.first().map_or(0, Vec::len);
    if rows == 0 || cols == 0 {
        return OsfpSolution {
            row: Vec::new(),
            col: Vec::new(),
            gap: 0.0,
            value: 0.0,
        };
    }
    let temp = if temp > 1e-9 { temp } else { 1e-9 };
    let mut avg_r = vec![1.0 / rows as f64; rows];
    let mut avg_c = vec![1.0 / cols as f64; cols];
    let mut prev_ur: Option<Vec<f64>> = None;
    let mut prev_uc: Option<Vec<f64>> = None;

    for t in 2..=iters.max(1) {
        let ur = row_values(m, &avg_c);
        let opt_r: Vec<f64> = match &prev_ur {
            Some(p) => ur.iter().zip(p).map(|(u, p)| u + (u - p)).collect(),
            None => ur.clone(),
        };
        prev_ur = Some(ur);
        let strat_r = softmax_scores(&opt_r.iter().map(|u| u / temp).collect::<Vec<_>>());

        let uc = col_values(m, &avg_r);
        let opt_c: Vec<f64> = match &prev_uc {
            Some(p) => uc.iter().zip(p).map(|(u, p)| u + (u - p)).collect(),
            None => uc.clone(),
        };
        prev_uc = Some(uc);
        // The column player minimizes, so its smooth response is the softmax
        // of the negated payoff.
        let strat_c =
            softmax_scores(&opt_c.iter().map(|u| -u / temp).collect::<Vec<_>>());

        let w = 1.0 / t as f64;
        for i in 0..rows {
            avg_r[i] = (1.0 - w) * avg_r[i] + w * strat_r[i];
        }
        for j in 0..cols {
            avg_c[j] = (1.0 - w) * avg_c[j] + w * strat_c[j];
        }
    }

    normalize(&mut avg_r);
    normalize(&mut avg_c);
    OsfpSolution {
        gap: nash_gap(m, &avg_r, &avg_c),
        value: expected_value(m, &avg_r, &avg_c),
        row: avg_r,
        col: avg_c,
    }
}

fn normalize(v: &mut [f64]) {
    let total: f64 = v.iter().sum();
    if total > 1e-12 {
        for x in v.iter_mut() {
            *x /= total;
        }
    } else if !v.is_empty() {
        let uniform = 1.0 / v.len() as f64;
        for x in v.iter_mut() {
            *x = uniform;
        }
    }
}
