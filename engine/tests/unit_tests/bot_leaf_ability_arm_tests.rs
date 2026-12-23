//! `V8_LEAF_ABILITY` probe.
//!
//! The shared end-of-Main leaf prices a staged member by hearts/blades/cost
//! only, so two real cards with the SAME stat profile but different printed
//! abilities can tie exactly - the TIE class recorded in docs/BOT_GAME_ANALYSIS.md.
//! The v8-scoped ability term must separate such a pair while the baseline
//! leaf cannot. The scope exists because v8 and v15 share the leaf: a shared
//! term would move both sides of the mirror equally.
//!
//! The pair is selected from the real database by the test itself (identical
//! stat profile, identical baseline leaf dev, different priced quality), so a
//! card-data regeneration cannot silently invalidate a hardcoded choice.

use std::collections::HashMap;

use rabuka_engine::bot::solver::main_dag::{
    evaluate_end_of_main_parts, stage_ability_quality, stage_ability_term,
};
use rabuka_engine::bot::solver::variant::{v8_leaf_arm_active, V8LeafArmGuard};
use rabuka_engine::card::CardType;

use crate::helpers::{load_real_database, TestGame};

#[test]
fn v8_leaf_scope_is_off_by_default_and_on_inside_the_guard() {
    assert!(!v8_leaf_arm_active());
    {
        let _arm = V8LeafArmGuard::enter();
        assert!(v8_leaf_arm_active());
    }
    assert!(!v8_leaf_arm_active(), "the guard must restore the outer scope");
}

#[test]
fn v8_ability_arm_breaks_a_stat_identical_tie() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let db_ref = game.state.card_database.clone();

    // Filler flips and a real energy zone keep the live evaluator on its
    // normal path instead of a degenerate empty-deck one.
    let filler = game.id("PL!N-bp3-016-N");
    game.give_energy(20);
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    // Real stat families: same cost, printed hearts, blades and blade hearts.
    let mut families: HashMap<String, Vec<String>> = HashMap::new();
    for (_, card) in db_ref.iter_cards() {
        if card.card_type != CardType::Member {
            continue;
        }
        let key = format!(
            "{:?}|{:?}|{:?}|{:?}",
            card.cost, card.base_heart, card.blade, card.blade_heart
        );
        families
            .entry(key)
            .or_default()
            .push(card.card_no.to_string());
    }
    let mut groups: Vec<Vec<String>> = families.into_values().filter(|v| v.len() > 1).collect();
    // Big families first: they are the ones with exact baseline ties.
    groups.sort_by_key(|v| std::cmp::Reverse(v.len()));

    let dev_of = |game: &mut TestGame, cid: i16| -> f64 {
        game.state.player1.stage.stage = [cid, -1, -1];
        evaluate_end_of_main_parts(&game.state, None, false, 0, &db_ref).1
    };

    // Find a pair with an EXACT baseline tie but a real ability-quality
    // difference: that is exactly the identity-blind tie the arm targets.
    let mut found: Option<(i16, i16, f64, f64)> = None;
    'groups: for group in &groups {
        let mut vals: Vec<(i16, f64, f64)> = Vec::with_capacity(group.len());
        for no in group {
            let cid = game.id(no);
            let dev = dev_of(&mut game, cid);
            let q = stage_ability_quality(db_ref.get_card(cid).unwrap());
            vals.push((cid, dev, q));
        }
        for a in &vals {
            for b in &vals {
                if (a.1 - b.1).abs() < 1e-12 && (a.2 - b.2) > 1e-9 {
                    found = Some((a.0, b.0, a.2, b.2));
                    break 'groups;
                }
            }
        }
    }
    let (best, worst, q_best, q_worst) =
        found.expect("a stat family with an exact baseline tie and differing ability quality");
    let best_no = db_ref.get_card(best).unwrap().card_no.to_string();
    let worst_no = db_ref.get_card(worst).unwrap().card_no.to_string();

    // Baseline: the shipped leaf prices them identically (the tie).
    let base_best = dev_of(&mut game, best);
    let base_worst = dev_of(&mut game, worst);
    assert_eq!(
        base_best, base_worst,
        "baseline leaf must price {best_no} and {worst_no} identically"
    );

    // Arm: the v8-scoped term separates them in the right direction.
    let arm = |game: &mut TestGame, cid: i16| -> f64 {
        game.state.player1.stage.stage = [cid, -1, -1];
        let _g = V8LeafArmGuard::enter();
        evaluate_end_of_main_parts(&game.state, None, false, 0, &db_ref).1
    };
    let arm_best = arm(&mut game, best);
    let arm_worst = arm(&mut game, worst);
    assert!(
        arm_best > arm_worst,
        "v8 ability arm must prefer {best_no} (q {q_best:.3}) over {worst_no} (q {q_worst:.3}): \
         {arm_best} vs {arm_worst}"
    );
    assert!(
        stage_ability_term(&[best, -1, -1], &db_ref, 0.004)
            > stage_ability_term(&[worst, -1, -1], &db_ref, 0.004)
    );
}
