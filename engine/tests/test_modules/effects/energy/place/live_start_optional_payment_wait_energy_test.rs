//! ライブ開始時 optional payment (PL!SP-bp5-222 ab#1, 聖澤悠奈):
//! 「E支払ってもよい：自分のエネルギーデッキから、エネルギーカードを1枚
//! ウェイト状態で置く。」
//!
//! Driven through a real live: Yuna is played to stage, a live is set, and
//! the walk steps into `FirstAttackerPerformance`, where the ライブ開始時
//! scan raises the pay-or-skip gate. Skip leaves both energy zones
//! untouched; paying spends 1 active energy and places 1 energy card from
//! the energy deck in wait state; with an empty energy deck the payment
//! still happens but nothing is placed.

use crate::helpers::*;
use rabuka_engine::game_state::Phase;
use rabuka_engine::zones::MemberArea;

fn setup_yuna_staged(game: &mut TestGame, active_energy: usize, deck_energy: usize) -> (i16, i16) {
    let yuna = game.id("PL!SP-bp5-222-R");
    game.assert_card_identity(yuna, "PL!SP-bp5-222-R");
    let live = game.id("PL!-sd1-020-SD");
    game.give_energy(active_energy);
    fill_energy_deck(game, 0, deck_energy);
    game.state.player1.hand.cards.push(yuna);
    game.play_to_stage(yuna, MemberArea::Center);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    game.state.player1.hand.cards.push(live);
    (yuna, live)
}

fn walk_to_live_start_payment(game: &mut TestGame, live: i16) {
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(Phase::FirstAttackerPerformance);
    assert!(
        game.has_pending_choice(),
        "optional E payment should prompt at ライブ開始時"
    );
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "expected the pay_optional_cost SelectTarget gate"
    );
}

#[test]
fn live_start_optional_payment_skip_leaves_both_energy_zones_untouched() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (_yuna, live) = setup_yuna_staged(&mut game, 9, 5);
    let zone_before = game.state.player1.energy_zone.cards.len();
    let active_before = game.state.player1.energy_zone.active_count();
    let deck_before = game.state.player1.energy_deck.cards.len();
    assert_eq!(active_before, 1, "fixture: 9 given − 8 play cost = 1 active left");

    walk_to_live_start_payment(&mut game, live);
    game.select_option(0); // skip

    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        zone_before,
        "skipping places nothing"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_before,
        "skipping pays nothing: active energy unchanged"
    );
    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        deck_before,
        "skipping draws nothing from the energy deck"
    );
}

#[test]
fn live_start_optional_payment_places_one_wait_energy_from_deck_when_paid() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (_yuna, live) = setup_yuna_staged(&mut game, 9, 5);
    let zone_before = game.state.player1.energy_zone.cards.len();
    let active_before = game.state.player1.energy_zone.active_count();
    let deck_before = game.state.player1.energy_deck.cards.len();

    walk_to_live_start_payment(&mut game, live);
    game.select_option(1); // pay

    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        zone_before + 1,
        "paying places 1 energy card from the energy deck"
    );
    // Placed WAIT: active count drops by the paid card only; the newly
    // placed card sits in wait.
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_before - 1,
        "paid 1 active; placed energy sits in wait"
    );
    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        deck_before - 1,
        "exactly one card left the energy deck"
    );
}

#[test]
fn live_start_optional_payment_with_empty_energy_deck_places_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (_yuna, live) = setup_yuna_staged(&mut game, 9, 0);
    let zone_before = game.state.player1.energy_zone.cards.len();
    let active_before = game.state.player1.energy_zone.active_count();
    let deck_before = game.state.player1.energy_deck.cards.len();

    walk_to_live_start_payment(&mut game, live);
    game.select_option(1); // pay

    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        deck_before,
        "energy deck unchanged (nothing to place)"
    );
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        zone_before,
        "the paid card rests in-zone and nothing is placed from an empty deck"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_before - 1,
        "only the paid card left the zone"
    );
}

/// No active energy (idx 606): the optional payment cannot be made,
/// so the gate is never offered and nothing is placed.
#[test]
fn live_start_optional_payment_not_offered_without_active_energy() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    // 8 given − 8 play cost = 0 active left.
    let (_yuna, live) = setup_yuna_staged(&mut game, 8, 5);
    let zone_before = game.state.player1.energy_zone.cards.len();
    let deck_before = game.state.player1.energy_deck.cards.len();
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "precondition: no active energy to pay"
    );

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(Phase::FirstAttackerPerformance);

    assert!(
        !game.has_pending_choice(),
        "unpayable optional cost must not be offered: {:?}",
        game.get_pending_choice()
    );
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        zone_before,
        "nothing placed without payment"
    );
    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        deck_before,
        "energy deck untouched"
    );
}
