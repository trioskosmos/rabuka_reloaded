//! `PL!SP-sd1-011-P` 鬼塚冬毬 ab#0 (起動, ターン1回):
//!
//!   {{E}}{{E}}：自分のエネルギーデッキから、エネルギーカードを1枚
//!   ウェイト状態で置く。
//!
//! Pinned: paying the two-energy cost consumes TWO active energy, the placed
//! card is WAITED (both in count and identity), and the ターン1回 limit refuses
//! a second activation without spending anything.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const TOMARI: &str = "PL!SP-sd1-011-P";

fn setup() -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    let tomari = game.id(TOMARI);
    game.assert_card_identity(tomari, TOMARI);
    fill_decks_default(&mut game);
    game.add_to_stage(MemberArea::Center, tomari);
    game.give_energy(4);
    fill_energy_deck(&mut game, 0, 2);
    (game, tomari)
}

#[test]
fn tomari_activation_pays_two_energy_and_places_one_waited_energy() {
    let (mut game, tomari) = setup();
    let zone_before = game.state.player1.energy_zone.cards.len();
    let active_before = game.state.player1.energy_zone.active_count();
    let energy_deck_before = game.state.player1.energy_deck.cards.len();

    game.activate_ability(tomari);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        energy_deck_before - 1,
        "exactly one card left the energy deck"
    );
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        zone_before + 1,
        "the placed energy joins the energy zone"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_before - 2,
        "the {{E}}{{E}} cost consumed two active energy; the placed card is WAITED"
    );
    let placed = *game
        .state
        .player1
        .energy_zone
        .cards
        .last()
        .expect("an energy card was placed");
    assert_eq!(
        game.state.mods.get_orientation_modifier(placed),
        Some("wait"),
        "the placed energy enters waited"
    );

    // ターン1回: a second activation is refused and spends nothing.
    let active_after = game.state.player1.energy_zone.active_count();
    let err = game
        .try_activate_ability(tomari)
        .expect_err("ターン1回 must refuse the second activation");
    assert!(!err.is_empty(), "the refusal carries a reason");
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_after,
        "a refusal spends no energy"
    );
    assert!(!game.has_pending_choice(), "a refusal opens no prompt");
}

#[test]
fn tomari_empty_energy_deck_still_pays_the_cost_without_placing() {
    let (mut game, tomari) = setup();
    game.state.player1.energy_deck.cards.clear();
    let zone_before = game.state.player1.energy_zone.cards.len();
    let active_before = game.state.player1.energy_zone.active_count();

    game.activate_ability(tomari);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        zone_before,
        "empty energy deck → nothing placed"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_before - 2,
        "the cost is paid regardless of the effect having nothing to place"
    );
}
