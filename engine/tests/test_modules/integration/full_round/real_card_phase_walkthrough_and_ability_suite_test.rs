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




