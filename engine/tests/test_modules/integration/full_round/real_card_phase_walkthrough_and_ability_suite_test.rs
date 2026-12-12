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

// ====================================================================
//  ディストーション (PL!SP-pb1-023-L) — sequential conditional ability
// ====================================================================
// ライブ開始時:
//   自分のステージに名前の異なる『CatChu!』のメンバーが2人以上いる場合
//     → エネルギーを6枚までアクティブにする。
//   その後:
//     自分のエネルギーがすべてアクティブ状態の場合
//       → このカードのスコアを＋１する。
//
// Q97: CatChu!不足でも全エネルギーがアクティブならスコア＋１
// Q96: スコア＋１は永続、あとでエネルギーをウェイトにしても戻らない
// ====================================================================

#[test]
fn distortion_q97_all_active_no_catchu_score_plus_1() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let distortion = game.id("PL!SP-pb1-023-L");
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }

    // Card in hand
    game.state.player1.hand.cards.push(distortion);
    game.state.player1.hand.cards.push(filler);

    // Give energy, ALL active — no wait energy
    game.give_energy(3);

    // NO CatChu! members on stage — condition for energy refresh NOT met

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(distortion);
    advance_to_live_start(&mut game);

    // Q97: CatChu!不足でもエネルギーが全アクティブなら＋１される
    assert!(!game.has_pending_choice(), "No pending choices expected");

    let live_card = game.state.player1.live_card_zone.cards[0];
    let score_mod = game.state.mods.get_score_modifier(live_card);
    assert_eq!(
        score_mod, 1,
        "Q97: score should be +1 when all energy active"
    );
}

#[test]
fn distortion_q96_score_permanent_after_energy_used() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let distortion = game.id("PL!SP-pb1-023-L");
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    let energy_id = game.id("LL-E-001-SD");

    // Card in hand
    game.state.player1.hand.cards.push(distortion);
    game.state.player1.hand.cards.push(filler);

    // Give energy, ALL active
    game.give_energy(3);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(distortion);
    advance_to_live_start(&mut game);

    let live_card_id = game.state.player1.live_card_zone.cards[0];
    assert_eq!(
        game.state.mods.get_score_modifier(live_card_id),
        1,
        "Score should be +1 initially (Q96 precondition)"
    );

    // Q96: Later making energy non-all-active doesn't undo score +1
    game.state.player1.energy_zone.cards.push(energy_id);
    // active_energy_count stays at 3, cards.len() = 4, so not all active anymore
    assert!(
        (game.state.player1.energy_zone.active_count() as usize)
            < game.state.player1.energy_zone.cards.len(),
        "Energy should not be all-active anymore"
    );

    // Score modifier should still be +1
    assert_eq!(
        game.state.mods.get_score_modifier(live_card_id),
        1,
        "Score +1 is permanent even after energy becomes non-all-active (Q96)"
    );
}

#[test]
fn distortion_basic_energy_refresh_with_catchu() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let distortion = game.id("PL!SP-pb1-023-L");
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    let catchu_a = game.id("PL!SP-sd1-001-SD"); // かのん
    let catchu_b = game.id("PL!SP-sd1-004-SD"); // 可可（可可）
    let energy_id = game.id("LL-E-001-SD");

    // Card in hand
    game.state.player1.hand.cards.push(distortion);
    game.state.player1.hand.cards.push(filler);

    // Two CatChu! members on stage with DIFFERENT names (condition met)
    game.state.player1.stage.stage[0] = catchu_a;
    game.state.player1.stage.stage[2] = catchu_b;

    // Give 3 active + 4 wait energy (= 7 total, 4 wait)
    game.give_energy(3);
    for _ in 0..4 {
        game.state.player1.energy_zone.cards.push(energy_id);
    }
    assert_eq!(game.state.player1.energy_zone.cards.len(), 7);
    assert_eq!(game.state.player1.energy_zone.active_count(), 3);
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        3,
        "3 active, 4 wait — not all active"
    );

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(distortion);
    advance_to_live_start(&mut game);

    // CatChu condition met → energy refresh should fire (up to 6, but only 4 wait)
    assert!(!game.has_pending_choice(), "No pending choices expected");

    // 4 wait cards should now be active
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        7,
        "All 7 energy should be active after refresh of 4 wait cards"
    );

    // Now all energy active → score +1 should fire
    let live_card_id = game.state.player1.live_card_zone.cards[0];
    assert_eq!(
        game.state.mods.get_score_modifier(live_card_id),
        1,
        "Score should be +1 when all energy becomes active"
    );
}

#[test]
fn distortion_no_refresh_when_no_wait_energy() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let distortion = game.id("PL!SP-pb1-023-L");
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    let catchu_a = game.id("PL!SP-sd1-001-SD");
    let catchu_b = game.id("PL!SP-sd1-004-SD");

    // Card in hand
    game.state.player1.hand.cards.push(distortion);
    game.state.player1.hand.cards.push(filler);

    // CatChu! members on stage
    game.state.player1.stage.stage[0] = catchu_a;
    game.state.player1.stage.stage[2] = catchu_b;

    // All energy already active (no wait)
    game.give_energy(6);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(distortion);

    // CatChu condition met, but no wait energy → nothing to refresh
    // All energy already active → score +1 should fire
    advance_to_live_start(&mut game);
    assert!(!game.has_pending_choice(), "No pending choices expected");

    let live_card_id = game.state.player1.live_card_zone.cards[0];
    assert_eq!(
        game.state.mods.get_score_modifier(live_card_id),
        1,
        "Score +1 even with no wait energy (all already active)"
    );
}

// ── Max cap: 8 wait → only 6 refreshed → 2 remain → no +1 ──────────

#[test]
fn distortion_max_cap_8_wait_refresh_6_only() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let distortion = game.id("PL!SP-pb1-023-L");
    let filler = game.id("PL!-sd1-010-SD");
    let catchu_a = game.id("PL!SP-sd1-001-SD");
    let catchu_b = game.id("PL!SP-sd1-004-SD");
    let energy_id = game.id("LL-E-001-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards.push(distortion);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.stage.stage[0] = catchu_a;
    game.state.player1.stage.stage[2] = catchu_b;
    advance_to_live_card_set_p1(&mut game);
    for _ in 0..8 {
        game.state.player1.energy_zone.cards.push(energy_id);
    }
    assert_energy(&game, 0, 8);
    game.set_live_card(distortion);
    advance_to_live_start(&mut game);
    assert!(!game.has_pending_choice());
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        6,
        "Only 6 of 8 wait cards should be refreshed (capped by max)"
    );
    assert_eq!(game.state.player1.energy_zone.cards.len(), 8);
    assert_eq!(
        game.state
            .mods
            .get_score_modifier(game.state.player1.live_card_zone.cards[0]),
        0,
        "Not all active -> no +1"
    );
}

// ── Exact max boundary: 6 wait → all refreshed → all active → +1 ────

#[test]
fn distortion_exact_max_boundary_6_wait_all_refreshed() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let distortion = game.id("PL!SP-pb1-023-L");
    let filler = game.id("PL!-sd1-010-SD");
    let catchu_a = game.id("PL!SP-sd1-001-SD");
    let catchu_b = game.id("PL!SP-sd1-004-SD");
    let energy_id = game.id("LL-E-001-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards.push(distortion);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.stage.stage[0] = catchu_a;
    game.state.player1.stage.stage[2] = catchu_b;
    advance_to_live_card_set_p1(&mut game);
    for _ in 0..6 {
        game.state.player1.energy_zone.cards.push(energy_id);
    }
    assert_energy(&game, 0, 6);
    game.set_live_card(distortion);
    advance_to_live_start(&mut game);
    assert!(!game.has_pending_choice());
    assert_energy(&game, 6, 6);
    assert_eq!(
        game.state
            .mods
            .get_score_modifier(game.state.player1.live_card_zone.cards[0]),
        1
    );
}

// ── Same-name CatChu! → distinct condition NOT met → no refresh ─────

#[test]
fn distortion_same_name_catchu_condition_not_met() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let distortion = game.id("PL!SP-pb1-023-L");
    let filler = game.id("PL!-sd1-010-SD");
    let same_name = game.id("PL!SP-sd1-001-SD");
    let energy_id = game.id("LL-E-001-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards.push(distortion);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.stage.stage[0] = same_name;
    game.state.player1.stage.stage[2] = same_name;
    game.give_energy(3);
    advance_to_live_card_set_p1(&mut game);
    for _ in 0..4 {
        game.state.player1.energy_zone.cards.push(energy_id);
    }
    assert_energy(&game, 3, 7);
    game.set_live_card(distortion);
    advance_to_live_start(&mut game);
    assert!(!game.has_pending_choice());
    assert_energy(&game, 3, 7);
    assert_eq!(
        game.state
            .mods
            .get_score_modifier(game.state.player1.live_card_zone.cards[0]),
        0
    );
}

// ── Q103: 7 wait, two Distortions → only one gets +1 ──────────────

#[test]
fn distortion_q103_two_triggers_only_one_plus_1() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let distortion1 = game.id("PL!SP-pb1-023-L");
    let distortion2 = game.id("PL!SP-pb1-023-L");
    let filler = game.id("PL!-sd1-010-SD");
    let catchu_a = game.id("PL!SP-sd1-001-SD");
    let catchu_b = game.id("PL!SP-sd1-004-SD");
    let energy_id = game.id("LL-E-001-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards.push(distortion1);
    game.state.player1.hand.cards.push(distortion2);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.stage.stage[0] = catchu_a;
    game.state.player1.stage.stage[2] = catchu_b;
    advance_to_live_card_set_p1(&mut game);
    for _ in 0..7 {
        game.state.player1.energy_zone.cards.push(energy_id);
    }
    assert_energy(&game, 0, 7);
    game.set_live_card(distortion1);
    game.set_live_card(distortion2);
    advance_to_live_start(&mut game);
    game.drain_auto_ability_choices();
    assert!(!game.has_pending_choice());
    assert_eq!(game.state.player1.energy_zone.active_count(), 7);
    let total_score: i16 = game
        .state
        .player1
        .live_card_zone
        .cards
        .iter()
        .map(|&cid| game.state.mods.get_score_modifier(cid))
        .sum();
    // Q103: only the second trigger sees all energy active → +1 on that card
    assert_eq!(
        total_score, 1,
        "Q103: only the second trigger's card gets +1"
    );
}

// ── 2 same-name + 1 different-name CatChu! → condition met ──────────

#[test]
fn distortion_two_same_one_diff_catchu_condition_met() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let distortion = game.id("PL!SP-pb1-023-L");
    let filler = game.id("PL!-sd1-010-SD");
    let catchu_same_a = game.id("PL!SP-sd1-001-SD");
    let catchu_same_b = game.id("PL!SP-sd1-001-SD");
    let catchu_diff = game.id("PL!SP-sd1-004-SD");
    let energy_id = game.id("LL-E-001-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards.push(distortion);
    game.state.player1.hand.cards.push(filler);
    // 2 same-name (kanon) + 1 different-name (keke)
    game.state.player1.stage.stage[0] = catchu_same_a;
    game.state.player1.stage.stage[1] = catchu_same_b;
    game.state.player1.stage.stage[2] = catchu_diff;
    advance_to_live_card_set_p1(&mut game);
    for _ in 0..4 {
        game.state.player1.energy_zone.cards.push(energy_id);
    }
    assert_energy(&game, 0, 4);
    game.set_live_card(distortion);
    advance_to_live_start(&mut game);
    assert!(!game.has_pending_choice());
    // 2 distinct CatChu! names → condition met → 4 wait activated
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        4,
        "All 4 wait energy activated — distinct condition met (Kanon + Keke)"
    );
    assert_eq!(
        game.state
            .mods
            .get_score_modifier(game.state.player1.live_card_zone.cards[0]),
        1,
        "All active → score +1"
    );
}

// ── Same-name CatChu! only + all-active energy → only +1 (Q97 path) ───

#[test]
fn distortion_same_name_catchu_all_active_score_plus_1() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let distortion = game.id("PL!SP-pb1-023-L");
    let filler = game.id("PL!-sd1-010-SD");
    let catchu_a = game.id("PL!SP-sd1-001-SD");
    let catchu_b = game.id("PL!SP-sd1-001-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards.push(distortion);
    game.state.player1.hand.cards.push(filler);
    // Same-name CatChu! on stage (both Kanon)
    game.state.player1.stage.stage[0] = catchu_a;
    game.state.player1.stage.stage[2] = catchu_b;
    // All energy already active (no wait)
    game.give_energy(4);
    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(distortion);
    advance_to_live_start(&mut game);
    assert!(!game.has_pending_choice());
    // Distinct condition fails (only 1 unique name) → no energy activation
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        4,
        "No wait energy added — distinct condition not met"
    );
    // But all energy active → score +1 (Q97 logic)
    assert_eq!(
        game.state
            .mods
            .get_score_modifier(game.state.player1.live_card_zone.cards[0]),
        1,
        "All active → score +1 even with same-name CatChu!"
    );
}

// ====================================================================
//  上原歩夢＆澁谷かのん＆日野下花帆 (LL-bp1-001-R+) — gain_ability
// ====================================================================
// 登場: 自分の控え室からメンバーカードを1枚手札に加える。
// ライブ開始時: 手札の「上原歩夢」と「澁谷かのん」と「日野下花帆」を、
//   好きな組み合わせで合計3枚まで、控え室に置いてもよい：
//   ライブ終了時まで、「常時ライブの合計スコアを＋３する。」を得る。
// ====================================================================

#[test]
fn ayumu_kanon_koko_debut_recover_from_discard() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let ayumu = game.id("LL-bp1-001-R\u{ff0b}");
    let member = game.id("PL!-sd1-010-SD");
    let filler = game.id("PL!-sd1-013-SD");

    // Member card in discard
    game.state.player1.waitroom.cards.push(member);
    game.state.player1.hand.cards.push(ayumu);
    game.state.player1.hand.cards.push(filler);
    game.give_energy(20);

    assert_eq!(game.state.player1.hand.cards.len(), 2);
    assert_eq!(game.state.player1.waitroom.cards.len(), 1);

    // Play the card to stage → debut ability triggers (auto: recover 1 member from discard)
    game.state.player1.stage.stage[0] = -1;
    game.play_to_stage(ayumu, rabuka_engine::zones::MemberArea::Center);

    // Debut auto-triggers: single recovery candidate auto-resolves.
    assert!(
        !game.has_pending_choice(),
        "single-candidate recovery must not prompt"
    );

    // Verify the member card was recovered from discard to hand
    assert!(
        game.state.player1.hand.cards.contains(&member),
        "Member should be recovered from discard to hand"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&member),
        "Member should no longer be in discard"
    );
}

// ── Q62: "&" in name means it has all individual names ──────────────

#[test]
fn ayumu_q62_and_name_has_individual_names() {
    let db = load_real_database();
    let ayumu = db
        .get_card_by_no("LL-bp1-001-R\u{ff0b}")
        .expect("Card should exist");
    let names: Vec<&str> = ayumu.name.split('&').collect();
    assert!(ayumu.name.contains('&'), "Name must contain '&' separator");
    assert_eq!(names.len(), 3, "Name should split into exactly 3 parts");
    assert_eq!(names[0], "上原歩夢", "First name should be 上原歩夢");
    assert_eq!(names[1], "澁谷かのん", "Second name should be 澁谷かのん");
    assert_eq!(names[2], "日野下花帆", "Third name should be 日野下花帆");

    // Verify the card has the expected abilities (debut recover + live_start gain_ability)
    let has_debut = ayumu
        .resolved_abilities()
        .any(|a| a.triggers.as_deref() == Some("登場"));
    let has_live_start = ayumu
        .resolved_abilities()
        .any(|a| a.triggers.as_deref() == Some("ライブ開始時"));
    assert!(has_debut, "Card should have a 登場 ability");
    assert!(has_live_start, "Card should have a ライブ開始時 ability");

    // Verify the live_start ability targets all 3 named characters specifically
    let live_start = ayumu
        .resolved_abilities()
        .find(|a| a.triggers.as_deref() == Some("ライブ開始時"))
        .expect("LiveStart ability exists");
    assert!(live_start.full_text.contains("上原歩夢"));
    assert!(live_start.full_text.contains("澁谷かのん"));
    assert!(live_start.full_text.contains("日野下花帆"));
}

// ── Live test: Ayumu on stage, LiveStart trigger fires ─────────────

#[test]
fn ayumu_live_start_triggers() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let ayumu = game.id("LL-bp1-001-R\u{ff0b}");
    let fill = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(fill);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(fill);
    }

    // Ayumu on stage, a copy of herself in hand as eligible named character
    game.state.player1.stage.stage[1] = ayumu;
    let ayumu_copy = game.new_id("LL-bp1-001-R\u{ff0b}");
    game.state.player1.hand.cards.push(ayumu_copy);

    // Live card to advance to LiveStart
    let filler_live = game.id("PL!-sd1-019-SD");
    game.state.player1.hand.cards.push(filler_live);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(filler_live);
    advance_to_live_start(&mut game);

    // The ability has an optional cost: discard named cards from hand to gain +3 score.
    // Since ayumu_copy contains the names 上原歩夢/澁谷かのん/日野下花帆, it should be eligible.
    assert!(
        game.has_pending_choice(),
        "LiveStart optional cost should prompt for named character discard"
    );

    // Pay the cost: discard the named copy (handling sequential prompts)
    while game.has_pending_choice() {
        game.assert_choice_kind(&["SelectAutoAbility", "SelectCard", "SelectTarget"]);
        game.select_indices(&[0]);
    }

    // Verify gain_ability effect: Ayumu should have gained the score +3 constant ability
    assert!(
        game.state.gained_abilities.contains_key(&ayumu),
        "Ayumu should have a gained ability from LiveStart effect"
    );
    let gained = &game.state.gained_abilities[&ayumu];
    assert!(
        gained
            .iter()
            .any(|t| t.contains("+3") || t.contains("＋３") || t.contains("スコア")),
        "Gained ability should be the score +3 constant (got: {:?})",
        gained
    );
}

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


