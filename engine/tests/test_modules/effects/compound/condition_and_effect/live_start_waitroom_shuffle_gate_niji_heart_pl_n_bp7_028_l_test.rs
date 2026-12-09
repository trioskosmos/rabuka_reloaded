//! `PL!N-bp7-028-L` Cooking with Love ab#0 (ライブ開始時):
//!
//!   自分の控え室に『虹ヶ咲』のライブカードと、ブレードハートを持たない『虹ヶ咲』の
//!   メンバーカードがある場合、自分の控え室にあるすべてのカードをシャッフルし、デッキの
//!   下に置いてもよい。そうしたとき、ライブ終了時まで、自分のステージにいるすべての
//!   『虹ヶ咲』のメンバーは heart01 を得る。
//!
//! # Why this is a separate file
//!
//! The baseline listed 900 as covered-but-undriven; no existing test drives this arm
//! from a real live start.
//!
//! # What "working as written" pins here
//!
//! The gate is a CONJUNCTION of two independent requirements, and each half is
//! pinned with its own negative:
//!
//!   * a 『虹ヶ咲』 live card in the waitroom, and
//!   * a 『虹ヶ咲』 MEMBER card WITHOUT a blade heart in the waitroom.
//!
//! A μ's live next to a blade-heart-free 虹ヶ咲 member fails the first half; a
//! blade-heart- carrying 虹ヶ咲 member next to a 虹ヶ咲 live fails the second. Only
//! both together open the optional.
//!
//! 「そうしたとき」 is also load-bearing: the heart01 grant happens ONLY if the
//! shuffle was accepted, which is what the decline case proves.
//!
//! @covers PL!N-bp7-028 trigger = ライブ開始時
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;

const COOKING: &str = "PL!N-bp7-028-L"; // the live carrying this ライブ開始時 arm
const NIJI_LIVE: &str = "PL!N-bp3-025-L"; // 虹ヶ咲 live, ライブ開始時 only — inert in a waitroom
const NIJI_NO_BLADE: &str = "PL!N-PR-008-PR"; // 近江彼方, 虹ヶ咲, NO blade heart, 起動 only
const NIJI_BLADE: &str = "PL!N-PR-009-PR"; // 優木せつ菜, 虹ヶ咲, HAS a blade heart
const NIJI_STAGE: &str = "PL!N-sd1-011-SD"; // 虹ヶ咲 member on stage
const MUS_STAGE: &str = "PL!-sd1-010-SD"; // μ's member on stage
const FILLER: &str = "PL!-sd1-010-SD";

/// Stage a 虹ヶ咲 member and a μ's member, seed `waitroom` into the waitroom, then
/// set Cooking with Love and walk Main → LiveCardSetP1 → LiveCardSetP2 →
/// FirstAttackerPerformance.
fn walk_live_start(waitroom: &[&str]) -> (TestGame, i16, i16, Vec<i16>) {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let filler = game.id(FILLER);
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player2.hand.cards.push(filler);
    game.give_energy(15);

    let niji = game.new_id(NIJI_STAGE);
    let mus = game.new_id(MUS_STAGE);
    game.state.player1.stage.stage = [niji, -1, mus];

    let mut seeded = Vec::new();
    for card_no in waitroom {
        let id = game.id(card_no);
        game.assert_card_identity(id, card_no);
        seeded.push(id);
        game.state.player1.waitroom.cards.push(id);
    }

    let live = game.id(COOKING);
    game.assert_card_identity(live, COOKING);
    game.add_to_hand(live);
    for _ in 0..5 {
        game.pass();
    }
    game.set_live_card(live);
    game.state.player1.main_deck.cards.truncate(6);
    game.pass();
    game.pass();
    game.drain_auto_ability_choices();

    (game, niji, mus, seeded)
}

/// The 「…してもよい」 offer. Option 0 is the skip, option 1 is the accept.
fn answer_offer(game: &mut TestGame, accept: bool) {
    game.assert_choice_kind(&["SelectTarget"]);
    match game.get_pending_choice() {
        Choice::SelectTarget { target, .. }
            if target == "pay_optional_cost:skip_optional_cost"
                || target == "conditional_optional" =>
        {
            game.select_option(if accept { 1 } else { 0 })
        }
        other => panic!(
            "expected the optional-cost offer, got {other:?}\n{}",
            game.pending_choice_summary()
        ),
    }
    game.drain_auto_ability_choices();
}

fn heart01(game: &TestGame, id: i16) -> i16 {
    game.state
        .mods
        .get_heart_modifier(id, HeartColor::Heart01)
}

/// Both gate halves satisfied → accepting shuffles the waitroom to the deck bottom
/// and grants heart01 to every 虹ヶ咲 member on stage.
#[test]
fn accepting_shuffles_the_waitroom_and_grants_heart01_to_niji_members() {
    let (mut game, niji, mus, seeded) =
        walk_live_start(&[NIJI_LIVE, NIJI_NO_BLADE, MUS_STAGE]);
    assert!(
        game.has_pending_choice(),
        "both gate halves are satisfied (a 虹ヶ咲 live AND a blade-heart-free 虹ヶ咲 member), \
         so the offer must appear. Got:\n{}",
        game.pending_choice_summary()
    );
    let deck_before = game.state.player1.main_deck.cards.len();
    let waitroom_before = game.state.player1.waitroom.cards.len();
    assert_eq!(
        waitroom_before,
        seeded.len(),
        "precondition: the walk itself adds nothing to the waitroom, so exactly the seeded \
         cards are there"
    );

    answer_offer(&mut game, true);

    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        0,
        "すべてのカードをシャッフルし、デッキの下に置く — the waitroom is emptied"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before + waitroom_before,
        "every waitroom card went to the DECK"
    );
    for id in &seeded {
        assert!(
            game.state.player1.main_deck.cards.contains(id),
            "the seeded waitroom card must be in the deck now"
        );
    }
    assert_eq!(
        heart01(&game, niji),
        1,
        "そうしたとき、…すべての『虹ヶ咲』のメンバーはheart01を得る — the grant follows the \
         accepted shuffle"
    );
    assert_eq!(
        heart01(&game, mus),
        0,
        "『虹ヶ咲』のメンバー only — the μ's member on the same stage gains nothing"
    );
}

/// 「そうしたとき」 — declining skips the shuffle AND the heart grant.
#[test]
fn declining_skips_both_the_shuffle_and_the_heart_grant() {
    let (mut game, niji, mus, _seeded) = walk_live_start(&[NIJI_LIVE, NIJI_NO_BLADE]);
    assert!(
        game.has_pending_choice(),
        "precondition: the offer is open"
    );
    let deck_before = game.state.player1.main_deck.cards.len();
    let waitroom_before = game.state.player1.waitroom.cards.len();

    answer_offer(&mut game, false);

    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        waitroom_before,
        "declining must not touch the waitroom"
    );
    assert_eq!(game.state.player1.main_deck.cards.len(), deck_before);
    assert_eq!(
        heart01(&game, niji),
        0,
        "「そうしたとき」 — no shuffle, no heart01 on the 虹ヶ咲 member"
    );
    assert_eq!(heart01(&game, mus), 0);
}

/// Gate half 1: no 『虹ヶ咲』 live in the waitroom → no offer at all.
#[test]
fn a_waitroom_without_a_niji_live_offers_nothing() {
    // A μ's live plus a blade-heart-free 虹ヶ咲 member: only half the conjunction.
    let (game, _niji, _mus, _s) = walk_live_start(&[NIJI_NO_BLADE, MUS_STAGE]);

    assert!(
        !game.has_pending_choice(),
        "the gate needs BOTH a 虹ヶ咲 live and a blade-heart-free 虹ヶ咲 member — without \
         the live, the whole effect is skipped. Got:\n{}",
        game.pending_choice_summary()
    );
    assert_eq!(heart01(&game, _niji), 0);
}

/// Gate half 2: a blade-heart-carrying 虹ヶ咲 member does not count.
#[test]
fn a_bibi_heart_member_in_the_waitroom_offers_nothing() {
    // A 虹ヶ咲 live plus a 虹ヶ咲 member that HAS a blade heart: the other half fails.
    let (game, niji, _mus, _s) = walk_live_start(&[NIJI_LIVE, NIJI_BLADE]);

    assert!(
        !game.has_pending_choice(),
        "ブレードハートを持たない is load-bearing — a 虹ヶ咲 member WITH a blade heart does \
         not satisfy the second half, so no offer may appear. Got:\n{}",
        game.pending_choice_summary()
    );
    assert_eq!(heart01(&game, niji), 0);
}
