//! `PL!SP-bp7-007-P` 米女メイ ab#0 (ライブ開始時):
//!
//!   エネルギー置き場にあるエネルギー2枚をエネルギーデッキに置いてもよい：
//!   ライブ終了時まで、{{icon_blade.png|ブレード}}{{icon_blade.png|ブレード}}
//!   {{icon_blade.png|ブレード}}を得る。
//!
//! Pinned: the cost is exactly TWO cards moved energy zone -> energy DECK (not
//! discarded, not to the main deck), and paying it grants exactly three blades.
//! Declining moves nothing and grants nothing.

use crate::helpers::*;

const MEI: &str = "PL!SP-bp7-007-P";

fn setup() -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    let mei = game.id(MEI);
    game.assert_card_identity(mei, MEI);
    fill_decks_default(&mut game);
    game.state.player1.stage.stage = [-1, mei, -1];
    game.give_energy(5);
    (game, mei)
}

#[test]
fn mei_live_start_pays_two_energy_to_energy_deck_for_three_blades() {
    let (mut game, mei) = setup();
    let zone_before = game.state.player1.energy_zone.cards.len();
    let edeck_before = game.state.player1.energy_deck.cards.len();

    fire_live_start(&mut game, mei);
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "the optional cost is offered as a pay/skip gate: {}",
        game.pending_choice_summary()
    );
    game.select_option(1); // pay
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.mods.get_blade_modifier(mei),
        3,
        "the printed payoff is exactly three blades"
    );
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        zone_before - 2,
        "exactly two cards leave the energy zone"
    );
    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        edeck_before + 2,
        "they go to the energy DECK, which grows by two"
    );
}

#[test]
fn mei_live_start_declining_the_cost_grants_nothing() {
    let (mut game, mei) = setup();
    let zone_before = game.state.player1.energy_zone.cards.len();
    let edeck_before = game.state.player1.energy_deck.cards.len();

    fire_live_start(&mut game, mei);
    game.select_option(0); // skip
    game.drain_choices_strict(&[], &[]);

    assert_eq!(game.state.mods.get_blade_modifier(mei), 0, "no blades");
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        zone_before,
        "nothing charged from the energy zone"
    );
    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        edeck_before,
        "nothing moved to the energy deck"
    );
}
