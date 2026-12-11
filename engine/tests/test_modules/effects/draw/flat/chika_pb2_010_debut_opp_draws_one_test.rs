//! 高海千歌 `PL!S-pb2-010-P＋` ab#0 (登場, idx 599 — PBLS02 QA):
//! the opponent draws 1 card.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const CHIKA: &str = "PL!S-pb2-010-P＋";

#[test]
fn chika_pb2_010_debut_opponent_draws_one_top_card() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let chika = game.id(CHIKA);
    game.assert_card_identity(chika, CHIKA);
    game.add_to_stage(MemberArea::Center, chika);

    let opp_top = game.state.player2.main_deck.cards[0];
    let p1_deck_before = game.state.player1.main_deck.cards.len();
    assert_eq!(game.state.player2.hand.cards.len(), 0, "fixture: opponent hand empty");

    fire_trigger(&mut game, chika, AbilityTrigger::Debut, "登場");
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player2.hand.cards.len(),
        1,
        "opponent draws exactly 1"
    );
    assert!(
        game.state.player2.hand.cards.contains(&opp_top),
        "drawn card is the opponent deck top"
    );
    assert_eq!(
        game.state.player2.main_deck.cards.len(),
        39,
        "opponent deck lost the drawn card"
    );
    assert_eq!(game.state.player1.hand.cards.len(), 0, "own hand untouched");
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        p1_deck_before,
        "own deck untouched"
    );
}
