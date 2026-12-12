//! PL!N-bp8-003-P 桜坂しずく — ライブ成功時: look 5, optionally take one
//! bladeless 虹ヶ咲 member. Split out of `ver109_bp08_test.rs` (section 35);
//! assertions unchanged. The filter is a card PROPERTY + negation, not a cost
//! comparison, and the look is scoped to the five moved cards.
use super::common::*;
use crate::helpers::{fire_trigger, TestGame};
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

/// Put `top` on top of the deck (index 0 = looked at first), fire
/// ライブ成功時, and return the game with the looked-at prompt still pending.
fn shizuku_look(top: &[&str]) -> (TestGame, Vec<i16>) {
    let mut game = setup();
    let shizuku = game.id(W7_SHIZUKU);
    game.assert_card_identity(shizuku, "PL!N-bp8-003-P");
    game.add_to_stage(MemberArea::Center, shizuku);
    let ids: Vec<i16> = top.iter().map(|no| game.new_id(no)).collect();
    // Identity-pin every seeded print (bp1-003-P vs bp8-003-P class traps):
    // a transposed literal must fail here, not silently stage another card.
    for (&id, no) in ids.iter().zip(top.iter()) {
        game.assert_card_identity(id, no);
    }
    for (i, id) in ids.iter().enumerate() {
        game.state.player1.main_deck.cards[i] = *id;
    }
    fire_trigger(&mut game, shizuku, AbilityTrigger::LiveSuccess, "ライブ成功時");
    (game, ids)
}

#[test]
fn shizuku_offers_only_bladeless_nijigasaki_members_from_the_five() {
    let (game, _) = shizuku_look(&[
        W7_NIJI_WITH_BLADE,
        W7_NIJI_BLADELESS,
        W7_MUS_MEMBER,
        W7_MUS_LIVE,
        W7_NIJI_BLADELESS_2,
    ]);
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "「…1枚公開して手札に加えてもよい」 must offer a filtered selection"
    );
    assert_eq!(
        game.pending_choice_option_count(),
        Some(2),
        "only the two 虹ヶ咲 members WITHOUT a blade heart qualify"
    );
}

#[test]
fn shizuku_adds_the_bladeless_member_and_discards_the_other_four() {
    let (mut game, ids) = shizuku_look(&[
        W7_NIJI_WITH_BLADE,
        W7_NIJI_BLADELESS,
        W7_MUS_MEMBER,
        W7_MUS_LIVE,
        W7_NIJI_BLADELESS_2,
    ]);
    game.select_indices(&[0]);
    w7_drain(&mut game);
    assert!(
        game.state.player1.hand.cards.contains(&ids[1]),
        "the chosen 虹ヶ咲 member goes to hand"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        4,
        "「残りを控え室に置く」 — the other four are discarded"
    );
    assert!(game.state.revealed_cards.contains(&ids[1]));
}

#[test]
fn shizuku_offers_nothing_when_every_nijigasaki_member_has_a_blade_heart() {
    // THE DISCRIMINATOR for `card_property: has_blade_heart` + `negation`.
    let (game, ids) = shizuku_look(&[
        W7_NIJI_WITH_BLADE,
        W7_MUS_MEMBER,
        W7_MUS_LIVE,
        W7_MUS_MEMBER,
        W7_MUS_LIVE,
    ]);
    assert!(!game.has_pending_choice(), "no legal card → no selection prompt");
    assert!(ids.iter().all(|id| !game.state.player1.hand.cards.contains(id)));
    assert_eq!(game.state.player1.waitroom.cards.len(), 5);
}

#[test]
fn shizuku_excludes_bladeless_members_of_another_group() {
    let (game, _) = shizuku_look(&[
        W7_MUS_MEMBER,
        W7_MUS_LIVE,
        W7_MUS_MEMBER,
        W7_MUS_LIVE,
        W7_MUS_MEMBER,
    ]);
    assert!(
        !game.has_pending_choice(),
        "「『虹ヶ咲』のメンバーカード」 — μ's members are not candidates"
    );
}

#[test]
fn shizuku_may_decline_and_discard_all_five() {
    let (mut game, ids) = shizuku_look(&[
        W7_NIJI_BLADELESS,
        W7_MUS_MEMBER,
        W7_MUS_LIVE,
        W7_MUS_MEMBER,
        W7_MUS_LIVE,
    ]);
    assert_eq!(game.pending_choice_option_count(), Some(1));
    game.select_indices(&[]);
    w7_drain(&mut game);
    assert!(ids.iter().all(|id| !game.state.player1.hand.cards.contains(id)));
    assert_eq!(game.state.player1.waitroom.cards.len(), 5);
}

#[test]
fn shizuku_takes_exactly_one_even_with_two_qualifying_members() {
    let (mut game, ids) = shizuku_look(&[
        W7_NIJI_BLADELESS,
        W7_NIJI_BLADELESS_2,
        W7_MUS_MEMBER,
        W7_MUS_LIVE,
        W7_MUS_MEMBER,
    ]);
    assert_eq!(game.pending_choice_option_count(), Some(2));
    game.select_indices(&[0]);
    w7_drain(&mut game);
    let taken = ids
        .iter()
        .filter(|&&id| game.state.player1.hand.cards.contains(&id))
        .count();
    assert_eq!(taken, 1, "「…1枚」 — exactly one card is added");
}
