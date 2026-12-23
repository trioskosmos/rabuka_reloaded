//! PL!SP-bp4-012-N ab#0 (ライブ開始時, idx 1071):
//!
//! 「E支払ってもよい：ライブ終了時まで、heart02を得る。」
//!
//! The cost is optional, so both answers are printed behaviour: paying must
//! spend exactly one energy AND grant exactly one heart02, declining must do
//! neither. The grant is ライブ終了時まで, so it must also be gone once the
//! live really ends.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::game_state::Phase;

const ME: &str = "PL!SP-bp4-012-N";

fn setup() -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    let me = game.id(ME);
    game.assert_card_identity(me, ME);
    game.state.player1.stage.stage = [-1, me, -1];
    (game, me)
}

fn heart02(game: &TestGame, me: i16) -> i16 {
    game.state.mods.get_heart_modifier(me, HeartColor::Heart02)
}

#[test]
fn paying_energy_grants_heart02() {
    let (mut game, me) = setup();
    game.give_energy(3);
    let active_before = game.state.player1.energy_zone.active_count();

    fire_live_start(&mut game, me);
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "the optional E cost is offered first"
    );
    match game.get_pending_choice() {
        Choice::SelectTarget { allow_skip, .. } => {
            assert!(*allow_skip, "「支払ってもよい」 must allow skipping")
        }
        other => panic!("expected the pay-or-skip cost gate, got {other:?}"),
    }
    game.select_option(1); // pay

    assert_eq!(
        heart02(&game, me),
        1,
        "「ライブ終了時まで、heart02を得る」 grants exactly one heart02"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_before - 1,
        "the cost is exactly one energy"
    );
}

#[test]
fn declining_keeps_energy_and_grants_nothing() {
    let (mut game, me) = setup();
    game.give_energy(3);
    let active_before = game.state.player1.energy_zone.active_count();

    fire_live_start(&mut game, me);
    game.select_option(0); // skip

    assert_eq!(heart02(&game, me), 0, "declined → no heart02");
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_before,
        "declined → no energy spent"
    );
    assert!(!game.has_pending_choice(), "a decline leaves nothing pending");
}

#[test]
fn heart02_expires_when_the_live_ends() {
    let (mut game, me) = setup();
    game.give_energy(3);
    fire_live_start(&mut game, me);
    game.select_option(1); // pay
    assert_eq!(heart02(&game, me), 1, "precondition: the grant is live");

    // Walk a real live to its end: ライブ終了時まで is the whole duration.
    let live = game.id("PL!-sd1-019-SD");
    game.state.player1.hand.cards.push(live);
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(Phase::Active);
    while game.has_pending_choice() {
        game.assert_choice_kind(&["SelectAutoAbility", "SelectCard", "SelectTarget"]);
        match game.pending_choice_type().as_deref() {
            Some("SelectTarget") => game.select_option(0),
            _ => game.select_indices(&[0]),
        }
    }

    assert_eq!(
        heart02(&game, me),
        0,
        "「ライブ終了時まで」 — the heart02 is gone once the live has ended"
    );
}
