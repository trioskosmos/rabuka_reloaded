//! PL!N-bp7-011-P ミア・テイラー ab#2 (ライブ成功時, idx 116):
//! 自分の控え室にある『虹ヶ咲』のカード1枚をデッキの一番上に置いてもよい。
//!
//! The waitroom pick is filtered to 虹ヶ咲: a non-虹ヶ咲 card parked FIRST in the
//! waitroom must never be the card that moves when the first offered option is
//! taken. Declining leaves deck and waitroom untouched.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const MIA: &str = "PL!N-bp7-011-P";
const NIJI: &str = "PL!N-sd1-025-SD";
const OUTSIDER: &str = "PL!S-sd1-001-SD"; // Aqours, not 虹ヶ咲

/// Stage Mia with [outsider, niji, niji] in the waitroom. The outsider is
/// FIRST so a broken group filter would offer it at index 0 and take it.
fn setup(game: &mut TestGame) -> (i16, i16, i16, i16) {
    fill_decks_default(game);
    let mia = game.id(MIA);
    game.assert_card_identity(mia, MIA);
    let outsider = game.id(OUTSIDER);
    game.assert_card_identity(outsider, OUTSIDER);
    let niji_a = game.id(NIJI);
    let niji_b = game.new_id(NIJI);
    game.add_to_discard(outsider);
    game.add_to_discard(niji_a);
    game.add_to_discard(niji_b);
    game.state.player1.stage.stage[1] = mia;
    (mia, outsider, niji_a, niji_b)
}

#[test]
fn mia_live_success_offered_pool_excludes_non_niji_waitroom_cards() {
    let mut game = TestGame::new(load_real_database());
    let (mia, outsider, niji_a, _niji_b) = setup(&mut game);
    let deck_top_before = game.state.player1.main_deck.cards.first().copied();

    fire_trigger(&mut game, mia, AbilityTrigger::LiveSuccess, "ライブ成功時");

    // Two 虹ヶ咲 cards are candidates, so the pick is a real prompt.
    game.assert_choice_kind(&["SelectCard"]);
    game.assert_select_card("discard", 1, true);
    // The offered pool itself must exclude the non-虹ヶ咲 card - not just
    // resolve the first index to the right one.
    let offered_outsider = game.generated_actions().iter().any(|a| {
        a.parameters.as_ref().and_then(|p| p.card_id) == Some(outsider)
    });
    assert!(
        !offered_outsider,
        "the non-虹ヶ咲 waitroom card must not be an offered option"
    );
    // The outsider is waitroom[0]; if it were offered, index 0 would be IT.
    game.select_indices(&[0]);

    assert_eq!(
        game.state.player1.main_deck.cards.first(),
        Some(&niji_a),
        "the first offered option must be the first 虹ヶ咲 card, not the outsider parked ahead of it"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&outsider),
        "the non-虹ヶ咲 card stays in the waitroom"
    );
    assert_ne!(
        game.state.player1.main_deck.cards.first().copied(),
        Some(outsider),
        "the non-虹ヶ咲 card must never reach the deck top"
    );
    assert_ne!(
        game.state.player1.main_deck.cards.first().copied(),
        deck_top_before,
        "a recovered card was actually placed on top"
    );
}

#[test]
fn mia_live_success_decline_moves_nothing() {
    let mut game = TestGame::new(load_real_database());
    let (mia, outsider, niji_a, niji_b) = setup(&mut game);
    let deck_before = game.state.player1.main_deck.cards.clone();
    let waitroom_before = game.state.player1.waitroom.cards.clone();

    fire_trigger(&mut game, mia, AbilityTrigger::LiveSuccess, "ライブ成功時");

    game.assert_choice_kind(&["SelectCard"]);
    game.select_indices(&[]); // decline the optional recovery

    assert_eq!(
        game.state.player1.main_deck.cards, deck_before,
        "declining leaves the deck untouched"
    );
    assert_eq!(
        game.state.player1.waitroom.cards, waitroom_before,
        "declining leaves the waitroom untouched"
    );
    for &keep in [&outsider, &niji_a, &niji_b] {
        assert!(
            game.state.player1.waitroom.cards.contains(&keep),
            "every waitroom card stays on decline"
        );
    }
}
