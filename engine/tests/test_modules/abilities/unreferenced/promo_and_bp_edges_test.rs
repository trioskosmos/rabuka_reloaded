//! Behavioural pins for abilities with ZERO mentions anywhere in engine/tests.
//!
//! Each test covers the printed positive case and its boundary, so a parser or
//! engine change that drops the gate cannot pass on "something happened".

use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::turn::TurnEngine;
use rabuka_engine::zones::MemberArea;

/// 常時: while 2+ of your members are on stage, gain heart05 and a blade.
const PR020: &str = "PL!N-PR-020-PR";
/// ライブ成功時: draw 1, then discard 1.
const BP8_015: &str = "PL!-bp8-015-N";
/// ライブ成功時: draw 2, then discard 2 (the print is 「手札を2枚」).
const BP6_011: &str = "PL!-bp6-011-N";
/// 登場: if your success-zone total is ≥N, draw 1.
const BP4_016: &str = "PL!-bp4-016-N";

fn db() -> std::sync::Arc<rabuka_engine::card::CardDatabase> {
    load_real_database()
}

fn stock(game: &mut TestGame, n: usize) {
    let f = game.id("PL!-sd1-010-SD");
    for _ in 0..n {
        game.state.player1.main_deck.cards.push(f);
    }
}

#[test]
fn pr020_gains_heart05_and_blade_only_at_two_or_more_members() {
    let mut game = TestGame::new(db());
    let me = game.id(PR020);
    game.assert_card_identity(me, PR020);
    let ally = game.new_id("PL!N-bp1-018-N");

    game.state.player1.stage.stage = [me, -1, -1];
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.get_heart_modifier(me, HeartColor::Heart05),
        0,
        "one member → no heart05"
    );
    assert_eq!(game.state.mods.get_blade_modifier(me), 0);

    game.state.player1.stage.stage = [me, ally, -1];
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.get_heart_modifier(me, HeartColor::Heart05),
        1,
        "two members → exactly one heart05"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(me),
        1,
        "two members → exactly one blade"
    );
}

#[test]
fn bp8_015_live_success_draws_one_then_discards_one() {
    let mut game = TestGame::new(db());
    let me = game.id(BP8_015);
    game.assert_card_identity(me, BP8_015);
    game.state.player1.hand.cards.push(me);
    stock(&mut game, 10);
    let deck0 = game.state.player1.main_deck.cards.len();
    let hand0 = game.state.player1.hand.cards.len();

    fire_trigger(&mut game, me, AbilityTrigger::LiveSuccess, "ライブ成功時");
    let mut guard = 0;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        guard += 1;
        assert!(guard < 8, "bp8-015: runaway prompt");
        game.select_indices(&[0]);
    }

    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck0 - 1,
        "exactly one card drawn"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand0,
        "one drawn and one discarded → net hand unchanged"
    );
    assert_eq!(game.state.player1.waitroom.cards.len(), 1, "one card discarded");
}

#[test]
fn bp6_011_live_success_draws_two_then_discards_two() {
    let mut game = TestGame::new(db());
    let me = game.id(BP6_011);
    game.assert_card_identity(me, BP6_011);
    game.state.player1.hand.cards.push(me);
    stock(&mut game, 10);
    let deck0 = game.state.player1.main_deck.cards.len();
    let hand0 = game.state.player1.hand.cards.len();

    fire_trigger(&mut game, me, AbilityTrigger::LiveSuccess, "ライブ成功時");
    let mut guard = 0;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        guard += 1;
        assert!(guard < 8, "bp6-011: runaway prompt");
        game.select_indices(&[0]);
    }

    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck0 - 2,
        "exactly two cards drawn"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand0,
        "the print is 「カードを2枚引き、手札を2枚控え室に置く」 → net 0"
    );
    assert_eq!(game.state.player1.waitroom.cards.len(), 2, "two cards discarded");
}

#[test]
fn bp4_016_debut_draws_only_when_success_zone_total_meets_the_printed_gate() {
    for qualified in [false, true] {
        let mut game = TestGame::new(db());
        let me = game.id(BP4_016);
        game.assert_card_identity(me, BP4_016);
        game.state.player1.hand.cards.push(me);
        game.state.player1.stage.stage = [-1, -1, -1];
        game.give_energy(5); // the 登場's own cost is 4
        stock(&mut game, 12);
        let deck0 = game.state.player1.main_deck.cards.len();

        // Printed gate: success-zone score TOTAL >= 3. Each live here scores
        // 2, so one card stays below (2) and two cards clear it (4).
        let live = game.new_id("PL!-sd1-020-SD");
        game.assert_card_score(live, 2);
        game.state.player1.success_live_card_zone.cards.push(live);
        if qualified {
            let second = game.new_id("PL!-sd1-020-SD");
            game.state.player1.success_live_card_zone.cards.push(second);
        }

        game.play_to_stage(me, MemberArea::Center);
        game.state.process_pending_auto_abilities("p1");
        let mut guard = 0;
        while let Some(choice) = game.state.get_pending_choice().cloned() {
            guard += 1;
            assert!(guard < 8, "bp4-016: runaway prompt");
            game.select_indices(&[]);
        }

        assert_eq!(
            game.state.player1.main_deck.cards.len(),
            if qualified { deck0 - 1 } else { deck0 },
            "the draw happens only when the printed success-zone total is met"
        );
    }
}
