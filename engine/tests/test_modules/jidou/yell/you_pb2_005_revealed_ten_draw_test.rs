//! 渡辺 曜 `PL!S-pb2-005-PP` ab#1 (ライブ成功時, idx 594 — PBLS02 QA):
//! if the cards revealed by your yell total 10 or more, draw 1 card.
//!
//! Boundary is exact: 10 draws, 9 does not.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const YOU: &str = "PL!S-pb2-005-PP";
const FILLER: &str = "PL!-sd1-013-SD";

fn setup_revealed(game: &mut TestGame, n: usize) -> i16 {
    fill_decks_default(game);
    let you = game.id(YOU);
    game.assert_card_identity(you, YOU);
    game.add_to_stage(MemberArea::Center, you);
    for _ in 0..n {
        game.state.push_revealed_card(
            game.new_id(FILLER),
            None,
            false,
            Some(0),
            rabuka_engine::game_state::RevealType::Yell,
        );
    }
    you
}

#[test]
fn you_pb2_005_ten_revealed_draws_one() {
    let mut game = TestGame::new(load_real_database());
    let you = setup_revealed(&mut game, 10);
    assert_eq!(game.state.revealed_cards.len(), 10, "fixture: exactly 10 revealed");
    assert_eq!(game.state.player1.hand.cards.len(), 0, "fixture: empty hand");
    let top_before = game.state.player1.main_deck.cards[0];
    let deck_len_before = game.state.player1.main_deck.cards.len();

    fire_trigger(&mut game, you, AbilityTrigger::LiveSuccess, "ライブ成功時");
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "10+ revealed -> draw 1"
    );
    assert!(
        game.state.player1.hand.cards.contains(&top_before),
        "drawn card is the deck top"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_len_before - 1,
        "deck lost exactly the drawn card"
    );
}

#[test]
fn you_pb2_005_eleven_revealed_draws_one() {
    let mut game = TestGame::new(load_real_database());
    // 10枚以上: 11 also draws (lower bound, not equality).
    let you = setup_revealed(&mut game, 11);
    assert_eq!(game.state.revealed_cards.len(), 11, "fixture: 11 revealed");
    let deck_len_before = game.state.player1.main_deck.cards.len();

    fire_trigger(&mut game, you, AbilityTrigger::LiveSuccess, "ライブ成功時");
    game.drain_choices_strict(&[], &[]);

    assert_eq!(game.state.player1.hand.cards.len(), 1, "11 revealed -> draw 1");
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_len_before - 1,
        "deck lost exactly the drawn card"
    );
}

#[test]
fn you_pb2_005_nine_revealed_draws_nothing() {
    let mut game = TestGame::new(load_real_database());
    let you = setup_revealed(&mut game, 9);
    assert_eq!(game.state.revealed_cards.len(), 9, "fixture: 9 revealed (below gate)");
    let deck_len_before = game.state.player1.main_deck.cards.len();

    fire_trigger(&mut game, you, AbilityTrigger::LiveSuccess, "ライブ成功時");
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        0,
        "9 revealed -> gate (10枚以上) not met, no draw"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_len_before,
        "deck unchanged"
    );
}
