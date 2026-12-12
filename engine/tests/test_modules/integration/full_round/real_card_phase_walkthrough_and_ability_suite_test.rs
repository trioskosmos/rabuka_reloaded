/// Gameplay integration tests using ONLY real card data.
///
/// Phase sequence per turn:
///   Active → Energy → Draw → Main  (player 1, first attacker)
///   Active → Energy → Draw → Main  (player 2, second attacker)
///   LiveCardSetP1 → LiveCardSetP2
///   → FirstAttackerPerformance → SecondAttackerPerformance
///   → LiveVictoryDetermination → LiveStart → LiveSuccess → Cheer
///   → cycle to next turn Active
///
/// Each advance_phase() moves exactly one step.
/// Turn 1 starts at Phase::Main, TurnPhase::FirstAttackerNormal.
use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

/// Smoke test: 20 pass() calls should cycle through 2+ turns without crashing.
#[test]
fn phase_walkthrough_two_turns() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let fill = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(fill);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(fill);
    }

    assert_eq!(game.state.turn_number, 1);
    assert_eq!(
        game.state.current_turn_phase.to_string(),
        "FirstAttackerNormal"
    );
    assert_eq!(game.state.current_phase.to_string(), "Main");

    for _ in 0..20 {
        game.pass();
    }

    assert!(
        game.state.turn_number >= 2,
        "Should be at least turn 2 after 20 passes"
    );
    assert!(
        game.state.player1.stage.stage.iter().all(|&id| id == -1),
        "P1 stage should be empty after 20 passes"
    );
    assert!(
        game.state.player2.stage.stage.iter().all(|&id| id == -1),
        "P2 stage should be empty after 20 passes"
    );
}

// ====================================================================
//  愛♡スクリ～ム！ (LL-PR-004-PR) — answer-based choice, target both
// ====================================================================
// ライブ開始時: 相手に何が好き？と聞く。
// Option 0: チョコミント系 → both discard 1 from hand
// Option 1: あなた → both draw 1
// Option 2: その他 → both members on stage gain blade

/// Advance from Main (turn 1) to LiveCardSetFirstAttacker.
/// This requires 5 passes: Main→P2Act→P2Ene→P2Drw→P2Main→LiveP1
fn advance_to_live_card_set_p1(game: &mut TestGame) {
    assert_eq!(game.state.current_phase.to_string(), "Main");
    game.pass();
    assert_eq!(game.state.current_phase.to_string(), "Active");
    game.pass();
    assert_eq!(game.state.current_phase.to_string(), "Energy");
    game.pass();
    assert_eq!(game.state.current_phase.to_string(), "Draw");
    game.pass();
    assert_eq!(game.state.current_phase.to_string(), "Main");
    game.pass();
    assert!(game.state.current_phase.to_string().contains("LiveCardSet"));
}

fn advance_to_live_start(game: &mut TestGame) {
    game.pass();
    game.pass();
}

#[allow(dead_code)]
fn assert_score(game: &TestGame, expected: i16) {
    let live_card_id = game.state.player1.live_card_zone.cards[0];
    assert_eq!(game.state.mods.get_score_modifier(live_card_id), expected);
}

fn assert_energy(game: &TestGame, active: u8, total: usize) {
    assert_eq!(game.state.player1.energy_zone.active_count(), active);
    assert_eq!(game.state.player1.energy_zone.cards.len(), total);
}

#[test]
fn ai_screeam_answer_both_discard() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let fill = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(fill);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(fill);
    }

    let screeam = game.id("LL-PR-004-PR");
    let filler_a = game.id("PL!-sd1-010-SD");
    let filler_b = game.id("PL!-sd1-013-SD");

    // Card in hand. Both players get filler cards for discard.
    game.state.player1.hand.cards.push(screeam);
    game.state.player1.hand.cards.push(filler_a);
    game.state.player2.hand.cards.push(filler_b);

    let _p1_hand_before = game.state.player1.hand.cards.len();
    let _p2_hand_before = game.state.player2.hand.cards.len();

    // Advance to LiveCardSetFirstAttacker
    advance_to_live_card_set_p1(&mut game);
    assert!(game.state.current_phase.to_string().contains("LiveCardSet"));

    // Set the live card — triggers ライブ開始時 abilities
    game.set_live_card(screeam);
    advance_to_live_start(&mut game);

    // The ability fires and creates a "choice" prompt
    assert!(
        game.has_pending_choice(),
        "Live card set should trigger answer choice"
    );

    // Verify choice_player_id is set to opponent
    let entry = game
        .state
        .ability_queue
        .current_entry()
        .expect("Queue should have an entry");
    assert_eq!(
        entry.choice_player_id.as_deref(),
        Some("p2"),
        "Choice player should be p2 (opponent decides flavor)"
    );

    // Option 0: mint/flavor/cookie → both discard 1 from hand
    // P1 flow: start 2 (screeam + filler_a), P2 active during passes so no draws,
    //   -1 set live, +1 live replacement, -1 discard = 1
    // P2 flow: start 1 (filler_b), +1 draw (DrawPhaseP2Turn), -1 discard = 1
    game.select_option(0);

    // "both" → effect targets P1 then P2; P2 also gets a discard choice
    assert!(
        game.has_pending_choice(),
        "P1 should get a discard choice first"
    );
    // Verify choice_player_id is "p1" — P1 chooses their own discard
    let entry = game
        .state
        .ability_queue
        .current_entry()
        .expect("Queue should have an entry");
    assert_eq!(
        entry.choice_player_id.as_deref(),
        Some("p1"),
        "P1's discard choice should have choice_player_id=p1"
    );
    // P1 discards card from hand
    game.select_indices(&[0]);
    // Now P2 gets a discard choice
    assert!(
        game.has_pending_choice(),
        "P2 should get a discard choice after P1 discards"
    );
    // Verify choice_player_id is "p2" — P2 chooses their own discard
    let entry = game
        .state
        .ability_queue
        .current_entry()
        .expect("Queue should have an entry");
    assert_eq!(
        entry.choice_player_id.as_deref(),
        Some("p2"),
        "P2's discard choice should have choice_player_id=p2"
    );
    game.select_indices(&[0]);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "P1 hand: 1 (start 2 -1 set live +1 replacement -1 discard)"
    );
    assert_eq!(
        game.state.player2.hand.cards.len(),
        1,
        "P2 hand: 1 (start 1 +1 draw -1 discard)"
    );
}

#[test]
fn ai_screeam_p2_owned_live_routes_answer_and_discard_choices() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let fill = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(fill);
        game.state.player2.main_deck.cards.push(fill);
    }

    let screeam = game.id("LL-PR-004-PR");
    let p1_discard = game.new_id("PL!-sd1-013-SD");
    let p2_discard = game.new_id("PL!-sd1-014-SD");
    game.state.player1.hand.cards.push(p1_discard);
    game.state.player2.hand.cards.push(screeam);
    game.state.player2.hand.cards.push(p2_discard);

    game.state.player1.is_first_attacker = false;
    game.state.player2.is_first_attacker = true;
    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(screeam);
    advance_to_live_start(&mut game);

    let entry = game
        .state
        .ability_queue
        .current_entry()
        .expect("Scream should create an answer choice");
    assert_eq!(entry.choice_player_id.as_deref(), Some("p1"));
    game.select_option(0);

    let entry = game
        .state
        .ability_queue
        .current_entry()
        .expect("P2 should receive the self discard choice first");
    assert_eq!(entry.choice_player_id.as_deref(), Some("p2"));
    game.select_indices(&[0]);

    let entry = game
        .state
        .ability_queue
        .current_entry()
        .expect("P1 should receive the opponent discard choice second");
    assert_eq!(entry.choice_player_id.as_deref(), Some("p1"));
    game.select_indices(&[0]);

    assert!(!game.has_pending_choice());
    assert!(!game.state.player1.hand.cards.contains(&p1_discard));
    assert!(!game.state.player2.hand.cards.contains(&p2_discard));
}

#[test]
fn ai_screeam_p2_owned_live_gives_blade_to_all_members() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let fill = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(fill);
        game.state.player2.main_deck.cards.push(fill);
    }

    let screeam = game.id("LL-PR-004-PR");
    let p1_left = game.id("PL!-sd1-013-SD");
    let p1_center = game.new_id("PL!-sd1-013-SD");
    let p2_left = game.id("PL!-sd1-014-SD");
    let p2_center = game.new_id("PL!-sd1-014-SD");
    game.state.player1.stage.stage = [p1_left, p1_center, -1];
    game.state.player2.stage.stage = [p2_left, p2_center, -1];
    game.state.player2.hand.cards.push(screeam);
    game.state.player1.is_first_attacker = false;
    game.state.player2.is_first_attacker = true;

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(screeam);
    advance_to_live_start(&mut game);
    game.select_option(2);

    for member in [p1_left, p1_center, p2_left, p2_center] {
        assert_eq!(
            game.state.mods.get_blade_modifier(member),
            1,
            "all members on both stages should receive one blade"
        );
    }
}

#[test]
fn ai_screeam_answer_both_draw() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let screeam = game.id("LL-PR-004-PR");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.hand.cards.push(screeam);
    game.state.player1.hand.cards.push(filler);
    // Add cards to decks so draws work
    game.state.player1.main_deck.cards.push(filler);
    game.state.player1.main_deck.cards.push(filler);
    game.state.player2.main_deck.cards.push(filler);
    game.state.player2.main_deck.cards.push(filler);

    let p1_hand_before = game.state.player1.hand.cards.len();
    let p2_hand_before = game.state.player2.hand.cards.len();
    let p1_deck = game.state.player1.main_deck.cards.len();
    let p2_deck = game.state.player2.main_deck.cards.len();

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(screeam);
    advance_to_live_start(&mut game);
    assert!(game.has_pending_choice());

    let entry = game
        .state
        .ability_queue
        .current_entry()
        .expect("Queue should have an entry");
    assert_eq!(
        entry.choice_player_id.as_deref(),
        Some("p2"),
        "Choice player should be p2 (opponent decides flavor)"
    );

    game.select_option(1);

    // P1: 2 initial - 1 live card + 1 (replacement draw from pass) + 1 (ability draw) = 3
    assert_eq!(
        game.state.player1.hand.cards.len(),
        p1_hand_before + 1,
        "P1: net +1 (-1 live, +2 draws)"
    );
    // P2 draws 1 naturally during phases + 1 from ability
    assert!(
        game.state.player2.hand.cards.len() > p2_hand_before,
        "P2 should have drawn"
    );
    // P1 draws 1, P2 draws 1 (plus P2's natural phase draw)
    assert!(
        game.state.player1.main_deck.cards.len() < p1_deck,
        "P1 deck should have decreased"
    );
    assert!(
        game.state.player2.main_deck.cards.len() < p2_deck,
        "P2 deck should have decreased"
    );
    assert!(
        game.state.player1.hand.cards.len() >= p1_hand_before - 1,
        "P1 should have at least as many cards as before (-1 live card)"
    );
    assert!(
        game.state.player2.hand.cards.len() > p2_hand_before,
        "P2 should have drawn at least 1"
    );
}

#[test]
fn ai_screeam_answer_both_gain_blade() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let screeam = game.id("LL-PR-004-PR");
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    let p1_member = game.id("PL!-sd1-013-SD");
    let p2_member = game.id("PL!-sd1-014-SD");

    game.state.player1.hand.cards.push(screeam);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.stage.stage[1] = p1_member;
    game.state.player2.stage.stage[1] = p2_member;

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(screeam);
    advance_to_live_start(&mut game);
    assert!(game.has_pending_choice());

    let entry = game
        .state
        .ability_queue
        .current_entry()
        .expect("Queue should have an entry");
    assert_eq!(
        entry.choice_player_id.as_deref(),
        Some("p2"),
        "Choice player should be p2 (opponent decides flavor)"
    );

    // Option 2: それ以外 → both members gain blade
    game.select_option(2);

    // Verify blade modifiers were applied
    assert!(
        !game.has_pending_choice(),
        "No more pending choices after blade gain"
    );
    // The printed option carries ONE ブレード icon, so each member gains exactly 1.
    assert_eq!(
        game.state.mods.get_blade_modifier(p1_member),
        1,
        "P1 member gains exactly one blade"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(p2_member),
        1,
        "P2 member gains exactly one blade"
    );
}

#[test]
fn shared_pr_debut_waits_only_low_cost_opposing_members_for_each_card_identity() {
    for card_no in [
        "PL!-PR-005-PR",
        "PL!-PR-006-PR",
        "PL!-PR-008-PR",
    ] {
        let db = load_real_database();
        let mut game = TestGame::new(db);
        let member = game.id(card_no);
        let cheap_a = game.id("PL!HS-pb1-002-R");
        let cheap_b = game.new_id("PL!HS-pb1-002-R");
        let expensive = game.id("PL!S-bp5-009-R");
        game.state.player2.stage.stage = [cheap_a, cheap_b, expensive];

        assert_eq!(game.db.get_card(member).unwrap().card_no, card_no);
        fire_trigger(&mut game, member, AbilityTrigger::Debut, "登場");
        game.select_option(1);

        assert_eq!(
            game.state.mods.get_orientation_modifier(cheap_a),
            Some("wait")
        );
        assert_eq!(
            game.state.mods.get_orientation_modifier(cheap_b),
            Some("wait")
        );
        assert_ne!(
            game.state.mods.get_orientation_modifier(expensive),
            Some("wait")
        );
        assert!(game.state.player2.stage.stage.contains(&cheap_a));
        assert!(game.state.player2.stage.stage.contains(&cheap_b));
        assert_eq!(game.state.player2.stage.stage[2], expensive);
    }
}






