//! 黒澤ルビィ `PL!S-pb2-036-N` ab#0 (ライブ成功時, idx 1047 — PBLS02 QA):
//! draw 1 card, then put 1 card from your hand on the bottom of
//! your deck.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const RUBY: &str = "PL!S-pb2-036-N";
const SEED: &str = "PL!-sd1-013-SD";

#[test]
fn ruby_pb2_036_draw_one_then_bottom_seeded_card() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let ruby = game.id(RUBY);
    game.assert_card_identity(ruby, RUBY);
    game.add_to_stage(MemberArea::Center, ruby);
    let seed = game.new_id(SEED);
    game.state.player1.hand.cards.push(seed);
    let top = game.state.player1.main_deck.cards[0];
    let deck_len_before = game.state.player1.main_deck.cards.len();

    fire_trigger(&mut game, ruby, AbilityTrigger::LiveSuccess, "ライブ成功時");

    let mut saw = false;
    let mut drawn_offered = false;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 16, "draw/bottom chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard {
                zone,
                destination,
                filtered_indices,
                ..
            } if zone == "hand" && destination.as_deref() == Some("deck_bottom") => {
                saw = true;
                // The drawn card must be among the bottom options:
                // that pins draw-then-bottom ORDER (bottoming first
                // would offer only the seed).
                let hand_now = game.state.player1.hand.cards.clone();
                drawn_offered = match &filtered_indices {
                    Some(fi) => fi.iter().any(|&hi| hand_now.get(hi) == Some(&top)),
                    None => hand_now.contains(&top),
                };
                let hand = game.state.player1.hand.cards.clone();
                let pos = match &filtered_indices {
                    Some(fi) => fi
                        .iter()
                        .position(|&hi| hand.get(hi) == Some(&seed))
                        .expect("seed among bottom options (drawn card also eligible)"),
                    None => hand
                        .iter()
                        .position(|&c| c == seed)
                        .expect("seed in hand"),
                };
                game.select_indices(&[pos]);
            }
            other => panic!("unexpected prompt in Ruby chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);

    assert!(saw, "deck-bottom placement prompt must appear after the draw");
    assert!(
        drawn_offered,
        "drawn card was among the bottom options (draw happens first)"
    );
    assert!(
        game.state.player1.hand.cards.contains(&top),
        "drawn deck-top card is in hand"
    );
    let deck = &game.state.player1.main_deck.cards;
    assert_eq!(
        deck.last(),
        Some(&seed),
        "chosen hand card placed on the deck BOTTOM"
    );
    assert_eq!(
        deck.len(),
        deck_len_before,
        "draw 1 + bottom 1 — deck size unchanged"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&seed),
        "bottomed card left the hand"
    );
}
