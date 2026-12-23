//! Offline decision log for reach-weighted belief: a real information set plus
//! the legal actions and the chosen index must survive the write/read round
//! trip, and a corrupt file must error instead of panicking.
//!
//! This is the data-capture half of reach weighting. No model is trained; the
//! likelihood helper is a plain softmax over scores the bot already produces.

use std::path::PathBuf;

use rabuka_engine::bot::observation::PublicObservation;
use rabuka_engine::bot::reach::{
    action_log_likelihood, calibrate_temperature, control_variate_effect, effective_sample_size,
    mixture_log_likelihood, normalized_weights, read_decision_log, read_world_set,
    append_value_targets, fit_value_baseline, group_value_targets,
    policy_target_for_decision, policy_targets_from_values, reach_log_likelihoods,
    read_policy_head, read_value_targets,
    read_value_head, train_linear_policy_head, train_linear_value_head, write_policy_head,
    write_value_head,
    score_baseline, softmax_likelihood, split_value_targets, value_baseline_mse,
    weighted_average, write_decision_log, write_value_targets, write_world_set, ActionKey,
    DecisionRecord, PolicyModel, PolicyTarget, ReachTracker, ValueTarget, WeightedWorld,
};
use rabuka_engine::bot::strategy_v8::score_actions_v8;
use rabuka_engine::card::CardType;
use rabuka_engine::game_setup::generate_possible_actions;

use crate::helpers::{load_real_database, TestGame};

fn temp_path(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "rabuka_decision_log_{}_{}.bin",
        std::process::id(),
        tag
    ))
}

fn record_for(game: &TestGame, seat: u8) -> DecisionRecord {
    let actions = generate_possible_actions(&game.state);
    let scores = score_actions_v8(&game.state, &actions, seat)
        .iter()
        .map(|(v, _)| *v)
        .collect();
    DecisionRecord {
        seat,
        observation: PublicObservation::from_state(&game.state, seat),
        actions,
        scores,
        chosen: 0,
    }
}

/// Deterministic pseudo-uniform in [-1, 1) for the synthetic statistics tests.
fn lcg(seed: &mut u64) -> f64 {
    *seed = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    ((*seed >> 33) as f64) / ((1u64 << 31) as f64) * 2.0 - 1.0
}

#[test]
fn decision_log_round_trips_a_real_information_set() {
    let mut game = TestGame::new(load_real_database());
    let hand_card = game.id("PL!-sd1-020-SD");
    let deck_card = game.id("PL!-sd1-021-SD");
    game.state.player1.hand.add_card(hand_card);
    game.state.player1.main_deck.cards.push(deck_card);

    let record = record_for(&game, 0);
    let path = temp_path("roundtrip");
    write_decision_log(&path, std::slice::from_ref(&record)).unwrap();
    let back = read_decision_log(&path).unwrap();
    let _ = std::fs::remove_file(&path);

    assert_eq!(back.len(), 1, "one record in, one record out");
    assert_eq!(back[0].seat, 0, "the acting seat survives too");
    assert_eq!(back[0].chosen, 0);
    assert_eq!(back[0].actions.len(), record.actions.len());
    assert_eq!(back[0].scores.len(), record.scores.len());
    assert_eq!(
        rmp_serde::to_vec(&back[0].observation).unwrap(),
        rmp_serde::to_vec(&record.observation).unwrap(),
        "the information set must survive byte-for-byte"
    );
    assert_eq!(
        back[0].observation.me.hand,
        vec![hand_card],
        "the reloaded view is the real one, not an emptied shell"
    );
    assert!(
        back[0]
            .observation
            .me
            .main_deck_composition
            .contains(&deck_card),
        "the deck composition is part of the information set"
    );
}

#[test]
fn decision_log_rejects_a_non_log_file() {
    let path = temp_path("garbage");
    std::fs::write(&path, b"not a decision log").unwrap();
    // `unwrap_err` would require `DecisionRecord: Debug`; match instead.
    let err = match read_decision_log(&path) {
        Err(e) => e,
        Ok(_) => panic!("garbage must not parse as a decision log"),
    };
    let _ = std::fs::remove_file(&path);
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
}

#[test]
fn decision_log_rejects_a_truncated_record() {
    let game = TestGame::new(load_real_database());
    let record = record_for(&game, 0);
    let path = temp_path("truncated");
    write_decision_log(&path, std::slice::from_ref(&record)).unwrap();
    let mut bytes = std::fs::read(&path).unwrap();
    bytes.truncate(bytes.len() - 2);
    std::fs::write(&path, &bytes).unwrap();
    let err = match read_decision_log(&path) {
        Err(e) => e,
        Ok(_) => panic!("a truncated record must not parse"),
    };
    let _ = std::fs::remove_file(&path);
    assert_eq!(err.kind(), std::io::ErrorKind::UnexpectedEof);
}

#[test]
fn softmax_likelihood_prefers_the_higher_scored_action() {
    let scores = [0.0, 1.0, 2.0];
    let best = softmax_likelihood(&scores, 2, 1.0);
    let worst = softmax_likelihood(&scores, 0, 1.0);
    assert!(best > worst, "{best} vs {worst}");
    let total: f64 = (0..3).map(|i| softmax_likelihood(&scores, i, 1.0)).sum();
    assert!((total - 1.0).abs() < 1e-12, "it is a distribution: {total}");

    // Non-finite scores are unavailable, not poisoned.
    let mixed = [f64::NEG_INFINITY, 0.0];
    assert_eq!(softmax_likelihood(&mixed, 0, 1.0), 0.0);
    assert_eq!(softmax_likelihood(&mixed, 1, 1.0), 1.0);

    // Degenerate inputs fall back to uniform instead of panicking.
    assert_eq!(softmax_likelihood(&[], 0, 1.0), 1.0);
    assert_eq!(softmax_likelihood(&[1.0, 2.0], 9, 1.0), 0.5);
}

#[test]
fn action_likelihood_prefers_the_action_the_bot_prefers() {
    let mut game = TestGame::new(load_real_database());
    game.give_energy(5);
    let cheap: Vec<String> = game
        .db
        .iter_cards()
        .filter(|(_, c)| {
            matches!(c.card_type, CardType::Member) && c.cost.is_some_and(|v| v <= 2)
        })
        .take(3)
        .map(|(_, c)| c.card_no.to_string())
        .collect();
    assert_eq!(cheap.len(), 3, "database must contain cheap members");
    for no in &cheap {
        let id = game.id(no);
        game.add_to_hand(id);
    }
    let actions = generate_possible_actions(&game.state);
    assert!(
        actions.len() >= 2,
        "expected a real choice, got {}",
        actions.len()
    );
    let scored = score_actions_v8(&game.state, &actions, 0);
    assert_eq!(scored.len(), actions.len());
    let best = (0..scored.len())
        .max_by(|&a, &b| scored[a].0.total_cmp(&scored[b].0))
        .unwrap();
    let worst = (0..scored.len())
        .min_by(|&a, &b| scored[a].0.total_cmp(&scored[b].0))
        .unwrap();
    assert!(
        scored[best].0 > scored[worst].0 + 1e-9,
        "need a non-tied choice: {} vs {}",
        scored[best].0,
        scored[worst].0
    );
    let p_best = action_log_likelihood(&game.state, &actions, best, 0, 0.5).unwrap();
    let p_worst = action_log_likelihood(&game.state, &actions, worst, 0, 0.5).unwrap();
    assert!(p_best > p_worst, "{p_best} vs {p_worst}");
}

#[test]
fn reach_weights_are_uniform_without_scorable_decisions() {
    let db = load_real_database();
    let ll = reach_log_likelihoods(&[], 0, 4, 0.5, 1, &db);
    assert_eq!(ll, vec![0.0; 4]);
    let w = normalized_weights(&ll);
    assert_eq!(w, vec![0.25; 4]);
    assert!((effective_sample_size(&w) - 4.0).abs() < 1e-12);
}

#[test]
fn score_baseline_sums_only_the_chosen_scored_actions() {
    let game = TestGame::new(load_real_database());
    let mut scored = record_for(&game, 0);
    scored.scores = vec![1.0, 2.0, 4.0];
    scored.chosen = 2;
    let mut unscored = scored.clone();
    unscored.scores.clear();
    assert_eq!(score_baseline(&[scored, unscored], 0), 4.0);
    assert_eq!(score_baseline(&[], 0), 0.0);
}

#[test]
fn control_variate_removes_correlated_variance() {
    let mut a = Vec::new();
    let mut b = Vec::new();
    let mut seed = 12_345u64;
    for _ in 0..400 {
        let base = lcg(&mut seed);
        let noise = 0.1 * lcg(&mut seed);
        let effect = 2.0 * base + noise + 0.05;
        a.push((effect / 2.0 + 1.0, base / 2.0));
        b.push((-effect / 2.0 + 1.0, -base / 2.0));
    }
    let e = control_variate_effect(&a, &b).unwrap();
    // dR = 2 dB + small noise, so the fitted coefficient must recover 2.
    assert!((e.coefficient - 2.0).abs() < 0.2, "c {}", e.coefficient);
    assert!(e.correlation > 0.99, "rho {}", e.correlation);
    assert!(
        e.adjusted_variance < e.raw_variance * 0.01,
        "{} vs {}",
        e.adjusted_variance,
        e.raw_variance
    );
    // The adjusted effect only shifts by c * mean(dB); with a small sample
    // baseline imbalance it must stay near the raw effect.
    assert!(
        (e.adjusted_effect - e.raw_effect).abs() < 0.1,
        "{} vs {}",
        e.adjusted_effect,
        e.raw_effect
    );
}

#[test]
fn control_variate_is_inert_without_correlation() {
    let mut a = Vec::new();
    let mut b = Vec::new();
    let mut seed = 999u64;
    for _ in 0..400 {
        let dr = lcg(&mut seed);
        let db = lcg(&mut seed);
        a.push((dr / 2.0, db / 2.0));
        b.push((-dr / 2.0, -db / 2.0));
    }
    let e = control_variate_effect(&a, &b).unwrap();
    assert!(e.coefficient.abs() < 0.3, "c {}", e.coefficient);
    assert!(
        (e.adjusted_variance / e.raw_variance - 1.0).abs() < 0.2,
        "no correlation should mean no gain"
    );
}

#[test]
fn control_variate_needs_at_least_two_pairs() {
    assert!(control_variate_effect(&[(1.0, 0.0)], &[(0.0, 0.0)]).is_none());
}

#[test]
fn mixture_likelihood_averages_over_worlds() {
    // Two worlds that disagree about which action is good: the mixture is
    // symmetric, and sharpening T does not move a symmetric average.
    let worlds = vec![vec![1.0, 0.0], vec![0.0, 1.0]];
    let a = mixture_log_likelihood(&worlds, 0, 1.0);
    let b = mixture_log_likelihood(&worlds, 1, 1.0);
    assert!((a - b).abs() < 1e-12, "symmetric worlds: {a} vs {b}");
    assert!((mixture_log_likelihood(&worlds, 0, 0.1) - a).abs() < 1e-3);
    // When the worlds agree, a sharper temperature sharpens the prediction.
    let agree = vec![vec![1.0, 0.0], vec![1.0, 0.0]];
    assert!(
        mixture_log_likelihood(&agree, 0, 0.1) > mixture_log_likelihood(&agree, 0, 1.0)
    );
    // An impossible action is floored, not -inf.
    assert!(mixture_log_likelihood(&worlds, 9, 1.0).is_finite());
}

#[test]
fn world_set_round_trips_states_and_weights() {
    let game = TestGame::new(load_real_database());
    let worlds = vec![
        WeightedWorld {
            state: game.state.clone(),
            weight: 0.25,
        },
        WeightedWorld {
            state: game.state.clone(),
            weight: 0.75,
        },
    ];
    let path = temp_path("worlds");
    write_world_set(&path, &worlds).unwrap();
    let back = read_world_set(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(back.len(), 2);
    assert_eq!(back[0].weight, 0.25);
    assert_eq!(back[1].weight, 0.75);
    assert_eq!(
        rmp_serde::to_vec(&back[0].state).unwrap(),
        rmp_serde::to_vec(&worlds[0].state).unwrap()
    );
}

#[test]
fn value_targets_round_trip() {
    let game = TestGame::new(load_real_database());
    let targets = vec![
        ValueTarget {
            decision_id: 7,
            observation: PublicObservation::from_state(&game.state, 0),
            action_index: 2,
            action_type: 3,
            card_cost: 12,
            value: 1.25,
        },
        ValueTarget {
            decision_id: 7,
            observation: PublicObservation::from_state(&game.state, 1),
            action_index: 0,
            action_type: 1,
            card_cost: -1,
            value: -0.5,
        },
    ];
    let path = temp_path("targets");
    write_value_targets(&path, &targets).unwrap();
    let back = read_value_targets(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(back.len(), 2);
    assert_eq!(back[0].action_index, 2);
    assert_eq!(back[0].action_type, 3);
    assert_eq!(back[0].card_cost, 12);
    assert_eq!(back[0].value, 1.25);
    assert_eq!(back[1].action_index, 0);
    assert_eq!(back[1].action_type, 1);
    assert_eq!(back[1].card_cost, -1);
    assert_eq!(back[1].value, -0.5);
    assert_eq!(
        rmp_serde::to_vec(&back[1].observation).unwrap(),
        rmp_serde::to_vec(&targets[1].observation).unwrap()
    );

    // Appending twice writes the header once and keeps every record.
    let path2 = temp_path("targets_append");
    append_value_targets(&path2, &targets[..1]).unwrap();
    append_value_targets(&path2, &targets[1..]).unwrap();
    let all = read_value_targets(&path2).unwrap();
    let _ = std::fs::remove_file(&path2);
    assert_eq!(all.len(), 2);
    assert_eq!(all[1].action_index, 0);
    assert_eq!(all[1].value, -0.5);
}

#[test]
fn value_baseline_is_the_mean_per_action() {
    let game = TestGame::new(load_real_database());
    let obs = PublicObservation::from_state(&game.state, 0);
    let t = |a: usize, v: f64| ValueTarget {
        decision_id: 0,
        observation: obs.clone(),
        action_index: a,
        action_type: 0,
        card_cost: -1,
        value: v,
    };
    let targets = vec![t(0, 1.0), t(0, 3.0), t(1, 10.0)];
    let b = fit_value_baseline(&targets);
    assert!((b.predict(0) - 2.0).abs() < 1e-12);
    assert!((b.predict(1) - 10.0).abs() < 1e-12);
    assert!(
        (b.predict(9) - 14.0 / 3.0).abs() < 1e-12,
        "unseen action falls back to the global mean"
    );
    // Action 0 contributes (2-1)^2 + (2-3)^2 = 2; action 1 contributes 0.
    assert!((value_baseline_mse(&targets, &b) - 2.0 / 3.0).abs() < 1e-12);
    let (train, eval) = split_value_targets(&targets);
    assert_eq!(train.len(), 2);
    assert_eq!(eval.len(), 1);
    assert_eq!(eval[0].action_index, 0);
}

#[test]
fn linear_value_head_learns_a_planted_signal() {
    let game = TestGame::new(load_real_database());
    let obs = PublicObservation::from_state(&game.state, 0);
    // Planted signal: the value depends only on the action bucket.
    let targets: Vec<ValueTarget> = (0..64)
        .map(|i| ValueTarget {
            decision_id: 0,
            observation: obs.clone(),
            action_index: i % 16,
            action_type: (i % 16) as u8,
            card_cost: -1,
            value: (i % 16) as f64,
        })
        .collect();
    let head = train_linear_value_head(&targets, 400, 0.5);
    // A checkpoint must survive a write/read and a truncated file must error.
    let path = temp_path("value_head");
    write_value_head(&path, &head).unwrap();
    let reloaded = read_value_head(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(head, reloaded);
    let mse = head.mse(&targets);
    assert!(mse < 1.0, "the head must beat a constant predictor: {mse}");
    assert!(
        (head.predict(&obs, 3) - 3.0).abs() < 0.5,
        "prediction {} for bucket 3",
        head.predict(&obs, 3)
    );
    // Deterministic: the same fit twice is identical.
    let again = train_linear_value_head(&targets, 400, 0.5);
    assert_eq!(head, again);
}

#[test]
fn value_targets_group_by_decision_and_regret_match() {
    let game = TestGame::new(load_real_database());
    let obs = PublicObservation::from_state(&game.state, 0);
    let t = |d: u32, a: usize, v: f64| ValueTarget {
        decision_id: d,
        observation: obs.clone(),
        action_index: a,
        action_type: 0,
        card_cost: -1,
        value: v,
    };
    let grouped = group_value_targets(&[t(1, 0, 1.0), t(1, 1, 0.0), t(2, 0, 2.0)]);
    assert_eq!(grouped.len(), 2, "two decisions");
    assert_eq!(grouped[0].0, 1);
    assert_eq!(grouped[0].1.len(), 2);
    // Uniform current over [1.0, 0.0]: baseline 0.5, only action 0 has regret.
    assert_eq!(
        policy_target_for_decision(&[(0, 1.0), (1, 0.0)]),
        vec![(0, 1.0), (1, 0.0)]
    );
    assert!(policy_target_for_decision(&[]).is_empty());
}

#[test]
fn policy_targets_from_values_group_and_normalize() {
    let game = TestGame::new(load_real_database());
    let obs = PublicObservation::from_state(&game.state, 0);
    let t = |d: u32, a: usize, ty: u8, cost: i16, v: f64| ValueTarget {
        decision_id: d,
        observation: obs.clone(),
        action_index: a,
        action_type: ty,
        card_cost: cost,
        value: v,
    };
    let examples = policy_targets_from_values(&[
        t(3, 0, 5, 12, 2.0),
        t(3, 1, 9, 4, 0.0),
        t(4, 0, 2, -1, 1.0),
    ]);
    assert_eq!(examples.len(), 2, "one example per decision");
    let sum: f64 = examples[0].actions.iter().map(|a| a.2).sum();
    assert!((sum - 1.0).abs() < 1e-12, "targets are a distribution");
    // Decision 3: uniform current over [2.0, 0.0] -> baseline 1.0, only action 0 has regret.
    let key = |ty: u8, cost: i16| ActionKey {
        action_type: ty,
        card_cost: cost,
    };
    assert_eq!(
        examples[0].actions,
        vec![(0, key(5, 12), 1.0), (1, key(9, 4), 0.0)]
    );
    // Decision 4: a single action always gets all the mass.
    assert_eq!(examples[1].actions, vec![(0, key(2, -1), 1.0)]);
}

#[test]
fn policy_head_learns_a_planted_signal() {
    let game = TestGame::new(load_real_database());
    let obs = PublicObservation::from_state(&game.state, 0);
    let key = |ty: u8| ActionKey {
        action_type: ty,
        card_cost: -1,
    };
    // Planted signal: action key type 3 is always the target among {0, 1, 3}.
    let examples: Vec<PolicyTarget> = (0..32)
        .map(|_| PolicyTarget {
            observation: obs.clone(),
            actions: vec![(0, key(0), 0.0), (1, key(1), 0.0), (3, key(3), 1.0)],
        })
        .collect();
    let head = train_linear_policy_head(&examples, 300, 0.5);
    assert_eq!(head.accuracy(&examples), 1.0, "always picks the planted action");
    let p = head.probabilities(&obs, &[key(0), key(1), key(3)]);
    assert!(p[2] > 0.8, "planted action probability {} is not dominant", p[2]);
    assert!(
        head.cross_entropy(&examples) < 0.5,
        "cross-entropy {} must beat the uniform {}",
        head.cross_entropy(&examples),
        (3.0f64).ln()
    );
    // Persistence round-trips exactly.
    let path = temp_path("policy_head");
    write_policy_head(&path, &head).unwrap();
    let reloaded = read_policy_head(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(head, reloaded);
    // Deterministic: the same fit twice is identical.
    assert_eq!(head, train_linear_policy_head(&examples, 300, 0.5));
}

#[test]
fn weighted_average_can_change_the_pick() {
    // World 0 prefers action 1, world 1 prefers action 0.
    let per_world = vec![
        vec![(0usize, 1.0f64), (1, 3.0)],
        vec![(0, 2.0), (1, 0.0)],
    ];
    let get = |v: &[(usize, f64)], i: usize| {
        v.iter()
            .find(|e| e.0 == i)
            .map(|e| e.1)
            .unwrap_or(f64::NAN)
    };
    let uniform = weighted_average(&per_world, &[1.0, 1.0]);
    assert!((get(&uniform, 0) - 1.5).abs() < 1e-12);
    assert!((get(&uniform, 1) - 1.5).abs() < 1e-12);
    let weighted = weighted_average(&per_world, &[0.25, 0.75]);
    assert!((get(&weighted, 0) - 1.75).abs() < 1e-12);
    assert!((get(&weighted, 1) - 0.75).abs() < 1e-12);
    // Zero weights are dropped, not divided by.
    let only_first = weighted_average(&per_world, &[1.0, 0.0]);
    assert_eq!(only_first, vec![(0, 1.0), (1, 3.0)]);
}

#[test]
fn information_set_card_numbers_sees_own_cards_only() {
    let mut game = TestGame::new(load_real_database());
    let hand_card = game.id("PL!-sd1-020-SD");
    let opp_card = game.id("PL!-sd1-021-SD");
    game.state.player1.hand.add_card(hand_card);
    game.state.player2.main_deck.cards.push(opp_card);
    let obs = PublicObservation::from_state(&game.state, 0);
    let own = rabuka_engine::bot::reach::information_set_card_numbers(&obs, &game.db);
    assert!(
        own.contains(&"PL!-sd1-020-SD".to_string()),
        "own hand is in the pool"
    );
    assert!(
        !own.contains(&"PL!-sd1-021-SD".to_string()),
        "the opponent's hidden card is not"
    );

    // The V8Static wrapper is exactly score_actions_v8, by construction.
    let actions = generate_possible_actions(&game.state);
    if !actions.is_empty() {
        let a = rabuka_engine::bot::reach::world_action_scores(
            &game.state,
            &actions,
            0,
            PolicyModel::V8Static,
            &game.db,
        )
        .unwrap();
        let b: Vec<f64> = score_actions_v8(&game.state, &actions, 0)
            .iter()
            .map(|(v, _)| *v)
            .collect();
        assert_eq!(a, b);
    }
}

#[test]
fn reach_tracker_reweights_then_resamples_on_collapse() {
    let mut t = ReachTracker::new(4, 7);
    assert_eq!(t.ess(), 4.0);
    let seeds_before = t.stream_seeds().to_vec();
    // Mild evidence: weights move, ESS stays healthy, no resample.
    let ess = t.update(&[0.0, 0.0, 0.0, -0.5]);
    assert!(ess > 2.0, "ESS {ess}");
    assert_eq!(t.resamples(), 0);
    assert_eq!(t.stream_seeds(), seeds_before.as_slice());
    // Decisive evidence: collapses, so the surviving stream is duplicated.
    let ess = t.update(&[0.0, -20.0, -20.0, -20.0]);
    assert!(ess < 2.0, "ESS {ess}");
    assert_eq!(t.resamples(), 1);
    assert!(t
        .stream_seeds()
        .iter()
        .all(|&s| s == seeds_before[0]));
    assert_eq!(t.ess(), 4.0, "weights reset after resampling");
}

#[test]
fn reach_tracker_is_deterministic() {
    let run = || {
        let mut t = ReachTracker::new(8, 11);
        for step in 0..5 {
            let ll: Vec<f64> = (0..8).map(|k| -((k as f64) - step as f64).abs()).collect();
            t.update(&ll);
        }
        (t.stream_seeds().to_vec(), t.resamples())
    };
    assert_eq!(run(), run(), "same inputs must resample identically");
}

#[test]
fn calibration_needs_enough_decisions() {
    let db = load_real_database();
    let grid = [0.25, 1.0, 4.0];
    assert!(calibrate_temperature(&[], 0, 4, 1, &db, &grid, PolicyModel::V8Static).is_none());
    assert!(calibrate_temperature(&[], 0, 4, 1, &db, &[], PolicyModel::V8Static).is_none());
}
