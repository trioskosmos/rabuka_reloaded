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

#[test]
fn live_score_convolution_preserves_single_card_histogram() {
    use rabuka_engine::bot::solver::belief::convolve_live_scores;
    use rabuka_engine::bot::v8_model::SCORE_SLOTS;

    // One-card set: the distribution IS the single-card printed-score histogram.
    let mut hist = [0.0f64; 8];
    hist[1] = 3.0;
    hist[2] = 2.0;
    hist[4] = 1.0;
    let d = convolve_live_scores(&hist, 6.0, 1, 0).expect("k=1 must resolve");
    assert!((d[1] - 0.5).abs() < 1e-12);
    assert!((d[2] - 2.0 / 6.0).abs() < 1e-12);
    assert!((d[4] - 1.0 / 6.0).abs() < 1e-12);
    let total: f64 = d.iter().sum();
    assert!((total - 1.0).abs() < 1e-12);
    assert_eq!(d.len(), SCORE_SLOTS);
}

#[test]
fn live_score_convolution_mean_is_additive_in_card_count() {
    use rabuka_engine::bot::solver::belief::convolve_live_scores;

    // Scores 1 and 3 keep the three-card maximum at 9, below the top score slot,
    // so the convolution does not saturate and the mean stays exactly additive.
    let mut hist = [0.0f64; 8];
    hist[1] = 1.0;
    hist[3] = 1.0;
    let mean = |k: usize| -> f64 {
        let d = convolve_live_scores(&hist, 2.0, k, 0).expect("must resolve");
        d.iter()
            .enumerate()
            .map(|(s, w)| s as f64 * w)
            .sum::<f64>()
    };
    // Two face-down cards score the sum of two independent draws.
    assert!((mean(2) - 2.0 * mean(1)).abs() < 1e-12);
    assert!((mean(3) - 3.0 * mean(1)).abs() < 1e-12);
    // A one-card set cannot out-score the best single card it could be.
    let d1 = convolve_live_scores(&hist, 2.0, 1, 0).unwrap();
    assert!(d1[5..].iter().all(|w| *w == 0.0));
}

#[test]
fn live_score_convolution_rejects_degenerate_inputs() {
    use rabuka_engine::bot::solver::belief::convolve_live_scores;

    let hist = [0.0f64; 8];
    assert!(convolve_live_scores(&hist, 0.0, 1, 0).is_none());
    assert!(convolve_live_scores(&hist, 3.0, 0, 0).is_none());
    // Blades add yell score icons on top of the printed total.
    let mut one = [0.0f64; 8];
    one[2] = 1.0;
    let with_icons = convolve_live_scores(&one, 1.0, 1, 3).unwrap();
    assert!(with_icons[2] < 1.0, "icons must spread mass above the printed score");
    let mass_above: f64 = with_icons[3..].iter().sum();
    assert!(mass_above > 0.0);
}

#[test]
fn solver_generation_guard_scopes_and_restores() {
    use rabuka_engine::bot::solver::variant::{
        self, GenGuard, GEN_LEGACY, GEN_V14, GEN_V15, GEN_V16,
    };

    assert_eq!(variant::current(), GEN_LEGACY);
    assert!(!variant::use_v14_live());
    {
        let _g = GenGuard::enter(GEN_V14);
        assert_eq!(variant::current(), GEN_V14);
        assert!(variant::use_v14_live());
        {
            let _n = GenGuard::enter(GEN_V15);
            assert_eq!(variant::current(), GEN_V15);
        }
        // Nested guard restores the enclosing generation, not the default.
        assert_eq!(variant::current(), GEN_V14);
        {
            let _n = GenGuard::enter(GEN_V16);
            assert_eq!(variant::current(), GEN_V16);
            assert!(variant::use_v14_live());
        }
        assert_eq!(variant::current(), GEN_V14);
    }
    assert_eq!(variant::current(), GEN_LEGACY);
    assert!(!variant::use_v14_live());
}

#[test]
fn v16_lookahead_mode_defaults_and_explicit_ablation_wins() {
    use rabuka_engine::bot::solver::main_dag;
    use rabuka_engine::bot::solver::variant::{GenGuard, GEN_LEGACY, GEN_V14, GEN_V15, GEN_V16};

    let saved = std::env::var("V15_LA_MODE").ok();
    std::env::remove_var("V15_LA_MODE");
    {
        let _legacy = GenGuard::enter(GEN_LEGACY);
        assert_eq!(main_dag::lookahead_mode(), 0);
        {
            let _v14 = GenGuard::enter(GEN_V14);
            assert_eq!(main_dag::lookahead_mode(), 0, "v14 keeps its sum rerank");
            {
                let _v15 = GenGuard::enter(GEN_V15);
                assert_eq!(main_dag::lookahead_mode(), 2, "v15 turns the rerank off");
                {
                    let _v16 = GenGuard::enter(GEN_V16);
                    assert_eq!(main_dag::lookahead_mode(), 3, "v16 rolls T+1 with the DAG");
                }
            }
        }
    }
    std::env::set_var("V15_LA_MODE", "2");
    {
        let _v16 = GenGuard::enter(GEN_V16);
        assert_eq!(
            main_dag::lookahead_mode(),
            2,
            "an explicit ablation must win over the generation default"
        );
    }
    match saved {
        Some(v) => std::env::set_var("V15_LA_MODE", v),
        None => std::env::remove_var("V15_LA_MODE"),
    }
}

#[test]
fn hidden_hand_score_dist_is_a_point_mass_without_icons() {
    use rabuka_engine::bot::solver::belief::hidden_hand_score_dist;
    let mut hist = [0.0f64; 8];
    hist[2] = 3.0;
    // The helper models a HYPERGEOMETRIC hand: with 3 lives in a 40-card pool
    // and a 6-card hand, most hands contain 0 lives and correctly score 0. To
    // assert a point mass at the printed score the hand must be the whole pool
    // of lives, so draw all 3 of them from a 3-card pool.
    let d = hidden_hand_score_dist(&hist, 3, 3, 1, 0).expect("single-score pool resolves");
    assert!((d[2] - 1.0).abs() < 1e-12, "all mass at the printed score");
    assert!(d.iter().enumerate().all(|(s, &w)| s == 2 || w == 0.0));
    // Keep the mixed-pool case pinned too: a 6-card hand drawn from a 40-card
    // pool with 3 lives puts the no-life mass at score 0, the rest at 2.
    let mixed = hidden_hand_score_dist(&hist, 40, 6, 1, 0).expect("mixed pool resolves");
    assert!(mixed[0] > 0.0, "some hands hold no live at all");
    assert!(mixed[2] > 0.0, "the rest hold one of the three score-2 lives");
    assert!(
        mixed.iter().enumerate().all(|(s, &w)| s == 0 || s == 2 || w == 0.0),
        "no other score is reachable"
    );
}

#[test]
fn hidden_hand_score_dist_selection_raises_expected_score_with_k() {
    use rabuka_engine::bot::solver::belief::hidden_hand_score_dist;
    let mut hist = [0.0f64; 8];
    hist[2] = 1.0;
    hist[6] = 1.0;
    let mean = |k| -> f64 {
        // Draw the whole 2-life pool so m=2 always happens. With a 20-card pool
        // only ~24% of 10-card hands hold both lives, which caps the k=2 bonus
        // at ~0.24 points and makes a `> +1` assertion impossible to satisfy.
        let d = hidden_hand_score_dist(&hist, 2, 2, k, 0).expect("must resolve");
        d.iter().enumerate().map(|(s, &w)| s as f64 * w).sum()
    };
    // k=1 keeps the 6; k=2 keeps the 2 and the 6 — a difference of 2.
    assert!(
        mean(2) > mean(1) + 1.0,
        "keeping two lives must outscore keeping one (k1={}, k2={})",
        mean(1), mean(2)
    );
}

#[test]
fn hidden_hand_score_dist_icons_shift_mass_above_printed_score() {
    use rabuka_engine::bot::solver::belief::hidden_hand_score_dist;
    let mut hist = [0.0f64; 8];
    hist[2] = 3.0;
    let d = hidden_hand_score_dist(&hist, 40, 6, 1, 3).expect("must resolve");
    let above: f64 = d[3..].iter().sum();
    assert!(above > 0.0, "blades must buy score icons");
    assert!((d.iter().sum::<f64>() - 1.0).abs() < 1e-12);
}

#[test]
fn hidden_hand_score_dist_rejects_degenerate_inputs() {
    use rabuka_engine::bot::solver::belief::hidden_hand_score_dist;
    let hist = [0.0f64; 8];
    assert!(hidden_hand_score_dist(&hist, 40, 6, 1, 0).is_none());
    let mut hist = [0.0f64; 8];
    hist[1] = 1.0;
    assert!(hidden_hand_score_dist(&hist, 40, 6, 0, 0).is_none());
    assert!(hidden_hand_score_dist(&hist, 40, 0, 1, 0).is_none());
    assert!(hidden_hand_score_dist(&hist, 2, 6, 1, 0).is_none());
}

#[test]
fn v16_registry_cli_name_roundtrips() {
    use rabuka_engine::bot::registry::BotKind;
    assert!(BotKind::ALL.contains(&"v16"));
    assert_eq!(BotKind::parse("v16").name(), "v16");
}
