//! 宮下 愛 `PL!N-bp7-005-P` / `-R` ab#0 (登場):
//!
//!   自分のステージに名前の異なる『DiverDiva』のメンバーが2人いる場合、以下から1つを選ぶ。
//!     ・エネルギーを2枚アクティブにする。
//!     ・自分のエネルギーデッキから、エネルギーカード1枚を自分のステージにいる
//!       『虹ヶ咲』のメンバーの下に置く。
//!
//! # Why this is a separate file
//!
//! The baseline listed 466 as covered-but-undriven: `PL!N-bp7-005` only ever appeared
//! as fodder in other tests' fixtures, so this 登場 choice was never dispatched.
//!
//! # What "working as written" pins here
//!
//!   * 「名前の異なる」 is load-bearing — 愛 herself is a 『DiverDiva』 member, so she
//!     supplies one of the two required members. A second copy of 愛 (different
//!     print, SAME name) is still only ONE distinct name and must not open the choice.
//!   * The two options are genuinely different effects, so each is asserted by its
//!     own observable result rather than by "a prompt appeared".
//!   * Option 1 places the energy UNDER a 『虹ヶ咲』 member, not into the energy zone —
//!     an implementation that treated it as "gain an energy" would pass a
//!     zone-count assertion but fail this one.
//!
//! @covers PL!N-bp7-005 trigger = 登場
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const AI: &str = "PL!N-bp7-005-P"; // 宮下 愛, DiverDiva, the source
const KARIN: &str = "PL!N-bp1-016-N"; // 朝香果林, DiverDiva, no printed ability
const AI_OTHER_PRINT: &str = "PL!N-bp1-017-N"; // 宮下 愛 — same NAME, no ability
const FILLER: &str = "PL!-sd1-010-SD";
const ENERGY: &str = "LL-E-001-SD";
/// 宮下 愛's play cost — the fixture must leave this much ACTIVE energy in the pool.
const PLAY_COST: usize = 11;

/// Stage `partner` in the centre, then PLAY 愛 to the left so her 登場 arm is
/// dispatched by a real play. Returns (game, ai, partner).
///
/// `energy_deck` seeds the energy deck for option 1; `wait_energy` seeds tapped
/// energy in the zone for option 0.
fn debut_ai(
    partner: &str,
    wait_energy: usize,
    energy_deck: usize,
) -> (TestGame, i16, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let filler = game.id(FILLER);
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player2.hand.cards.push(filler);

    let partner_id = game.id(partner);
    game.assert_card_identity(partner_id, partner);
    game.state.player1.stage.stage = [-1, partner_id, -1];

    if wait_energy > 0 {
        // 愛 costs 11 to play, so the fixture must hold BOTH the 11 she will spend
        // and the extra cards that stay tapped for the option-0 assertion. Tapping
        // the whole pool before the play would leave nothing to pay with.
        game.give_energy(PLAY_COST + wait_energy);
        game.state
            .player1
            .energy_zone
            .pay_energy(wait_energy as u8)
            .expect("the fixture must own the energy it taps");
    } else {
        game.give_energy(PLAY_COST);
    }
    for _ in 0..energy_deck {
        let e = game.id(ENERGY);
        game.state.player1.energy_deck.cards.push(e);
    }

    let ai = game.new_id(AI);
    game.assert_card_identity(ai, AI);
    game.add_to_hand(ai);
    game.play_to_stage(ai, MemberArea::LeftSide);

    (game, ai, partner_id)
}

fn is_choice(game: &TestGame) -> bool {
    game.has_pending_choice()
        && matches!(
            game.get_pending_choice(),
            Choice::SelectTarget { target, .. } if target == "choice"
        )
}

fn under_count(game: &TestGame) -> usize {
    MemberArea::ALL
        .iter()
        .map(|area| game.state.player1.stage.get_under_cards(*area).len())
        .sum()
}

/// 愛 + 果林 = two 『DiverDiva』 members with different names → the choice opens.
#[test]
fn distinct_diverdiva_names_open_the_choice() {
    let (game, _ai, _karin) = debut_ai(KARIN, 4, 4);

    assert!(
        is_choice(&game),
        "自分のステージに名前の異なる『DiverDiva』のメンバーが2人いる場合 — 愛 and 果林 are \
         two different names, so the choice must be offered. Got:\n{}",
        game.pending_choice_summary()
    );
}

/// Option 0 really activates exactly two energy cards.
#[test]
fn choosing_the_energy_option_activates_exactly_two() {
    let (mut game, _ai, _karin) = debut_ai(KARIN, 4, 0);
    assert!(is_choice(&game), "precondition: the choice is offered");
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "precondition: every energy card starts WAIT"
    );

    game.select_option(0);
    game.drain_auto_ability_choices();

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        2,
        "エネルギーを2枚アクティブにする — exactly two, out of the four that were WAIT"
    );
}

/// Option 1 places the energy UNDER a 『虹ヶ咲』 member — it does not enter the
/// energy zone, and it does come out of the energy DECK.
#[test]
fn choosing_the_under_member_option_places_energy_under_a_niji_member() {
    let (mut game, _ai, _karin) = debut_ai(KARIN, 0, 4);
    assert!(is_choice(&game), "precondition: the choice is offered");
    let deck_before = game.state.player1.energy_deck.cards.len();
    let zone_before = game.state.player1.energy_zone.cards.len();
    assert_eq!(under_count(&game), 0, "precondition: nothing is under anyone");

    game.select_option(1);
    // Two 虹ヶ咲 members are on stage (愛 and 果林), so a target pick follows.
    let mut guard = 0;
    while game.has_pending_choice() && guard < 8 {
        guard += 1;
        game.assert_choice_kind(&["SelectCard"]);
        game.select_indices(&[0]);
    }

    assert_eq!(
        under_count(&game),
        1,
        "エネルギーカード1枚を…メンバーの下に置く — exactly one card goes UNDER a member"
    );
    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        deck_before - 1,
        "the card comes from the energy DECK"
    );
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        zone_before,
        "placing energy UNDER a member must not add it to the energy zone — an \
         implementation that treated this option as 「gain an energy」 would pass a \
         zone-count check and fail this one"
    );
}

/// 「名前の異なる」 — 愛 plus a SECOND 愛 (different print, same name) is one name.
#[test]
fn two_copies_of_the_same_name_do_not_open_the_choice() {
    let (game, ai, partner) = debut_ai(AI_OTHER_PRINT, 4, 4);

    assert_ne!(ai, partner, "the two instances must be distinct cards");
    game.assert_same_card_name(ai, partner, "「名前の異なる」 must be reading the NAME");
    assert!(
        !game.has_pending_choice(),
        "「名前の異なる『DiverDiva』のメンバーが2人」 — two prints of 宮下 愛 are ONE name, \
         so the choice must not be offered. Got:\n{}",
        game.pending_choice_summary()
    );
}

/// A non-『DiverDiva』 partner does not satisfy the gate even though 愛 is on stage.
#[test]
fn a_non_diverdiva_partner_does_not_open_the_choice() {
    let (game, _ai, _filler_partner) = debut_ai(FILLER, 4, 4);

    assert!(
        !game.has_pending_choice(),
        "the second required member must be 『DiverDiva』 — a μ's member beside 愛 leaves \
         only one qualifying member. Got:\n{}",
        game.pending_choice_summary()
    );
}
