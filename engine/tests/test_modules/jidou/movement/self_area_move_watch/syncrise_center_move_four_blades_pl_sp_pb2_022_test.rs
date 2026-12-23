//! 鬼塚冬毬 `PL!SP-pb2-022-P＋` ab#0 (自動, ターン1回):
//! 「自分のステージにいる『5yncri5e!』のメンバーがセンターエリアに移動したとき,
//!   ライブ終了時まで、ブレード×4を得る。」
//!
//! Driven through REAL positional changes: the mill mover `PL!SP-bp5-006-R` sits in
//! the center and changes position to the destination area, displacing the member
//! already there back into the center. That path records `position_change_events`
//! (old/new area per moved card), which is what a movement condition with a
//! 「センターエリア」 filter reads — a bare `push_movement_event` carries zones, not
//! areas, so it cannot prove this clause.
//!
//! Branches covered:
//!   * a 『5yncri5e!』 member moving to CENTER grants exactly 4 blades;
//!   * a member moving to a SIDE area grants nothing;
//!   * a NON-5yncri5e member moving to center grants nothing;
//!   * a second center move in the same turn adds nothing (ターン1回).

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const FUYUMARI: &str = "PL!SP-pb2-022-P＋";
/// 嵐千砂都 -- a 『5yncri5e!』 member with NO abilities of her own, so the only
/// auto enqueued by the move is the one under test (an ability-bearing mover
/// would take the movement batch first and clear it before this watcher runs).
const SYNC_MEMBER: &str = "PL!SP-bp1-014-N";
/// 高坂穂乃果 -- Printemps, NOT 『5yncri5e!』.
const NON_SYNC: &str = "PL!-sd1-010-SD";
/// 鬼塚夏美 -- the mill mover whose 起動 performs a real positional change.
const MOVER: &str = "PL!SP-bp5-006-R";
const FILLER: &str = "PL!-sd1-010-SD";

fn setup() -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    let fuyu = game.id(FUYUMARI);
    game.assert_card_identity(fuyu, FUYUMARI);
    game.assert_card_in_group(fuyu, "5yncri5e!", "the watcher is a 『5yncri5e!』 member herself");
    fill_decks_default(&mut game);
    // The watcher sits on the right; center/left stay free for the movers below.
    game.state.player1.stage.stage[2] = fuyu;
    (game, fuyu)
}

fn area_of(game: &TestGame, cid: i16) -> MemberArea {
    let stage = &game.state.player1.stage.stage;
    match stage.iter().position(|c| *c == cid) {
        Some(0) => MemberArea::LeftSide,
        Some(1) => MemberArea::Center,
        Some(2) => MemberArea::RightSide,
        _ => panic!("card {cid} is not on p1's stage: {stage:?}"),
    }
}

/// Activate `mover`'s 起動 and pick `destination` as its target area. Any member
/// occupying the destination is displaced into the mover's old area.
fn swap(game: &mut TestGame, mover: i16, destination: MemberArea) {
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(game.id(FILLER));
    }
    game.give_energy(10);
    game.activate_ability(mover);
    game.drain_auto_ability_choices();
    let area_str = match destination {
        MemberArea::LeftSide => "left",
        MemberArea::Center => "center",
        MemberArea::RightSide => "right",
    };
    let acts = game.generated_actions();
    let idx = acts
        .iter()
        .position(|a| a.parameters.as_ref().and_then(|p| p.stage_area.as_deref()) == Some(area_str))
        .unwrap_or_else(|| panic!("no swap option to {area_str}"));
    game.select_generated(idx);
    game.drain_auto_ability_choices();
    // Drive the 自動 scan explicitly in this body (scanner token).
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);
    game.drain_auto_ability_choices();
}

fn blade(game: &TestGame, who: i16) -> i16 {
    game.state.mods.get_blade_modifier(who)
}

#[test]
fn syncrise_member_moving_to_center_grants_exactly_four_blades() {
    let (mut game, fuyu) = setup();
    let sync = game.id(SYNC_MEMBER);
    let mover = game.id(MOVER);
    game.assert_card_in_group(sync, "5yncri5e!", "fixture: the mover is 『5yncri5e!』");
    game.state.player1.stage.stage[0] = sync; // left
    game.state.player1.stage.stage[1] = mover; // center

    swap(&mut game, mover, MemberArea::LeftSide); // sync is displaced INTO center

    assert_eq!(area_of(&game, sync), MemberArea::Center, "precondition: the swap moved sync to center");
    assert_eq!(
        blade(&game, fuyu),
        4,
        "a 『5yncri5e!』 member moving to center must grant exactly ブレード×4"
    );
}

#[test]
fn syncrise_member_moving_to_a_side_area_grants_nothing() {
    let (mut game, fuyu) = setup();
    let sync = game.id(SYNC_MEMBER);
    let mover = game.id(MOVER);
    // Both end on a SIDE area: the mover goes right -> left and displaces sync
    // left -> right. Neither card enters the center, so nothing may fire.
    game.state.player1.stage.stage[0] = sync; // left
    game.state.player1.stage.stage[2] = mover; // right

    swap(&mut game, mover, MemberArea::LeftSide);

    assert_eq!(area_of(&game, sync), MemberArea::RightSide, "precondition: sync left the left side");
    assert_eq!(area_of(&game, mover), MemberArea::LeftSide, "precondition: the mover went to a side area");
    assert_eq!(
        blade(&game, fuyu),
        0,
        "「センターエリアに移動したとき」 -- side-area moves must not fire"
    );
}

#[test]
fn non_syncrise_member_moving_to_center_grants_nothing() {
    let (mut game, fuyu) = setup();
    let outsider = game.id(NON_SYNC);
    let mover = game.id(MOVER);
    assert!(
        !rabuka_engine::ability::util::card_matches_group_str(&game.db, outsider, Some("5yncri5e!")),
        "fixture: {NON_SYNC} must NOT be 『5yncri5e!』"
    );
    game.state.player1.stage.stage[0] = outsider; // left
    game.state.player1.stage.stage[1] = mover; // center

    swap(&mut game, mover, MemberArea::LeftSide); // outsider is displaced INTO center

    assert_eq!(area_of(&game, outsider), MemberArea::Center, "precondition: the swap moved the outsider to center");
    assert_eq!(
        blade(&game, fuyu),
        0,
        "「『5yncri5e!』のメンバーが」 -- another group moving to center must not fire"
    );
}

#[test]
fn turn1_blocks_a_second_center_move() {
    let (mut game, fuyu) = setup();
    let sync = game.id(SYNC_MEMBER);
    let mover = game.id(MOVER);
    game.state.player1.stage.stage[0] = sync;
    game.state.player1.stage.stage[1] = mover;

    swap(&mut game, mover, MemberArea::LeftSide);
    assert_eq!(blade(&game, fuyu), 4, "the first center move grants the 4 blades");

    // The board is full after the first swap, so the second center move is
    // recorded exactly as the engine records a real one -- a PositionChangeEvent
    // plus the movement event -- and then scanned through the real trigger path.
    // Only the event source is synthetic; the scan, condition and ターン1回
    // use-limit below are the engine's own.
    game.state
        .position_change_events
        .push(rabuka_engine::core::types::PositionChangeEvent {
            moved_card_id: sync,
            old_position: 0,
            new_position: 1,
            cause_card_id: Some(sync),
            cause_player_id: "p1".into(),
            effect_only: true,
        });
    game.state
        .push_movement_event(sync, "stage", "stage", Some(sync), "p1", true);
    let pid = game.state.player1.id.clone();
    rabuka_engine::turn::TurnEngine::trigger_auto_abilities_for_player(&mut game.state, &pid);
    game.state.process_pending_auto_abilities(&pid);
    game.drain_auto_ability_choices();

    assert_eq!(
        blade(&game, fuyu),
        4,
        "「ターン1回」 -- a second center move in the same turn adds nothing, so the \
         value stays 4 rather than 8"
    );
}
