//! 村野さやか `PL!HS-PR-017-PR` ab#0 (ライブ開始時, idx 795):
//!
//! 「手札の同じユニット名を持つカード2枚を控え室に置いてもよい：ライブ終了時まで、
//!   heart05 heart05 blade blade を得る。」
//!
//! The sibling `PL!HS-PR-016-PR` (heart04) file pins the same-unit-name cost
//! filter; this print's OWN gain is different (two heart05, two blade instead of
//! two heart04), so it is asserted here by colour and count, with the decline
//! arm proving the gain comes from the paid cost and not from the trigger.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;

const SAYAKA: &str = "PL!HS-PR-017-PR";
const FILLER: &str = "PL!-sd1-010-SD";

/// Stage さやか with three Printemps cards in hand, fire ライブ開始時 and
/// optionally pay the same-unit discard cost.
fn resolve(pay: bool) -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let sayaka = game.id(SAYAKA);
    game.assert_card_identity(sayaka, SAYAKA);
    game.state.player1.stage.stage[0] = sayaka;
    for no in ["PL!-sd1-010-SD", "PL!-sd1-008-SD", "PL!-sd1-003-SD"] {
        let card = game.new_id(no); // all Printemps, so any two share a unit name
        game.state.player1.hand.cards.push(card);
    }
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);

    fire_live_start(&mut game, sayaka);
    assert!(
        game.has_pending_choice(),
        "「置いてもよい」 must offer the optional cost"
    );
    if pay {
        // First card of the pair: the optional prompt itself (skippable).
        game.assert_select_card("hand", 1, true);
        game.select_indices(&[0]);
        // Second card: the committed cost re-prompts, not skippable.
        game.assert_select_card("hand", 1, false);
        game.select_indices(&[0]);
    } else {
        game.select_indices(&[]);
    }
    game.drain_choices_strict(&[], &[]);
    game
}

#[test]
fn paying_the_same_unit_cost_grants_two_heart05_and_two_blade() {
    let game = resolve(true);
    let sayaka = game
        .state
        .player1
        .stage
        .stage
        .iter()
        .copied()
        .find(|&id| id != -1)
        .expect("さやか is staged");
    assert_eq!(
        game.state.mods.get_heart_modifier(sayaka, HeartColor::Heart05),
        2,
        "{{heart_05}}{{heart_05}}"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(sayaka),
        2,
        "{{icon_blade}}{{icon_blade}}"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "exactly two of the three hand cards paid the cost"
    );
}

#[test]
fn declining_the_cost_grants_nothing() {
    let game = resolve(false);
    let sayaka = game
        .state
        .player1
        .stage
        .stage
        .iter()
        .copied()
        .find(|&id| id != -1)
        .expect("さやか is staged");
    assert_eq!(
        game.state.mods.get_heart_modifier(sayaka, HeartColor::Heart05),
        0,
        "no heart05 without the paid cost"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(sayaka),
        0,
        "no blade without the paid cost"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        3,
        "the declined cost discarded nothing"
    );
}
