//! PL!S-cl1-005-CL 渡辺曜 — ライブ開始時, a look-at-top with an optional reposition.
//!
//! {{live_start.png|ライブ開始時}}自分のデッキの一番上のカードを見る。それをデッキの一番下に
//! 置いてもよい。
//!
//! The parse is a `sequential` of [look_at(deck_top, 1), move_cards(looked_at ->
//! deck_bottom, optional)]. Two clauses, each independently unproven until now:
//! the LOOK must actually reveal the top card (a look that silently reveals nothing
//! still satisfies "may put it on the bottom" when the deck is set up to hide it),
//! and the 「もよい」 must be a real choice — accepting moves the card to the bottom,
//! declining leaves the deck byte-identical.
//!
//! The same clause pair exists on PL!HS-cl1-001-CL (日野下花帆, 控え室 variant); that
//! printing shares the mechanic but not the destination, so this file pins the
//! deck_bottom destination on the Aqours printing.
use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const YOH: &str = "PL!S-cl1-005-CL";
/// Deck-top marker — the card the look must reveal.
const TOP_MARKER: &str = "PL!S-bp7-006-R";
/// Deck-bottom marker — must not move when the offer is declined.
const BOTTOM_MARKER: &str = "PL!SP-sd1-001-SD";
const FILLER: &str = "PL!-sd1-010-SD";

fn setup_deck(game: &mut TestGame) -> (i16, i16) {
    let top = game.id(TOP_MARKER);
    let bottom = game.id(BOTTOM_MARKER);
    let filler = game.new_id(FILLER);
    game.state.player1.main_deck.cards.clear();
    game.state.player1.main_deck.cards.push(top); // index 0 = top
    for _ in 0..8 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.player1.main_deck.cards.push(bottom); // last = bottom
    (top, bottom)
}

fn deck_of(game: &TestGame) -> Vec<i16> {
    game.state.player1.main_deck.cards.iter().copied().collect()
}

/// The look must reveal the deck's top card: once the ability fires, the top card
/// has left the deck and sits in the looked-at set the optional move acts on.
/// (Observed: the look removes the card from the deck immediately; the prompt that
/// follows is a `SelectCard` over `zone: "looked_at"` with `destination:
/// deck_bottom`.)
#[test]
fn cl1_005_look_removes_the_deck_top_card() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (top, _bottom) = setup_deck(&mut game);
    let yoh = game.id(YOH);
    game.state.player1.stage.stage[1] = yoh;

    fire_trigger(&mut game, yoh, AbilityTrigger::LiveStart, "ライブ開始時");

    let deck = deck_of(&game);
    assert_eq!(
        deck.len(),
        9,
        "the look takes the top card out of the deck (10 -> 9)"
    );
    assert!(
        !deck.contains(&top),
        "the looked-at top card is no longer in the deck body"
    );
    // The prompt that follows is the optional reposition, over the looked-at card.
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "the optional reposition is a SelectCard over the looked-at card"
    );
}

/// Declining the offer (skipping the selection) leaves the deck exactly as it was —
/// the 「もよい」 is a real optional, not a forced move.
#[test]
fn cl1_005_declining_leaves_the_deck_untouched() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (top, bottom) = setup_deck(&mut game);
    let yoh = game.id(YOH);
    game.state.player1.stage.stage[1] = yoh;
    let before = deck_of(&game);

    fire_trigger(&mut game, yoh, AbilityTrigger::LiveStart, "ライブ開始時");

    game.assert_pending_choice_type(
        "SelectCard",
        "the optional reposition must be offered as a SelectCard",
    );
    // Observed: declining is an empty selection on the looked-at prompt.
    game.select_indices(&[]);
    game.drain_auto_ability_choices();

    let after = deck_of(&game);
    assert_eq!(
        after, before,
        "declining 「それをデッキの一番下に置いてもよい」 must leave the deck identical"
    );
    assert_eq!(after.first().copied(), Some(top), "top card stays on top");
    assert_eq!(
        after.last().copied(),
        Some(bottom),
        "the previous bottom card stays at the bottom"
    );
}

/// Accepting the offer moves exactly the looked-at top card to the bottom.
#[test]
fn cl1_005_accepting_moves_the_top_card_to_the_bottom() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (top, bottom) = setup_deck(&mut game);
    let yoh = game.id(YOH);
    game.state.player1.stage.stage[1] = yoh;

    fire_trigger(&mut game, yoh, AbilityTrigger::LiveStart, "ライブ開始時");

    game.select_indices(&[0]);
    game.drain_auto_ability_choices();

    let after = deck_of(&game);
    assert_eq!(after.len(), 10, "no card enters or leaves the deck");
    assert_eq!(
        after.last().copied(),
        Some(top),
        "the looked-at top card must now be the bottom card, deck={:?}",
        after
    );
    assert!(
        !after[..9].contains(&top),
        "the moved card must not also remain in the deck body"
    );
    // The previous bottom card shifts up by one — the move is a rotation, not a swap.
    assert_eq!(
        after[8],
        bottom,
        "the old bottom card shifts up one slot when the top card goes under it"
    );
}
