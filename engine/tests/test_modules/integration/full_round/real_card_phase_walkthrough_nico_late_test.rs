//! Tail of `real_card_phase_walkthrough_nico_test.rs` (T6 split): cost-filter,
//! Q169 area occupancy, prompt-path placements (direct + full-stage), placed
//! cards' debut firing. Assertions unchanged; no helper duplication needed.
use crate::helpers::*;

// ── Cost filter: only cost ≤2 cards should appear in the choice prompt ──

#[test]
fn nico_cost_filter_only_shows_eligible() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let nico = game.id("PL!-pb1-018-R");
    let cheap = game.id("PL!SP-sd1-019-SD"); // cost 2
    let expensive = game.id("PL!-sd1-014-SD"); // cost 9

    game.state.player1.hand.cards.push(nico);
    game.state.player1.hand.cards.push(cheap);
    // Both cost-2 and cost-9 in P1 discard; filter only allows cheap (cost ≤2)
    game.state.player1.waitroom.cards.push(cheap);
    game.state.player1.waitroom.cards.push(expensive);
    // P2 has 1 eligible card
    game.state.player2.waitroom.cards.push(cheap);

    game.give_energy(7);
    game.state.player1.stage.stage[0] = -1;
    game.play_to_stage(nico, rabuka_engine::zones::MemberArea::LeftSide);

    // Only 1 card in P1 discard passes cost ≤2 → Exact → MoveCardsPosition
    // P2 also has 1 card → Exact → MoveCardsPosition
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
        "P1's own position choice should have choice_player_id=p1"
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

    // Cheap card on P1 stage, expensive NOT on P1 stage
    assert_eq!(
        game.state.player1.stage.stage[1], cheap,
        "Cost-2 card on P1 center"
    );
    assert!(
        !game.state.player1.stage.stage.contains(&expensive),
        "Cost-9 card NOT on stage"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(cheap),
        Some("wait")
    );

    // P2's card also in wait state
    assert_eq!(
        game.state.mods.get_orientation_modifier(
            *game
                .state
                .player2
                .stage
                .stage
                .iter()
                .find(|&&id| id != -1)
                .unwrap()
        ),
        Some("wait"),
        "P2's card wait state"
    );

    // Expensive card still in discard
    assert!(
        game.state.player1.waitroom.cards.contains(&expensive),
        "Cost-9 card should remain in discard (was never selectable)"
    );
}

// ── Q169: Appeared card occupies area (natural stage slot restriction) ──

#[test]
fn nico_q169_appeared_card_occupies_area() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let nico = game.id("PL!-pb1-018-R");
    let cheap = game.id("PL!SP-sd1-019-SD");
    let cheap_p2 = game.id("PL!SP-sd1-020-SD");

    game.state.player1.hand.cards.push(nico);
    game.state.player1.hand.cards.push(cheap);
    game.state.player1.waitroom.cards.push(cheap);
    game.state.player2.waitroom.cards.push(cheap_p2);
    game.give_energy(7);
    game.state.player1.stage.stage[0] = -1;
    game.play_to_stage(nico, rabuka_engine::zones::MemberArea::LeftSide);

    // Both-target: each has 1 card → Exact → MoveCardsPosition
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
        "P1's own position choice should have choice_player_id=p1"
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

    // Cheap card occupies a stage slot
    assert!(
        game.state.player1.stage.stage.contains(&cheap),
        "Cheap card on P1 stage"
    );
    assert_eq!(
        game.state.player1.stage.stage[1], cheap,
        "P1 center = cheap"
    );
    // Area is not empty (stage slot rule prevents second card there)
    assert_ne!(game.state.player1.stage.stage[1], -1, "Area occupied");
    // Wait state
    assert_eq!(
        game.state.mods.get_orientation_modifier(cheap),
        Some("wait")
    );
}

// ── Prompt path: 2+ eligible cards in discard → SelectCard prompt ──

#[test]
fn nico_prompt_path_two_eligible_in_discard() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let nico = game.id("PL!-pb1-018-R");
    let cheap_a = game.id("PL!SP-sd1-019-SD"); // cost 2, member
    let cheap_b = game.id("PL!SP-sd1-020-SD"); // cost 2, member
    let filler = game.id("PL!-sd1-010-SD");

    // P1 has 2 eligible cards in discard → should create a SelectCard prompt
    game.state.player1.hand.cards.push(nico);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.waitroom.cards.push(cheap_a);
    game.state.player1.waitroom.cards.push(cheap_b);
    // P2 has 1 eligible card → Exact
    game.state.player2.waitroom.cards.push(cheap_a);

    game.give_energy(7);
    game.state.player1.stage.stage[0] = -1;
    game.play_to_stage(nico, rabuka_engine::zones::MemberArea::LeftSide);

    // P1: 2 eligible cards in discard → SelectCard prompt
    assert_eq!(
        game.pending_choice_type(),
        Some("SelectCard".to_string()),
        "P1 gets SelectCard prompt (2 eligible in discard)"
    );
    assert_eq!(
        game.state
            .ability_queue
            .current_entry()
            .and_then(|e| e.choice_player_id.as_deref()),
        Some("p1"),
        "P1's SelectCard should have choice_player_id=p1"
    );
    game.select_indices(&[0]); // select cheap_a

    // P1's card needs a position choice (multiple empty slots)
    assert_eq!(
        game.pending_choice_type(),
        Some("SelectPosition".to_string()),
        "P1 gets SelectPosition for card from discard (multiple empty slots)"
    );
    game.select_option(1); // P1: center

    // Then P2's effect runs with MoveCardsPosition (P2 has 1 card → exact → position)
    assert_eq!(
        game.pending_choice_type(),
        Some("SelectPosition".to_string()),
        "P2 gets their position choice"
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

    // P1: cheap_a placed at center
    assert_eq!(
        game.state.player1.stage.stage[1], cheap_a,
        "P1 selected card placed at center"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(cheap_a),
        Some("wait")
    );
    // cheap_b still in discard (was not selected)
    assert!(
        game.state.player1.waitroom.cards.contains(&cheap_b),
        "cheap_b remains in discard"
    );

    // P2: their card appeared
    assert!(
        game.state.player2.stage.stage.contains(&cheap_a),
        "P2's card on stage"
    );

    // No cards in hand
    assert!(
        !game.state.player1.hand.cards.contains(&cheap_a),
        "P1's selected card NOT in hand"
    );
    assert!(
        !game.state.player2.hand.cards.contains(&cheap_a),
        "P2's card NOT in hand"
    );

    // Both cards placed are in wait state
    assert_eq!(
        game.state.mods.get_orientation_modifier(cheap_a),
        Some("wait"),
        "P1's card wait state"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(
            *game
                .state
                .player2
                .stage
                .stage
                .iter()
                .find(|&&id| id != -1)
                .unwrap()
        ),
        Some("wait"),
        "P2's card wait state"
    );
}

// ── Both players have 2+ eligible cards → both get SelectCard prompts ──

#[test]
fn nico_both_players_two_eligible_cards() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let nico = game.id("PL!-pb1-018-R");
    let cheap_p1a = game.id("PL!SP-sd1-019-SD");
    let cheap_p1b = game.id("PL!SP-sd1-020-SD");
    let cheap_p2a = game.id("PL!-sd1-002-SD");
    let cheap_p2b = game.id("PL!-sd1-005-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.hand.cards.push(nico);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.waitroom.cards.push(cheap_p1a);
    game.state.player1.waitroom.cards.push(cheap_p1b);
    game.state.player2.waitroom.cards.push(cheap_p2a);
    game.state.player2.waitroom.cards.push(cheap_p2b);

    game.give_energy(7);
    game.state.player1.stage.stage[0] = -1;
    game.play_to_stage(nico, rabuka_engine::zones::MemberArea::LeftSide);

    // P1 has 2 eligible cards → SelectCard prompt
    assert_eq!(
        game.pending_choice_type(),
        Some("SelectCard".to_string()),
        "P1 gets SelectCard prompt"
    );
    assert_eq!(
        game.state
            .ability_queue
            .current_entry()
            .and_then(|e| e.choice_player_id.as_deref()),
        Some("p1"),
        "P1's SelectCard should have choice_player_id=p1"
    );
    game.select_indices(&[0]);

    // P1 position choice
    assert_eq!(
        game.pending_choice_type(),
        Some("SelectPosition".to_string()),
        "P1 gets SelectPosition"
    );
    assert_eq!(
        game.state
            .ability_queue
            .current_entry()
            .and_then(|e| e.choice_player_id.as_deref()),
        Some("p1"),
        "P1's SelectPosition should have choice_player_id=p1"
    );
    game.select_option(1);

    // P2 has 2 eligible cards → SelectCard prompt (must be routed to P2)
    assert_eq!(
        game.pending_choice_type(),
        Some("SelectCard".to_string()),
        "P2 gets SelectCard prompt"
    );
    assert_eq!(
        game.state
            .ability_queue
            .current_entry()
            .and_then(|e| e.choice_player_id.as_deref()),
        Some("p2"),
        "P2's SelectCard should have choice_player_id=p2"
    );
    game.select_indices(&[0]);

    // P2 position choice
    assert_eq!(
        game.pending_choice_type(),
        Some("SelectPosition".to_string()),
        "P2 gets SelectPosition"
    );
    assert_eq!(
        game.state
            .ability_queue
            .current_entry()
            .and_then(|e| e.choice_player_id.as_deref()),
        Some("p2"),
        "P2's SelectPosition should have choice_player_id=p2"
    );
    game.select_option(2);

    assert!(!game.has_pending_choice(), "No more prompts");

    // Verify final board state
    assert_eq!(game.state.player1.stage.stage[0], nico, "Nico at left");
    assert_eq!(
        game.state.player1.stage.stage[1], cheap_p1a,
        "P1 selected card at center"
    );
    assert_eq!(game.state.player1.stage.stage[2], -1, "P1 right empty");
    assert_eq!(game.state.player2.stage.stage[0], -1, "P2 left empty");
    assert_eq!(game.state.player2.stage.stage[1], -1, "P2 center empty");
    assert_eq!(
        game.state.player2.stage.stage[2], cheap_p2a,
        "P2 selected card at right"
    );

    // Both in wait state
    assert_eq!(
        game.state.mods.get_orientation_modifier(cheap_p1a),
        Some("wait"),
        "P1 card wait"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(cheap_p2a),
        Some("wait"),
        "P2 card wait"
    );
}

// ── Prompt path + direct placement: 2+ eligible cards, 1 empty slot ──
// Ensures wait state is preserved when cards are placed directly
// (no position-choice to re-apply wait after clear_all_for_card).

#[test]
fn nico_prompt_path_direct_placement_wait_state() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let nico = game.id("PL!-pb1-018-R");
    let cheap_a = game.id("PL!SP-sd1-019-SD"); // cost 2, member
    let cheap_b = game.id("PL!SP-sd1-020-SD"); // cost 2, member
    let filler = game.id("PL!-sd1-010-SD");

    // P1 has 2 eligible cards in discard → SelectCard prompt
    game.state.player1.hand.cards.push(nico);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.waitroom.cards.push(cheap_a);
    game.state.player1.waitroom.cards.push(cheap_b);
    // P2 has 1 eligible card → Exact
    game.state.player2.waitroom.cards.push(cheap_b);

    game.give_energy(7);
    // P1 stage: [nico, filler, -] → only 1 empty slot (right) → direct placement
    // First play Nico to center
    let filler_copy2 = game.new_id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [filler, -1, filler_copy2];
    // Deliberate overlap: this play targets an occupied slot (see the guard in
    // TestGame::play_to_stage). Kept as-is so the behaviour under test is
    // unchanged; the explicit variant keeps the swap from being silent.
    game.play_to_stage_baton(nico, rabuka_engine::zones::MemberArea::Center);
    // Now [filler, nico, filler] — full — then play_to_stage makes [filler, nico, -]
    // Actually, let's set up properly before playing Nico:
    // Reset: fresh game for precise setup
    let db2 = load_real_database();
    let mut game2 = TestGame::new(db2);
    let nico2 = game2.id("PL!-pb1-018-R");
    let cheap_a2 = game2.id("PL!SP-sd1-019-SD");
    let cheap_b2 = game2.id("PL!SP-sd1-020-SD");

    game2.state.player1.hand.cards.push(nico2);
    game2.state.player1.waitroom.cards.push(cheap_a2);
    game2.state.player1.waitroom.cards.push(cheap_b2);
    game2.state.player2.waitroom.cards.push(cheap_b2);
    game2.give_energy(7);
    // Stage: [filler, filler, -] → 1 empty slot (right) for P1's own card
    let filler2 = game2.id("PL!-sd1-010-SD");
    let filler2_copy2 = game2.new_id("PL!-sd1-010-SD");
    game2.state.player1.stage.stage = [filler2, filler2_copy2, -1];
    game2.play_to_stage_baton(nico2, rabuka_engine::zones::MemberArea::Center);
    // After playing Nico: [filler2, nico2, -] → 1 empty slot for the effect

    // P1: 2 eligible cards in discard → SelectCard prompt
    assert_eq!(
        game2.pending_choice_type(),
        Some("SelectCard".to_string()),
        "P1 gets SelectCard prompt (2 eligible in discard)"
    );
    assert_eq!(
        game2
            .state
            .ability_queue
            .current_entry()
            .and_then(|e| e.choice_player_id.as_deref()),
        Some("p1"),
        "P1's SelectCard should have choice_player_id=p1"
    );
    game2.select_indices(&[0]); // select cheap_a2

    // P1 has only 1 empty slot on stage → direct placement (no position choice)
    // P2 also has 1 eligible card → Exact → P2 stage empty → MoveCardsPosition
    assert_eq!(
        game2.pending_choice_type(),
        Some("SelectPosition".to_string()),
        "P2 gets position choice (P1 placed directly)"
    );
    assert_eq!(
        game2
            .state
            .ability_queue
            .current_entry()
            .and_then(|e| e.choice_player_id.as_deref()),
        Some("p2"),
        "P2's position choice should have choice_player_id=p2"
    );
    game2.select_option(0); // P2: left

    assert!(!game2.has_pending_choice(), "No more prompts");

    // P1's card placed directly at right (only empty slot)
    assert_eq!(
        game2.state.player1.stage.stage[2], cheap_a2,
        "P1's card appeared at right (only empty slot)"
    );
    // P2's card on left
    assert_eq!(
        game2.state.player2.stage.stage[0], cheap_b2,
        "P2's card on left"
    );

    // BOTH must be in wait state
    assert_eq!(
        game2.state.mods.get_orientation_modifier(cheap_a2),
        Some("wait"),
        "P1's card wait state (direct placement via Prompt path)"
    );
    assert_eq!(
        game2.state.mods.get_orientation_modifier(cheap_b2),
        Some("wait"),
        "P2's card wait state"
    );

    // cheap_b2 still in P1 discard (was not selected)
    assert!(
        game2.state.player1.waitroom.cards.contains(&cheap_b2),
        "cheap_b2 remains in P1 discard"
    );
}

// ── Full stage edge case: no empty slot → card returns to discard ──

#[test]
fn nico_full_stage_then_prompt_path() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let nico = game.id("PL!-pb1-018-R");
    let cheap_a = game.id("PL!SP-sd1-019-SD");
    let cheap_b = game.id("PL!SP-sd1-020-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.hand.cards.push(nico);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.waitroom.cards.push(cheap_a);
    game.state.player1.waitroom.cards.push(cheap_b);
    game.state.player2.waitroom.cards.push(cheap_a);

    // 1 empty slot for Nico, then full after
    let filler_copy2 = game.new_id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [filler, -1, filler_copy2];
    game.give_energy(7);
    game.play_to_stage(nico, rabuka_engine::zones::MemberArea::Center);
    // [filler, nico, filler] — full

    // P1 has no empty slot → effect skipped for P1
    // P2 has empty stage → SelectPosition
    assert_eq!(
        game.pending_choice_type(),
        Some("SelectPosition".to_string()),
        "P2 position choice (P1 skipped, P2 succeeds)"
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
    // Both fillers are distinct instances: the stage started as
    // [filler, -1, filler_copy2] and Niko filled the middle.
    assert_eq!(game.state.player1.stage.stage, [filler, nico, filler_copy2]);
    // P1's discard untouched (no selection was shown)
    assert!(
        game.state.player1.waitroom.cards.contains(&cheap_a),
        "P1 cheap_a stays in discard"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&cheap_b),
        "P1 cheap_b stays in discard"
    );
    assert!(
        game.state.player2.stage.stage.contains(&cheap_a),
        "P2's card appeared"
    );
}

// ── Q170: Placed cards' 登場 abilities actually fire ─────────────────
// Both players place a cost ≤2 member that itself has a 登場 ability.
// Verify each placed card's debut ability fires and is enqueued.

#[test]
fn nico_q170_placed_cards_debut_abilities_fire() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let nico = game.id("PL!-pb1-018-R");
    let keke_p1 = game.id("PL!SP-bp2-002-P"); // cost 2, 登場: look top 3, add cost 11+
    let keke_p2 = game.new_id("PL!SP-bp2-002-P"); // different copy for P2
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.hand.cards.push(nico);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.waitroom.cards.push(keke_p1);
    game.state.player2.waitroom.cards.push(keke_p2);

    // Fill decks so Keke's look_at (top 3) succeeds
    for _ in 0..5 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    game.give_energy(7);
    game.state.player1.stage.stage[0] = -1;
    game.play_to_stage(nico, rabuka_engine::zones::MemberArea::LeftSide);

    // P1: turn player gets position choice first
    assert_eq!(
        game.pending_choice_type(),
        Some("SelectPosition".to_string()),
        "P1 gets position choice first"
    );
    game.select_option(1); // P1: center

    // P2 gets their position choice
    assert_eq!(
        game.pending_choice_type(),
        Some("SelectPosition".to_string()),
        "P2 gets position choice"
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

    // After both placements, the placed Kekes' 登場 abilities fire.
    // Since no deck cards have cost ≥ 11, both auto-skip without a prompt.

    // Verify debut_count reflects all 3 登場 events
    assert_eq!(
        game.state.player1.debut_count_this_turn, 2,
        "P1: Nico + placed Keke = 2 debuts"
    );
    assert_eq!(
        game.state.player2.debut_count_this_turn, 1,
        "P2: placed Keke = 1 debut"
    );

    // Verify both Kekes are on stage in wait state
    assert_eq!(
        game.state.player1.stage.stage[1], keke_p1,
        "P1 Keke at center"
    );
    assert_eq!(
        game.state.player2.stage.stage[2], keke_p2,
        "P2 Keke at right"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(keke_p1),
        Some("wait"),
        "P1 Keke wait state"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(keke_p2),
        Some("wait"),
        "P2 Keke wait state"
    );
}
