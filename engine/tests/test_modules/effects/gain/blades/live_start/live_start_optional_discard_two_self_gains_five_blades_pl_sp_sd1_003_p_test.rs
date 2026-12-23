//! `PL!SP-sd1-003-P` 嵐 千砂都 ab#0 (ライブ開始時):
//!
//!   手札を2枚控え室に置いてもよい：ライブ終了時まで、
//!   {{icon_blade.png|ブレード}}×5を得る。
//!
//! Pinned: the optional cost is exactly two hand cards, and the payoff is
//! exactly five blades on this member. Declining discards nothing and grants
//! nothing.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const CHISATO: &str = "PL!SP-sd1-003-P";

fn setup() -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    let chisato = game.id(CHISATO);
    game.assert_card_identity(chisato, CHISATO);
    fill_decks_default(&mut game);
    game.add_to_stage(MemberArea::Center, chisato);
    for _ in 0..2 {
        let h = game.new_id("PL!-sd1-010-SD");
        game.state.player1.hand.cards.push(h);
    }
    (game, chisato)
}

#[test]
fn chisato_live_start_optional_discard_two_gains_five_blades() {
    let (mut game, chisato) = setup();
    let hand_before = game.state.player1.hand.cards.len();

    fire_live_start(&mut game, chisato);

    // The pair is offered whole as the optional "may pay" step (skippable)...
    game.assert_select_card("hand", 2, true);
    game.select_indices(&[0]);
    // ...then the leftover card is a mandatory re-prompt (Rule 9.4.2.3).
    game.assert_select_card("hand", 1, false);
    game.select_indices(&[0]);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before - 2,
        "the printed cost is exactly two hand cards"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(chisato),
        5,
        "the printed payoff is exactly five blades"
    );
}

#[test]
fn chisato_live_start_declining_the_cost_grants_no_blades() {
    let (mut game, chisato) = setup();
    let hand_before = game.state.player1.hand.cards.len();

    fire_live_start(&mut game, chisato);
    game.assert_select_card("hand", 2, true);
    game.select_indices(&[]); // decline
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "declining discards nothing"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(chisato),
        0,
        "declining grants no blades"
    );
}
