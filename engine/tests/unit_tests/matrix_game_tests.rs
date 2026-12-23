//! Matrix-game math shared by the solver layer: exact best responses, the
//! Nash gap, and CFR+ convergence.
//!
//! Training-free by construction - these pin the numbers a later live-set
//! equilibrium solver would report, on games whose answers are known by hand.

use rabuka_engine::bot::solver::matrix_game::{
    best_response_value, expected_value, exploitability, nash_gap, regret_matching_target,
    solve_cfr_plus, solve_osfp,
};

const EPS: f64 = 1e-12;

fn matching_pennies() -> Vec<Vec<f64>> {
    vec![vec![1.0, -1.0], vec![-1.0, 1.0]]
}

fn rock_paper_scissors() -> Vec<Vec<f64>> {
    vec![
        vec![0.0, -1.0, 1.0],
        vec![1.0, 0.0, -1.0],
        vec![-1.0, 1.0, 0.0],
    ]
}

#[test]
fn uniform_is_the_equilibrium_of_matching_pennies() {
    let m = matching_pennies();
    let u = vec![0.5, 0.5];
    assert!((best_response_value(&m, &u, true) - 0.0).abs() < EPS);
    assert!((best_response_value(&m, &u, false) - 0.0).abs() < EPS);
    assert!(nash_gap(&m, &u, &u).abs() < EPS);
    assert!(exploitability(&m, &u, &u).abs() < EPS);
    assert!(expected_value(&m, &u, &u).abs() < EPS);
}

#[test]
fn uniform_is_the_equilibrium_of_rock_paper_scissors() {
    let m = rock_paper_scissors();
    let u = vec![1.0 / 3.0; 3];
    assert!(nash_gap(&m, &u, &u).abs() < 1e-12);
    let s = solve_cfr_plus(&m, 512);
    assert!(s.gap < 1e-9, "symmetric CFR+ should be exact here: {}", s.gap);
    assert!((s.value - 0.0).abs() < 1e-9);
}

#[test]
fn best_response_is_the_extreme_row_or_column() {
    let m = vec![vec![3.0, 0.0], vec![0.0, 2.0]];
    // vs uniform columns: row 0 = 1.5, row 1 = 1.0.
    assert!((best_response_value(&m, &[0.5, 0.5], true) - 1.5).abs() < EPS);
    // vs uniform rows: col 0 = 1.5, col 1 = 1.0; the minimizer picks 1.0.
    assert!((best_response_value(&m, &[0.5, 0.5], false) - 1.0).abs() < EPS);
}

#[test]
fn nash_gap_is_non_negative_and_zero_only_at_equilibrium() {
    let m = vec![vec![3.0, 0.0], vec![0.0, 2.0]];
    let uniform = vec![0.5, 0.5];
    let gap = nash_gap(&m, &uniform, &uniform);
    assert!(gap > 0.0, "uniform is not an equilibrium here: {}", gap);
    assert!(exploitability(&m, &uniform, &uniform) > 0.0);
    // [[3,0],[0,2]] has p = q = 0.4 and value 1.2.
    let eq = vec![0.4, 0.6];
    assert!(nash_gap(&m, &eq, &eq).abs() < 1e-9);
    assert!((expected_value(&m, &eq, &eq) - 1.2).abs() < 1e-9);
}

#[test]
fn regret_matching_target_puts_mass_on_positive_regret_only() {
    // Baseline is the current strategy's value: 0.5*1 + 0.5*0 = 0.5.
    let t = regret_matching_target(&[1.0, 0.0], &[0.5, 0.5]);
    assert_eq!(t, vec![1.0, 0.0]);
    // No positive regret: keep the current strategy untouched.
    let same = regret_matching_target(&[1.0, 1.0], &[0.25, 0.75]);
    assert_eq!(same, vec![0.25, 0.75]);
    // Non-finite values contribute nothing.
    let t = regret_matching_target(&[f64::NEG_INFINITY, 2.0], &[0.5, 0.5]);
    assert_eq!(t, vec![0.0, 1.0]);
    // Degenerate inputs do not panic.
    assert!(regret_matching_target(&[], &[]).is_empty());
    assert_eq!(regret_matching_target(&[0.0], &[]), vec![1.0]);
}

#[test]
fn osfp_converges_where_fictitious_play_cycles() {
    // Matching pennies: plain fictitious play cycles forever; optimism fixes it.
    let m = vec![vec![1.0, -1.0], vec![-1.0, 1.0]];
    let s = solve_osfp(&m, 2_000, 0.1);
    assert!(
        s.gap < 0.05,
        "OSFP gap {} should be near zero on matching pennies",
        s.gap
    );
    let sum_r: f64 = s.row.iter().sum();
    let sum_c: f64 = s.col.iter().sum();
    assert!((sum_r - 1.0).abs() < 1e-9 && (sum_c - 1.0).abs() < 1e-9);
    assert!((s.value).abs() < 0.05, "value {} of a fair game", s.value);
}

#[test]
fn osfp_drops_a_dominated_action() {
    // Row 1 is strictly dominated by row 0.
    let m = vec![vec![1.0, 1.0], vec![0.0, 0.0]];
    let s = solve_osfp(&m, 2_000, 0.1);
    assert!(
        s.row[1] < 0.05,
        "dominated row weight {} should vanish",
        s.row[1]
    );
    assert!(s.row[0] > 0.95);
}

#[test]
fn osfp_handles_degenerate_shapes_and_is_deterministic() {
    assert!(solve_osfp(&[], 10, 0.1).row.is_empty());
    assert!(solve_osfp(&[vec![]], 10, 0.1).row.is_empty());
    let m = vec![vec![2.0]];
    let s = solve_osfp(&m, 10, 0.1);
    assert_eq!(s.row, vec![1.0]);
    assert_eq!(s.col, vec![1.0]);
    assert_eq!(s.value, 2.0);
    let again = solve_osfp(&m, 10, 0.1);
    assert_eq!(s, again);
}

#[test]
fn cfr_plus_converges_to_the_known_equilibrium() {
    // [[3,0],[0,2]]: value 1.2 at p = q = 0.4.
    let m = vec![vec![3.0, 0.0], vec![0.0, 2.0]];
    let s = solve_cfr_plus(&m, 4_000);
    assert!((s.value - 1.2).abs() < 1e-3, "value {} != 1.2", s.value);
    assert!((s.row[0] - 0.4).abs() < 1e-3, "row {:?}", s.row);
    assert!((s.col[0] - 0.4).abs() < 1e-3, "col {:?}", s.col);
    assert!(s.gap < 1e-3, "gap {}", s.gap);
}

#[test]
fn cfr_plus_gap_shrinks_with_more_iterations() {
    // Asymmetric on purpose: symmetric games converge to an exact uniform
    // average and the gap is zero at every budget, which would test nothing.
    let m = vec![vec![2.0, -1.0, 0.0], vec![1.0, 1.0, -2.0], vec![0.0, 3.0, 1.0]];
    let short = solve_cfr_plus(&m, 32);
    let long = solve_cfr_plus(&m, 2_048);
    assert!(short.gap > 0.0, "32 iterations should still have slack");
    assert!(
        long.gap < short.gap * 0.1,
        "gap should shrink: {} -> {}",
        short.gap,
        long.gap
    );
    assert!(long.gap >= 0.0, "gap is non-negative by construction");
}

#[test]
fn cfr_plus_eliminates_a_strictly_dominated_action() {
    // Row 1 is strictly dominated by row 0.
    let m = vec![vec![1.0, 1.0], vec![0.0, 0.0]];
    let s = solve_cfr_plus(&m, 512);
    assert!(s.row[1] < 0.01, "dominated row weight {}", s.row[1]);
    assert!(s.row[0] > 0.99);
}

#[test]
fn cfr_plus_handles_degenerate_shapes() {
    let empty: Vec<Vec<f64>> = Vec::new();
    let e = solve_cfr_plus(&empty, 10);
    assert!(e.row.is_empty() && e.col.is_empty());
    assert_eq!(e.gap, 0.0);

    let one = solve_cfr_plus(&[vec![2.5]], 10);
    assert_eq!(one.row, vec![1.0]);
    assert_eq!(one.col, vec![1.0]);
    assert!((one.value - 2.5).abs() < EPS);

    // One row: the column player must concentrate on its smallest entry.
    let row_only = solve_cfr_plus(&[vec![1.0, -3.0, 2.0]], 100);
    assert_eq!(row_only.row, vec![1.0]);
    assert!(row_only.col[1] > 0.99, "col {:?}", row_only.col);

    // One column: the row player must concentrate on its largest entry.
    let col_only = solve_cfr_plus(&[vec![1.0], vec![-3.0], vec![2.0]], 100);
    assert_eq!(col_only.col, vec![1.0]);
    assert!(col_only.row[2] > 0.99, "row {:?}", col_only.row);
}
