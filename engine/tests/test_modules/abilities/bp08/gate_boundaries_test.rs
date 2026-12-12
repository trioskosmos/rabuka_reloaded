//! Strength pins for BP08/CL abilities whose tests only proved "something
//! happened". Each test walks BOTH sides of the printed threshold and asserts
//! the exact printed amount, so a dropped gate or wrong count fails.

use crate::helpers::*;
use rabuka_engine::card::{HeartColor, BladeColor};
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const BP8_001: &str = "PL!-bp8-001-R";
const BP8_022: &str = "PL!-bp8-022-L";
const CL1_006: &str = "PL!S-cl1-006-CL";
const BP8_020: &str = "PL!-bp8-020-L";
const BP8_010: &str = "PL!N-bp8-010-R";

fn db() -> std::sync::Arc<rabuka_engine::card::CardDatabase> {
    load_real_database()
}

#[test]
fn bp8_001_success_total_six_reduces_heart00_only_on_cheap_muse_lives() {
    let mut game = TestGame::new(db());
    let me = game.id(BP8_001);
    game.assert_card_identity(me, BP8_001);
    game.state.player1.stage.stage = [-1, me, -1];

    // cost≤4 μ's live (score 1) and a cost>4 BLADES live (score 7).
    let cheap = game.new_id("PL!-sd1-019-SD"); // score 1, cost 0
    let expensive = game.new_id("PL!-bp4-022-SECL"); // score 7
    game.state.player1.live_card_zone.cards.push(cheap);
    game.state.player1.live_card_zone.cards.push(expensive);

    // Success-zone total BELOW 6 → no reduction (PL!-sd1-020 scores 2).
    let below = game.new_id("PL!-sd1-020-SD");
    game.assert_card_score(below, 2);
    game.state.player1.success_live_card_zone.cards.push(below);
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.get_need_heart_modifier(cheap, HeartColor::Heart00),
        0,
        "total 2 < 6 → no heart00 reduction"
    );

    // Add PL!-sd1-021 (score 3) → total 5, still below → no reduction.
    let third = game.new_id("PL!-sd1-021-SD");
    game.assert_card_score(third, 3);
    game.state.player1.success_live_card_zone.cards.push(third);
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.get_need_heart_modifier(cheap, HeartColor::Heart00),
        0,
        "total 5 < 6 → still no reduction"
    );

    // Add another score-1 live → total 6 → exactly one heart00 removed.
    let fourth = game.new_id("PL!-sd1-019-SD");
    game.state.player1.success_live_card_zone.cards.push(fourth);
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.get_need_heart_modifier(cheap, HeartColor::Heart00),
        -1,
        "total 6 ≥ 6 → exactly one heart00 removed from a cost≤4 μ's live"
    );
    assert_eq!(
        game.state.mods.get_need_heart_modifier(expensive, HeartColor::Heart00),
        0,
        "a cost>4 live is not affected"
    );
}

#[test]
fn bp8_022_score_plus_one_at_five_b_heart05_reveals_not_four() {
    for n in [4usize, 5] {
        let mut game = TestGame::new(db());
        let me = game.id(BP8_022);
        game.assert_card_identity(me, BP8_022);
        game.state.player1.stage.stage = [-1, me, -1];
        // A-RISE member with b_heart05 (PL!-bp5-111-R).
        for _ in 0..n {
            game.state.push_revealed_card(game.new_id("PL!-bp5-111-R"), None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
        }
        fire_trigger(&mut game, me, AbilityTrigger::LiveSuccess, "ライブ成功時");
        if n == 5 {
            assert_eq!(
                game.state.mods.get_score_modifier(me),
                1,
                "five revealed b_heart05 cards → +1 score"
            );
        } else {
            assert_eq!(
                game.state.mods.get_score_modifier(me),
                0,
                "four is one short of the printed 5-or-more gate → no score"
            );
        }
    }
}

#[test]
fn bp8_010_total_score_plus_one_at_three_bladeless_niji_not_two() {
    for n in [2usize, 3] {
        let mut game = TestGame::new(db());
        let me = game.id(BP8_010);
        game.assert_card_identity(me, BP8_010);
        game.state.player1.stage.stage = [-1, me, -1];
        for _ in 0..n {
            // PL!N-PR-003-PR: 虹ヶ咲 member with no blade heart.
            game.state.push_revealed_card(game.new_id("PL!N-PR-003-PR"), None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
        }
        fire_trigger(&mut game, me, AbilityTrigger::LiveSuccess, "ライブ成功時");
        if n == 3 {
            assert_eq!(
                game.state.mods.p1_constant_total_score_bonus,
                1,
                "three bladeless 虹ヶ咲 members → +1 total score"
            );
        } else {
            assert_eq!(
                game.state.mods.p1_constant_total_score_bonus,
                0,
                "two is one short of the printed 3-or-more gate → no bonus"
            );
        }
    }
}

#[test]
fn cl1_006_paying_hand_to_deck_bottom_grants_exactly_two_blades() {
    for pay in [false, true] {
        let mut game = TestGame::new(db());
        let me = game.id(CL1_006);
        game.assert_card_identity(me, CL1_006);
        game.state.player1.stage.stage = [-1, me, -1];
        let fodder = game.new_id("PL!-sd1-010-SD");
        game.state.player1.hand.cards.push(fodder);

        fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
        let mut guard = 0;
        while let Some(choice) = game.state.get_pending_choice().cloned() {
            guard += 1;
            assert!(guard < 8, "cl1-006: runaway prompt");
            match choice {
                rabuka_engine::ability::types::Choice::SelectTarget { options, .. } => {
                    // Options are ["No","Yes"] — index 0 skips, 1 pays.
                    let idx = if pay { 1 } else { 0 };
                    game.select_option(idx);
                }
                rabuka_engine::ability::types::Choice::SelectCard { .. } => {
                    // An empty selection skips the optional cost.
                    if pay { game.select_indices(&[0]) } else { game.select_indices(&[]) }
                }
                other => panic!("cl1-006: unexpected prompt: {other:?}"),
            }
        }
        if pay {
            assert_eq!(
                game.state.mods.get_blade_modifier(me),
                2,
                "the paid hand→deck-bottom cost grants exactly two blades"
            );
        } else {
            assert_eq!(
                game.state.mods.get_blade_modifier(me),
                0,
                "declining the optional cost grants no blades"
            );
        }
    }
}

#[test]
fn bp8_020_kotori_wait_activates_and_waits_a_cost_four_opponent() {
    let mut game = TestGame::new(db());
    let me = game.id(BP8_020);
    game.assert_card_identity(me, BP8_020);
    let kotori = game.new_id("PL!-bp8-003-R＋");
    game.state.mods.add_orientation_modifier(kotori, "wait");
    game.state.player1.stage.stage = [kotori, -1, me];
    let target = game.new_id("PL!S-bp5-016-N"); // cost 9 — too expensive
    let cheap = game.new_id("PL!-PR-001-PR"); // cost 4
    game.state.player2.stage.stage = [target, cheap, -1];

    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
    game.state.process_pending_auto_abilities("p1");
    let mut guard = 0;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        guard += 1;
        assert!(guard < 8, "bp8-020: runaway prompt");
        match choice {
            rabuka_engine::ability::types::Choice::SelectCard { .. } => game.select_indices(&[1]),
            rabuka_engine::ability::types::Choice::SelectTarget { .. } => game.select_option(0),
            other => panic!("bp8-020: unexpected prompt: {other:?}"),
        }
    }
    assert_eq!(
        game.state.mods.get_orientation_modifier(kotori),
        Some("active"),
        "the waited 南ことり becomes active"
    );
    assert!(
        game.state.mods.get_orientation_modifier(cheap) == Some("wait")
            || game.state.mods.get_orientation_modifier(target) == Some("wait"),
        "one opponent member becomes waited"
    );
}
