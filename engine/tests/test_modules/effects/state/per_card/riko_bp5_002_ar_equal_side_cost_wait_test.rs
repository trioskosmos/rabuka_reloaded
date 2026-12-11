//! 桜内梨子 `PL!S-bp5-002-AR` (ライブ開始時, センター) — an untested one-print
//! rare ability:
//!
//!   自分のステージの右サイドエリアと左サイドエリアにいるメンバーのコストが
//!   同じ場合、相手のステージにいる元々持つブレードの数が3つ以下のすべての
//!   メンバーをウェイトにする。
//!
//! The three discriminators are all in the printed line: the two SIDE costs
//! must be equal, the target is the OPPONENT's stage, and the bound reads
//! PRINTED blades (<= 3) across ALL members. Each test varies one of them so
//! an engine that ignores it cannot pass.

use crate::helpers::*;
use rabuka_engine::turn::TurnEngine;

const RIKO: &str = "PL!S-bp5-002-AR";
/// 11 cost, 2 printed blades — a qualifying opponent member.
const LOW_BLADE: &str = "PL!-bp3-012-N";
/// 11 cost, 4 printed blades — ONE over the bound.
const HIGH_BLADE: &str = "PL!-bp3-003-P";
/// 4 cost — used to make the two side costs unequal.
const CHEAP_SIDE: &str = "PL!-bp3-005-P";

fn fire_live_start(game: &mut TestGame) {
    TurnEngine::trigger_live_start_abilities(&mut game.state, "p1");
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);
    game.drain_choices_strict(&[], &[]);
}

#[test]
fn equal_side_costs_wait_every_opponent_member_at_or_below_three_printed_blades() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let riko = game.id(RIKO);
    game.assert_card_identity(riko, RIKO);
    let left = game.id(RIKO);
    let right = game.id(RIKO);
    assert_eq!(
        game.db.get_card(left).and_then(|c| c.cost),
        game.db.get_card(right).and_then(|c| c.cost),
        "fixture: the two side members must print the same cost"
    );
    game.state.player1.stage.stage = [left, riko, right];

    let low = game.id(LOW_BLADE);
    let high = game.id(HIGH_BLADE);
    assert!(
        game.db.get_card(low).is_some_and(|c| c.blade <= 3),
        "fixture: LOW_BLADE must be inside the printed bound"
    );
    assert!(
        game.db.get_card(high).is_some_and(|c| c.blade > 3),
        "fixture: HIGH_BLADE must be outside the printed bound"
    );
    game.state.player2.stage.stage = [low, high, -1];

    fire_live_start(&mut game);

    assert_eq!(
        game.state.mods.get_orientation_modifier(low),
        Some("wait"),
        "元々持つブレードが3つ以下 — this opponent member must enter wait"
    );
    assert_ne!(
        game.state.mods.get_orientation_modifier(high),
        Some("wait"),
        "4 printed blades is one over the bound — this member must stay active"
    );
    assert_ne!(
        game.state.mods.get_orientation_modifier(riko),
        Some("wait"),
        "target=opponent — the activating member is never her own target"
    );
}

#[test]
fn unequal_side_costs_do_not_wait_anyone() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let riko = game.id(RIKO);
    let expensive = game.id(RIKO);
    let cheap = game.id(CHEAP_SIDE);
    assert_ne!(
        game.db.get_card(expensive).and_then(|c| c.cost),
        game.db.get_card(cheap).and_then(|c| c.cost),
        "fixture: the side costs must differ for the negative case"
    );
    game.state.player1.stage.stage = [expensive, riko, cheap];

    let low = game.id(LOW_BLADE);
    game.state.player2.stage.stage = [low, -1, -1];

    fire_live_start(&mut game);

    assert_ne!(
        game.state.mods.get_orientation_modifier(low),
        Some("wait"),
        "右サイドと左サイドのコストが同じ場合 — unequal costs must not fire"
    );
}

/// Exact bound: printed blade EXACTLY 3 is inside 「3つ以下」.
#[test]
fn printed_blade_exactly_three_waits() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let riko = game.id(RIKO);
    let left = game.id(RIKO);
    let right = game.id(RIKO);
    game.state.player1.stage.stage = [left, riko, right];

    let exact = game.id("PL!-bp4-008-R");
    game.assert_card_identity(exact, "PL!-bp4-008-R");
    assert_eq!(
        game.db.get_card(exact).unwrap().blade,
        3,
        "fixture: opponent member prints exactly 3 blades — the bound itself"
    );
    game.state.player2.stage.stage = [exact, -1, -1];

    fire_live_start(&mut game);

    assert_eq!(
        game.state.mods.get_orientation_modifier(exact),
        Some("wait"),
        "元々持つブレードが3つ以下 includes exactly 3"
    );
}

/// 【センター】 gate: Riko on a SIDE breaks the activation even when
/// the side costs are equal.
#[test]
fn off_center_riko_does_not_wait_anyone() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let riko = game.id(RIKO);
    // Equal-cost NON-Riko mates with no LiveStart ability of their own
    // (bp3-003 Kotori: debut-only; a second Riko copy at center would
    // legitimately fire from center and mask the gate under test).
    let center_mate = game.id("PL!-bp3-003-R");
    let right = game.id("PL!-bp3-003-R");
    game.assert_card_identity(right, "PL!-bp3-003-R");
    assert_eq!(
        game.db.get_card(right).and_then(|c| c.cost),
        Some(11),
        "fixture: right mate costs 11, matching Riko's left-side cost"
    );
    assert_ne!(center_mate, right, "distinct mate instances");
    assert_eq!(
        game.db.get_card(center_mate).and_then(|c| c.cost),
        game.db.get_card(right).and_then(|c| c.cost),
        "fixture: center and right costs equal (the side-cost condition would pass)"
    );
    // Riko at LEFT — the 【センター】 activation position fails.
    game.state.player1.stage.stage = [riko, center_mate, right];

    let low = game.id(LOW_BLADE);
    game.state.player2.stage.stage = [low, -1, -1];

    fire_live_start(&mut game);

    assert_ne!(
        game.state.mods.get_orientation_modifier(low),
        Some("wait"),
        "【センター】: a side-position Riko must not fire"
    );
}

/// Original-value leg: the bound reads PRINTED blades — an opponent
/// member at printed 2 with +2 granted blades (effective 4) still waits.
#[test]
fn modified_blade_opponent_still_waits_on_printed_count() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let riko = game.id(RIKO);
    let left = game.id(RIKO);
    let right = game.id(RIKO);
    game.state.player1.stage.stage = [left, riko, right];

    let low = game.id(LOW_BLADE); // printed blade 2
    assert_eq!(game.db.get_card(low).unwrap().blade, 2, "fixture: printed 2");
    game.state.player2.stage.stage = [low, -1, -1];
    game.state.mods.add_blade_modifier(low, 2);
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.get_blade_modifier(low),
        2,
        "precondition: effective blade is now 4 (printed 2 + granted 2)"
    );

    fire_live_start(&mut game);

    assert_eq!(
        game.state.mods.get_orientation_modifier(low),
        Some("wait"),
        "元々持つブレード — printed 2 <= 3 waits despite the +2 modifier"
    );
}
