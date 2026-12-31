//! 米女メイ `PL!SP-bp7-007-P` / `-P＋` / `-R＋` / `-SEC` ab#2 (ライブ成功時):
//!
//!   自分のエネルギーが相手より多い場合、エネルギーを6枚アクティブにする。
//!
//! # Why this is a separate file
//!
//! The card carries THREE abilities and the existing coverage
//! (`bp7_q280_energy_do_not_activate_test.rs`, `fodder_only_abilities_test.rs`)
//! only drives ab#1 — the 「エネルギーを2枚ウェイト状態で置く」 arm — plus Q280's
//! "the placed energy still does not activate" ruling. ab#2 was never dispatched,
//! so the baseline still listed 188.
//!
//! # The ordering trap this file deliberately avoids
//!
//! ab#1 and ab#2 are BOTH ライブ成功時, on the same card, and ab#1 CHANGES the very
//! number ab#2 compares: it places two energy cards from the energy deck into the
//! energy zone. So a board of "3 energy vs 4 energy" has two legal answers —
//! `3 > 4` is false if ab#2 resolves first, `5 > 4` is true if ab#1 resolves first.
//! Both orders are legal for the owner of simultaneous auto abilities, so pinning
//! either one would be pinning an engine accident as a rule.
//!
//! Every test here is therefore constructed to be ORDER-INDEPENDENT:
//!
//!   * either the energy deck is EMPTY, which makes ab#1 a no-op and freezes the
//!     counts, so 「より多い」 can be tested at the exact boundary; or
//!   * the margin is wide enough that no order can flip it (8 vs 0).
//!
//! @covers PL!SP-bp7-007 trigger = ライブ成功時
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
const MEI: &str = "PL!SP-bp7-007-P";
const BIG_LEFT: &str = "PL!-sd1-014-SD"; // cost 9, no printed ability
const BIG_RIGHT: &str = "PL!-bp6-018-N"; // cost 13, no printed ability
const LIVE: &str = "PL!-sd1-020-SD"; // ability-free live
const FILLER: &str = "PL!-sd1-010-SD";
const ENERGY: &str = "LL-E-001-SD";

/// Decline every optional prompt the walk raises. ab#0 (ライブ開始時) is an
/// optional 「エネルギー2枚をエネルギーデッキに置いてもよい」, and paying it would
/// move energy out of the zone and change the counts this file is about — so it
/// must be declined, not confirmed. `advance_to_phase` answers every prompt with
/// index 0, which would PAY it, hence the explicit walk below.
fn decline_optionals(game: &mut TestGame) {
    let mut guard = 0;
    while game.has_pending_choice() && guard < 20 {
        guard += 1;
        match game.pending_choice_type().unwrap_or_default().as_str() {
            // §4.6: SelectAutoAbility is mandatory — take the first offered
            // ability (the old default-0 empty answer did the same).
            "SelectAutoAbility" => game.select_option(0),
            "SelectCard" => game.select_indices(&[]),
            // 「…してもよい」 is asked as its own prompt; option 0 is the skip.
            "SelectTarget" => match game.get_pending_choice() {
                Choice::SelectTarget { target, .. }
                    if target == "pay_optional_cost:skip_optional_cost"
                        || target == "conditional_optional" =>
                {
                    game.select_option(0)
                }
                other => panic!(
                    "unexpected SelectTarget {other:?} while declining optionals:\n{}",
                    game.pending_choice_summary()
                ),
            },
            other => panic!(
                "unexpected prompt kind {other} while declining optionals:\n{}",
                game.pending_choice_summary()
            ),
        }
    }
}

/// Stage メイ with two big ability-free members, set a live, and walk through a real
/// live start and live success.
///
/// `energy_deck` is how many energy cards the energy DECK holds — pass 0 to freeze
/// the energy counts (ab#1 becomes a no-op), which is what the boundary tests need.
fn run_live_success(p1_energy: usize, p2_energy: usize, energy_deck: usize) -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let filler = game.id(FILLER);
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player2.hand.cards.push(filler);

    let mei = game.id(MEI);
    game.assert_card_identity(mei, MEI);
    let left = game.new_id(BIG_LEFT);
    let right = game.new_id(BIG_RIGHT);
    game.state.player1.stage.stage = [left, mei, right];

    // Energy: everything arrives ACTIVE, then gets tapped so the assertion can see
    // ab#2 turn exactly six of them back.
    game.give_energy(p1_energy);
    if p1_energy > 0 {
        game.state
            .player1
            .energy_zone
            .pay_energy(p1_energy as u8)
            .expect("the fixture must own the energy it taps");
    }
    game.give_energy_for(Side::P2, p2_energy);
    for _ in 0..energy_deck {
        let e = game.id(ENERGY);
        game.state.player1.energy_deck.cards.push(e);
    }

    let live = game.id(LIVE);
    game.add_to_hand(live);
    for _ in 0..5 {
        game.pass();
        decline_optionals(&mut game);
    }
    game.set_live_card(live);
    game.state.player1.main_deck.cards.truncate(6);
    for _ in 0..10 {
        game.pass();
        decline_optionals(&mut game);
        if game.state.player1.success_live_card_zone.cards.contains(&live) {
            break;
        }
    }

    assert!(
        game.state.player1.success_live_card_zone.cards.contains(&live),
        "fixture: the live must actually SUCCEED — otherwise a missing activation \
         proves nothing. Phase is {:?}",
        game.state.current_phase
    );
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        p1_energy + if energy_deck >= 2 { 2 } else { 0 },
        "fixture: ab#1 either placed exactly two energy cards from the deck or none \
         (declined / empty deck) — anything else means the walk paid ab#0 or ab#1 by \
         accident"
    );
    game
}

fn active_energy(game: &TestGame) -> u8 {
    game.state.player1.energy_zone.active_count()
}

/// The headline: a wide energy advantage activates six energy cards.
///
/// 8 vs 0 is order-independent — ab#1 would make it 10 vs 0, still a clear advantage.
#[test]
fn live_success_with_more_energy_activates_six_energy() {
    let game = run_live_success(8, 0, 4);

    assert_eq!(
        active_energy(&game),
        6,
        "自分のエネルギーが相手より多い場合、エネルギーを6枚アクティブにする — with 8 \
         energy against 0, exactly six must be ACTIVE at live success"
    );
}

/// 「より多い」 is STRICT: equal counts do not activate anything.
///
/// The energy deck is empty, so ab#1 cannot move the counts and the boundary is
/// exact — 4 vs 4 stays 4 vs 4 whatever the resolution order.
#[test]
fn equal_energy_does_not_activate_anything() {
    let game = run_live_success(4, 4, 0);

    assert_eq!(
        active_energy(&game),
        0,
        "自分のエネルギーが相手より多い — 「より多い」 is strict, so 4 vs 4 must activate \
         nothing. An activation here would mean the comparison is >= or is reading the \
         wrong side"
    );
}

/// One more energy than the opponent is already enough — the boundary from below.
///
/// Only five energy exist, so 「6枚」 activates all of them; the assertion is about
/// the comparison passing, not about the number six.
#[test]
fn one_more_energy_than_the_opponent_is_enough() {
    let game = run_live_success(5, 4, 0);

    assert_eq!(
        active_energy(&game),
        5,
        "5 vs 4 satisfies 「相手より多い」 — every available energy card is activated \
         because only five exist and the effect asks for six"
    );
}

/// One FEWER energy than the opponent activates nothing — the boundary from above.
#[test]
fn one_fewer_energy_than_the_opponent_activates_nothing() {
    let game = run_live_success(4, 5, 0);

    assert_eq!(
        active_energy(&game),
        0,
        "4 vs 5 fails 「相手より多い」 — the comparison must read the opponent's count, \
         not just check that I have energy"
    );
}
