//! `PL!SP-bp4-028-L` / `-SRL` DAISUKI FULL POWER ab#0 (ライブ開始時), driven through a
//! REAL live-start phase walk:
//!
//!   ライブ開始時 アクティブ状態の自分のエネルギーがある場合、このカードのスコアを＋1する。
//!
//! # Why this is a separate file
//!
//! `effects/score/per_card/energy_state_condition_active_energy_gate_test.rs` covers
//! the same ability (its header calls it idx 389), but reaches it by calling
//! `state.trigger_auto_ability(…)` directly. That pins the `energy_state_condition`
//! verdict and nothing else: it never shows that the ライブ開始時 window hands the
//! ability over when the live is actually performed. A live card whose live-start
//! arm is unreachable from the real phase walk would pass that file untouched.
//!
//! These tests therefore set the live through `set_live_card` and walk
//! Main → LiveCardSetP1 → LiveCardSetP2 → FirstAttackerPerformance with `pass()`.
//!
//! @covers PL!SP-bp4-028 trigger = ライブ開始時
use crate::helpers::*;

const DAISUKI: &str = "PL!SP-bp4-028-L";
const FILLER: &str = "PL!-sd1-010-SD"; // ability-free member

/// Set DAISUKI as this live, then walk to FirstAttackerPerformance.
///
/// `active_energy` is how many of the given energy cards stay ACTIVE; the rest are
/// tapped with `pay_energy`, which is exactly how the engine models WAIT energy.
fn walk_live_start(active_energy: usize, total_energy: usize) -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let filler = game.id(FILLER);
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player2.hand.cards.push(filler);

    // A single ability-free member keeps the board non-empty without adding a
    // second ライブ開始時 arm to the window.
    let member = game.new_id(FILLER);
    game.state.player1.stage.stage = [-1, member, -1];

    let live = game.id(DAISUKI);
    game.assert_card_identity(live, DAISUKI);
    game.add_to_hand(live);
    game.give_energy(total_energy);
    let tapped = total_energy - active_energy;
    if tapped > 0 {
        game.state
            .player1
            .energy_zone
            .pay_energy(tapped as u8)
            .expect("the fixture must own the energy it taps");
    }

    for _ in 0..5 {
        game.pass();
    }
    game.set_live_card(live);
    game.state.player1.main_deck.cards.truncate(6);
    // LiveCardSetP1 -> LiveCardSetP2 -> FirstAttackerPerformance
    game.pass();
    game.pass();

    (game, live)
}

#[test]
fn daisuki_grants_plus_one_score_at_a_real_live_start_when_active_energy_exists() {
    let (game, live) = walk_live_start(1, 1);

    assert_eq!(
        game.state.mods.get_score_modifier(live),
        1,
        "アクティブ状態の自分のエネルギーがある場合 — one ACTIVE energy at the real live \
         start must raise THIS live's score by 1"
    );
}

#[test]
fn daisuki_grants_nothing_when_every_energy_is_wait() {
    let (game, live) = walk_live_start(0, 1);

    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "「アクティブ状態の」 is the whole condition — a tapped energy card is WAIT, so the \
         live start must add nothing"
    );
}

#[test]
fn daisuki_grants_nothing_with_no_energy_at_all() {
    let (game, live) = walk_live_start(0, 0);

    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "no energy in the zone at all → no active energy → no score bonus"
    );
}

#[test]
fn daisuki_ignores_the_opponents_active_energy() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player2.hand.cards.push(filler);

    // ONLY the opponent has energy, and it is ACTIVE.
    let energy_card = game.id("LL-E-001-SD");
    game.state.player2.energy_zone.cards.push(energy_card);
    game.state.player2.energy_zone.add_active(1);

    let live = game.id(DAISUKI);
    game.add_to_hand(live);
    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.state.player1.main_deck.cards.truncate(6);
    game.pass();
    game.pass();

    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "「自分の」エネルギー — the opponent's ACTIVE energy must not satisfy this card's \
         condition"
    );
}
