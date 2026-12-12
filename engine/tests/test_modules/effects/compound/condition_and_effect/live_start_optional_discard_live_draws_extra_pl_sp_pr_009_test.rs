//! 米女メイ `PL!SP-PR-009-PR` (ab#0) — ライブ開始時.
//!
//! Text, icon markup rendered as plain labels:
//!
//!   ライブ開始時 — 手札を1枚控え室に置いてもよい：ライブ終了時まで、ブレードを得る。
//!   **これによりライブカードを控え室に置いた場合**、さらにカードを1枚引く。
//!
//! In English: at live start you MAY discard a card from hand; until the end of
//! the live you gain 1 blade; **if the card you discarded this way was a LIVE
//! card**, draw 1 more.
//!
//! Two other prints share this ability verbatim: `PL!SP-PR-011-PR` (鬼塚夏美)
//! and `PL!SP-PR-012-PR` (ウィーン・マルガレーテ).
//!
//! # Why this file exists
//!
//! The inventory credits this ability with 16 covering tests, but every one of
//! them belongs to a DIFFERENT ability: the `liella_*` set is the
//! center-Liella 「ブレードの数は3つになる」 constant (`set_blade_count`), and the
//! `pl_sp_bp7_013_n_*` pair is the KALEIDOSCORE heart/blade constant. Nothing in
//! the tree exercises メイ's own two-step clause. `grep` for the card numbers or
//! the printed phrase finds only those unrelated files.
//!
//! # The subtlety this pins
//!
//! The parsed shape is
//!
//! ```text
//! cost:  move_cards hand -> discard, count 1, optional
//! effect: conditional_on_result {
//!           primary_effect: gain_resource(blade, 1),   // moves NOTHING
//!           result_condition: card_count_condition {
//!               card_type: live_card, source: preceding_moved },
//!           followup_action: draw_card(deck -> hand, 1) }
//! ```
//!
//! The primary effect moves no card, so 「これにより…置いたカード」 has to resolve
//! to the COST card the player just discarded — not to "any live card in the
//! waitroom". That distinction is invisible unless a live card is already sitting
//! in the waitroom before the ability runs AND the discarded card is NOT a live
//! card: a sweep/dirty-waitroom reading then fires the draw it must not, and the
//! two cases collapse into one. See the sibling clause on `PL!SP-bp5-009-R`
//! (`live_start_repeat_mill_blade_live_self_wait_q222_test.rs`), which pins the
//! same 「これにより…置いたカード」 reading for a `change_state` follow-up.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

/// 米女メイ, the ab#0 carrier.
const MAY: &str = "PL!SP-PR-009-PR";
/// A ライブ card to discard for the cost — the case that MUST draw.
const LIVE: &str = "PL!-sd1-019-SD";
/// A メンバー card to discard for the cost — the case that must NOT draw.
const MEMBER: &str = "PL!-sd1-010-SD";

fn fill_deck(game: &mut TestGame, count: usize) {
    let f = game.id("PL!-sd1-010-SD");
    for _ in 0..count {
        game.state.player1.main_deck.cards.push(f);
    }
}

/// Stand MAY on stage, put ONE card (the one under test) in hand, and fire her
/// ライブ開始時, leaving the optional discard cost prompt pending.
///
/// `pre_seeded_waitroom` lets a caller park a live card in the waitroom BEFORE the
/// ability resolves, which is what separates "the card I just discarded" from "any
/// live card in the zone".
///
/// Returns the game, THE 米女メイ INSTANCE THAT WAS STAGED, the deck size before
/// the draw, and the id of the hand card that the cost will discard.
///
/// `may` has to come back from here: `game.id()` CONSUMES a pool entry per call,
/// so calling it again in the test body hands out the *next* copy of 米女メイ —
/// a different id from the staged one — and every modifier read against it
/// answers 0 for an ability that fired correctly on the stage card.
fn fired_with_discard(
    pre_seeded_waitroom: Option<&str>,
    hand_card: &str,
) -> (TestGame, i16, i16, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let may = game.id(MAY);
    game.assert_card_identity(may, MAY);
    game.state.player1.stage.stage[1] = may;

    if let Some(preset) = pre_seeded_waitroom {
        let live = game.new_id(preset);
        game.state.player1.waitroom.cards.push(live);
    }

    fill_deck(&mut game, 30);
    let deck_before = game.state.player1.main_deck.cards.len();

    // The discardable card must be IN HAND before the trigger fires: the optional
    // cost prompt is raised during `fire_trigger`, and an empty-eligible hand would
    // auto-skip it.
    let discard = game.new_id(hand_card);
    game.state.player1.hand.cards.push(discard);

    fire_trigger(&mut game, may, AbilityTrigger::LiveStart, "ライブ開始時");

    (game, may, deck_before as i16, discard)
}

/// Accept the optional cost, discarding the single hand card placed by
/// `fired_with_discard`.
fn pay_with(game: &mut TestGame) {
    assert!(
        game.has_pending_choice(),
        "「手札を1枚控え室に置いてもよい」 must offer the optional discard; got {:?}",
        game.pending_choice_summary()
    );
    // SelectCard over the hand; the only card is the one under test.
    game.select_indices(&[0]);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
}

/// Discarding a LIVE card: blade is gained AND one extra card is drawn.
#[test]
fn discarding_a_live_card_gains_blade_and_draws_one() {
    let (mut game, may, deck_before, discard) = fired_with_discard(None, LIVE);
    let hand_before = game.state.player1.hand.cards.len();
    game.state.activating_card = Some(may);

    pay_with(&mut game);

    assert_eq!(
        game.state.mods.get_blade_modifier(may),
        1,
        "そうした場合、ブレードを得る — the blade is unconditional once the cost is paid"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&discard),
        "the discarded live card must be in the waitroom"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len() as i16,
        deck_before - 1,
        "これによりライブカードを控え室に置いた場合、さらにカードを1枚引く — discarding a \
         LIVE card draws exactly one (deck {deck_before} -> {})",
        game.state.player1.main_deck.cards.len()
    );
    // The drawn card came back to hand, so the hand did not shrink by the discard.
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "one card left hand as the cost and one was drawn back"
    );
}

/// Discarding a MEMBER card: blade is gained, but NO extra card is drawn.
///
/// This is the negative half of 「これにより**ライブカード**を控え室に置いた場合」.
#[test]
fn discarding_a_member_card_gains_blade_but_draws_nothing() {
    let (mut game, may, deck_before, _discard) = fired_with_discard(None, MEMBER);
    game.state.activating_card = Some(may);

    pay_with(&mut game);

    assert_eq!(
        game.state.mods.get_blade_modifier(may),
        1,
        "the blade is still gained — only the DRAW is gated on the discarded card type"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len() as i16,
        deck_before,
        "discarding a MEMBER must NOT draw: 「これによりライブカードを控え室に置いた場合」 \
         names the card this cost discarded, and a member card is not a ライブ card"
    );
}

/// A live card ALREADY in the waitroom must not satisfy the clause when the
/// discarded cost card is a member.
///
/// 「これにより…置いたカード」 is the card THIS effect moved, not the waitroom's
/// contents. Every other test here discards into a clean waitroom, where "the
/// card I just discarded is a live card" and "the waitroom contains a live card"
/// answer the same way — so a dirty-zone reading passes them all. Pre-seeding the
/// waitroom with a live card is the only fixture that separates the two readings.
#[test]
fn a_live_card_already_in_the_waitroom_does_not_draw_when_a_member_is_discarded() {
    let (mut game, may, deck_before, _discard) = fired_with_discard(Some(LIVE), MEMBER);
    game.state.activating_card = Some(may);

    pay_with(&mut game);

    assert_eq!(
        game.state.mods.get_blade_modifier(may),
        1,
        "the blade is gained regardless"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len() as i16,
        deck_before,
        "the live card that was ALREADY in the waitroom is not 「これにより控え室に置いた\
         カード」 — the discarded member is — so no draw may happen"
    );
}
