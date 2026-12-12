//! Nico (PL!-pb1-018-R) block split out of
//! `real_card_phase_walkthrough_and_ability_suite_test.rs` (T6): both-target
//! appear-from-discard flows. Assertions unchanged; no duplicated helpers
//! needed (this block drives via play_to_stage/pass directly).
use crate::helpers::*;

// ====================================================================
//  矢澤にこ (PL!-pb1-018-R) — both-target, appear from discard
// ====================================================================
// 登場: 自分と相手はそれぞれ、自分の控え室からコスト2以下のメンバーカードを
//   1枚、メンバーのいないエリアにウェイト状態で登場させる。
//   （この効果で登場したメンバーのいるエリアには、このターンにメンバーは
//   登場できない。）
// ====================================================================

#[test]
fn nico_q168_both_appear_from_discard() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let nico = game.id("PL!-pb1-018-R");
    let cheap_p1 = game.id("PL!SP-sd1-019-SD");
    let cheap_p2 = game.id("PL!SP-sd1-020-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.hand.cards.push(nico);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.waitroom.cards.push(cheap_p1);
    game.state.player2.waitroom.cards.push(cheap_p2);
    game.give_energy(7);
    game.state.player1.stage.stage[0] = -1;

    // Play Nico → both-target debut triggers.
    // Each player has exactly 1 eligible card in discard → Exact path (no SelectCard).
    // P1 stage: [nico, -, -] → 2 empty slots → MoveCardsPosition prompt (SelectPosition).
    game.play_to_stage(nico, rabuka_engine::zones::MemberArea::LeftSide);

    // P1 gets position choice for their own member — choice_player_id stays None (self)
    assert_eq!(
        game.pending_choice_type(),
        Some("SelectPosition".to_string()),
        "P1 should get position choice"
    );
    assert_eq!(
        game.state
            .ability_queue
            .current_entry()
            .and_then(|e| e.choice_player_id.as_deref()),
        Some("p1"),
        "P1's own position choice should have choice_player_id=p1"
    );
    game.select_option(1); // center

    // Opponent's effect runs inside finalize_choice, creating P2's MoveCardsPosition
    assert_eq!(
        game.pending_choice_type(),
        Some("SelectPosition".to_string()),
        "P2 should get position choice"
    );
    assert_eq!(
        game.state
            .ability_queue
            .current_entry()
            .and_then(|e| e.choice_player_id.as_deref()),
        Some("p2"),
        "P2's position choice should have choice_player_id=p2"
    );
    game.select_option(2); // right

    assert!(
        !game.has_pending_choice(),
        "No more pending choices after both players resolve"
    );

    // P1: Nico at left, cheap_p1 at center
    assert_eq!(game.state.player1.stage.stage[0], nico, "Nico at left");
    assert_eq!(
        game.state.player1.stage.stage[1], cheap_p1,
        "P1's cheap member at center"
    );
    assert_eq!(game.state.player1.stage.stage[2], -1, "P1 right empty");

    // P2: cheap_p2 at right
    assert_eq!(game.state.player2.stage.stage[0], -1, "P2 left empty");
    assert_eq!(game.state.player2.stage.stage[1], -1, "P2 center empty");
    assert_eq!(
        game.state.player2.stage.stage[2], cheap_p2,
        "P2's cheap member at right"
    );

    // Both in wait state
    assert_eq!(
        game.state.mods.get_orientation_modifier(cheap_p1),
        Some("wait"),
        "P1's member wait state"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(cheap_p2),
        Some("wait"),
        "P2's member wait state"
    );

    // Cards removed from discard, NOT in hand
    assert!(
        !game.state.player1.waitroom.cards.contains(&cheap_p1),
        "P1's card removed from discard"
    );
    assert!(
        !game.state.player2.waitroom.cards.contains(&cheap_p2),
        "P2's card removed from discard"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&cheap_p1),
        "P1's card NOT in hand"
    );
    assert!(
        !game.state.player2.hand.cards.contains(&cheap_p2),
        "P2's card NOT in hand"
    );
}

#[test]
fn nico_q168_no_suitable_card_skips() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let nico = game.id("PL!-pb1-018-R");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.hand.cards.push(nico);
    game.state.player1.hand.cards.push(filler);
    game.give_energy(7);
    game.state.player1.stage.stage[0] = -1;
    game.play_to_stage(nico, rabuka_engine::zones::MemberArea::LeftSide);

    // Q168: No suitable card in either discard → skip gracefully
    assert!(
        !game.has_pending_choice(),
        "No pending choice when both sides have no valid cards"
    );
    // Only Nico on stage
    assert_eq!(game.state.player1.stage.stage[0], nico, "Nico at left");
    assert_eq!(game.state.player1.stage.stage[1], -1, "center empty");
    assert_eq!(game.state.player1.stage.stage[2], -1, "right empty");
    assert_eq!(
        game.state
            .player1
            .stage
            .stage
            .iter()
            .filter(|&&id| id != -1)
            .count(),
        1,
        "Exactly 1 member (Nico) on P1 stage"
    );
    assert_eq!(
        game.state
            .player2
            .stage
            .stage
            .iter()
            .filter(|&&id| id != -1)
            .count(),
        0,
        "No members on P2 stage"
    );
}

// ── Sync path: P1 has no matching cards → opponent gets choice ────

#[test]
fn nico_sync_path_opponent_gets_choice_when_self_has_none() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let nico = game.id("PL!-pb1-018-R");
    let cheap_a = game.id("PL!SP-sd1-019-SD");
    let cheap_b = game.id("PL!SP-sd1-020-SD");
    let filler = game.id("PL!-sd1-010-SD");

    // P1 has NO matching cards in discard (only filler)
    game.state.player1.hand.cards.push(nico);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.waitroom.cards.push(filler);
    // P2 has 2 eligible cards → should get SelectCard prompt
    game.state.player2.waitroom.cards.push(cheap_a);
    game.state.player2.waitroom.cards.push(cheap_b);

    game.give_energy(7);
    game.state.player1.stage.stage[0] = -1;
    game.play_to_stage(nico, rabuka_engine::zones::MemberArea::LeftSide);

    // P1 has 0 matching cards → no choice created for self
    // Sync path: opponent effect runs directly (handle_both_targets sync path)
    // Before the fix, spawn_context.target stayed "self" → choice went to P1.
    // After the fix, spawn_context.target = "opponent" → choice goes to P2.
    assert_eq!(
        game.pending_choice_type(),
        Some("SelectCard".to_string()),
        "P2 gets SelectCard prompt (P1 had no valid cards)"
    );
    assert_eq!(
        game.state
            .ability_queue
            .current_entry()
            .and_then(|e| e.choice_player_id.as_deref()),
        Some("p2"),
        "P2's SelectCard should have choice_player_id=p2 (sync path)"
    );

    // Verify the selection shows P2's discard cards, not P1's
    let actions = rabuka_engine::game_setup::generate_possible_actions(&game.state);
    let select_actions: Vec<_> = actions
        .iter()
        .filter(|a| a.action_type == rabuka_engine::game_setup::ActionType::ChoiceSelect)
        .collect();
    assert_eq!(
        select_actions.len(),
        2,
        "P2 should see 2 selectable cards from their discard"
    );

    game.select_indices(&[0]); // P2 selects cheap_a

    // P2 then gets position choice for placing on their stage
    assert_eq!(
        game.pending_choice_type(),
        Some("SelectPosition".to_string()),
        "P2 gets position choice after selecting card"
    );
    assert_eq!(
        game.state
            .ability_queue
            .current_entry()
            .and_then(|e| e.choice_player_id.as_deref()),
        Some("p2"),
        "P2's position choice should have choice_player_id=p2"
    );
    game.select_option(0); // P2: left

    assert!(!game.has_pending_choice(), "No more prompts");

    // P1 stage unchanged: Nico at left
    assert_eq!(game.state.player1.stage.stage[0], nico);
    assert_eq!(game.state.player1.stage.stage[1], -1);
    assert_eq!(game.state.player1.stage.stage[2], -1);

    // P2's card on stage
    assert!(game.state.player2.stage.stage.contains(&cheap_a));
    assert_eq!(
        game.state.mods.get_orientation_modifier(cheap_a),
        Some("wait")
    );

    // cheap_b still in P2 discard (was not selected)
    assert!(game.state.player2.waitroom.cards.contains(&cheap_b));
}

// ── Q170: Turn player's debut resolves first ───────────────────────

#[test]
fn nico_q170_turn_player_appears_first() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let nico = game.id("PL!-pb1-018-R");
    let cheap_p1 = game.id("PL!SP-sd1-019-SD");
    let cheap_p2 = game.id("PL!SP-sd1-020-SD");

    game.state.player1.hand.cards.push(nico);
    game.state.player1.hand.cards.push(cheap_p1);
    game.state.player1.waitroom.cards.push(cheap_p1);
    game.state.player2.waitroom.cards.push(cheap_p2);
    game.give_energy(7);
    game.state.player1.stage.stage[0] = -1;
    game.play_to_stage(nico, rabuka_engine::zones::MemberArea::LeftSide);

    // P1 resolves first (turn player) → MoveCardsPosition prompt
    assert_eq!(
        game.pending_choice_type(),
        Some("SelectPosition".to_string()),
        "P1 gets position choice first"
    );
    game.select_option(1); // P1: center

    // Opponent resolves immediately after P1's choice
    assert_eq!(
        game.pending_choice_type(),
        Some("SelectPosition".to_string()),
        "P2 gets position choice after P1"
    );
    assert_eq!(
        game.state
            .ability_queue
            .current_entry()
            .and_then(|e| e.choice_player_id.as_deref()),
        Some("p2"),
        "P2's position choice should have choice_player_id=p2"
    );
    game.select_option(2); // P2: right

    assert!(!game.has_pending_choice(), "No remaining prompts");

    // P1: Nico left, cheap_p1 center
    assert_eq!(game.state.player1.stage.stage[0], nico);
    assert_eq!(game.state.player1.stage.stage[1], cheap_p1);
    // P2: cheap_p2 right
    assert_eq!(game.state.player2.stage.stage[2], cheap_p2);

    assert_eq!(
        game.state.mods.get_orientation_modifier(cheap_p1),
        Some("wait")
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(cheap_p2),
        Some("wait")
    );
}

// ── Q181: Area freed when appeared card leaves → new card can appear ──

#[test]
fn nico_q181_area_freed_after_card_leaves() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let nico = game.id("PL!-pb1-018-R");
    let cheap = game.id("PL!SP-sd1-019-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.hand.cards.push(nico);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.waitroom.cards.push(cheap);
    // P2 gets a different cheap card
    let cheap_p2 = game.id("PL!SP-sd1-020-SD");
    game.state.player2.waitroom.cards.push(cheap_p2);

    game.give_energy(7);
    game.state.player1.stage.stage[0] = -1;

    // Play Nico — ability triggers: both players appear a member
    game.play_to_stage(nico, rabuka_engine::zones::MemberArea::LeftSide);

    // Both have 1 card in discard → Exact path → MoveCardsPosition prompts
    assert_eq!(
        game.pending_choice_type(),
        Some("SelectPosition".to_string()),
        "P1 position choice"
    );
    assert_eq!(
        game.state
            .ability_queue
            .current_entry()
            .and_then(|e| e.choice_player_id.as_deref()),
        Some("p1"),
        "P1's position choice should have choice_player_id=p1"
    );
    game.select_option(1); // P1: center
    assert_eq!(
        game.pending_choice_type(),
        Some("SelectPosition".to_string()),
        "P2 position choice"
    );
    assert_eq!(
        game.state
            .ability_queue
            .current_entry()
            .and_then(|e| e.choice_player_id.as_deref()),
        Some("p2"),
        "P2's position choice should have choice_player_id=p2"
    );
    game.select_option(2); // P2: right

    assert!(!game.has_pending_choice(), "No more prompts");

    // Cheap member is at center
    assert_eq!(game.state.player1.stage.stage[1], cheap);
    assert_eq!(
        game.state.mods.get_orientation_modifier(cheap),
        Some("wait")
    );

    // Remove the appeared member
    game.state.player1.stage.stage[1] = -1;
    game.state.player1.waitroom.cards.push(cheap);

    // Q181: The area is now free
    assert_eq!(game.state.player1.stage.stage[1], -1, "Area freed");
    assert!(
        game.state.player1.waitroom.cards.contains(&cheap),
        "Removed card back in waitroom"
    );

    let replacement = game.new_id("PL!SP-sd1-019-SD");
    game.state.player1.hand.cards.push(replacement);
    game.give_energy(10);
    game.play_to_stage(replacement, rabuka_engine::zones::MemberArea::Center);
    assert_eq!(game.state.player1.stage.stage[1], replacement);
}

// ── Empty area restriction: only appears on empty areas ────────────

#[test]
fn nico_requires_empty_area() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let nico = game.id("PL!-pb1-018-R");
    let cheap = game.id("PL!SP-sd1-019-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.hand.cards.push(nico);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.waitroom.cards.push(cheap);
    game.state.player2.waitroom.cards.push(cheap);

    // Stage [filler, -, filler] → play Nico to center → [filler, nico, filler]
    let filler_copy2 = game.new_id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [filler, -1, filler_copy2];
    game.give_energy(7);
    game.play_to_stage(nico, rabuka_engine::zones::MemberArea::Center);

    assert_eq!(
        game.pending_choice_type(),
        Some("SelectPosition".to_string()),
        "P2 gets position choice (P1 had no room)"
    );
    assert_eq!(
        game.state
            .ability_queue
            .current_entry()
            .and_then(|e| e.choice_player_id.as_deref()),
        Some("p2"),
        "P2's position choice should have choice_player_id=p2"
    );
    game.select_option(2); // P2: right

    assert!(!game.has_pending_choice(), "No more prompts");

    // P1 stage unchanged [filler, nico, filler_copy2] — two distinct filler
    // instances, so the board is one that can actually occur.
    assert_eq!(
        game.state.player1.stage.stage,
        [filler, nico, filler_copy2],
        "P1 stage full, no extra card appeared"
    );
    // P1's card returned to discard
    assert!(
        game.state.player1.waitroom.cards.contains(&cheap),
        "P1's card back in discard (no room on stage)"
    );
    // P2's card appeared on stage
    assert_eq!(
        game.state.player2.stage.stage[2], cheap,
        "P2's card on right"
    );
}


