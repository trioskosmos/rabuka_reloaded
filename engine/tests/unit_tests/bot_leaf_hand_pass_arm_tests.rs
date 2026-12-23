//! `V8_LEAF_HAND_PASS` probe.
//!
//! The shared leaf prices a hand live by a coverage ratio over the stage pool,
//! which never reads the deck. Exact pass probability does: it samples the
//! actual yell distribution. Two states with the SAME board and live but decks
//! that can / cannot supply the missing heart colour must tie at baseline and
//! separate under the v8-scoped arm.

use rabuka_engine::bot::solver::main_dag::evaluate_end_of_main_parts;
use rabuka_engine::bot::solver::variant::{v8_hand_pass_arm_active, V8HandPassArmGuard};
use rabuka_engine::card::HeartColor;

use crate::helpers::{load_real_database, TestGame};

#[test]
fn v8_hand_pass_scope_is_off_by_default_and_on_inside_the_guard() {
    assert!(!v8_hand_pass_arm_active());
    {
        let _arm = V8HandPassArmGuard::enter();
        assert!(v8_hand_pass_arm_active());
    }
    assert!(
        !v8_hand_pass_arm_active(),
        "the guard must restore the outer scope"
    );
}

#[test]
fn v8_hand_pass_arm_prices_the_deck_that_the_coverage_proxy_ignores() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let db_ref = game.state.card_database.clone();

    // Stage: one heart01 body plus a +1 heart03 modifier, so the board holds
    // exactly one blue heart and two blades. Three more heart01 cover the
    // live's colourless bucket, which the coverage proxy never reads.
    let body = game.id("PL!-PR-007-PR");
    game.state.player1.stage.stage = [body, -1, -1];
    game.state
        .mods
        .add_heart_modifier(body, HeartColor::Heart03, 1);
    game.state
        .mods
        .add_heart_modifier(body, HeartColor::Heart01, 3);

    // Hand: one live needing heart03 x2 (+ colourless 4). The coverage proxy
    // sees only the board (1 of 2 specific hearts = 0.5) and is blind to the
    // deck.
    let live = game.id("PL!N-bp5-026-L");
    game.state.player1.hand.cards.push(live);

    // Two decks with the same member-cost profile, differing only in the
    // blade heart a yell can reveal: blue in A, none in B.
    let blue_filler = game.id("PL!-PR-012-PR");
    let plain_filler = game.id("PL!-PR-007-PR");
    let deck_with_blue = vec![blue_filler; 40];
    let deck_without = vec![plain_filler; 40];

    let hand_v = |game: &mut TestGame, deck: &[i16], arm: bool| -> f64 {
        game.state.player1.main_deck.cards.clear();
        for &c in deck {
            game.state.player1.main_deck.cards.push(c);
        }
        if arm {
            let _a = V8HandPassArmGuard::enter();
            evaluate_end_of_main_parts(&game.state, None, false, 0, &db_ref).2
        } else {
            evaluate_end_of_main_parts(&game.state, None, false, 0, &db_ref).2
        }
    };

    let base_blue = hand_v(&mut game, &deck_with_blue, false);
    let base_plain = hand_v(&mut game, &deck_without, false);
    assert_eq!(
        base_blue, base_plain,
        "the coverage proxy must tie: it never reads the deck"
    );

    let arm_blue = hand_v(&mut game, &deck_with_blue, true);
    let arm_plain = hand_v(&mut game, &deck_without, true);
    assert!(
        arm_blue > arm_plain,
        "exact pass must prefer the deck that can supply the missing blue heart: \
         {arm_blue} vs {arm_plain}"
    );
}
