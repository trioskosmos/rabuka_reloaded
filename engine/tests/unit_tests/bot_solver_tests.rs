use rabuka_engine::bot::solver::macro_dp::{tie_next_scores, MacroValueTable};
use rabuka_engine::bot::solver::mulligan::p_hit_at_least_one;

#[test]
fn hypergeometric_hit_probability_exact_values() {
    // Drawing 1 from 54 cards with 12 hits = 12/54
    assert!((p_hit_at_least_one(54, 12, 1) - (12.0 / 54.0)).abs() < 1e-12);
    // Drawing 2 from 4 cards with 2 hits: 1 - (2/4)*(1/3) = 5/6
    assert!((p_hit_at_least_one(4, 2, 2) - (5.0 / 6.0)).abs() < 1e-12);
    // Edge cases
    assert_eq!(p_hit_at_least_one(54, 0, 5), 0.0);
    assert_eq!(p_hit_at_least_one(54, 10, 0), 0.0);
    assert_eq!(p_hit_at_least_one(10, 4, 7), 1.0);
}

#[test]
fn macro_dp_satisfies_monotonicity_and_tie_block_asymmetry() {
    let t = MacroValueTable::default_table();

    // Terminal boundaries (1.2.1.1 & 1.2.1.2)
    assert_eq!(t.value(3, 0, true), 1.0);
    assert_eq!(t.value(0, 3, false), -1.0);
    assert_eq!(t.value(3, 3, true), 0.0);

    // Strictly monotone in my_successes and opponent_successes
    for s2 in 0..3 {
        for first in [false, true] {
            assert!(t.value(1, s2, first) > t.value(0, s2, first));
            assert!(t.value(2, s2, first) > t.value(1, s2, first));
        }
    }
    for s1 in 0..3 {
        for first in [false, true] {
            assert!(t.value(s1, 0, first) > t.value(s1, 1, first));
            assert!(t.value(s1, 1, first) > t.value(s1, 2, first));
        }
    }

    // Rule 8.4.7.1: tie at (2, 1) blocks my 3rd placement -> (2, 2) (hurts me),
    // whereas tie at (1, 2) blocks opp's 3rd placement -> (2, 2) (helps me).
    assert_eq!(tie_next_scores(2, 1), (2, 2));
    assert_eq!(tie_next_scores(1, 2), (2, 2));
    assert_eq!(tie_next_scores(2, 2), (2, 2));
    assert!(t.value(2, 2, true) < t.value(2, 1, true));
    assert!(t.value(2, 2, true) > t.value(1, 2, true));
}

#[test]
fn exact_pass_dp_matches_bruteforce_multicolor_and_wildcards() {
    use rabuka_engine::bot::v10_live_solver::exact_pass_probability_from_categories;
    use rabuka_engine::bot::v8_model::feasible;

    // 10-card rainbow deck: 2 pink, 2 yellow (unneeded color -> excess), 1 blue,
    // 2 wildcard (BAll), 1 double-colorless, 2 blanks.
    let cards: [[i16; 8]; 10] = [
        [0, 1, 0, 0, 0, 0, 0, 0], // pink
        [0, 1, 0, 0, 0, 0, 0, 0], // pink
        [0, 0, 1, 0, 0, 0, 0, 0], // yellow (unused color)
        [0, 0, 1, 0, 0, 0, 0, 0], // yellow (unused color)
        [0, 0, 0, 1, 0, 0, 0, 0], // blue
        [0, 0, 0, 0, 0, 0, 0, 1], // wildcard
        [0, 0, 0, 0, 0, 0, 0, 1], // wildcard
        [2, 0, 0, 0, 0, 0, 0, 0], // 2 colorless
        [0, 0, 0, 0, 0, 0, 0, 0], // blank
        [0, 0, 0, 0, 0, 0, 0, 0], // blank
    ];
    let cats: Vec<([i16; 8], u32)> = vec![
        ([0, 1, 0, 0, 0, 0, 0, 0], 2),
        ([0, 0, 1, 0, 0, 0, 0, 0], 2),
        ([0, 0, 0, 1, 0, 0, 0, 0], 1),
        ([0, 0, 0, 0, 0, 0, 0, 1], 2),
        ([2, 0, 0, 0, 0, 0, 0, 0], 1),
        ([0, 0, 0, 0, 0, 0, 0, 0], 2),
    ];
    let board = [0, 1, 1, 0, 0, 0, 0, 0]; // 1 pink + 1 excess yellow
    let need = [2, 2, 0, 1, 0, 0, 0, 0, 0, 0, 0]; // 2 colorless + 2 pink + 1 blue

    for draws in 0..=6usize {
        let mut total = 0u64;
        let mut passes = 0u64;
        // Enumerate all subsets of size `draws` from 10 cards via bitmask.
        for mask in 0u32..(1u32 << 10) {
            if mask.count_ones() as usize != draws {
                continue;
            }
            total += 1;
            let mut pool = board;
            for (idx, card) in cards.iter().enumerate() {
                if (mask & (1 << idx)) != 0 {
                    for c in 0..8 {
                        pool[c] += card[c];
                    }
                }
            }
            if feasible(&pool, &need) {
                passes += 1;
            }
        }
        let expected = passes as f64 / total as f64;
        let actual = exact_pass_probability_from_categories(&cats, 10, draws, &board, &need)
            .expect("small deck must solve exactly");
        assert!(
            (actual - expected).abs() < 1e-12,
            "draws={draws}: actual={actual} expected={expected}"
        );
    }
}
