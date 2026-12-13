//! Official QA rulings on ターン1回 自動 abilities (cards/qa_data.json):
//!
//! - Q58: the SAME member staged twice — each copy's ターン1回 ability may
//!   be used once per turn independently.
//! - Q59: a member that used its ターン1回 ability, left the stage, and
//!   returned the same turn is treated as a NEW card — the ability may be
//!   used again (zone moves other than stage↔stage reset it).
//! - Q61 (decline at trigger): not applicable to this engine's prompt
//!   model — single autos auto-resolve; see the note at file end.
//!
//! Card under test: 澁谷かのん `PL!SP-sd2-012-SD2` — 自動/ターン1回: this
//! member moves area → heart02 until live end. Movement idiom copied from
//! area_move_grant_turn_limit_and_live_end_expiry_test.rs.
use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::turn::TurnEngine;

const KANON: &str = "PL!SP-sd2-012-SD2";

/// Push a stage→stage move caused by p1 and run p1's 自動 scan.
fn move_and_trigger(game: &mut TestGame, who: i16) {
    game.state
        .push_movement_event(who, "stage", "stage", Some(who), "p1", true);
    let pid = game.state.player1.id.clone();
    TurnEngine::trigger_auto_abilities_for_player(&mut game.state, &pid);
    game.state.process_pending_auto_abilities(&pid);
    game.drain_auto_ability_choices();
}

fn heart02_of(game: &TestGame, who: i16, colour: HeartColor) -> i16 {
    game.state.mods.get_heart_modifier(who, colour)
}

/// Q58: two copies of the same member on stage — each copy's ターン1回
/// ability fires once independently this turn.
#[test]
fn q58_two_copies_each_use_their_turn1_ability_once() {
    let mut game = TestGame::new(load_real_database());
    let first = game.id(KANON);
    let second = game.new_id(KANON);
    game.assert_card_identity(first, KANON);
    game.assert_card_identity(second, KANON);
    assert_ne!(first, second, "two distinct instances of the same card");
    fill_decks_default(&mut game);
    game.state.player1.stage.stage = [first, second, -1];

    move_and_trigger(&mut game, first);
    assert_eq!(heart02_of(&game, first, HeartColor::Heart02), 1, "first copy fires");
    assert_eq!(
        heart02_of(&game, second, HeartColor::Heart02),
        0,
        "second copy has not fired yet"
    );

    move_and_trigger(&mut game, second);
    assert_eq!(
        heart02_of(&game, second, HeartColor::Heart02),
        1,
        "Q58: the second copy's own ターン1回 is still available this turn"
    );

    move_and_trigger(&mut game, first);
    assert_eq!(
        heart02_of(&game, first, HeartColor::Heart02),
        1,
        "first copy remains capped at one use"
    );
}

/// Q59: use the ability, leave the stage to the waitroom, return to the
/// stage — all in one turn. The returned member is a new card for
/// ターン1回 purposes: the ability may fire again.
#[test]
fn q59_zone_return_resets_turn_limit() {
    let mut game = TestGame::new(load_real_database());
    let kanon = game.id(KANON);
    game.assert_card_identity(kanon, KANON);
    fill_decks_default(&mut game);
    game.state.player1.stage.stage = [-1, kanon, -1];

    move_and_trigger(&mut game, kanon);
    assert_eq!(heart02_of(&game, kanon, HeartColor::Heart02), 1, "first use fires");

    // Leave the stage for the waitroom (a real zone exit), then return.
    game.state.player1.stage.stage[1] = -1;
    game.state.player1.waitroom.cards.push(kanon);
    game.state
        .push_movement_event(kanon, "stage", "waitroom", Some(kanon), "p1", true);
    game.state.player1.waitroom.cards.retain(|c: &mut i16| *c != kanon);
    game.state.player1.stage.stage[1] = kanon;
    game.state
        .push_movement_event(kanon, "waitroom", "stage", Some(kanon), "p1", true);

    move_and_trigger(&mut game, kanon);
    assert_eq!(
        heart02_of(&game, kanon, HeartColor::Heart02),
        2,
        "Q59: after leaving and returning, she is a new card — the ability fires again"
    );
}

// Q61 (declining a ターン1回 auto at its trigger) is intentionally NOT
// tested: single auto abilities auto-resolve without a prompt in this
// engine (SelectAutoAbility exists only to order simultaneous autos), so
// there is no decline prompt to drive. The ruling's other half — a
// declined use is not consumed — is already pinned by the cost-gate
// decline paths (pay/skip gates record no use on skip).
