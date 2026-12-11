//! 黒澤ルビィ `PL!S-pb2-009-PP` ab#0 (登場, idx 598 — PBLS02 QA):
//! the opponent draws 2 cards.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const RUBY: &str = "PL!S-pb2-009-PP";

#[test]
fn ruby_pb2_009_debut_opponent_draws_two_top_cards() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let ruby = game.id(RUBY);
    game.assert_card_identity(ruby, RUBY);
    game.add_to_stage(MemberArea::Center, ruby);

    let opp_top2: Vec<i16> = game.state.player2.main_deck.cards[..2].to_vec();
    let p1_deck_before = game.state.player1.main_deck.cards.len();
    assert_eq!(game.state.player2.hand.cards.len(), 0, "fixture: opponent hand empty");

    fire_trigger(&mut game, ruby, AbilityTrigger::Debut, "登場");
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player2.hand.cards.len(),
        2,
        "opponent draws exactly 2"
    );
    for &id in &opp_top2 {
        assert!(
            game.state.player2.hand.cards.contains(&id),
            "drawn card {id} is an opponent deck-top card"
        );
    }
    assert_eq!(
        game.state.player2.main_deck.cards.len(),
        38,
        "opponent deck lost the 2 drawn cards"
    );
    assert_eq!(game.state.player1.hand.cards.len(), 0, "own hand untouched");
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        p1_deck_before,
        "own deck untouched"
    );
}
