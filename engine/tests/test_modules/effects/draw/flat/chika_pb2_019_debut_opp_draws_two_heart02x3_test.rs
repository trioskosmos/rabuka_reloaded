//! 高海千歌 `PL!S-pb2-019-N` ab#0 (登場, idx 1034 — PBLS02 QA):
//! the opponent draws 2 cards; then, until end of live, gain
//! heart02 x3.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const CHIKA: &str = "PL!S-pb2-019-N";

#[test]
fn chika_pb2_019_debut_opp_draws_two_and_gains_heart02x3() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let chika = game.id(CHIKA);
    game.assert_card_identity(chika, CHIKA);
    game.add_to_stage(MemberArea::Center, chika);
    let opp_top2: Vec<i16> = game.state.player2.main_deck.cards[..2].to_vec();

    fire_trigger(&mut game, chika, AbilityTrigger::Debut, "登場");
    game.drain_choices_strict(&[], &[]);

    assert_eq!(game.state.player2.hand.cards.len(), 2, "opponent draws 2");
    for &id in &opp_top2 {
        assert!(
            game.state.player2.hand.cards.contains(&id),
            "drawn card {id} is an opponent deck-top card"
        );
    }
    assert_eq!(
        game.state.mods.get_heart_modifier(chika, HeartColor::Heart02),
        3,
        "then gain heart02 x3 until live end (self)"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(chika, HeartColor::Heart04),
        0,
        "only heart02 granted"
    );
    assert_eq!(game.state.player1.hand.cards.len(), 0, "own hand untouched");
}
