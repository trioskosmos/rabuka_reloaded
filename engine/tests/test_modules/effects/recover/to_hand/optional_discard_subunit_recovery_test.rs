//! 「手札を1枚控え室に置いてもよい：自分の控え室から『<sub-unit>』のカードを1枚手札に加える」
//!
//! `PL!SP-pb2-015-R` (CatChu!), `PL!SP-pb2-019-R` (5yncri5e!), `PL!SP-pb2-021-R`
//! (KALEIDOSCORE) — one mechanic, three printings that differ ONLY in the group name.
//!
//! # Why this file got harder
//!
//! The original version had three tests, all positive: pay the discard, assert the
//! card reached hand. `TEST_INVENTORY.json` flagged all three abilities
//! `has_negative: false` — and a positive-only test cannot tell "the group filter
//! works" from "the group filter is not applied at all". Drop `group_names` and every
//! one of those three tests still passes while the player retrieves anything they
//! like. That is the exact failure mode a group filter exists to prevent, so the
//! negatives are the load-bearing half.
//!
//! What is asserted now:
//!
//! | case | discriminates |
//! |------|----------------|
//! | wrong-group card in the waitroom | the filter REJECTS (the missing half) |
//! | one right + two wrong cards | the filter SELECTS, not merely allows |
//! | declining the optional cost | 「してもよい」 is genuinely optional |
//! | the fodder's destination | the cost is PAID, not free |
//! | empty waitroom | no crash, nothing gained |
//!
//! Every fixture's group is asserted before use, so a card-data edit cannot silently
//! turn a cross-group case into a same-group one and make the test tautological.
//!
//! **Fixture note.** The 5yncri5e! retrieval used to name `PL!SP-bp1-014-PR`, which
//! does not exist in `cards.json`. It still passed, because `CardDatabase::get_card_id`
//! falls back to "any rarity of this base" and resolved it to `PL!SP-bp1-014-N` — the
//! same 5yncri5e! member, so the assertion held by luck rather than by intent. The
//! fixture now names the real printing.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

/// Printemps member — matches no Liella! sub-unit, so it is never a legal retrieval.
const FILLER: &str = "PL!-sd1-010-SD";

/// Ability card, its group, and a member of that group to retrieve.
const CATCHU: &str = "PL!SP-pb2-015-R";
const CATCHU_GROUP: &str = "CatChu!";
const CATCHU_CARD: &str = "PL!SP-bp1-004-PR";

const FIVE: &str = "PL!SP-pb2-019-R";
const FIVE_GROUP: &str = "5yncri5e!";
const FIVE_CARD: &str = "PL!SP-bp1-014-N";

const KALEIDO: &str = "PL!SP-pb2-021-R";
const KALEIDO_GROUP: &str = "KALEIDOSCORE";
const KALEIDO_CARD: &str = "PL!SP-bp1-013-PR";

/// A game with `me_no` in hand, enough energy to deploy it, and `waitroom` already
/// sitting in the discard pile. The fodder for the optional discard cost is in hand.
fn setup(me_no: &str, waitroom: &[&str]) -> (TestGame, i16, i16, Vec<i16>) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let me = game.id(me_no);
    game.state.player1.hand.cards.push(me);
    game.give_energy(20);

    let mut targets = Vec::new();
    for no in waitroom {
        let t = game.id(no);
        game.state.player1.waitroom.cards.push(t);
        targets.push(t);
    }

    let fodder = game.new_id(FILLER);
    game.state.player1.hand.cards.push(fodder);
    (game, me, fodder, targets)
}

/// Assert the fixtures really are what the tests claim.
fn pin_fixtures(game: &TestGame) {
    for (no, group) in [
        (CATCHU, CATCHU_GROUP),
        (CATCHU_CARD, CATCHU_GROUP),
        (FIVE, FIVE_GROUP),
        (FIVE_CARD, FIVE_GROUP),
        (KALEIDO, KALEIDO_GROUP),
        (KALEIDO_CARD, KALEIDO_GROUP),
    ] {
        let id = game
            .db
            .get_card_id(no)
            .unwrap_or_else(|| panic!("{no} missing from the database"));
        game.assert_card_in_group(id, group, "fixture");
    }
    let filler = game.db.get_card_id(FILLER).expect("filler exists");
    for other in [CATCHU_GROUP, FIVE_GROUP, KALEIDO_GROUP] {
        assert!(
            !rabuka_engine::ability::util::card_matches_group_str(
                &game.db, filler, Some(other)
            ),
            "{FILLER} must NOT be in {other}, or the cross-group tests are tautologies"
        );
    }
}

/// Deploy `me` and pay the optional discard (picking the first offered card).
/// Returns the game after the whole chain has resolved.
fn deploy_and_pay(me: i16, mut game: TestGame) -> TestGame {
    game.play_to_stage(me, MemberArea::Center);
    assert!(
        game.has_pending_choice(),
        "the optional 「手札を1枚控え室に置いてもよい」 cost must be offered"
    );
    game.select_indices(&[0]);
    // Whatever the retrieval then asks (a candidate list, or nothing at all), answer
    // it without inventing an answer for a mandatory prompt.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    game
}

// ---------------------------------------------------------------------------
// Positives — the original three, with the 5yncri5e! fixture corrected.
// ---------------------------------------------------------------------------

#[test]
fn sp_pb2_015_debut_discard_recovers_catchu_card() {
    let (game, me, _fodder, t) = setup(CATCHU, &[CATCHU_CARD]);
    pin_fixtures(&game);
    let game = deploy_and_pay(me, game);
    assert!(
        game.state.player1.hand.cards.contains(&t[0]),
        "{CATCHU_CARD} retrieved to hand"
    );
}

#[test]
fn sp_pb2_019_debut_discard_recovers_5yncri5e_card() {
    let (game, me, _fodder, t) = setup(FIVE, &[FIVE_CARD]);
    pin_fixtures(&game);
    let game = deploy_and_pay(me, game);
    assert!(
        game.state.player1.hand.cards.contains(&t[0]),
        "{FIVE_CARD} retrieved to hand"
    );
}

#[test]
fn sp_pb2_021_debut_discard_recovers_kaleidoscore_card() {
    let (game, me, _fodder, t) = setup(KALEIDO, &[KALEIDO_CARD]);
    pin_fixtures(&game);
    let game = deploy_and_pay(me, game);
    assert!(
        game.state.player1.hand.cards.contains(&t[0]),
        "{KALEIDO_CARD} retrieved to hand"
    );
}

// ---------------------------------------------------------------------------
// The missing half: the group filter must REJECT.
// ---------------------------------------------------------------------------

/// Each ability is offered a card from a DIFFERENT sub-unit. None may be retrieved.
///
/// This is the test the family was missing. Without the filter, all three cases
/// retrieve the wrong card and the three positives above still pass.
#[test]
fn a_card_from_another_sub_unit_is_not_retrievable() {
    let cases: [(&str, &str, &str, &str); 3] = [
        (CATCHU, CATCHU_GROUP, FIVE_CARD, FIVE_GROUP),
        (FIVE, FIVE_GROUP, KALEIDO_CARD, KALEIDO_GROUP),
        (KALEIDO, KALEIDO_GROUP, CATCHU_CARD, CATCHU_GROUP),
    ];
    for (me_no, want_group, other_no, other_group) in cases {
        let (game, me, fodder, t) = setup(me_no, &[other_no]);
        pin_fixtures(&game);
        let game = deploy_and_pay(me, game);

        assert!(
            !game.state.player1.hand.cards.contains(&t[0]),
            "{me_no} ({want_group}) must NOT retrieve {other_no} ({other_group}) — \
             「『{want_group}』のカード」 is a filter, not a description"
        );
        assert!(
            game.state.player1.waitroom.cards.contains(&t[0]),
            "{other_no} must stay in the waitroom"
        );
        assert!(
            !game.state.player1.hand.cards.contains(&fodder),
            "the cost was paid, so the fodder cannot still be in hand"
        );
    }
}

/// With one legal and two illegal candidates, the filter must SELECT the legal one —
/// not merely allow the first thing it sees.
///
/// The illegal cards are placed FIRST and LAST on purpose: a dropped filter would
/// offer a three-card candidate list and the harness's first-index answer would take
/// the wrong card, failing here.
#[test]
fn the_filter_selects_the_legal_card_among_several() {
    let (game, me, _fodder, t) = setup(CATCHU, &[FIVE_CARD, CATCHU_CARD, KALEIDO_CARD]);
    pin_fixtures(&game);
    let game = deploy_and_pay(me, game);

    assert!(
        game.state.player1.hand.cards.contains(&t[1]),
        "the one CatChu! card is the only legal candidate and must be the one taken"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&t[0]),
        "the 5yncri5e! card is not a legal candidate"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&t[2]),
        "the KALEIDOSCORE card is not a legal candidate"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&t[0])
            && game.state.player1.waitroom.cards.contains(&t[2]),
        "both illegal cards must remain in the waitroom"
    );
}

// ---------------------------------------------------------------------------
// 「してもよい」 — the cost is genuinely optional, and the retrieval is not free.
// ---------------------------------------------------------------------------

/// Declining the optional discard must retrieve nothing and move nothing.
#[test]
fn declining_the_optional_discard_retrieves_nothing() {
    let (game, me, fodder, t) = setup(CATCHU, &[CATCHU_CARD]);
    pin_fixtures(&game);
    let mut game = game;

    game.play_to_stage(me, MemberArea::Center);
    assert!(game.has_pending_choice(), "optional cost offered");
    game.select_indices(&[]); // decline
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert!(
        !game.state.player1.hand.cards.contains(&t[0]),
        "declining 「してもよい」 must not retrieve the card"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&t[0]),
        "the card stays in the waitroom when the cost is declined"
    );
    assert!(
        game.state.player1.hand.cards.contains(&fodder),
        "no cost was paid, so the fodder is still in hand"
    );
}

/// The retrieval is bought with a discard: the fodder must end up in the waitroom.
/// A test that only asserts the card reached hand cannot see a free retrieval.
#[test]
fn paying_the_cost_puts_the_fodder_in_the_waitroom() {
    let (game, me, fodder, _t) = setup(CATCHU, &[CATCHU_CARD]);
    pin_fixtures(&game);
    let game = deploy_and_pay(me, game);

    assert!(
        game.state.player1.waitroom.cards.contains(&fodder),
        "「手札を1枚控え室に置いてもよい」 — the fodder must be in the waitroom after \
         paying, not still in hand"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&fodder),
        "the fodder left the hand"
    );
}

// ---------------------------------------------------------------------------
// Degenerate board.
// ---------------------------------------------------------------------------

/// An empty waitroom leaves nothing to retrieve. The cost may or may not be offered;
/// either way the hand must not grow and the ability must not panic.
#[test]
fn an_empty_waitroom_yields_nothing() {
    for me_no in [CATCHU, FIVE, KALEIDO] {
        let (game, me, _fodder, _t) = setup(me_no, &[]);
        pin_fixtures(&game);
        let before = game.state.player1.hand.cards.len();
        let game = deploy_and_pay(me, game);
        let after = game.state.player1.hand.cards.len();

        assert!(
            after <= before,
            "{me_no}: an empty waitroom cannot ADD a card to hand (before={before}, \
             after={after}) — the only legal hand movement is the discard shrinking it"
        );
    }
}
