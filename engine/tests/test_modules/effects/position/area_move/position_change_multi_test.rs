/// Tests for position_change/formation_change with multiple_targets=true (それぞれ) pattern.
///
/// Card: PL!HS-bp2-006-R/P (藤島 慈) ab#0
/// 登場: 自分のステージにいるメンバーを、それぞれ好きなエリアに移動させてもよい。
///   action: position_change, multiple_targets: true, optional: true
/// Cost: 15, Blade: 4
use crate::helpers::*;

/// 藤島 慈 PL!HS-bp2-006-R (登場 それぞれポジションチェンジ).
/// The card number is one letter from PL!HS-pb1-006-R (安養寺姫芽, a different
/// card with a completely different ability), so every use pins the print.
fn chii_id(game: &mut TestGame) -> i16 {
    let id = game.id("PL!HS-bp2-006-R");
    game.assert_card_identity(id, "PL!HS-bp2-006-R");
    id
}

/// 安養寺姫芽 PL!HS-pb1-006-R (ライブ開始時 グループ指定のポジションチェンジ).
/// Sibling-transposition guard against 藤島 慈 above.
fn himeno_id(game: &mut TestGame) -> i16 {
    let id = game.id("PL!HS-pb1-006-R");
    game.assert_card_identity(id, "PL!HS-pb1-006-R");
    id
}

/// 3 members on stage (2 existing + 慈), 3 sequential choices, all moved.
#[test]
fn position_change_three_members_all_move() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let chii = chii_id(&mut game);
    let a = game.new_id("PL!-sd1-013-SD");
    let b = game.new_id("PL!-sd1-013-SD");

    game.state.player1.stage.stage = [a, b, -1];
    game.state.player1.hand.cards.push(chii);
    game.give_energy(15);

    game.play_to_stage(chii, rabuka_engine::zones::MemberArea::RightSide);

    // All 3 positions occupied → 3 sequential choices, each with
    // reduced options as zones are claimed (formation change).
    assert!(game.has_pending_choice(), "First choice");
    let actions = game.generated_actions();
    assert_eq!(actions.len(), 3, "First: all 3 zones available");
    game.select_generated(1); // a → Center

    assert!(game.has_pending_choice(), "Second choice");
    let actions = game.generated_actions();
    assert_eq!(actions.len(), 2, "Second: 2 zones remain after first pick");
    game.select_generated(1); // → Right

    assert!(game.has_pending_choice(), "Third choice");
    let actions = game.generated_actions();
    assert_eq!(actions.len(), 1, "Third: last remaining zone");
    game.select_generated(0); // → Left

    assert!(!game.has_pending_choice());
    assert_ne!(game.state.player1.stage.stage[0], -1);
    assert_ne!(game.state.player1.stage.stage[1], -1);
    assert_ne!(game.state.player1.stage.stage[2], -1);
}

/// 3 members (2 existing + 慈), 3 choices.
#[test]
fn position_change_two_members() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let chii = chii_id(&mut game);
    let a = game.new_id("PL!-sd1-013-SD");
    let b = game.new_id("PL!-sd1-013-SD");

    game.state.player1.stage.stage = [a, b, -1];
    game.state.player1.hand.cards.push(chii);
    game.give_energy(15);

    game.play_to_stage(chii, rabuka_engine::zones::MemberArea::RightSide);

    assert!(game.has_pending_choice(), "First choice");
    game.select_option(0);
    assert!(game.has_pending_choice(), "Second choice");
    // Collision rule: later members see only unclaimed areas.
    let opts = pending_target_options(&game);
    assert!(opts.len() < 3 && !opts.is_empty(), "claimed areas excluded");
    game.select_option(opts.len() as i16 - 1);
    assert!(game.has_pending_choice(), "Third choice");
    let opts = pending_target_options(&game);
    assert_eq!(opts.len(), 1, "only one area remains for the last member");
    game.select_option(0);

    assert!(!game.has_pending_choice());
    assert_ne!(game.state.player1.stage.stage[0], -1);
    assert_ne!(game.state.player1.stage.stage[1], -1);
    assert_ne!(game.state.player1.stage.stage[2], -1);
}

/// 2 members (1 existing + ち), 2 choices.
#[test]
fn position_change_one_member() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let chii = chii_id(&mut game);
    let a = game.new_id("PL!-sd1-013-SD");

    game.state.player1.stage.stage = [a, -1, -1];
    game.state.player1.hand.cards.push(chii);
    game.give_energy(15);

    game.play_to_stage(chii, rabuka_engine::zones::MemberArea::RightSide);

    // 2 members on stage → 2 sequential choices
    assert!(game.has_pending_choice(), "First choice");
    game.select_option(1); // move first card to Center

    assert!(game.has_pending_choice(), "Second choice");
    game.select_option(2); // move second card to Right

    assert!(!game.has_pending_choice());
}


/// The decline path, on a SECOND card — the blast-radius question, now answered.
///
/// `live_start_subunit_threshold_formation_test` showed that declining the optional
/// フォーメーションチェンジ DESTROYED the stage: both members gone from every zone while
/// `cards_moved_this_turn` recorded them as moved. It was the only decline path in the tree,
/// so the fault's reach was unmeasured — the open question was whether it lived in that
/// card's parse or in the shared `position_change` executor.
///
/// It was the executor: `build_choice_result` turned a decline on a `position|destination`
/// prompt into the string `"0"`, which the position handler reads as `"left"`, so declining
/// selected an area. Nothing card-specific was involved.
///
/// 嵐 千砂都 `PL!SP-pb2-014-P＋` is one of the three genuinely OPTIONAL whole-stage formation
/// changes (`PL!SP-bb4-027-L`, this one, `PL!SP-pb2-050-L`) and is driven by a plain 登場,
/// so it needs none of the live-start machinery. `PL!SP-sd2-001-SD2` 澁谷かのん is a
/// `sequential` whose formation change is ALSO optional (its parse carries
/// `optional: true` on the nested leg, and 「…フォーメーションチェンジしてもよい」
/// says so); its decline is pinned by `kanono_formation_change_can_be_declined`.
///
/// This started as a `println!` probe against a typo'd id (`PL!SP-sd1-001-SD2`, which does not
/// exist — the helper asserts the card HAS the ability and would have failed immediately). It
/// is an assertion test now: a diagnostic that only prints cannot fail, so it would have kept
/// passing while the defect lived.
#[test]
fn declining_the_formation_change_on_a_second_card_is_a_complete_no_op() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let chisa = game.id("PL!SP-pb2-014-P＋");
    let kinoko = game.id("PL!SP-PR-008-PR"); // 桜小路きな子, also 5yncri5e!
    game.assert_card_identity(chisa, "PL!SP-pb2-014-P＋");
    game.assert_card_identity(kinoko, "PL!SP-PR-008-PR");

    // The gate is 「自分のステージにいるメンバーが『5yncri5e!』のみの場合」 — ALL members must
    // be 5yncri5e!, so the partner is one too and nothing else is on stage.
    game.state.player1.stage.stage = [kinoko, -1, -1];
    let deck_before = game.state.player1.main_deck.cards.len();
    game.give_energy(20);

    game.add_to_hand(chisa);
    game.play_to_stage(chisa, rabuka_engine::zones::MemberArea::Center);
    // Her DEBUT legitimately places her in the centre; it is the formation change that must
    // not move anything. So the reference board is the post-debut one, not the pre-debut one.
    let after_debut = game.state.player1.stage.stage;
    assert_eq!(
        after_debut,
        [kinoko, chisa, -1],
        "precondition: the debut itself places her in the centre; only the formation change \
         is in question"
    );
    assert!(
        game.has_pending_choice(),
        "precondition: all stage members are 5yncri5e!, so her OPTIONAL フォーメーション\
         チェンジ must be offered"
    );

    let declined = game.decline_all_remaining();
    assert!(
        declined.iter().any(|k| *k == "SelectTarget"),
        "precondition: what was declined must be a destination prompt, otherwise this never \
         reached the formation change (declined {declined:?})"
    );
    assert!(
        !game.has_pending_choice(),
        "declining must end the ability, not park a prompt"
    );

    assert_eq!(
        game.state.player1.stage.stage, after_debut,
        "declining 「フォーメーションチェンジしてもよい」 must leave every member exactly where \
         the debut put it. Before the fix this dropped members out of the stage into no zone \
         while logging them as moved, because an empty answer became the string \"0\" and the \
         position handler reads \"0\" as \"left\"."
    );
    assert!(
        game.state.cards_moved_this_turn.is_empty(),
        "and nothing may be recorded as having moved, got {:?}",
        game.state.cards_moved_this_turn
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before,
        "the deck is untouched — a vanished member went nowhere"
    );
    assert!(
        game.state.player1.hand.cards.is_empty() && game.state.player1.waitroom.cards.is_empty(),
        "no member may be relocated as a side effect of declining"
    );
}

/// Play 慈 alone on empty stage → only 1 member → 1 choice.
/// Options should show left, center, right (empty slots are valid destinations).
/// This test has NO group_names filter, so empty slots are valid.
#[test]
fn position_change_no_other_members() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let chii = chii_id(&mut game);

    game.state.player1.stage.stage = [-1, -1, -1];
    game.state.player1.hand.cards.push(chii);
    game.give_energy(15);

    game.play_to_stage(chii, rabuka_engine::zones::MemberArea::Center);

    assert!(game.has_pending_choice(), "Choice for 慈");
    // chii is the only member at center. All 3 positions are valid destinations
    // (empty slots included). Source card's position (center) is not excluded
    // when exclude_self=false.
    let actions = game.generated_actions();
    assert_eq!(
        actions.len(),
        3,
        "Should show 3 position options (left, center, right)"
    );
    // Verify the stage areas of all 3 options
    assert_eq!(
        actions[0]
            .parameters
            .as_ref()
            .unwrap()
            .stage_area
            .as_deref(),
        Some("left")
    );
    assert_eq!(
        actions[1]
            .parameters
            .as_ref()
            .unwrap()
            .stage_area
            .as_deref(),
        Some("center")
    );
    assert_eq!(
        actions[2]
            .parameters
            .as_ref()
            .unwrap()
            .stage_area
            .as_deref(),
        Some("right")
    );
    game.select_generated(0); // move to Left

    assert!(!game.has_pending_choice());
    assert_eq!(game.state.player1.stage.stage[0], chii);
}

/// Swap between first and second processed cards.
#[test]
fn position_change_with_swap() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let chii = chii_id(&mut game);
    let a = game.new_id("PL!-sd1-013-SD");
    let b = game.new_id("PL!-sd1-013-SD");

    game.state.player1.stage.stage = [a, b, -1];
    game.state.player1.hand.cards.push(chii);
    game.give_energy(15);

    game.play_to_stage(chii, rabuka_engine::zones::MemberArea::RightSide);

    assert!(
        game.has_pending_choice(),
        "First: move a (L) → Right, swaps chii to Left"
    );
    let actions = game.generated_actions();
    assert_eq!(actions.len(), 3, "First: all 3 zones available");
    game.select_generated(2); // Move to Right

    assert!(game.has_pending_choice(), "Second choice");
    let actions = game.generated_actions();
    assert_eq!(actions.len(), 2, "Second: 2 zones remain after first pick");
    game.select_generated(0); // Move to Left

    assert!(game.has_pending_choice(), "Third choice");
    let actions = game.generated_actions();
    assert_eq!(actions.len(), 1, "Third: last remaining zone");
    game.select_generated(0); // Move to Center

    assert!(!game.has_pending_choice());
    assert_ne!(game.state.player1.stage.stage[0], -1);
    assert_ne!(game.state.player1.stage.stage[1], -1);
    assert_ne!(game.state.player1.stage.stage[2], -1);
}

/// 3 members, resolve all choices (test verifies ability completes without crash).
#[test]
fn position_change_skip_optional() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let chii = chii_id(&mut game);
    let a = game.new_id("PL!-sd1-013-SD");
    let b = game.new_id("PL!-sd1-013-SD");

    game.state.player1.stage.stage = [a, b, -1];
    game.state.player1.hand.cards.push(chii);
    game.give_energy(15);

    game.play_to_stage(chii, rabuka_engine::zones::MemberArea::RightSide);

    assert!(game.has_pending_choice(), "First choice");
    game.select_option(0);
    assert!(game.has_pending_choice(), "Second choice");
    let opts = pending_target_options(&game);
    assert!(opts.len() < 3 && !opts.is_empty(), "claimed areas excluded");
    game.select_option(opts.len() as i16 - 1);
    assert!(game.has_pending_choice(), "Third choice");
    let opts = pending_target_options(&game);
    assert_eq!(opts.len(), 1, "last member: single remaining area");
    game.select_option(0);

    assert!(!game.has_pending_choice());
    assert_ne!(game.state.player1.stage.stage[0], -1);
    assert_ne!(game.state.player1.stage.stage[1], -1);
    assert_ne!(game.state.player1.stage.stage[2], -1);
}

/// Filter destinations by group_names and exclude_self.
///
/// Card: PL!HS-pb1-006-R (安養寺姫芽) ab#0
/// ライブ開始時: 自分のステージにいる他の『みらくらぱーく！』のメンバーがいるエリアに
/// ポジションチェンジしてもよい。そうした場合、ライブ終了時まで、heart01+bladeを得る。
///   action: sequential [ position_change(group_names=[みらくらぱーく！], exclude_self, optional),
///                         gain_resource(blade, conditional) ]
#[test]
fn position_change_filters_by_group_names() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let himeno = himeno_id(&mut game);
    let member_same = game.id("PL!HS-sd1-014-SD"); // みらくらぱーく！ member
    let member_other = game.id("PL!-sd1-010-SD"); // non-group filler

    // Place members on stage
    game.state.player1.stage.stage = [member_other, member_same, -1];

    // Put himeno in hand and play to stage
    game.state.player1.hand.cards.push(himeno);
    game.give_energy(11);
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.play_to_stage(himeno, rabuka_engine::zones::MemberArea::RightSide);

    // Play himeno to RightSide — debut/live trigger will fire later.
    // Advance to live start to trigger the ability
    game.pass(); // Main -> Active
    game.pass(); // Active -> Energy
    game.pass(); // Energy -> Draw
    game.pass(); // Draw -> Main
    game.pass(); // Main -> LiveCardSetFirstAttacker

    // Set a live card so live starts
    game.state
        .player1
        .live_card_zone
        .cards
        .push(game.id("PL!-sd1-010-SD"));
    game.pass(); // LiveCardSetP1 -> LiveCardSetSecondAttacker
    game.state
        .player2
        .live_card_zone
        .cards
        .push(game.id("PL!-sd1-010-SD"));
    game.pass(); // LiveCardSetP2 -> FirstAttackerPerformance

    // The live start trigger fires and the sequential effect starts.
    // First sub-action: position_change with group_names=[みらくらぱーく！], exclude_self=true
    // Only Center (member_same) should be offered — Left (member_other) should NOT.
    assert!(
        game.has_pending_choice(),
        "position_change destination prompt expected"
    );
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "expected SelectTarget (position|destination)"
    );

    // The position change should only offer the Center area (みらくらぱーく！ member)
    // We'll check by looking at the generated actions
    let actions = rabuka_engine::game_setup::generate_possible_actions(&game.state);
    let position_actions: Vec<_> = actions
        .iter()
        .filter(|a| a.action_type == rabuka_engine::game_setup::ActionType::ChoicePosition)
        .collect();

    // Should have exactly 1 position option (Center, the only valid destination)
    // Left slot has member_other (non-group) → excluded. Right slot was where
    // himeno played but exclude_self excludes her own position. Center has
    // member_same (みらくらぱーく！) → valid. Empty slots are excluded here
    // because this is a single position change (not multiple_targets).
    assert_eq!(
        position_actions.len(),
        1,
        "Only Center (みらくらぱーく！ member) should be offered as destination"
    );
    if let Some(ref params) = position_actions[0].parameters {
        assert_eq!(
            params.stage_area.as_deref(),
            Some("center"),
            "Only Center should be a valid position change destination"
        );
    }
}

/// Filter by group_names with exclude_self: own position should be excluded.
#[test]
fn position_change_group_names_excludes_self() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let himeno = himeno_id(&mut game);
    let member_same_a = game.id("PL!HS-sd1-014-SD"); // みらくらぱーく！ member (cost 9)
    let member_same_b = game.id("PL!HS-sd1-006-SD"); // みらくらぱーく！ member (cost 15)

    // Place a みらくらぱーく！ member on stage
    game.state.player1.stage.stage = [member_same_a, -1, -1];

    // Put himeno in hand and play to stage — himeno is also みらくらぱーく！
    game.state.player1.hand.cards.push(himeno);
    game.give_energy(11);
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.play_to_stage(himeno, rabuka_engine::zones::MemberArea::Center);

    // Add another みらくらぱーく！ member on stage
    game.state.player1.stage.stage[2] = member_same_b;

    // Now stage has: [member_same_a, himeno, member_same_b]
    // If himeno activates position_change with group_names=[みらくらぱーく！], exclude_self=true,
    // only Left and Right should be offered (not Center, which is himeno's own position).

    // Advance to live start
    game.pass(); // Main -> Active
    game.pass(); // Active -> Energy
    game.pass(); // Energy -> Draw
    game.pass(); // Draw -> Main
    game.pass(); // Main -> LiveCardSetFirstAttacker

    game.state
        .player1
        .live_card_zone
        .cards
        .push(game.id("PL!-sd1-010-SD"));
    game.pass(); // LiveCardSetP1 -> LiveCardSetSecondAttacker
    game.state
        .player2
        .live_card_zone
        .cards
        .push(game.id("PL!-sd1-010-SD"));
    game.pass(); // LiveCardSetP2 -> FirstAttackerPerformance
    game.drain_auto_ability_choices();

    let actions = rabuka_engine::game_setup::generate_possible_actions(&game.state);
    let position_actions: Vec<_> = actions
        .iter()
        .filter(|a| a.action_type == rabuka_engine::game_setup::ActionType::ChoicePosition)
        .collect();

    // Should have 2 position options (Left and Right, excluding Center=self)
    assert_eq!(
        position_actions.len(),
        2,
        "Left and Right should be offered, Center (self) should be excluded"
    );
    // Verify specific position labels
    let offered: Vec<&str> = position_actions
        .iter()
        .filter_map(|a| a.parameters.as_ref()?.stage_area.as_deref())
        .collect();
    assert!(offered.contains(&"left"), "Left should be offered");
    assert!(offered.contains(&"right"), "Right should be offered");
    assert!(
        !offered.contains(&"center"),
        "Center (self) should be excluded"
    );
}

/// No matching group members → position change should be skipped silently.
#[test]
fn position_change_skip_when_no_valid_destinations() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let himeno = himeno_id(&mut game);
    let member_other = game.id("PL!-sd1-010-SD"); // non-group filler

    // Stage has only non-group members
    game.state.player1.stage.stage = [member_other, -1, -1];

    // Put himeno in hand and play to stage
    game.state.player1.hand.cards.push(himeno);
    game.give_energy(11);
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.play_to_stage(himeno, rabuka_engine::zones::MemberArea::RightSide);

    // Advance to live start
    game.pass(); // Main -> Active
    game.pass(); // Active -> Energy
    game.pass(); // Energy -> Draw
    game.pass(); // Draw -> Main
    game.pass(); // Main -> LiveCardSetFirstAttacker

    game.state
        .player1
        .live_card_zone
        .cards
        .push(game.id("PL!-sd1-010-SD"));
    game.pass(); // LiveCardSetP1 -> LiveCardSetSecondAttacker
    game.state
        .player2
        .live_card_zone
        .cards
        .push(game.id("PL!-sd1-010-SD"));
    game.pass(); // LiveCardSetP2 -> FirstAttackerPerformance

    // No valid destinations → position change should be skipped silently.
    // This is the expected behavior for single position changes (no multiple_targets):
    // empty slots are excluded because the effect says "move to ANOTHER member's
    // area", not "move to any area". Left has non-group → excluded, Center is
    // empty → excluded (non-formation change), Right is self → excluded.
    // Total=0 valid destinations → no choice presented.
    let actions = rabuka_engine::game_setup::generate_possible_actions(&game.state);
    let position_actions: Vec<_> = actions
        .iter()
        .filter(|a| a.action_type == rabuka_engine::game_setup::ActionType::ChoicePosition)
        .collect();

    assert_eq!(
        position_actions.len(),
        0,
        "No position choice should appear when no valid group member destinations exist"
    );
}

/// Verify card movement tracking.
#[test]
fn position_change_tracks_card_movement() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let chii = chii_id(&mut game);
    let a = game.new_id("PL!-sd1-013-SD");
    let b = game.new_id("PL!-sd1-013-SD");

    game.state.player1.stage.stage = [a, b, -1];
    game.state.player1.hand.cards.push(chii);
    game.give_energy(15);

    game.play_to_stage(chii, rabuka_engine::zones::MemberArea::RightSide);

    assert!(game.has_pending_choice());
    let actions = game.generated_actions();
    assert_eq!(actions.len(), 3, "First: all 3 zones available");
    game.select_generated(1); // a → Center

    assert!(game.has_pending_choice());
    let actions = game.generated_actions();
    assert_eq!(actions.len(), 2, "Second: 2 zones remain");
    game.select_generated(0); // → Left

    assert!(game.has_pending_choice());
    let actions = game.generated_actions();
    assert_eq!(actions.len(), 1, "Third: last remaining zone");
    game.select_generated(0); // → Right

    let moved = &game.state.cards_moved_this_turn;
    assert!(!moved.is_empty(), "At least one card should have moved");
}

fn game_state_ref(
    game: &mut crate::helpers::TestGame,
) -> &mut rabuka_engine::game_state::GameState {
    &mut game.state
}

fn pending_target_options(game: &crate::helpers::TestGame) -> Vec<String> {
    match game.get_pending_choice() {
        rabuka_engine::ability::types::Choice::SelectTarget { options, .. } => {
            options.as_ref().map(|o| o.to_vec()).unwrap_or_default()
        }
        _ => Vec::new(),
    }
}


