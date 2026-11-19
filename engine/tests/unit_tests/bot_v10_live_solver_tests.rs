use rabuka_engine::bot::v10_live_solver::exact_pass_probability_from_categories;
use rabuka_engine::bot::v8_model::feasible;
use rabuka_engine::bot::BotKind;
use rabuka_engine::bot::strategy_common::{Acc, Pool};

fn need(values: [i16; 3]) -> Acc {
    let mut out = [0i16; 11];
    out[0] = values[0];
    out[1] = values[1];
    out[2] = values[2];
    out
}

/// Two copies of a colourless-heart card and one colour-1 card, drawing two.
/// Only the two mixed draws satisfy `need = (1,1,0)`, so the exact answer is
/// 2/3. This pins the multivariate-hypergeometric weighting, not just the
/// feasibility predicate.
#[test]
fn exact_pass_dp_matches_hand_enumerated_hypergeometric_probability() {
    let cats: Vec<(Pool, u32)> = vec![
        ([1, 0, 0, 0, 0, 0, 0, 0], 2),
        ([0, 1, 0, 0, 0, 0, 0, 0], 1),
    ];
    let board: Pool = [0; 8];
    let want = need([1, 1, 0]);

    let got = exact_pass_probability_from_categories(&cats, 3, 2, &board, &want)
        .expect("small DP must stay under the cap");
    assert!((got - 2.0 / 3.0).abs() < 1e-12, "got {got}");

    // Explicit combinations of the three concrete cards: A1A2, A1B, A2B.
    let concrete: Vec<Pool> = vec![
        [1, 0, 0, 0, 0, 0, 0, 0],
        [1, 0, 0, 0, 0, 0, 0, 0],
        [0, 1, 0, 0, 0, 0, 0, 0],
    ];
    let mut passing = 0usize;
    for i in 0..concrete.len() {
        for j in (i + 1)..concrete.len() {
            let mut pool = board;
            for c in 0..8 {
                pool[c] += concrete[i][c] + concrete[j][c];
            }
            if feasible(&pool, &want) {
                passing += 1;
            }
        }
    }
    assert!((got - passing as f64 / 3.0).abs() < 1e-12);
}

#[test]
fn exact_pass_dp_with_no_draws_uses_the_board_alone() {
    let cats: Vec<(Pool, u32)> = vec![([1, 0, 0, 0, 0, 0, 0, 0], 4)];
    let board: Pool = [0, 1, 0, 0, 0, 0, 0, 0];
    let ok = need([0, 1, 0]);
    let not_ok = need([0, 2, 0]);

    let p_ok = exact_pass_probability_from_categories(&cats, 4, 0, &board, &ok).unwrap();
    let p_bad = exact_pass_probability_from_categories(&cats, 4, 0, &board, &not_ok).unwrap();
    assert_eq!(p_ok, 1.0);
    assert_eq!(p_bad, 0.0);
}

#[test]
fn v10_is_a_named_arena_seat() {
    assert_eq!(BotKind::parse("v10"), BotKind::V10);
    assert_eq!(BotKind::V10.name(), "v10");
    assert!(BotKind::ALL.contains(&"v10"));
}
