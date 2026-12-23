//! `PL!S-bp6-012-N` 松浦果南 ab#0 (登場):
//!
//!   自分のデッキの上からカードを5枚控え室に置く。
//!
//! The exact count is the whole ability: five cards leave the TOP of the deck,
//! in order, and land in the waitroom. A regression to 4 (or a mill from the
//! wrong end) must fail this test.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const KANAN: &str = "PL!S-bp6-012-N";
const FILLER: &str = "PL!-sd1-010-SD";

#[test]
fn kanan_debut_mills_exactly_the_top_five_to_the_waitroom() {
    let mut game = TestGame::new(load_real_database());
    let kanan = game.id(KANAN);
    game.assert_card_identity(kanan, KANAN);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    game.give_energy(20);
    game.add_to_hand(kanan);

    // Five DISTINCT markers on top, in a known order.
    let markers = [
        game.new_id("PL!-sd1-019-SD"),
        game.new_id("PL!-sd1-020-SD"),
        game.new_id("PL!-sd1-021-SD"),
        game.new_id("PL!S-bp2-022-L"),
        game.new_id("PL!N-bp5-028-L"),
    ];
    for (i, m) in markers.iter().enumerate() {
        game.state.player1.main_deck.cards.insert(i, *m);
    }
    let deck_before = game.state.player1.main_deck.cards.len();
    let waitroom_before = game.state.player1.waitroom.cards.len();

    game.play_to_stage(kanan, MemberArea::Center);

    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 5,
        "exactly five cards leave the deck"
    );
    for m in &markers {
        assert!(
            game.state.player1.waitroom.cards.contains(m),
            "top card {m} was milled to the waitroom"
        );
    }
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        waitroom_before + 5,
        "the waitroom gained exactly five"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.first(),
        Some(&filler),
        "the sixth card is now on top"
    );
}
