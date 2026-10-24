//! PL!S-cl1-006-CL 津島善子 — ライブ開始時, an optional hand-to-deck-bottom cost that
//! buys two blades.
//!
//! {{live_start.png|ライブ開始時}}手札を1枚デッキの一番下に置いてもよい：ライブ終了時まで、
//! {{icon_blade.png|ブレード}}{{icon_blade.png|ブレード}}を得る。
//!
//! ## The engine bug this file exists to pin
//!
//! The cost's destination is `deck_bottom`, and the hand-cost payment path used to
//! HARDCODE the 控え室: `discard_hand_cost_selection` (ability/choice/payment.rs) moved
//! every validated hand-cost card to `Zone::Discard` without reading the cost node's
//! `destination`. Paying this cost therefore left the hand one card shorter, landed the
//! card in the 控え室, and still granted the blades — a state that looks paid from every
//! assertion except the zone check. This was the ONLY corpus card with a non-discard
//! hand cost (verified across all 996 parsed abilities), which is why the hardcode
//! survived until the PL!S-cl1-* set landed. The fix threads the cost's own destination
//! through the move and the movement event.
//!
//! The blade amount is pinned exactly (2, not >= 2) and the decline path is pinned at 0,
//! so the exact pair brackets the value.
//!
//! Interaction model (observed): the optional cost is offered as a `SelectCard` over the
//! hand with `allow_skip` — paying is `select_indices(&[i])`, declining is
//! `select_indices(&[])`. There is no yes/no `select_option` gate for this cost shape.
use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const YOHANE: &str = "PL!S-cl1-006-CL";
/// The hand card that pays the cost — a distinctive card_no.
const COST_CARD: &str = "PL!S-sd1-019-SD";
const FILLER: &str = "PL!-sd1-010-SD";

fn card_no_of(game: &TestGame, id: i16) -> String {
    game.db.get_card(id).unwrap().card_no.to_string()
}

/// Stage 善子 with one known card in hand and a 10-card deck.
fn setup(game: &mut TestGame) -> (i16, i16) {
    let yohane = game.id(YOHANE);
    let cost_card = game.id(COST_CARD);
    let filler = game.new_id(FILLER);
    game.state.player1.main_deck.cards.clear();
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(cost_card);
    game.state.player1.stage.stage[1] = yohane;
    (yohane, cost_card)
}

fn blade_total(game: &TestGame, cid: i16) -> i16 {
    game.state.mods.get_blade_modifier(cid)
}

#[test]
fn cl1_006_paying_the_cost_grants_exactly_two_blades() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (yohane, cost_card) = setup(&mut game);

    fire_trigger(&mut game, yohane, AbilityTrigger::LiveStart, "ライブ開始時");

    assert!(
        game.has_pending_choice(),
        "the optional cost must be offered as a choice"
    );
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "the optional hand cost is a SelectCard over the hand (skip = decline)"
    );
    game.select_indices(&[0]); // pay: the one hand card
    game.drain_auto_ability_choices();

    assert_eq!(
        blade_total(&game, yohane),
        2,
        "「ブレードブレードを得る」 is EXACTLY two blades — a double-grant passes >= 2, so \
         the value is pinned, not the sign"
    );

    // The cost card left the hand...
    let hand: Vec<i16> = game.state.player1.hand.cards.iter().copied().collect();
    assert!(
        !hand.contains(&cost_card),
        "the cost removes the chosen hand card, hand={:?}",
        hand.iter().map(|&c| card_no_of(&game, c)).collect::<Vec<_>>()
    );
    // ...and went to the deck BOTTOM, not the 控え室. This is the assertion the
    // hardcoded-discard engine failed.
    let deck = game.state.player1.main_deck.cards.clone();
    assert_eq!(
        deck.last().copied(),
        Some(cost_card),
        "the cost destination is デッキの一番下 — the hardcoded 控え室 destination put this \
         card in the waitroom instead"
    );
    let waitroom: Vec<i16> = game.state.player1.waitroom.cards.iter().copied().collect();
    assert!(
        !waitroom.contains(&cost_card),
        "the cost card must NOT be in the 控え室 — this cost bottoms the deck"
    );
    assert_eq!(deck.len(), 11, "the card stays in the deck, just at the bottom");
}

#[test]
fn cl1_006_declining_the_cost_grants_no_blades() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (yohane, cost_card) = setup(&mut game);
    let deck_before: Vec<i16> = game.state.player1.main_deck.cards.iter().copied().collect();

    fire_trigger(&mut game, yohane, AbilityTrigger::LiveStart, "ライブ開始時");

    game.select_indices(&[]); // decline: skip the optional cost
    game.drain_auto_ability_choices();

    assert_eq!(
        blade_total(&game, yohane),
        0,
        "declining the optional cost grants nothing — the blades are conditional on the \
         cost having been paid"
    );
    let hand: Vec<i16> = game.state.player1.hand.cards.iter().copied().collect();
    assert!(
        hand.contains(&cost_card),
        "declining leaves the hand card in hand"
    );
    let deck_after: Vec<i16> = game.state.player1.main_deck.cards.iter().copied().collect();
    assert_eq!(
        deck_after, deck_before,
        "declining leaves the deck untouched"
    );
}
