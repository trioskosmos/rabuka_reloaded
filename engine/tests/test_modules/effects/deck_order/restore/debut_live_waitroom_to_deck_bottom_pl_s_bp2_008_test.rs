//! `PL!S-bp2-008-P` 小原鞠莉 ab#0 (登場):
//!
//!   自分の控え室からライブカードを1枚までデッキの一番下に置く。
//!
//! Both halves of the print are pinned: the waitroom pick is filtered to live
//! cards, and the card lands at the BOTTOM of the deck (last slot), not on top.
//! The 「1枚まで」 clause is an optional pick that may be declined.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const MARI: &str = "PL!S-bp2-008-P";
const FILLER: &str = "PL!-sd1-010-SD";

fn setup() -> (TestGame, i16, i16, i16, i16) {
    let mut game = TestGame::new(load_real_database());
    let mari = game.id(MARI);
    game.assert_card_identity(mari, MARI);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    game.give_energy(20);
    game.add_to_hand(mari);
    // Waitroom order: [member, live_a, live_b] -> only the two lives qualify.
    let member = game.new_id(FILLER);
    let live_a = game.new_id("PL!-sd1-019-SD");
    let live_b = game.new_id("PL!-sd1-020-SD");
    game.add_to_discard(member);
    game.add_to_discard(live_a);
    game.add_to_discard(live_b);
    (game, mari, member, live_a, live_b)
}

#[test]
fn mari_debut_moves_one_live_from_waitroom_to_deck_bottom() {
    let (mut game, mari, member, live_a, live_b) = setup();
    let deck_before = game.state.player1.main_deck.cards.len();

    game.play_to_stage(mari, MemberArea::Center);

    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "「1枚まで」 offers a pick: {}",
        game.pending_choice_summary()
    );
    assert_eq!(
        game.pending_choice_option_count(),
        Some(2),
        "only live cards are offered (the member is filtered out)"
    );
    game.select_indices(&[1]); // live_b
    assert!(
        !game.has_pending_choice(),
        "nothing left after the pick: {}",
        game.pending_choice_summary()
    );

    let deck = &game.state.player1.main_deck.cards;
    assert_eq!(deck.len(), deck_before + 1, "one card returns to the deck");
    assert_eq!(
        deck.last().copied(),
        Some(live_b),
        "「デッキの一番下」 means the LAST slot"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&live_a),
        "the unchosen live stays in the waitroom"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&member),
        "the member never qualified"
    );
}

#[test]
fn mari_debut_may_decline_the_placement() {
    let (mut game, mari, member, live_a, live_b) = setup();
    let deck_before = game.state.player1.main_deck.cards.len();

    game.play_to_stage(mari, MemberArea::Center);
    assert_eq!(game.pending_choice_type().as_deref(), Some("SelectCard"));
    game.select_indices(&[]); // decline the 「1枚まで」
    assert!(!game.has_pending_choice());

    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before,
        "declined placement leaves the deck untouched"
    );
    for c in [member, live_a, live_b] {
        assert!(
            game.state.player1.waitroom.cards.contains(&c),
            "card {c} stays in the waitroom"
        );
    }
}
