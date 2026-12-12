//! PL!HS-sd1-020-SD 「Link to the FUTURE（104期Ver.）」 ab#1 — ライブ開始時.
//!
//! Printed text:
//!
//!   ライブ開始時 — 手札の『蓮ノ空』のメンバーカードを3枚まで控え室に置いてもよい：
//!   ライブ終了時まで、自分のステージのメンバー1人は、これにより控え室に置いた
//!   カード1枚につき、ブレードを得る。
//!
//! In English: at live start you MAY discard up to three 『蓮ノ空』 member cards
//! from hand; until the end of the live, ONE member on your stage gains one blade
//! for each card discarded this way.
//!
//! # Why this file exists
//!
//! The parsed effect is
//!
//! ```text
//! action: gain_resource, resource: blade, per_unit: true,
//! per_unit_source: previous_moved_cards, target: self,
//! duration: live_end
//! ```
//!
//! — with **no** `target_count` and **no** `card_type`/`group_names`. The blade
//! half of `resource.rs` resolves its recipients from `card_type` / `group` /
//! `target_count` / `position`; with all four absent the candidate list is empty
//! and the empty-list fallback in `apply_blade` hands the blades to
//! `activating_card_id` — which for a ライブ ability is the LIVE CARD ITSELF.
//! 「自分のステージのメンバー1人は…ブレードを得る」 names a STAGE MEMBER, so the
//! fallback is exactly wrong here: the stage member gains nothing and the live
//! card (which has no blade characteristic at all) is credited instead.
//!
//! The same shape is the reason `PL!S-cl1-013-CL` lost its hearts; the heart half
//! has the analogous "no targeting info → activating card" branch. Both are
//! pinned here and in `s_cl1_013_water_blue_new_world_test.rs`.
//!
//! The tests are written against the BEHAVIOUR the card text states — the stage
//! member receives the blades — not against the current JSON, so they fail while
//! the parser leaves `target_count` unset and pass once it does not.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::types::TurnPhase;

/// The ab#1 carrier.
const LIVE: &str = "PL!HS-sd1-020-SD";
/// A 『蓮ノ空』 member to stand on stage and receive the blades.
const STAGE_MEMBER: &str = "PL!HS-bp6-009-R";
/// A 『蓮ノ空』 member card to discard from hand as the cost.
const HAND_MEMBER: &str = "PL!HS-sd1-009-SD";

fn blade_of(game: &TestGame, id: i16) -> i16 {
    game.state
        .mods
        .blade_modifiers
        .get(&id)
        .map_or(0, rabuka_engine::core::game_modifiers::ModifierEntry::total)
}

/// Stand the live card and one stage member, stock `hand_cards` 『蓮ノ空』 members
/// in hand, and fire ライブ開始時 on the live card, leaving the optional discard
/// cost prompt pending.
///
/// Returns the game, the LIVE instance, the STAGE MEMBER instance, and the hand
/// card ids in selection order.
fn fired(hand_cards: usize) -> (TestGame, i16, i16, Vec<i16>) {
    let mut game = TestGame::new(load_real_database());

    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    let member = game.id(STAGE_MEMBER);
    game.state.player1.stage.stage[1] = member;

    // The live card has to be the card that fires, so it is what `fire_trigger`
    // is pointed at; the cost then pulls from hand, not from the live zone.
    let hand: Vec<i16> = (0..hand_cards).map(|_| game.new_id(HAND_MEMBER)).collect();
    for &c in &hand {
        game.state.player1.hand.cards.push(c);
    }

    game.state.current_turn_phase = TurnPhase::Live;
    fire_trigger(&mut game, live, AbilityTrigger::LiveStart, "ライブ開始時");

    (game, live, member, hand)
}

/// Discarding two 『蓮ノ空』 members gives the STAGE MEMBER two blades.
///
/// This is the card's own sentence: 「自分のステージのメンバー1人は、これにより
/// 控え室に置いたカード1枚につき、ブレードを得る」 — one stage member, one blade
/// per discarded card.
#[test]
fn discarding_two_members_gives_the_stage_member_two_blades() {
    let (mut game, live, member, hand) = fired(3);

    assert!(
        game.has_pending_choice(),
        "「…を3枚まで控え室に置いてもよい」 must offer the optional discard; got {:?}",
        game.pending_choice_summary()
    );
    // Take the first two hand cards; the third stays in hand.
    game.select_indices(&[0, 1]);
    let drained = game.drain_choices();
    assert!(
        drained.iter().all(|k| matches!(*k, "SelectCard")),
        "unexpected prompt kinds: {drained:?}"
    );

    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        2,
        "exactly the two selected cards were discarded, waitroom={:?}",
        game.state.player1.waitroom.cards
    );
    assert!(
        game.state.player1.hand.cards.contains(&hand[2]),
        "the unselected third card must stay in hand"
    );
    assert_eq!(
        blade_of(&game, member),
        2,
        "「これにより控え室に置いたカード1枚につき、ブレードを得る」 — two discarded \
         cards must give the STAGE MEMBER two blades"
    );
    assert_eq!(
        blade_of(&game, live),
        0,
        "the blades belong to 「自分のステージのメンバー1人」, not to the LIVE card \
         that activated the ability"
    );
}

/// Discarding a single card gives exactly one blade — 「カード1枚につき」 is per
/// card, not a flat amount.
#[test]
fn discarding_one_member_gives_exactly_one_blade() {
    let (mut game, live, member, _hand) = fired(3);

    game.select_indices(&[1]);
    let drained = game.drain_choices();
    assert!(
        drained.iter().all(|k| matches!(*k, "SelectCard")),
        "unexpected prompt kinds: {drained:?}"
    );

    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        1,
        "only the selected card was discarded"
    );
    assert_eq!(
        blade_of(&game, member),
        1,
        "one discarded card → one blade on the stage member"
    );
    assert_eq!(blade_of(&game, live), 0, "the live card gains nothing");
}

/// Declining the optional cost grants nothing at all.
///
/// The cost is 「…てもよい」, so an empty selection is legal and the effect must
/// produce zero blades — 「これにより控え室に置いたカード」 is zero cards.
#[test]
fn declining_the_optional_cost_grants_no_blades() {
    let (mut game, live, member, _hand) = fired(3);

    assert!(game.has_pending_choice(), "the optional cost must be offered");
    game.select_indices(&[]);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert!(
        game.state.player1.waitroom.cards.is_empty(),
        "declining must discard nothing, waitroom={:?}",
        game.state.player1.waitroom.cards
    );
    assert_eq!(
        blade_of(&game, member),
        0,
        "no card discarded this way → no blade on the stage member"
    );
    assert_eq!(blade_of(&game, live), 0, "and none on the live card either");
}

/// With TWO eligible stage members the blade recipient must be
/// CHOSEN (pending SelectCard), not silently truncated to the first
/// candidate: discarding two gives the CHOSEN member two blades and
/// the other none. (target.rs: a singular member recipient on a
/// non-member source offers the choice even though the parsed
/// effect is per_unit + target:self.)
#[test]
fn two_stage_members_blade_recipient_is_chosen() {
    let (mut game, _live, member, _hand) = fired(3);
    // Second eligible Hasunosora stage member, left slot.
    let other = game.id("PL!HS-sd1-003-SD");
    game.state.player1.stage.stage[0] = other;

    game.select_indices(&[0, 1]);
    assert!(
        game.has_pending_choice(),
        "blade recipient choice must appear with 2 candidates; got {:?}",
        game.pending_choice_summary()
    );
    // Drain answers the blade choice with its first option (left).
    let drained = game.drain_choices();
    assert!(
        drained.iter().all(|k| matches!(*k, "SelectCard")),
        "unexpected prompt kinds: {drained:?}"
    );

    assert_eq!(
        blade_of(&game, other),
        2,
        "chosen left member receives both blades"
    );
    assert_eq!(
        blade_of(&game, member),
        0,
        "unchosen center member receives none"
    );
}

/// With an empty hand the cost cannot be paid, so nothing happens and no prompt
/// is raised at all.
#[test]
fn empty_hand_raises_no_prompt_and_grants_nothing() {
    let (mut game, live, member, _hand) = fired(0);

    assert!(
        !game.has_pending_choice(),
        "an unpayable optional cost must not prompt; got {:?}",
        game.pending_choice_summary()
    );
    assert_eq!(blade_of(&game, member), 0);
    assert_eq!(blade_of(&game, live), 0);
}
