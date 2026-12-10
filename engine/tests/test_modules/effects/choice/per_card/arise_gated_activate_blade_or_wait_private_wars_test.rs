//! Private Wars `PL!-bp5-024-L` ab#0 (ライブ開始時, idx 698):
//! if an A-RISE member is on your stage, choose 1 — activate a wait
//! member (it gains a blade until live end), or wait an opponent
//! member that originally has 3+ blades.
//!
//! Driven by a real live walk (cycle 86): phases advance to
//! LiveCardSet, the live is set, and LiveStart fires at
//! FirstAttackerPerformance. Assertions stop at prompt resolution
//! (orientation/blade modifiers), before performance scoring.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const LIVE: &str = "PL!-bp5-024-L";
const ARISE: &str = "PL!-bp5-333-R";

fn setup() -> (TestGame, i16, i16, i16) {
    let mut game = TestGame::new(load_real_database());
    let live = game.id(LIVE);
    let arise = game.id(ARISE);
    let ally = game.id("PL!-sd1-010-SD");
    game.assert_card_identity(live, LIVE);
    game.assert_card_in_group(arise, "A-RISE", "fixture: A-RISE member staged");
    game.add_to_stage(MemberArea::LeftSide, arise);
    game.add_to_stage(MemberArea::Center, ally);
    game.state.mods.add_orientation_modifier(ally, "wait");
    game.state.player1.hand.cards.push(live);
    fill_decks_default(&mut game);
    (game, live, arise, ally)
}

fn advance_to_live_card_set_p1(game: &mut TestGame) {
    assert_eq!(game.state.current_phase.to_string(), "Main");
    game.pass();
    assert_eq!(game.state.current_phase.to_string(), "Active");
    game.pass();
    assert_eq!(game.state.current_phase.to_string(), "Energy");
    game.pass();
    assert_eq!(game.state.current_phase.to_string(), "Draw");
    game.pass();
    assert_eq!(game.state.current_phase.to_string(), "Main");
    game.pass();
    assert!(game.state.current_phase.to_string().contains("LiveCardSet"));
}

fn advance_to_live_start(game: &mut TestGame) {
    game.pass();
    game.pass();
}

/// Real walk to this live's LiveStart prompt.
fn walk_to_live_start(game: &mut TestGame, live: i16) {
    advance_to_live_card_set_p1(game);
    game.set_live_card(live);
    advance_to_live_start(game);
}

#[test]
fn private_wars_activates_waited_member_and_grants_only_that_member_one_blade() {
    let (mut game, live, arise, ally) = setup();
    walk_to_live_start(&mut game, live);

    game.select_choice_option(0);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(game.state.mods.get_orientation_modifier(ally), Some("active"));
    assert_eq!(game.state.mods.get_blade_modifier(ally), 1);
    assert_eq!(game.state.mods.get_blade_modifier(arise), 0);
    assert_eq!(game.state.mods.get_blade_modifier(live), 0);
}

#[test]
fn private_wars_waits_original_three_blades_but_not_four() {
    let (mut game, live, _, ally) = setup();
    let low = game.id("PL!-sd1-014-SD");
    let high = game.id("PL!SP-sd1-010-SD");
    game.state.player2.stage.stage = [high, low, -1];
    assert_eq!(game.db.get_card(low).unwrap().blade, 3);
    assert_eq!(game.db.get_card(high).unwrap().blade, 4);

    walk_to_live_start(&mut game, live);
    game.select_choice_option(1);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(game.state.mods.get_orientation_modifier(low), Some("wait"));
    assert_ne!(game.state.mods.get_orientation_modifier(high), Some("wait"));
    assert_eq!(game.state.mods.get_orientation_modifier(ally), Some("wait"));
    assert_eq!(game.state.mods.get_blade_modifier(ally), 0);
}

#[test]
fn private_wars_without_arise_does_not_activate_or_grant_blades() {
    let (mut game, live, arise, ally) = setup();
    game.state.player1.stage.stage[MemberArea::LeftSide as usize] = -1;
    assert_eq!(
        game.state.mods.get_orientation_modifier(arise),
        None,
        "precondition: the A-RISE member left the stage"
    );

    walk_to_live_start(&mut game, live);

    assert!(!game.has_pending_choice());
    assert_eq!(game.state.mods.get_orientation_modifier(ally), Some("wait"));
    assert_eq!(game.state.mods.get_blade_modifier(ally), 0);
}
