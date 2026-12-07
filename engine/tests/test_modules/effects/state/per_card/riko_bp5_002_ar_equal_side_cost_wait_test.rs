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
