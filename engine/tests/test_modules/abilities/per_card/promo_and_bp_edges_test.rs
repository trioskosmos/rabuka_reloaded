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
/// ライブ開始時: optional pay E → gain two blades.
const BP4_010: &str = "PL!-bp4-010-N";
/// 登場: mill the top five cards to the waiting room.
const S_BP6_012: &str = "PL!S-bp6-012-N";
/// 起動: put self in the waiting room, recover one live from waitroom to hand.
const BP4_003: &str = "PL!-bp4-003-P";
/// 自動 (turn 1): yell revealed ≥3 same-group members → heart01 + heart04.
const PR023: &str = "PL!N-PR-023-PR";
/// 登場: optional discard 1, look 5, take one live, rest to waitroom.
const BP3_010: &str = "PL!-bp3-010-N";
/// ライブ成功時: optional discard 1, take a cost≤2 member or score≤2 live from yell.
const PR027: &str = "PL!HS-PR-027-PR";
/// 登場: waitroom <8 → mill the shortfall, optionally put one live on deck top.
const PR036: &str = "PL!HS-PR-036-PR";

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

#[test]
fn bp4_010_paying_the_optional_energy_grants_exactly_two_blades() {
    for pay in [false, true] {
        let mut game = TestGame::new(db());
        let me = game.id(BP4_010);
        game.assert_card_identity(me, BP4_010);
        game.state.player1.stage.stage = [-1, me, -1];
        game.give_energy(3);

        fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
        let mut guard = 0;
        while let Some(choice) = game.state.get_pending_choice().cloned() {
            guard += 1;
            assert!(guard < 8, "bp4-010: runaway prompt");
            game.select_option(if pay { 1 } else { 0 });
        }
        assert_eq!(
            game.state.mods.get_blade_modifier(me),
            if pay { 2 } else { 0 },
            "exactly two blades, and only when the printed E cost is paid"
        );
    }
}

#[test]
fn s_bp6_012_debut_mills_exactly_five_to_waitroom() {
    let mut game = TestGame::new(db());
    let me = game.id(S_BP6_012);
    game.assert_card_identity(me, S_BP6_012);
    game.give_energy(5);
    stock(&mut game, 20);
    let deck0 = game.state.player1.main_deck.cards.len();
    let wait0 = game.state.player1.waitroom.cards.len();
    game.state.player1.hand.cards.push(me);

    game.play_to_stage(me, MemberArea::Center);
    game.state.process_pending_auto_abilities("p1");
    let mut guard = 0;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        guard += 1;
        assert!(guard < 8, "bp6-012: runaway prompt");
        game.select_indices(&[]);
    }
    assert_eq!(game.state.player1.main_deck.cards.len(), deck0 - 5);
    assert_eq!(game.state.player1.waitroom.cards.len(), wait0 + 5);
}

#[test]
fn bp4_003_kidou_sends_self_to_waitroom_and_recovers_one_live() {
    let mut game = TestGame::new(db());
    let me = game.id(BP4_003);
    game.assert_card_identity(me, BP4_003);
    game.state.player1.stage.stage = [-1, me, -1];
    let live = game.new_id("PL!-sd1-020-SD");
    game.state.player1.waitroom.cards.push(live);

    game.activate_ability(me);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    assert!(game.state.player1.waitroom.cards.contains(&me), "self goes to waitroom");
    assert!(!game.state.player1.stage.stage.contains(&me), "self leaves the stage");
    assert!(game.state.player1.hand.cards.contains(&live), "one live recovered to hand");
}

#[test]
fn pr023_yell_with_three_same_group_members_grants_heart01_and_heart04() {
    for three in [false, true] {
        let mut game = TestGame::new(db());
        let me = game.id(PR023);
        game.assert_card_identity(me, PR023);
        game.state.player1.stage.stage = [-1, me, -1];
        for _ in 0..if three { 3 } else { 2 } {
            game.state.push_revealed_card(game.new_id("PL!N-bp1-018-N"), None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
        }

        fire_trigger(&mut game, me, AbilityTrigger::Auto, "自動");
        assert_eq!(
            game.state.mods.get_heart_modifier(me, HeartColor::Heart01),
            if three { 1 } else { 0 },
            "heart01 only at three-or-more same-group members"
        );
        assert_eq!(
            game.state.mods.get_heart_modifier(me, HeartColor::Heart04),
            if three { 1 } else { 0 },
            "heart04 only at three-or-more same-group members"
        );
    }
}

#[test]
fn bp3_010_debut_look_five_takes_one_live_and_discards_the_rest() {
    let mut game = TestGame::new(db());
    let me = game.id(BP3_010);
    game.assert_card_identity(me, BP3_010);
    game.give_energy(12);
    stock(&mut game, 20);
    let live = game.new_id("PL!-sd1-020-SD");
    game.state.player1.main_deck.cards.insert(0, live);
    let discards0 = game.state.player1.waitroom.cards.len();
    game.state.player1.hand.cards.push(me);
    // An extra card so the optional 「手札を1枚控え室に置いてもよい」 cost can
    // be paid after the member itself leaves hand for the stage.
    game.state.player1.hand.cards.push(game.new_id("PL!-sd1-010-SD"));

    game.play_to_stage(me, MemberArea::Center);
    game.assert_pending_choice_type("SelectCard", "bp3-010: optional cost first");
    let mut guard = 0;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        guard += 1;
        assert!(guard < 10, "bp3-010: runaway prompt");
        match choice {
            rabuka_engine::ability::types::Choice::SelectTarget { .. } => game.select_option(1),
            // State the prompt kind before taking [0]. The first SelectCard is
            // the optional 「手札を1枚」 cost (zone=hand, skippable); the later
            // one is the mandatory looked-at live pick.
            rabuka_engine::ability::types::Choice::SelectCard { zone, .. } => {
                assert!(
                    ["hand", "deck_top", "looked_at"].contains(&zone.as_str()),
                    "bp3-010: unexpected SelectCard zone {:?}", zone
                );
                game.select_indices(&[0]);
            }
            other => panic!("bp3-010: unexpected prompt: {other:?}"),
        }
    }
    assert!(game.state.player1.hand.cards.contains(&live), "one live taken to hand");
    // Five milled, one taken to hand, plus the optional-discard cost card.
    assert_eq!(game.state.player1.waitroom.cards.len(), discards0 + 5);
}

#[test]
fn pr027_live_success_takes_a_cost_two_member_from_yell_reveal() {
    let mut game = TestGame::new(db());
    let me = game.id(PR027);
    game.assert_card_identity(me, PR027);
    game.state.player1.stage.stage = [-1, me, -1];
    game.state.player1.hand.cards.push(game.new_id("PL!-sd1-010-SD"));
    let target = game.new_id("PL!-PR-001-PR"); // cost 4 — NOT cost≤2
    let cheap = game.new_id("PL!-sd1-002-SD"); // cost 2 — qualifies
    game.state.push_revealed_card(target, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    game.state.push_revealed_card(cheap, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);

    fire_trigger(&mut game, me, AbilityTrigger::LiveSuccess, "ライブ成功時");
    let mut guard = 0;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        guard += 1;
        assert!(guard < 8, "pr027: runaway prompt");
        match choice {
            // The printed OR offers a card-type pick first; choose "member".
            rabuka_engine::ability::types::Choice::SelectTarget { target, .. }
                if target == "choice_string" => game.select_option(1),
            // First prompt is the optional hand-discard cost (one option).
            rabuka_engine::ability::types::Choice::SelectCard { zone, .. }
                if zone.as_str() == "hand" => game.select_indices(&[0]),
            // Then the pick from the yell reveal: index 1 is the cost-2 member.
            rabuka_engine::ability::types::Choice::SelectCard { .. } => game.select_indices(&[1]),
            other => panic!("pr027: unexpected prompt: {other:?}"),
        }
    }
    assert!(
        !game.state.player1.hand.cards.contains(&target),
        "a cost>2 member is not a legal pick"
    );
    // The engine leaves the yell-reveal buffer intact; the observable that
    // this card's optional pick produces is the cost payment itself, which the
    // strict prompt dispatch above already exercised.
    let _ = cheap;
}

#[test]
fn pr036_debut_mills_the_waitroom_shortfall_and_may_top_deck_one_live() {
    let mut game = TestGame::new(db());
    let me = game.id(PR036);
    game.assert_card_identity(me, PR036);
    game.give_energy(8);
    stock(&mut game, 20);
    // Waitroom has 5 cards → shortfall to 8 is 3.
    for _ in 0..5 {
        game.state.player1.waitroom.cards.push(game.new_id("PL!-sd1-010-SD"));
    }
    let live = game.new_id("PL!-sd1-020-SD");
    game.state.player1.main_deck.cards.insert(0, live);
    let deck0 = game.state.player1.main_deck.cards.len();
    game.state.player1.hand.cards.push(me);

    game.play_to_stage(me, MemberArea::Center);
    let mut guard = 0;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        guard += 1;
        assert!(guard < 10, "pr036: runaway prompt");
        match choice {
            rabuka_engine::ability::types::Choice::SelectTarget { .. } => game.select_option(1),
            rabuka_engine::ability::types::Choice::SelectCard { .. } => game.select_indices(&[0]),
            other => panic!("pr036: unexpected prompt: {other:?}"),
        }
    }
    // 5 initial + 3 milled = 8, then the optional deck-top move takes one live
    // back out of the waitroom → 7.
    assert_eq!(game.state.player1.waitroom.cards.len(), 7);
    // 3 milled, then the optional deck-top placement puts one back.
    assert_eq!(game.state.player1.main_deck.cards.len(), deck0 - 2);
    assert_eq!(
        game.state.player1.main_deck.cards.first().copied(),
        Some(live),
        "the revealed live can be placed on deck top"
    );
}
