//! Tail of `double_baton_touch_draw_deploy_q193_q194_test.rs` (T6 split):
//! web-server string-parsing action path + explicit double-baton paths.
//! Assertions unchanged; advance/drain helpers duplicated from that file.
use crate::helpers::*;
use rabuka_engine::game_setup::ActionType;
use rabuka_engine::turn::TurnEngine;
use rabuka_engine::zones::MemberArea;

fn advance_to_turn2(game: &mut TestGame) {
    for _ in 0..7 {
        game.pass();
    }
}

/// Drain the double-baton prompts: the `double_baton_touch` area-pair choice
/// and the later deployment/draw picks. Dispatch on the Choice variant so an
/// unexpected prompt fails instead of being swallowed by a blind `[0]` drain.
fn drain_baton_prompts(game: &mut TestGame) {
    let mut guard = 0;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        guard += 1;
        assert!(guard < 10, "drain_baton_prompts: runaway prompt");
        match choice {
            rabuka_engine::ability::types::Choice::SelectTarget { .. }
            | rabuka_engine::ability::types::Choice::SelectCard { .. }
            | rabuka_engine::ability::types::Choice::SelectAutoAbility { .. } => {
                game.select_indices(&[0]);
            }
            other => panic!("unexpected prompt in double-baton test: {other:?}"),
        }
    }
}

/// Helper that mimics the web server's action type parsing path.
/// This is the exact code path the button click goes through:
///   1. UI sends action_type as a string (e.g. "play_member_to_stage")
///   2. Web server parses it via FromStr
///   3. If parsing fails, defaults to Pass (skips turn)
///   4. Otherwise executes the action
fn execute_action_via_string_parsing(
    game: &mut TestGame,
    action_type_str: &str,
    card_id: Option<i16>,
    card_indices: Option<Vec<usize>>,
    stage_area: Option<MemberArea>,
    use_baton_touch: Option<bool>,
) -> Result<(), String> {
    // Same parsing logic as web_server.rs execute_action handler
    let action_type = action_type_str
        .parse::<ActionType>()
        .unwrap_or(ActionType::Pass);
    TurnEngine::execute_main_phase_action(
        &mut game.state,
        &action_type,
        card_id,
        card_indices.map(|v| v.into()),
        stage_area,
        use_baton_touch,
    )
}

/// Verify the string-parsing path works for the correct snake_case format
/// that the fixed button now sends.
#[test]
fn sumire_action_type_string_parsing_play_member_to_stage() {
    let parsed: Result<ActionType, String> = "play_member_to_stage".parse();
    assert_eq!(
        parsed.expect("snake_case should parse"),
        ActionType::PlayMemberToStage
    );

    let parsed: Result<ActionType, String> = "PlayMemberToStage".parse();
    assert!(parsed.is_err(), "PascalCase should fail to parse");

    // This is what the web server does on parse failure — defaults to Pass
    let fallback = "PlayMemberToStage"
        .parse::<ActionType>()
        .unwrap_or(ActionType::Pass);
    assert_eq!(
        fallback,
        ActionType::Pass,
        "Failed parse falls back to Pass → turn skips"
    );
}

/// Full integration test that exercises the button path end-to-end:
/// the action_type string goes through the same parsing logic as the web server.
#[test]
fn sumire_double_baton_integration_via_string_path() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let sumire = game.id("PL!SP-bp4-004-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD");
    let liella1 = game.id("PL!SP-bp1-004-R");
    let liella2 = game.id("PL!SP-bp1-005-R");

    game.state.player1.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards.push(sumire);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.stage.stage = [liella1, liella2, -1];
    game.give_energy(20);

    advance_to_turn2(&mut game);

    // This is what the fixed double baton button sends:
    // action_type = "play_member_to_stage" (snake_case)
    // card_indices = [0, 1] (replace left & center)
    // stage_area = "center" (place Sumire in center)
    // use_baton_touch = true
    execute_action_via_string_parsing(
        &mut game,
        "play_member_to_stage",
        Some(sumire),
        Some(vec![0, 1]),
        Some(MemberArea::Center),
        Some(true),
    )
    .expect("double baton via string-parsed action_type should succeed");

    drain_baton_prompts(&mut game);

    assert_eq!(
        game.state.baton_touch_count_p1, 2,
        "2 baton touches via button integration path"
    );
    assert_eq!(
        game.state.player1.stage.stage[1], sumire,
        "Sumire occupies Center"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        3,
        "Hand: filler + 2 draws from ab#1"
    );

    // Both occupied areas should have their cards tracked as deployed this turn
    let on_stage = game.state.player1.stage.stage;
    assert!(
        game.state.player1.deployed_this_turn.contains(&on_stage[0]),
        "LeftSide card should be in deployed_this_turn"
    );
    assert!(
        game.state.player1.deployed_this_turn.contains(&on_stage[1]),
        "Center card (Sumire) should be in deployed_this_turn"
    );
}

/// Explicit double baton via card_indices parameter (UI double-baton button path).
#[test]
fn sumire_explicit_double_baton_via_card_indices() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let sumire = game.id("PL!SP-bp4-004-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD");
    let liella1 = game.id("PL!SP-bp1-004-R");
    let liella2 = game.id("PL!SP-bp1-005-R");

    game.state.player1.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards.push(sumire);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.stage.stage = [liella1, liella2, -1];
    game.give_energy(20);

    let energy_before = game.state.player1.energy_zone.active_count();
    advance_to_turn2(&mut game);

    TurnEngine::execute_main_phase_action(
        &mut game.state,
        &ActionType::PlayMemberToStage,
        Some(sumire),
        Some(vec![0, 1].into()),
        Some(MemberArea::Center),
        Some(true),
    )
    .expect("explicit double baton via card_indices");

    drain_baton_prompts(&mut game);

    assert_eq!(game.state.baton_touch_count_p1, 2, "2 baton touches");
    assert_eq!(
        game.state.baton_touch_arriving_card_id,
        Some(sumire),
        "baton_touch_arriving_card_id set"
    );

    let on_stage = game.state.player1.stage.stage;
    assert_eq!(
        on_stage[0], liella2,
        "Left has deployed liella2 (cost 2 <= 4)"
    );
    assert_eq!(on_stage[1], sumire, "Center has Sumire");
    assert_eq!(on_stage[2], -1, "Right empty");

    assert!(
        game.state.player1.waitroom.cards.contains(&liella1),
        "liella1 in waitroom (cost 15 > 4)"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&liella2),
        "liella2 deployed back to stage"
    );

    assert_eq!(
        game.state.player1.hand.cards.len(),
        3,
        "Hand: filler + 2 draws"
    );

    let expected_cost = 5u32;
    let energy_after = game.state.player1.energy_zone.active_count();
    assert_eq!(
        energy_after,
        energy_before.saturating_sub(expected_cost as u8),
        "Energy: paid {}, remaining {}",
        expected_cost,
        energy_after
    );

    // Both occupied areas should have their cards tracked as deployed this turn
    let on_stage = game.state.player1.stage.stage;
    assert!(
        game.state.player1.deployed_this_turn.contains(&on_stage[0]),
        "Left card (deployed liella2) should be in deployed_this_turn"
    );
    assert!(
        game.state.player1.deployed_this_turn.contains(&on_stage[1]),
        "Center card (Sumire) should be in deployed_this_turn"
    );
}

/// Explicit double baton to non-Center position should NOT trigger ab#1.
#[test]
fn sumire_explicit_double_baton_to_left_no_debut() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let sumire = game.id("PL!SP-bp4-004-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD");
    let liella1 = game.id("PL!SP-bp1-004-R");
    let liella2 = game.id("PL!SP-bp1-005-R");

    game.state.player1.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards.push(sumire);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.stage.stage = [liella1, liella2, -1];
    game.give_energy(20);

    let energy_before = game.state.player1.energy_zone.active_count();
    advance_to_turn2(&mut game);

    TurnEngine::execute_main_phase_action(
        &mut game.state,
        &ActionType::PlayMemberToStage,
        Some(sumire),
        Some(vec![0, 1].into()),
        Some(MemberArea::LeftSide),
        Some(true),
    )
    .expect("explicit double baton to Left");

    drain_baton_prompts(&mut game);

    assert_eq!(game.state.baton_touch_count_p1, 2, "2 baton touches");

    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "No draw: center required"
    );

    let expected_cost = 5u32;
    let energy_after = game.state.player1.energy_zone.active_count();
    assert_eq!(
        energy_after,
        energy_before.saturating_sub(expected_cost as u8),
        "Energy: paid {}, remaining {}",
        expected_cost,
        energy_after
    );

    assert_eq!(game.state.player1.stage.stage[0], sumire, "Sumire at Left");
    assert_eq!(game.state.player1.stage.stage[1], -1, "Center empty");
    assert_eq!(game.state.player1.stage.stage[2], -1, "Right empty");

    // Only Sumire was deployed this turn (Center is empty, no card to lock)
    assert!(
        game.state.player1.deployed_this_turn.contains(&sumire),
        "Sumire should be in deployed_this_turn"
    );
    assert_eq!(
        game.state.player1.deployed_this_turn.len(),
        1,
        "Only Sumire deployed this turn"
    );
}

/// Pins the STANDALONE double-baton choice path: `execute_play_baton_touch`
/// with count>1 emits a `double_baton_touch` SelectTarget whose answer is the
/// option text ("left,center" etc.), handled by
/// `handle_double_baton_touch`. Asserts:
/// - both chosen members go to the waitroom,
/// - exactly 2 baton touches are recorded (matching phases.rs's canonical
///   double-baton path),
/// - the un-chosen member stays on stage,
/// - the choice round-trip works through resume_with_choice (the option-text
///   encoding in build_choice_result).
#[test]
fn sumire_double_baton_choice_path_records_two_touches() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let sumire = game.id("PL!SP-bp4-004-R\u{ff0b}");
    let bystander = game.id("PL!-sd1-010-SD");
    let liella1 = game.id("PL!SP-bp1-004-R");
    let liella2 = game.id("PL!SP-bp1-005-R");

    // Stage [bystander, liella1, liella2]; choosing "left,center" (option 0)
    // must remove the first two and leave the bystander... rather, leave
    // RIGHT (liella2) untouched.
    game.state.player1.stage.stage = [bystander, liella1, liella2];

    // Trigger Sumire ab#0 (常時: play_baton_touch count=2) through the ability
    // queue, mirroring helpers::fire_trigger but for the 常時 label.
    let ability_id = {
        let card = db.get_card(sumire).unwrap();
        let ab = card.resolved_abilities().next().unwrap();
        format!("{}_{}", card.card_no, ab.full_text)
    };
    let card_no = db.get_card(sumire).unwrap().card_no.to_string();
    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_ability(
        ability_id,
        rabuka_engine::core::types::AbilityTrigger::Constant,
        pid.clone(),
        Some(card_no),
        Some(sumire),
        None,
        None,
    );
    game.state.activating_card = Some(sumire);
    game.state.process_pending_auto_abilities(&pid);

    assert!(
        game.has_pending_choice(),
        "double_baton_touch choice should be pending, got: {:?}",
        game.pending_choice_summary()
    );

    // Answer with option 0 = "left,center".
    game.select_option(0);

    assert_eq!(
        game.state.baton_touch_count_p1, 2,
        "double baton via choice path records 2 baton touches"
    );
    let stage = game.state.player1.stage.stage;
    assert_eq!(stage[2], liella2, "unchosen Right member stays on stage");
    let waitroom = &game.state.player1.waitroom.cards;
    assert!(
        waitroom.contains(&bystander) && waitroom.contains(&liella1),
        "both chosen members moved to waitroom; waitroom={:?}",
        waitroom
    );
}
