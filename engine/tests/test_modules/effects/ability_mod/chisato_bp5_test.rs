/// Tests for PL!SP-bp5-003-R+ (嵐 千砂都) ab#0 — Q219
///
/// ab#0 (常時): コスト10のLiella!のメンバーカードが手札から登場するコストが2減る
/// Q219: 手札のコスト10Liella!をバトンタッチで登場させる場合、常時は適用か？
/// Answer: はい、適用される。
use crate::helpers::*;
use rabuka_engine::game_setup::ActionType;
use rabuka_engine::turn::TurnEngine;

/// Without cost reduction, a cost-10 Liella! member needs exactly 10 energy.
/// 10 works, 9 fails.
#[test]
fn chisato_bp5_q219_cost_10_needs_10_energy() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let liella = game.id("PL!SP-bp2-006-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.hand.cards.push(liella);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.stage.stage[0] = -1;
    game.give_energy(10);

    let r = TurnEngine::execute_main_phase_action(
        &mut game.state,
        &ActionType::PlayMemberToStage,
        Some(liella),
        None,
        Some(rabuka_engine::zones::MemberArea::LeftSide),
        Some(false),
    );
    assert!(r.is_ok(), "Cost-10 needs 10 energy: {:?}", r);
    assert!(
        game.state.player1.stage.stage[0] == liella,
        "Member on stage"
    );
    assert_eq!(game.state.player1.energy_zone.active_count(), 0, "Spent 10");
}

/// 9 energy is NOT enough for a cost-10 member.
#[test]
fn chisato_bp5_q219_cost_10_fails_with_9() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let liella = game.id("PL!SP-bp2-006-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.hand.cards.push(liella);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.stage.stage[0] = -1;
    game.give_energy(9);

    let r = TurnEngine::execute_main_phase_action(
        &mut game.state,
        &ActionType::PlayMemberToStage,
        Some(liella),
        None,
        Some(rabuka_engine::zones::MemberArea::LeftSide),
        Some(false),
    );
    assert!(r.is_err(), "9 energy should NOT be enough for cost-10");
    // "Refused" must mean "cannot afford", not some unrelated failure: the 9
    // energy is untouched and the member never reached the stage.
    game.assert_energy_untouched_after_refusal(9, "cost-10 member with 9 energy");
    assert_eq!(
        game.state.player1.stage.stage[0],
        -1,
        "a refused play must leave the area empty"
    );
    assert!(
        game.state.player1.hand.cards.contains(&liella),
        "a refused play leaves the card in hand"
    );
}

/// Chisato on stage → cost-10 Liella! needs only 8 energy (10 - 2).
#[test]
fn chisato_bp5_q219_cross_card_reduction_8_works() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let chisato = game.id("PL!SP-bp5-003-R\u{ff0b}");
    let liella = game.id("PL!SP-bp2-006-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD");

    // Chisato on stage (cost-10 Liella! reducer)
    game.state.player1.stage.stage = [chisato, -1, -1];
    game.state.player1.hand.cards.push(liella);
    game.state.player1.hand.cards.push(filler);
    game.give_energy(8); // 10 - 2 = 8

    let r = TurnEngine::execute_main_phase_action(
        &mut game.state,
        &ActionType::PlayMemberToStage,
        Some(liella),
        None,
        Some(rabuka_engine::zones::MemberArea::Center),
        Some(false),
    );
    assert!(
        r.is_ok(),
        "Chisato on stage: cost-10 Liella! needs 8 energy: {:?}",
        r
    );
    assert!(
        game.state.player1.stage.stage[1] == liella,
        "Liella! on stage after cost reduction"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "Spent 8 (reduced from 10)"
    );
}

/// Chisato on stage, but only 7 energy → NOT enough (needs 8).
#[test]
fn chisato_bp5_q219_cross_card_reduction_7_fails() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let chisato = game.id("PL!SP-bp5-003-R\u{ff0b}");
    let liella = game.id("PL!SP-bp2-006-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [chisato, -1, -1];
    game.state.player1.hand.cards.push(liella);
    game.state.player1.hand.cards.push(filler);
    game.give_energy(7);

    let r = TurnEngine::execute_main_phase_action(
        &mut game.state,
        &ActionType::PlayMemberToStage,
        Some(liella),
        None,
        Some(rabuka_engine::zones::MemberArea::Center),
        Some(false),
    );
    assert!(
        r.is_err(),
        "Chisato on stage: 7 energy should NOT be enough for cost-10 (needs 8)"
    );
    // The 1-energy shortfall must be the whole reason: 7 are still active and
    // the member never moved.
    game.assert_energy_untouched_after_refusal(7, "cost-10 member reduced to 8 with 7 energy");
    assert_eq!(
        game.state.player1.stage.stage[1],
        -1,
        "a refused play must leave the centre area empty"
    );
    assert!(game.state.player1.hand.cards.contains(&liella));
}

/// Verify that PL!SP-bp5-003-P (cost 17) costs exactly 17 to play from hand,
/// and does not get its own -2 cost reduction (which is only for cost-10 members).
#[test]
fn chisato_bp5_self_cost_not_reduced() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let chisato_promo = game.id("PL!SP-bp5-003-P");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.hand.cards.push(chisato_promo);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.stage.stage[0] = -1;

    // 16 energy should NOT be enough
    game.give_energy(16);
    let r = TurnEngine::execute_main_phase_action(
        &mut game.state,
        &ActionType::PlayMemberToStage,
        Some(chisato_promo),
        None,
        Some(rabuka_engine::zones::MemberArea::LeftSide),
        Some(false),
    );
    assert!(
        r.is_err(),
        "16 energy should fail to play 17-cost card: {:?}",
        r
    );

    // 17 energy should work
    game.give_energy(1); // 16 + 1 = 17
    let r = TurnEngine::execute_main_phase_action(
        &mut game.state,
        &ActionType::PlayMemberToStage,
        Some(chisato_promo),
        None,
        Some(rabuka_engine::zones::MemberArea::LeftSide),
        Some(false),
    );
    assert!(r.is_ok(), "17 energy is enough to play Chisato: {:?}", r);
}

/// Chisato promo on stage → cost-10 Liella! needs only 8 energy (10 - 2).
#[test]
fn chisato_promo_ab0_cross_card_reduction() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let chisato = game.id("PL!SP-bp5-003-P");
    let liella = game.id("PL!SP-bp2-006-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD");

    // Chisato on stage (cost-10 Liella! reducer)
    game.state.player1.stage.stage = [chisato, -1, -1];
    game.state.player1.hand.cards.push(liella);
    game.state.player1.hand.cards.push(filler);
    game.give_energy(8); // 10 - 2 = 8

    let r = TurnEngine::execute_main_phase_action(
        &mut game.state,
        &ActionType::PlayMemberToStage,
        Some(liella),
        None,
        Some(rabuka_engine::zones::MemberArea::Center),
        Some(false),
    );
    assert!(
        r.is_ok(),
        "Chisato promo on stage: cost-10 Liella! needs 8 energy: {:?}",
        r
    );
    assert!(
        game.state.player1.stage.stage[1] == liella,
        "Liella! on stage after cost reduction"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "Spent 8 (reduced from 10)"
    );
}

/// LiveStart Center ability: activates all Liella! members and all energy.
#[test]
fn chisato_promo_ab1_live_start() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let chisato = game.id("PL!SP-bp5-003-P");
    let liella = game.id("PL!SP-bp2-006-R\u{ff0b}"); // Kanon (Liella!)
    let filler = game.id("PL!-sd1-010-SD");

    // Chisato must be in the CENTER area for her Center ability to activate
    game.state.player1.stage.stage = [liella, chisato, filler];

    // Set Liella member and Chisato to wait (rested) state
    game.state.mods.orientation_modifiers.insert(
        liella,
        rabuka_engine::core::game_modifiers::CardOrientation::Wait,
    );
    game.state.mods.orientation_modifiers.insert(
        chisato,
        rabuka_engine::core::game_modifiers::CardOrientation::Wait,
    );

    // Give 3 energy, but make them all rested
    game.give_energy(3);
    game.state.player1.energy_zone.set_active_count(0);

    // Set up deck and live card to trigger LiveStart phase
    let live_card = game.id("PL!-sd1-019-SD"); // Valid live card
    game.state.player1.hand.cards.push(live_card);
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    // Step to the live setup BY NAME — a pass-count walk means "roughly here"
    // and moves silently when a phase gains or loses a step.
    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live_card);

    // Step into the first attacker performance, where ライブ開始時 resolves.
    game.advance_to_phase(rabuka_engine::game_state::Phase::FirstAttackerPerformance);
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    // Since Chisato's ab#1 triggers automatically and is not optional,
    // the members and energy should be activated.
    let liella_ori = game.state.mods.orientation_modifiers.get(&liella).copied();
    let chisato_ori = game.state.mods.orientation_modifiers.get(&chisato).copied();
    assert!(
        liella_ori != Some(rabuka_engine::core::game_modifiers::CardOrientation::Wait),
        "Liella! member should be active"
    );
    assert!(
        chisato_ori != Some(rabuka_engine::core::game_modifiers::CardOrientation::Wait),
        "Chisato should be active"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        3,
        "All 3 energy should be active"
    );
}

/// idx 173 boundary (Anniversary2026 QA): the −2 applies ONLY to
/// cost EXACTLY 10 — a cost-9 Liella! member pays full price.
#[test]
fn chisato_cost9_liella_not_reduced() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let chisato = game.id("PL!SP-bp5-003-R\u{ff0b}");
    let nine = game.id("PL!SP-bp1-013-PR"); // Liella!, cost 9
    game.assert_card_identity(nine, "PL!SP-bp1-013-PR");
    assert_eq!(
        game.db.get_card(nine).and_then(|c| c.cost),
        Some(9),
        "fixture: Liella! member prints cost 9 (one under the bound)"
    );

    game.state.player1.hand.cards.push(chisato);
    game.give_energy(40);
    game.play_to_stage(chisato, rabuka_engine::zones::MemberArea::Center);
    game.drain_choices_strict(&[], &[]);

    let energy_before = game.state.player1.energy_zone.active_count() as i32;
    game.state.player1.hand.cards.push(nine);
    game.play_to_stage(nine, rabuka_engine::zones::MemberArea::LeftSide);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        energy_before - game.state.player1.energy_zone.active_count() as i32,
        9,
        "cost 9 != 10: no reduction, full price paid"
    );
}

/// idx 174 negative arm (Anniversary2026 QA): the LiveStart
/// activation hits Liella! members only — a waited NON-Liella!
/// member stays waited.
#[test]
fn chisato_ab1_non_liella_member_not_activated() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let chisato = game.id("PL!SP-bp5-003-P");
    let liella = game.id("PL!SP-bp2-006-R\u{ff0b}"); // Kanon (Liella!)
    let non_liella = game.id("PL!-sd1-010-SD"); // μ's filler

    game.state.player1.stage.stage = [liella, chisato, non_liella];
    for m in [liella, chisato, non_liella] {
        game.state.mods.orientation_modifiers.insert(
            m,
            rabuka_engine::core::game_modifiers::CardOrientation::Wait,
        );
    }
    game.give_energy(3);
    game.state.player1.energy_zone.set_active_count(0);

    let live_card = game.id("PL!-sd1-019-SD");
    game.state.player1.hand.cards.push(live_card);
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(non_liella);
        game.state.player2.main_deck.cards.push(non_liella);
    }

    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live_card);
    game.advance_to_phase(rabuka_engine::game_state::Phase::FirstAttackerPerformance);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert_ne!(
        game.state.mods.orientation_modifiers.get(&liella).copied(),
        Some(rabuka_engine::core::game_modifiers::CardOrientation::Wait),
        "Liella! member activated by Chisato's LiveStart"
    );
    assert_eq!(
        game.state.mods.orientation_modifiers.get(&non_liella).copied(),
        Some(rabuka_engine::core::game_modifiers::CardOrientation::Wait),
        "non-Liella! member stays waited — the activation is group-scoped"
    );
}

/// idx 173 baton arm (Anniversary2026 QA, Q219's exact scenario):
/// a cost-10 Liella! member played VIA BATON TOUCH under the aura
/// still gets the −2: net payment = (10−2) − sent cost 2 = 6.
#[test]
fn chisato_baton_play_cost10_liella_discounted() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let chisato = game.id("PL!SP-bp5-003-R\u{ff0b}");
    let sent = game.id("PL!-sd1-002-SD"); // no-ability, cost 2
    let liella10 = game.id("PL!SP-bp2-006-R\u{ff0b}"); // Kanon, Liella! cost 10
    game.assert_card_identity(liella10, "PL!SP-bp2-006-R\u{ff0b}");
    assert_eq!(
        game.db.get_card(liella10).and_then(|c| c.cost),
        Some(10),
        "fixture: played member prints cost exactly 10"
    );
    assert_eq!(
        game.db.get_card(sent).and_then(|c| c.cost),
        Some(2),
        "fixture: sent member costs 2"
    );

    game.state.player1.hand.cards.push(chisato);
    game.give_energy(40);
    game.play_to_stage(chisato, rabuka_engine::zones::MemberArea::Center);
    game.drain_choices_strict(&[], &[]);
    game.add_to_stage(rabuka_engine::zones::MemberArea::LeftSide, sent);
    game.state.player1.hand.cards.push(liella10);

    let energy_before = game.state.player1.energy_zone.active_count() as i32;
    game.play_to_stage_baton(liella10, rabuka_engine::zones::MemberArea::LeftSide);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        energy_before - game.state.player1.energy_zone.active_count() as i32,
        6,
        "baton net with aura discount: (10-2) - 2 = 6 (Q219)"
    );
    assert_eq!(
        game.state.player1.stage.stage[0], liella10,
        "cost-10 Liella! baton-debuted at Left"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&sent),
        "sent member in waitroom"
    );
}

/// idx 173 group leg (Anniversary2026 QA): a NON-Liella! cost-10
/// member pays full price under the aura.
#[test]
fn chisato_non_liella_cost10_not_reduced() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let chisato = game.id("PL!SP-bp5-003-R\u{ff0b}");
    let muse10 = game.id("PL!-bp5-005-R"); // 星空凛 μ's, cost 10
    game.assert_card_identity(muse10, "PL!-bp5-005-R");
    assert_eq!(
        game.db.get_card(muse10).and_then(|c| c.cost),
        Some(10),
        "fixture: non-Liella! member prints cost exactly 10"
    );

    game.state.player1.hand.cards.push(chisato);
    game.give_energy(40);
    game.play_to_stage(chisato, rabuka_engine::zones::MemberArea::Center);
    game.drain_choices_strict(&[], &[]);

    let energy_before = game.state.player1.energy_zone.active_count() as i32;
    game.state.player1.hand.cards.push(muse10);
    game.play_to_stage(muse10, rabuka_engine::zones::MemberArea::RightSide);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        energy_before - game.state.player1.energy_zone.active_count() as i32,
        10,
        "cost 10 but NOT Liella!: full price, no reduction"
    );
}

/// idx 173 above-bound arm (Anniversary2026 QA): a Liella! member
/// printed ABOVE 10 (Keke cost 13) pays full price under the aura —
/// the equality is exact, not a cap.
#[test]
fn chisato_liella_cost13_not_reduced() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let chisato = game.id("PL!SP-bp5-003-R\u{ff0b}");
    let liella13 = game.id("PL!SP-bp5-002-R\u{ff0b}"); // 唐 可可, Liella! cost 13
    game.assert_card_identity(liella13, "PL!SP-bp5-002-R\u{ff0b}");
    assert_eq!(
        game.db.get_card(liella13).and_then(|c| c.cost),
        Some(13),
        "fixture: Liella! member prints cost 13"
    );

    game.state.player1.hand.cards.push(chisato);
    game.give_energy(40);
    game.play_to_stage(chisato, rabuka_engine::zones::MemberArea::Center);
    game.drain_choices_strict(&[], &[]);

    let energy_before = game.state.player1.energy_zone.active_count() as i32;
    game.state.player1.hand.cards.push(liella13);
    game.play_to_stage(liella13, rabuka_engine::zones::MemberArea::RightSide);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        energy_before - game.state.player1.energy_zone.active_count() as i32,
        13,
        "cost 13 > 10: no reduction (equality is exact)"
    );
}

/// idx 174 center gate (Anniversary2026 QA): Chisato on a SIDE
/// (【センター】 fails) — waited Liella! member and waited energy
/// both stay waited through a real LiveStart walk.
#[test]
fn chisato_ab1_off_center_activates_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let chisato = game.id("PL!SP-bp5-003-P");
    let liella = game.id("PL!SP-bp2-006-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD");

    // Chisato at LEFT — center gate fails.
    game.state.player1.stage.stage = [chisato, liella, filler];
    for m in [chisato, liella] {
        game.state.mods.orientation_modifiers.insert(
            m,
            rabuka_engine::core::game_modifiers::CardOrientation::Wait,
        );
    }
    game.give_energy(3);
    game.state.player1.energy_zone.set_active_count(0);

    let live_card = game.id("PL!-sd1-019-SD");
    game.state.player1.hand.cards.push(live_card);
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live_card);
    game.advance_to_phase(rabuka_engine::game_state::Phase::FirstAttackerPerformance);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert_eq!(
        game.state.mods.orientation_modifiers.get(&liella).copied(),
        Some(rabuka_engine::core::game_modifiers::CardOrientation::Wait),
        "off-center Chisato: Liella! member stays waited"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "off-center Chisato: energy stays waited"
    );
}
