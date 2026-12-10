/// Tests for 優木せつ菜 (PL!N-bp5-007-R+) — Q230
///
/// ab#0 (LiveStart): If both players have equal counts in success_live_zone,
///   gain heart02 x2 until live end.
/// ab#1 (LiveSuccess): If surplus heart >= 1, draw 2, then discard 1 from hand.
/// @covers PL!N-bp5-007 trigger = ライブ成功時
use crate::helpers::*;
use rabuka_engine::ability::condition::ConditionContext;
use rabuka_engine::ability::resolver::AbilityResolver;
use rabuka_engine::game_state::Phase;
use rabuka_engine::zones::MemberArea;
fn advance_to_live_set(game: &mut TestGame) {
    for _ in 0..5 {
        game.pass();
    }
}

// ========================
// ab#0 — LiveStart: equality check on success_live_zone
// ========================

/// Q230: Both have 0 success cards → equal → gain heart02 x2.
#[test]
fn setsuna_q230_both_zero_heart02_gained() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let setsuna = game.id("PL!N-bp5-007-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD");
    let live = game.id("PL!-sd1-019-SD");

    game.state.player1.stage.stage = [setsuna, filler, -1];
    game.state.player1.hand.cards.push(live);
    game.state.player1.hand.cards.push(filler);

    game.state.player1.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.player2.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.give_energy(15);

    advance_to_live_set(&mut game);
    game.set_live_card(live);
    game.pass();
    game.pass();

    // Both 0 → equal → single fixed heart02 → modifier applied to activating card
    let mod_val = game
        .state
        .mods
        .get_heart_modifier(setsuna, rabuka_engine::card::HeartColor::Heart02);
    assert_eq!(mod_val, 2, "Q230: Both 0 success cards → heart02 x2 gained");
}

#[test]
fn setsuna_q230_both_zero_heart02_gained_all_rarities() {
    for suffix in ["AR", "P", "R＋", "SEC"] {
        let db = load_real_database();
        let mut game = TestGame::new(db);
        let card_no = format!("PL!N-bp5-007-{suffix}");
        let setsuna = game.id(&card_no);
        let filler = game.id("PL!-sd1-010-SD");
        let live = game.id("PL!-sd1-019-SD");

        game.state.player1.stage.stage = [setsuna, filler, -1];
        game.state.player1.hand.cards.push(live);
        game.state.player1.hand.cards.push(filler);
        for _ in 0..40 {
            game.state.player1.main_deck.cards.push(filler);
            game.state.player2.main_deck.cards.push(filler);
        }
        game.give_energy(15);

        advance_to_live_set(&mut game);
        game.set_live_card(live);
        game.pass();
        game.pass();

        assert_eq!(
            game.state
                .mods
                .get_heart_modifier(setsuna, rabuka_engine::card::HeartColor::Heart02),
            2,
            "{card_no}: equal zero counts should grant heart02 twice"
        );
    }
}

/// ab#0: P1 has 1 success card, P2 has 1 → equal → no pending choice (fixed heart color).
#[test]
fn setsuna_unequal_success_cards_no_heart() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let setsuna = game.id("PL!N-bp5-007-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD");
    let live = game.id("PL!-sd1-019-SD");

    game.state.player1.stage.stage = [setsuna, filler, -1];
    game.state.player1.hand.cards.push(live);
    game.state.player1.hand.cards.push(filler);

    // P1 has 2 success cards, P2 has 1 → not equal
    game.state.player1.success_live_card_zone.cards.push(live);
    game.state.player1.success_live_card_zone.cards.push(live);
    game.state.player2.success_live_card_zone.cards.push(live);

    game.state.player1.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.player2.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.give_energy(15);

    advance_to_live_set(&mut game);
    game.set_live_card(live);
    game.pass();
    game.pass();

    // Condition should fail: P1 has 2 success cards, P2 has 1 (not equal)
    game.drain_choices_taking(&["SelectAutoAbility", "SelectCard"]);
    let mod_val = game
        .state
        .mods
        .get_heart_modifier(setsuna, rabuka_engine::card::HeartColor::Heart02);
    assert_eq!(
        mod_val, 0,
        "Unequal success cards (P1=2, P2=1) → condition correctly fails → heart02 not applied"
    );
}

// ========================
// ab#1 — LiveSuccess: surplus heart draw-discard
// ========================

/// Surplus heart >= 1 → draw 2, discard 1 → net +1.
/// PL!-sd1-019-SD needs heart01+03+06 = 3.
/// PL!-sd1-001-SD (Honoka) has heart01=1, heart03=2, heart06=1 = 4 total → surplus 1.
#[test]
fn setsuna_surplus_heart_draw_2_discard_1_net_plus_1() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let setsuna = game.id("PL!N-bp5-007-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD");
    let live = game.id("PL!-sd1-019-SD");
    let provider = game.id("PL!-sd1-001-SD"); // 4 hearts, surplus = 1

    game.state.player1.stage.stage = [setsuna, provider, -1];
    game.state.player1.hand.cards.push(live);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.hand.cards.push(filler);

    game.state.player1.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.player2.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.give_energy(15);

    advance_to_live_set(&mut game);
    game.set_live_card(live);
    game.pass(); // LiveCardSetP1 → P2 (draws for P1)
    game.pass(); // LiveCardSetP2 → Performance (LiveStart triggers)
    game.pass(); // P1 performance
    game.pass(); // P2 performance
    game.pass(); // LiveVictoryDetermination → triggers LiveSuccess

    // Resolve choices (discard 1 from hand after drawing 2)
    game.drain_choices_taking(&["SelectAutoAbility", "SelectCard"]);

    // Advance to next turn
    game.pass();

    // Net effect of ab#1: draw 2, discard 1
    let hand = game.state.player1.hand.cards.len();
    assert!(hand >= 3, "ab#1: surplus heart >=1 → net +1 hand");
}

/// ab#1: Same surplus scenario but with bigger deck, verifies discard choice resolves.
#[test]
fn setsuna_surplus_heart_draw_and_discard_net_plus_1() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let setsuna = game.id("PL!N-bp5-007-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD");
    let live = game.id("PL!-sd1-019-SD");
    let provider = game.id("PL!-sd1-001-SD");

    game.state.player1.stage.stage = [setsuna, provider, -1];
    game.state.player1.hand.cards.push(live);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.hand.cards.push(filler);

    game.state.player1.main_deck.cards.clear();
    for _ in 0..60 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.player2.main_deck.cards.clear();
    for _ in 0..60 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.give_energy(15);

    advance_to_live_set(&mut game);
    game.set_live_card(live);
    game.pass();
    game.pass();
    game.pass();
    game.pass();
    game.pass();

    game.drain_choices_taking(&["SelectAutoAbility", "SelectCard"]);
    game.pass();

    let hand = game.state.player1.hand.cards.len();
    assert!(hand >= 3, "ab#1: surplus heart triggers → net +1 hand");
}

fn landing_action_yeah_surplus_heart_condition() -> rabuka_engine::core::card::Condition {
    let db = load_real_database();
    let card = db
        .get_card_by_no("PL!S-bp5-020-L")
        .expect("Landing action Yeah!! should exist in the database");
    let abilities: Vec<_> = card.resolved_abilities().collect();

    abilities
        .iter()
        .find_map(|ability| {
            let effect = ability.effect.as_ref()?;
            let condition = effect.condition.as_ref()?;
            if condition.get_resource_type() == Some("surplus_heart") {
                Some((**condition).clone())
            } else {
                None
            }
        })
        .expect("Landing action Yeah!! surplus-heart condition should be parsed")
}

fn landing_action_yeah_surplus_heart_effect() -> rabuka_engine::core::card::AbilityEffect {
    let db = load_real_database();
    let card = db
        .get_card_by_no("PL!S-bp5-020-L")
        .expect("Landing action Yeah!! should exist in the database");
    let abilities: Vec<_> = card.resolved_abilities().collect();

    abilities
        .iter()
        .find_map(|ability| {
            let effect = ability.effect.as_ref()?;
            if effect
                .condition
                .as_ref()
                .is_some_and(|c| c.get_resource_type() == Some("surplus_heart"))
            {
                Some((**effect).clone())
            } else {
                None
            }
        })
        .expect("Landing action Yeah!! surplus-heart effect should be parsed")
}

/// ab#0 (LiveSuccess): surplus heart >= 3 evaluates to true in the engine.
#[test]
fn landing_action_yeah_surplus_heart_ge_3_true() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!S-bp5-020-L");
    let provider = game.id("PL!S-sd1-001-SD");
    let condition = landing_action_yeah_surplus_heart_condition();

    let provider_copy2 = game.new_id("PL!S-sd1-001-SD");
    let provider_copy3 = game.new_id("PL!S-sd1-001-SD");
    game.state.player1.stage.stage = [provider, provider_copy2, provider_copy3];
    game.state.player1.live_card_zone.cards.push(live);

    let ctx = ConditionContext::new(&game.state);
    assert!(
        ctx.evaluate_condition(&condition),
        "surplus heart >= 3 should evaluate to true"
    );
}

/// Below the threshold, the same condition must evaluate to false.
#[test]
fn landing_action_yeah_surplus_heart_below_3_false() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!S-bp5-020-L");
    let provider = game.id("PL!-sd1-001-SD");
    let condition = landing_action_yeah_surplus_heart_condition();

    game.state.player1.stage.stage = [provider, -1, -1];
    game.state.player1.live_card_zone.cards.push(live);

    let ctx = ConditionContext::new(&game.state);
    assert!(
        !ctx.evaluate_condition(&condition),
        "surplus heart below 3 should evaluate to false"
    );
}

/// When the condition passes, the engine applies the +1 score modifier.
#[test]
fn landing_action_yeah_surplus_heart_applies_score_bonus() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!S-bp5-020-L");
    let provider = game.id("PL!S-sd1-001-SD");
    let effect = landing_action_yeah_surplus_heart_effect();

    let provider_copy2 = game.new_id("PL!S-sd1-001-SD");
    let provider_copy3 = game.new_id("PL!S-sd1-001-SD");
    game.state.player1.stage.stage = [provider, provider_copy2, provider_copy3];
    game.state.player1.live_card_zone.cards.push(live);
    game.state.activating_card = Some(live);

    let mut resolver =
        AbilityResolver::new(game.state.card_database.clone(), game.state.activating_card);
    resolver
        .execute_effect(&mut game.state, &effect)
        .expect("surplus-heart effect should execute cleanly");

    assert_eq!(
        game.state.mods.get_score_modifier(live),
        1,
        "surplus heart >= 3 should apply +1 score to Landing action Yeah!!"
    );
}

// ====================================================================
// Real winning-live walks (cycle 103): the surplus>=3 LiveSuccess
// fires through performance + victory determination, not direct
// resolver execution.
// ====================================================================

fn landing_walk(game: &mut TestGame, live: i16) -> i16 {
    advance_to_live_set(game);
    game.set_live_card(live);
    game.pass();
    game.advance_to_phase(Phase::FirstAttackerPerformance);
    game.pass();
    game.advance_to_phase(Phase::LiveVictoryDetermination);
    game.pass();
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[0]);
    // The LiveSuccess score bonus is transient in mods (cleared at live
    // end) but durable in the performance snapshot: score - base_score.
    for snap in &game.state.performance_snapshots {
        for result in &snap.lives {
            if result.card_id == live {
                return i16::from(result.score) - i16::from(result.base_score);
            }
        }
    }
    0
}

#[test]
fn landing_action_yeah_real_walk_surplus_three_grants_score() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    fill_decks_default(&mut game);
    let live = game.id("PL!S-bp5-020-L");
    game.assert_card_identity(live, "PL!S-bp5-020-L");
    game.add_to_hand(live);
    // Three heart-rich providers (02:3/04:2/05:2 each): supply 21 vs
    // need 3 (04:1 + heart00:2) -> surplus far above 3.
    for area in [MemberArea::LeftSide, MemberArea::Center, MemberArea::RightSide] {
        let p = game.id("PL!S-sd1-001-SD");
        game.add_to_stage(area, p);
    }

    let score_mod = landing_walk(&mut game, live);

    assert_eq!(score_mod, 1, "surplus >= 3 on a real win -> +1 score");
}

#[test]
fn landing_action_yeah_real_walk_surplus_below_three_no_score() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    fill_decks_default(&mut game);
    let live = game.id("PL!S-bp5-020-L");
    game.assert_card_identity(live, "PL!S-bp5-020-L");
    game.add_to_hand(live);
    // Blade-0 filler deck: yell reveals add no hearts, so surplus is
    // purely supply-minus-need.
    game.state.player1.main_deck.cards.clear();
    let inert = game.id("PL!-bp6-001-P");
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(inert);
    }
    // One lean provider (01:1/04:1/05:2 = 4 hearts): performance passes
    // (04:1 + heart00 flex 2), surplus = 4 - 3 = 1 < 3.
    let p = game.id("PL!HS-PR-002-PR");
    game.add_to_stage(MemberArea::Center, p);

    let score_mod = landing_walk(&mut game, live);

    assert_eq!(score_mod, 0, "surplus 1 < 3 -> no score bonus");
}
