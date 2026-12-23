//! 上原歩夢 `PL!N-bp4-001-P` ab#0 (ライブ成功時, idx 465):
//!
//!   「自分のエネルギーが相手より少ない場合、自分のエネルギーデッキから、
//!     エネルギーカードを1枚ウェイト状態で置く。」
//!
//! The clause has two independent halves, so both are pinned here:
//!
//!   * the gate is a STRICT `<` over the energy-zone count (equal is a no-op),
//!   * the placed card arrives in WAIT state, not active.
//!
//! A test that only counts the placement stays green if the gate is dropped;
//! one that only checks the gate cannot see the orientation.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const AYUMU: &str = "PL!N-bp4-001-P";
const ENERGY: &str = "LL-E-001-SD";

/// Give p1 `own` energy cards, p2 `opp` energy cards, stock three energy cards
/// in p1's energy deck, then dispatch 歩夢's ライブ成功時.
fn fire_with_energy(own: usize, opp: usize) -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);

    for _ in 0..3 {
        game.state.player1.energy_deck.cards.push(game.id(ENERGY));
    }
    for _ in 0..own {
        game.state.player1.energy_zone.push_active(game.id(ENERGY));
    }
    for _ in 0..opp {
        game.state.player2.energy_zone.push_active(game.id(ENERGY));
    }

    let ayumu = game.id(AYUMU);
    game.assert_card_identity(ayumu, AYUMU);
    fire_trigger(&mut game, ayumu, AbilityTrigger::LiveSuccess, "ライブ成功時");
    game.drain_auto_ability_choices();
    game
}

/// Behind on energy → exactly one card leaves the energy deck and lands WAIT.
#[test]
fn fewer_energy_than_the_opponent_places_exactly_one_wait_energy() {
    let game = fire_with_energy(0, 2);

    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        1,
        "exactly one energy card is placed"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "「ウェイト状態で置く」 — the placed card must not be active"
    );
    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        2,
        "exactly one of the three stocked cards left the energy deck"
    );
}

/// The comparison is strict: equal counts are not 「相手より少ない」.
#[test]
fn equal_energy_places_nothing() {
    let game = fire_with_energy(2, 2);

    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        2,
        "equal energy is not fewer → the zone is untouched"
    );
    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        3,
        "equal energy is not fewer → the energy deck is untouched"
    );
}

/// Being ahead is the other side of the same strict comparison.
#[test]
fn more_energy_than_the_opponent_places_nothing() {
    let game = fire_with_energy(3, 2);

    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        3,
        "more energy than the opponent → the zone is untouched"
    );
    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        3,
        "more energy than the opponent → the energy deck is untouched"
    );
}
