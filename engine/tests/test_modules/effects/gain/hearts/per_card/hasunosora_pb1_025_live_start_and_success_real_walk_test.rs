//! `PL!HS-pb1-025-L` 抱きしめる花びら — both arms driven through a REAL live:
//!
//!   ab#0 ライブ開始時: if my waitroom holds >= 10 蓮ノ空 members, one 蓮ノ空
//!         member on my stage gains heart04 until the live ends.
//!   ab#1 ライブ成功時: if my hand has <= 6 cards, recover one MEMBER card from
//!         the waitroom (no group filter) to hand.
//!
//! The older `hasunosora_live_start_waitroom_ten_heart04_gain_test.rs` fired
//! ab#0 directly with `trigger_auto_ability`, which proves the resolver but not
//! that the live-start window hands over the ability. These tests keep the
//! same clauses honest from the real phase walk.
//!
//! @covers PL!HS-pb1-025 trigger = ライブ開始時
//! @covers PL!HS-pb1-025 trigger = ライブ成功時
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::Phase;

const LIVE: &str = "PL!HS-pb1-025-L";
const HS_A: &str = "PL!HS-sd1-011-SD"; // 大沢瑠璃乃, b_heart01
const HS_B: &str = "PL!HS-sd1-012-SD"; // 百生吟子, b_heart04
const HS_C: &str = "PL!HS-sd1-010-SD"; // 村野さやか, b_heart05
const HS_WAIT: &str = "PL!HS-PR-001-PR"; // waitroom fodder, 蓮ノ空 member
const MUS_MARKER: &str = "PL!-sd1-010-SD"; // waitroom member, NOT 蓮ノ空
const FILLER: &str = "PL!-sd1-010-SD";

fn heart04(game: &TestGame, id: i16) -> i16 {
    game.state.mods.get_heart_modifier(id, HeartColor::Heart04)
}

/// Seed a board that can satisfy the live's heart requirement: four 蓮ノ空
/// members printing the four coloured hearts, and heart00 cancelled
/// (the printed heart00 requirement is not something this fixture prints).
fn setup_board(game: &mut TestGame, waitroom_hs: usize, hand_extra: usize) -> (i16, i16, i16, i16, i16) {
    let filler = game.new_id(FILLER);
    fill_decks(game, filler);

    let a = game.new_id(HS_A);
    let b = game.new_id(HS_B);
    let c = game.new_id(HS_C);
    for id in [a, b, c] {
        game.assert_card_in_group(id, "蓮ノ空", "stage fixture: 蓮ノ空 member");
    }
    // 011/012/010 print heart01 / heart04 / heart05 (plus heart06), covering
    // all four coloured requirements of the live.
    game.state.player1.stage.stage = [a, b, c];

    for _ in 0..waitroom_hs {
        let id = game.new_id(HS_WAIT);
        game.assert_card_in_group(id, "蓮ノ空", "waitroom fodder must be 蓮ノ空");
        game.state.player1.waitroom.cards.push(id);
    }
    let marker = game.new_id(MUS_MARKER);
    game.state.player1.waitroom.cards.push(marker);

    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.state
        .mods
        .add_need_heart_modifier(live, HeartColor::Heart00, -4);

    for _ in 0..5 {
        game.pass();
    }
    game.state.player1.hand.cards.clear();
    for _ in 0..hand_extra {
        game.state.player1.hand.cards.push(game.new_id(FILLER));
    }
    game.state.player1.hand.cards.push(live);
    (live, a, b, c, marker)
}

fn advance_to_live_start(game: &mut TestGame) {
    game.pass();
    game.pass();
}

/// Real ライブ開始時: 10 waitroom members open the target selection; exactly one
/// 蓮ノ空 member on my stage gains heart04.
#[test]
fn live_start_ten_waitroom_members_grant_heart04_to_one_chosen_member() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (live, a, b, _c, _marker) = setup_board(&mut game, 10, 0);
    game.set_live_card(live);
    advance_to_live_start(&mut game);

    assert!(
        game.has_pending_choice(),
        "the ライブ開始時 target selection must be pending. Got:\n{}",
        game.pending_choice_summary()
    );
    match game.get_pending_choice() {
        Choice::SelectCard {
            zone,
            filtered_indices: Some(indices),
            target_player_id,
            ..
        } => {
            assert_eq!(zone, "stage");
            assert_eq!(indices, &[0, 1, 2], "all three 蓮ノ空 members are eligible");
            assert_eq!(target_player_id.as_deref(), Some("self"));
        }
        other => panic!("expected filtered stage selection, got {other:?}"),
    }
    game.select_indices(&[1]); // HS_B
    assert_eq!(heart04(&game, a), 0);
    assert_eq!(heart04(&game, b), 1, "the chosen member gains heart04");
    assert_eq!(heart04(&game, _c), 0);
}

/// The waitroom count gate is real: nine is below 「10枚以上」.
#[test]
fn live_start_nine_waitroom_members_grants_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (live, a, b, c, _marker) = setup_board(&mut game, 9, 0);
    game.set_live_card(live);
    advance_to_live_start(&mut game);

    assert!(
        !game.has_pending_choice(),
        "nine members do not satisfy 「10枚以上」. Got:\n{}",
        game.pending_choice_summary()
    );
    for id in [a, b, c] {
        assert_eq!(heart04(&game, id), 0);
    }
}

/// Real ライブ成功時: with a hand of six or fewer, one waitroom MEMBER returns
/// to hand — the μ's marker proves the recover has no 蓮ノ空 group filter.
#[test]
fn live_success_with_small_hand_recovers_one_member_from_waitroom() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (live, _a, _b, _c, marker) = setup_board(&mut game, 10, 0);
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    // Stop AT LiveVictoryDetermination: that is the phase that raises the
    // ライブ成功時 selection. One more `advance_to_phase` would answer it for us.
    game.advance_to_phase(Phase::LiveVictoryDetermination);
    // `advance_to_phase` stops at the phase ENTRY; the victory determination —
    // and the ライブ成功時 prompt it raises — happens on the pass OUT of it.
    game.pass();

    assert!(
        game.state.p1_live_success_this_turn,
        "precondition: the live must SUCCEED for ライブ成功時 to run"
    );
    assert!(
        game.state.player1.hand.cards.len() <= 6,
        "precondition: the hand gate is open"
    );
    let waitroom_before = game.state.player1.waitroom.cards.len();
    assert!(
        game.has_pending_choice(),
        "a waitroom member must be selected. Got:\n{}",
        game.pending_choice_summary()
    );
    match game.get_pending_choice() {
        Choice::SelectCard { zone, card_type, .. } => {
            assert_eq!(zone, "discard");
            assert_eq!(card_type.as_deref(), Some("member_card"));
        }
        other => panic!("expected the waitroom member selection, got {other:?}"),
    }
    game.select_waitroom_card_filtered(marker);

    assert!(
        game.state.player1.hand.cards.contains(&marker),
        "the μ's member was recovered — the card prints no group filter"
    );
    assert!(!game.state.player1.waitroom.cards.contains(&marker));
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        waitroom_before - 1,
        "exactly one member left the waitroom"
    );
}

/// Above six cards the ライブ成功時 recover is gated off, even on a live that
/// really succeeded.
#[test]
fn live_success_with_seven_card_hand_recovers_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (live, _a, _b, _c, marker) = setup_board(&mut game, 10, 7);
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(Phase::LiveVictoryDetermination);
    let waitroom_before = game.state.player1.waitroom.cards.len();
    // `advance_to_phase` stops at the phase ENTRY; the victory determination —
    // and the ライブ成功時 prompt it raises — happens on the pass OUT of it.
    game.pass();

    assert!(
        game.state.p1_live_success_this_turn,
        "precondition: the live must SUCCEED — otherwise this test proves nothing"
    );
    assert!(
        game.state.player1.hand.cards.len() > 6,
        "precondition: the hand gate is closed, got {} cards",
        game.state.player1.hand.cards.len()
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&marker),
        "no member card may be taken while the hand has more than six cards"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        waitroom_before,
        "the hand gate must leave the whole waitroom untouched"
    );
    assert!(
        !game.has_pending_choice(),
        "the closed gate must not raise a selection. Got:\n{}",
        game.pending_choice_summary()
    );
}
