/// @covers PL!N-pb1-004 trigger = 常時
use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

// ====================================================================
// PL!SP-pb1-008-R (若菜四季) — 登場 trigger: draw → select area → move → conditional swap
// ====================================================================
// Full text:
//   カードを1枚引く。その後、登場したエリアとは別の自分のエリア1つを選ぶ。
//   このメンバーをそのエリアに移動する。選んだエリアにメンバーがいる場合、
//   そのメンバーは、このメンバーがいたエリアに移動させる。
//
// Parsed structure (after 移動する dispatch rule fix):
//   sequential [
//     draw_card(1),
//     sequential [
//       select(area, count=1),
//       position_change(no dest),
//       position_change(destination="same_area", condition=card_count_condition)
//     ]
//   ]
//
// Parts:
//   - Trigger: 登場 (debut, auto-fires on play_to_stage)
//   - Step 1: draw 1 card from deck to hand
//   - Step 2a: area_select choice (excludes current position)
//   - Step 2b: position_change uses selected area as destination
//   - Step 2c: conditional position_change with same_area → no-op (swap already done)
// ====================================================================

/// Play 若菜四季 to Center, select empty Right → card moves to Right.
#[test]
fn wakana_008_debut_move_to_empty_area() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let wakana = game.id("PL!SP-pb1-008-R"); game.assert_card_identity(wakana, "PL!SP-pb1-008-R");
    let filler = game.id("PL!-sd1-010-SD");

    // Fill deck so draw works
    for _ in 0..3 {
        game.state.player1.main_deck.cards.push(filler);
    }
    let deck_before = game.state.player1.main_deck.cards.len();
    let hand_before = game.state.player1.hand.cards.len();

    game.add_to_hand(wakana);
    game.give_energy(15);
    game.state.player1.stage.stage = [-1, -1, -1];

    game.play_to_stage(wakana, MemberArea::Center);

    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 1,
        "Deck should have 1 fewer card after draw"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before + 1,
        "Should have drawn 1 card"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&wakana),
        "Wakana should not be in hand (played to stage)"
    );

    // Step 2a: area_select choice should appear
    let choice = game
        .state
        .ability_queue
        .is_waiting_for_choice()
        .cloned()
        .expect("Area select choice should be pending");
    // Verify it's a SelectTarget with area_select target
    match &choice {
        rabuka_engine::ability::types::Choice::SelectTarget {
            target, options, ..
        } => {
            assert_eq!(target, "area_select", "Choice target should be area_select");
            // Current position is Center(1), so options should exclude center
            if let Some(opts) = options {
                assert!(
                    !opts.contains(&"center".to_string()),
                    "Center should NOT be a valid option (current position)"
                );
                assert!(
                    opts.contains(&"left".to_string()),
                    "Left should be a valid option"
                );
                assert!(
                    opts.contains(&"right".to_string()),
                    "Right should be a valid option"
                );
            }
        }
        _ => panic!("Expected SelectTarget choice, got {:?}", choice),
    }

    // Select Right (index 2 among [left, right] → option 1 since we have 2 options)
    // Options are ["left", "right"], so option 1 = "right"
    game.select_option(1);

    // After position_change: wakana should be at Right, Center empty
    assert_eq!(
        game.state.player1.stage.stage[0], -1,
        "Left should be empty"
    );
    assert_eq!(
        game.state.player1.stage.stage[1], -1,
        "Center should be empty (wakana moved out)"
    );
    assert_eq!(
        game.state.player1.stage.stage[2], wakana,
        "Wakana should now be at Right"
    );

    // No further choice should be pending (same_area was a no-op)
    assert!(
        game.state.ability_queue.is_waiting_for_choice().is_none(),
        "No choice should remain after position change completes"
    );
}

/// Play 若菜四季 to Center where Right is occupied → swap occurs.
#[test]
fn wakana_008_debut_move_to_occupied_area() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let wakana = game.id("PL!SP-pb1-008-R"); game.assert_card_identity(wakana, "PL!SP-pb1-008-R");
    let occupant = game.id("PL!-sd1-010-SD");
    let filler = game.id("PL!-sd1-010-SD");

    for _ in 0..3 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.add_to_hand(wakana);
    game.give_energy(15);

    // Occupant at Right, Center empty for debut
    game.state.player1.stage.stage = [-1, -1, occupant];

    game.play_to_stage(wakana, MemberArea::Center);

    // Draw happened
    // Area select choice → pick Right
    assert!(
        game.has_pending_choice(),
        "Area select choice should appear"
    );

    // Options should exclude Center (current), include Left and Right
    // Options: ["left", "right"] → option 1 = "right"
    game.select_option(1);

    // After position_change (swap): occupant goes to Center, wakana goes to Right
    assert_eq!(
        game.state.player1.stage.stage[0], -1,
        "Left should be empty"
    );
    assert_eq!(
        game.state.player1.stage.stage[1], occupant,
        "Occupant should now be at Center (swapped)"
    );
    assert_eq!(
        game.state.player1.stage.stage[2], wakana,
        "Wakana should be at Right"
    );

    assert!(
        game.state.ability_queue.is_waiting_for_choice().is_none(),
        "No choice should remain"
    );
}

// ====================================================================
// PL!SP-bp2-008-R (若菜四季) — 起動 trigger: select area → move → conditional swap
// ====================================================================
// Text:
//   起動 ターン1回 E：このメンバーがいるエリアとは別の自分のエリア1つを選ぶ。
//   このメンバーをそのエリアに移動する。選んだエリアにメンバーがいる場合、
//   そのメンバーは、このメンバーがいたエリアに移動させる。
//
// Parts:
//   - Trigger: 起動 (activation, manual)
//   - Use limit: ターン1回 (once per turn)
//   - Cost: E (1 active energy)
//   - Effect: identical body to pb1-008-R (area select → position_change → same_area)
// ====================================================================

/// Activate bp2-008-R, pay cost, select empty area → move succeeds.
#[test]
fn wakana_bp2_008_activate_move_to_empty_area() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let wakana = game.id("PL!SP-bp2-008-R"); game.assert_card_identity(wakana, "PL!SP-bp2-008-R");
    let _filler = game.id("PL!-sd1-010-SD");

    // Deploy wakana to stage manually (no debut ability test here)
    game.state.player1.stage.stage = [wakana, -1, -1];
    game.give_energy(1);

    let energy_before = game.state.player1.energy_zone.active_count();

    // Activate ability
    game.activate_ability(wakana);

    // Cost is paid first (1 energy)
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        energy_before - 1,
        "1 energy should be consumed"
    );

    // Then area_select choice appears
    let choice = game
        .state
        .ability_queue
        .is_waiting_for_choice()
        .cloned()
        .expect("Area select choice should appear after cost payment");
    match &choice {
        rabuka_engine::ability::types::Choice::SelectTarget {
            target, options, ..
        } => {
            assert_eq!(target, "area_select", "Choice target should be area_select");
            // Current position is Left(0), so options should exclude left
            if let Some(opts) = options {
                assert!(
                    !opts.contains(&"left".to_string()),
                    "Left should NOT be a valid option (current position)"
                );
                assert!(
                    opts.contains(&"center".to_string()),
                    "Center should be valid"
                );
                assert!(opts.contains(&"right".to_string()), "Right should be valid");
            }
        }
        _ => panic!("Expected SelectTarget choice, got {:?}", choice),
    }

    // Select Center → wakana moves from Left to Center
    // Options: ["center", "right"] → option 0 = "center"
    game.select_option(0);

    assert_eq!(
        game.state.player1.stage.stage[0], -1,
        "Left should be empty after move"
    );
    assert_eq!(
        game.state.player1.stage.stage[1], wakana,
        "Wakana should be at Center"
    );
    assert_eq!(
        game.state.player1.stage.stage[2], -1,
        "Right should still be empty"
    );

    assert!(
        game.state.ability_queue.is_waiting_for_choice().is_none(),
        "No choice should remain"
    );
}

/// Activate bp2-008-R, swap with occupant at selected area.
#[test]
fn wakana_bp2_008_activate_move_to_occupied_area() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let wakana = game.id("PL!SP-bp2-008-R"); game.assert_card_identity(wakana, "PL!SP-bp2-008-R");
    let occupant = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [wakana, occupant, -1];
    game.give_energy(1);

    game.activate_ability(wakana);

    // Cost paid, area select appears
    assert!(
        game.has_pending_choice(),
        "Area select should appear after cost"
    );

    // Current position is Left(0), options: ["center", "right"]
    // Select Center → option 0 (occupied → triggers swap)
    game.select_option(0);

    // Swap: occupant→Left, wakana→Center
    assert_eq!(
        game.state.player1.stage.stage[0], occupant,
        "Occupant should be at Left (swapped)"
    );
    assert_eq!(
        game.state.player1.stage.stage[1], wakana,
        "Wakana should be at Center (swapped)"
    );
    assert_eq!(
        game.state.player1.stage.stage[2], -1,
        "Right should be empty"
    );

    assert!(
        game.state.ability_queue.is_waiting_for_choice().is_none(),
        "No choice should remain"
    );
}

/// Use limit: second activation in same turn is blocked.
#[test]
fn wakana_bp2_008_use_limit_blocks_second_activation() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let wakana = game.id("PL!SP-bp2-008-R"); game.assert_card_identity(wakana, "PL!SP-bp2-008-R");
    let _filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [wakana, -1, -1];
    game.give_energy(3);

    // First activation: succeeds
    game.activate_ability(wakana);
    // Pay cost, select Center
    assert!(
        game.has_pending_choice(),
        "Area select for first activation"
    );
    game.select_option(0); // Center
    assert!(
        game.state.player1.energy_zone.active_count() == 2,
        "1 energy spent, 2 remaining"
    );

    // Second activation: should fail due to use limit
    let result = game.try_activate_ability(wakana);
    assert!(result.is_err(), "Second activation should fail (use limit)");
}

// ====================================================================
// PL!SP-pb1-008-R (若菜四季) — ADDITIONAL EDGE CASE TESTS
// ====================================================================

fn setup_wakana_debut_game(deck_count: usize) -> (TestGame, i16, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let wakana = game.id("PL!SP-pb1-008-R"); game.assert_card_identity(wakana, "PL!SP-pb1-008-R");
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..deck_count {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.add_to_hand(wakana);
    game.give_energy(15);
    (game, wakana, filler)
}

/// Area_select choice is NOT a yes/no binary — it must be SelectTarget with
/// target="area_select", allow_skip=false, and valid area options.
#[test]
fn wakana_008_choice_is_select_target_not_yes_no() {
    let (mut game, wakana, _) = setup_wakana_debut_game(3);
    game.state.player1.stage.stage = [-1, -1, -1];
    game.play_to_stage(wakana, MemberArea::Center);

    let choice = game.get_pending_choice();
    match choice {
        rabuka_engine::ability::types::Choice::SelectTarget {
            target,
            allow_skip,
            options,
            ..
        } => {
            assert_eq!(target, "area_select", "Must be area_select, not yes/no");
            assert!(!allow_skip, "Area selection must NOT be skippable");
            if let Some(opts) = options {
                assert!(!opts.contains(&"center".to_string()), "Center excluded");
                assert!(opts.contains(&"left".to_string()), "Left is option");
                assert!(opts.contains(&"right".to_string()), "Right is option");
            }
        }
        _ => panic!("Choice must be SelectTarget(area_select), got {:?}", choice),
    }
}

/// Play to Center, move to empty Left.
#[test]
fn wakana_008_debut_center_to_empty_left() {
    let (mut game, wakana, _) = setup_wakana_debut_game(3);
    game.state.player1.stage.stage = [-1, -1, -1];
    game.play_to_stage(wakana, MemberArea::Center);
    game.select_option(0); // Left (index 0 in ["left", "right"])

    assert_eq!(game.state.player1.stage.stage[0], wakana, "Wakana at Left");
    assert_eq!(game.state.player1.stage.stage[1], -1, "Center empty");
    assert_eq!(game.state.player1.stage.stage[2], -1, "Right empty");
    assert!(!game.has_pending_choice(), "No remaining choice");
}

/// Play to Center, swap with occupant at Left.
#[test]
fn wakana_008_debut_center_swap_with_left_occupant() {
    let (mut game, wakana, filler) = setup_wakana_debut_game(3);
    game.state.player1.stage.stage = [filler, -1, -1];
    game.play_to_stage(wakana, MemberArea::Center);
    game.select_option(0); // Left

    assert_eq!(game.state.player1.stage.stage[0], wakana, "Wakana at Left");
    assert_eq!(
        game.state.player1.stage.stage[1], filler,
        "Filler swapped to Center"
    );
    assert_eq!(game.state.player1.stage.stage[2], -1, "Right empty");
}

/// Play to Left, move to empty Center.
#[test]
fn wakana_008_debut_left_to_empty_center() {
    let (mut game, wakana, _) = setup_wakana_debut_game(3);
    game.state.player1.stage.stage = [-1, -1, -1];
    game.play_to_stage(wakana, MemberArea::LeftSide);

    // Options should exclude Left, include Center and Right
    let choice = game.get_pending_choice();
    if let rabuka_engine::ability::types::Choice::SelectTarget {
        options: Some(opts),
        ..
    } = choice
    {
        assert!(!opts.contains(&"left".to_string()), "Left excluded");
        assert!(opts.contains(&"center".to_string()), "Center is option");
        assert!(opts.contains(&"right".to_string()), "Right is option");
    }
    game.select_option(0); // Center (index 0 in ["center", "right"])

    assert_eq!(game.state.player1.stage.stage[0], -1, "Left empty");
    assert_eq!(
        game.state.player1.stage.stage[1], wakana,
        "Wakana at Center"
    );
    assert_eq!(game.state.player1.stage.stage[2], -1, "Right empty");
}

/// Play to Left, swap with occupant at Center.
#[test]
fn wakana_008_debut_left_swap_with_center_occupant() {
    let (mut game, wakana, filler) = setup_wakana_debut_game(3);
    game.state.player1.stage.stage = [-1, filler, -1];
    game.play_to_stage(wakana, MemberArea::LeftSide);
    game.select_option(0); // Center (index 0 in ["center", "right"])

    assert_eq!(
        game.state.player1.stage.stage[0], filler,
        "Filler swapped to Left"
    );
    assert_eq!(
        game.state.player1.stage.stage[1], wakana,
        "Wakana at Center"
    );
    assert_eq!(game.state.player1.stage.stage[2], -1, "Right empty");
}

/// Play to Right, move to empty Center.
#[test]
fn wakana_008_debut_right_to_empty_center() {
    let (mut game, wakana, _) = setup_wakana_debut_game(3);
    game.state.player1.stage.stage = [-1, -1, -1];
    game.play_to_stage(wakana, MemberArea::RightSide);

    let choice = game.get_pending_choice();
    if let rabuka_engine::ability::types::Choice::SelectTarget {
        options: Some(opts),
        ..
    } = choice
    {
        assert!(!opts.contains(&"right".to_string()), "Right excluded");
        assert!(opts.contains(&"left".to_string()), "Left is option");
        assert!(opts.contains(&"center".to_string()), "Center is option");
    }
    // Options: ["left", "center"] → option 0 = "left"
    game.select_option(0); // Left

    assert_eq!(game.state.player1.stage.stage[0], wakana, "Wakana at Left");
    assert_eq!(game.state.player1.stage.stage[1], -1, "Center empty");
    assert_eq!(game.state.player1.stage.stage[2], -1, "Right empty");
}

/// Play to Right, swap with occupant at Center.
#[test]
fn wakana_008_debut_right_swap_with_center_occupant() {
    let (mut game, wakana, filler) = setup_wakana_debut_game(3);
    game.state.player1.stage.stage = [-1, filler, -1];
    game.play_to_stage(wakana, MemberArea::RightSide);
    game.select_option(1); // Center (index 1 in ["left", "center"])

    assert_eq!(game.state.player1.stage.stage[0], -1, "Left empty");
    assert_eq!(
        game.state.player1.stage.stage[1], wakana,
        "Wakana at Center"
    );
    assert_eq!(
        game.state.player1.stage.stage[2], filler,
        "Filler swapped to Right"
    );
}

/// Both other areas occupied → still must select one, swap occurs.
#[test]
fn wakana_008_debut_both_occupied_swap_either() {
    let (mut game, wakana, filler) = setup_wakana_debut_game(3);
    let occupant2 = game.id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [filler, -1, occupant2];
    game.play_to_stage(wakana, MemberArea::Center);

    // Both Left and Right are options (Center excluded)
    let choice = game.get_pending_choice();
    if let rabuka_engine::ability::types::Choice::SelectTarget {
        options: Some(opts),
        ..
    } = choice
    {
        assert!(opts.contains(&"left".to_string()), "Left is option");
        assert!(opts.contains(&"right".to_string()), "Right is option");
        assert_eq!(opts.len(), 2, "Exactly 2 options");
    }
    game.select_option(0); // Left → swap with filler

    assert_eq!(game.state.player1.stage.stage[0], wakana, "Wakana at Left");
    assert_eq!(
        game.state.player1.stage.stage[1], filler,
        "Filler at Center"
    );
    assert_eq!(
        game.state.player1.stage.stage[2], occupant2,
        "Occupant2 at Right"
    );
}

/// Draw when deck has exactly 1 card → draw succeeds, area change still happens.
#[test]
fn wakana_008_debut_draw_last_card_then_move() {
    let (mut game, wakana, filler) = setup_wakana_debut_game(1);
    game.state.player1.main_deck.cards.push(filler);
    let deck_before = game.state.player1.main_deck.cards.len();
    let hand_before = game.state.player1.hand.cards.len();

    game.state.player1.stage.stage = [-1, -1, -1];
    game.play_to_stage(wakana, MemberArea::Center);

    // play_to_stage removes Wakana from hand, debut draw adds 1 → net hand change = 0
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 1,
        "Last card drawn from deck"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "Hand size: -1 Wakana +1 draw = unchanged"
    );

    game.select_option(0); // Left
    assert_eq!(
        game.state.player1.stage.stage[0], wakana,
        "Wakana at Left after draw+move"
    );
}

/// Draw when deck is empty → draw is a no-op, area change still happens.
#[test]
fn wakana_008_debut_empty_deck_draw_noop_then_move() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let wakana = game.id("PL!SP-pb1-008-R"); game.assert_card_identity(wakana, "PL!SP-pb1-008-R");
    game.add_to_hand(wakana);
    game.give_energy(15);
    game.state.player1.main_deck.cards.clear();
    let hand_before = game.state.player1.hand.cards.len();

    game.state.player1.stage.stage = [-1, -1, -1];
    game.play_to_stage(wakana, MemberArea::Center);

    // Wakana removed from hand, empty deck draw adds nothing → hand = hand_before - 1
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before - 1,
        "Hand has 1 fewer card (Wakana played, empty deck draw adds nothing)"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        0,
        "Deck remains empty"
    );

    // Area change STILL happens even though draw did nothing
    game.select_option(0); // Left
    assert_eq!(
        game.state.player1.stage.stage[0], wakana,
        "Wakana at Left despite empty deck"
    );
}

/// Position change events are cleared after ability resolution, but
/// position_change_occurred_this_turn flag persists — verify it's set
/// after moving to an empty area.
#[test]
fn wakana_008_debut_position_change_flag_empty() {
    let (mut game, wakana, _) = setup_wakana_debut_game(3);
    game.state.player1.stage.stage = [-1, -1, -1];
    game.play_to_stage(wakana, MemberArea::Center);
    game.select_option(0); // Left (empty)

    assert!(
        game.state.position_change_occurred_this_turn,
        "position_change_occurred_this_turn should be true after move to empty"
    );
}

/// position_change_occurred_this_turn is set after a swap.
#[test]
fn wakana_008_debut_position_change_flag_swap() {
    let (mut game, wakana, filler) = setup_wakana_debut_game(3);
    game.state.player1.stage.stage = [-1, -1, filler];
    game.play_to_stage(wakana, MemberArea::Center);
    game.select_option(1); // Right (occupied)

    assert!(
        game.state.position_change_occurred_this_turn,
        "position_change_occurred_this_turn should be true after swap"
    );
}

// ====================================================================
// PL!SP-bp2-008-R (若菜四季) — 起動 ADDITIONAL EDGE CASE TESTS
// ====================================================================

/// Activate from Left, select empty Right.
#[test]
fn wakana_bp2_008_activate_left_to_empty_right() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let wakana = game.id("PL!SP-bp2-008-R"); game.assert_card_identity(wakana, "PL!SP-bp2-008-R");
    game.state.player1.stage.stage = [wakana, -1, -1];
    game.give_energy(1);
    game.activate_ability(wakana);

    // Options: ["center", "right"] → option 1 = "right"
    game.select_option(1);

    assert_eq!(game.state.player1.stage.stage[0], -1, "Left empty");
    assert_eq!(game.state.player1.stage.stage[1], -1, "Center empty");
    assert_eq!(game.state.player1.stage.stage[2], wakana, "Wakana at Right");
}

/// Activate from Center, select empty Left.
#[test]
fn wakana_bp2_008_activate_center_to_empty_left() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let wakana = game.id("PL!SP-bp2-008-R"); game.assert_card_identity(wakana, "PL!SP-bp2-008-R");
    game.state.player1.stage.stage = [-1, wakana, -1];
    game.give_energy(1);
    game.activate_ability(wakana);

    // Options: ["left", "right"] → option 0 = "left"
    game.select_option(0);

    assert_eq!(game.state.player1.stage.stage[0], wakana, "Wakana at Left");
    assert_eq!(game.state.player1.stage.stage[1], -1, "Center empty");
    assert_eq!(game.state.player1.stage.stage[2], -1, "Right empty");
}

/// Activate from Right, swap with occupant at Center.
#[test]
fn wakana_bp2_008_activate_right_swap_with_center() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let wakana = game.id("PL!SP-bp2-008-R"); game.assert_card_identity(wakana, "PL!SP-bp2-008-R");
    let occupant = game.id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [-1, occupant, wakana];
    game.give_energy(1);
    game.activate_ability(wakana);

    // Options: ["left", "center"] (Right is current, excluded)
    game.select_option(1); // Center

    assert_eq!(game.state.player1.stage.stage[0], -1, "Left empty");
    assert_eq!(
        game.state.player1.stage.stage[1], wakana,
        "Wakana at Center"
    );
    assert_eq!(
        game.state.player1.stage.stage[2], occupant,
        "Occupant swapped to Right"
    );
}

/// Activate choice is SelectTarget(area_select), not yes/no.
#[test]
fn wakana_bp2_008_choice_is_select_target() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let wakana = game.id("PL!SP-bp2-008-R"); game.assert_card_identity(wakana, "PL!SP-bp2-008-R");
    game.state.player1.stage.stage = [wakana, -1, -1];
    game.give_energy(1);
    game.activate_ability(wakana);

    let choice = game.get_pending_choice();
    match choice {
        rabuka_engine::ability::types::Choice::SelectTarget {
            target, allow_skip, ..
        } => {
            assert_eq!(target, "area_select", "Must be area_select, not yes/no");
            assert!(
                !allow_skip,
                "Area selection must NOT be skippable for activation ability"
            );
        }
        _ => panic!("Choice must be SelectTarget(area_select), got {:?}", choice),
    }
}

/// With 0 active energy, the mandatory cost (E = 1 active energy) can't be
/// paid — per rules 9.6.2.3 the activation is rejected outright (rules-correct
/// gating), no energy is consumed and no area select appears.
#[test]
fn wakana_bp2_008_no_energy_skips_effect() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let wakana = game.id("PL!SP-bp2-008-R"); game.assert_card_identity(wakana, "PL!SP-bp2-008-R");
    game.state.player1.stage.stage = [wakana, -1, -1];
    // No energy given
    let err = game.try_activate_ability(wakana).unwrap_err();
    assert!(
        err.contains("cost") || err.contains("energy"),
        "expected affordability rejection, got: {}",
        err
    );
    // Energy stays 0 (nothing to consume)
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "No energy consumed"
    );
    // No area select appears — the ability never started
    assert!(
        !game.has_pending_choice(),
        "With 0 energy, cost can't be paid so effect is skipped entirely"
    );
}

/// Activate from Center, swap: position_change_occurred_this_turn is set.
#[test]
fn wakana_bp2_008_position_change_flag_swap() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let wakana = game.id("PL!SP-bp2-008-R"); game.assert_card_identity(wakana, "PL!SP-bp2-008-R");
    let occupant = game.id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [-1, wakana, occupant];
    game.give_energy(1);
    game.activate_ability(wakana);
    game.select_option(1); // Right (occupied)

    assert!(
        game.state.position_change_occurred_this_turn,
        "Flag set after activation position change swap"
    );
}


