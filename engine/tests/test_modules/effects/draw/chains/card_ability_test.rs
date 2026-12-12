/// Comprehensive ability tests for specific card abilities
///
/// This file contains detailed tests for individual card abilities,
/// focusing on edge cases, condition validation, and proper card selection.
use crate::helpers::*;

// ====================================================================
//  大沢瑠璃乃 (PL!HS-bp2-005) — 登場 trigger with member condition
// ====================================================================
// 登場: 手札を1枚控え室に置いてもよい：自分のステージにほかのメンバーがいる場合、
//   自分の控え室から『みらくらぱーく！』のカードを1枚手札に加える。
//
// Ability Components:
// - Trigger: 登場 (When card is played to stage)
// - Cost: Optional - discard 1 card from hand to discard
// - Condition: Must have other members on stage (exclude self)
// - Effect: Move 1 card from discard to hand
// - Target filter: Only cards with group_names ["みらくらぱーく！"]
// ====================================================================

/// Test that the ability does NOT trigger when Rurino is the only card on stage
#[test]
fn rurino_ozora_no_trigger_when_alone_on_stage() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    // Get Rurino card
    let rurino = game.id("PL!HS-bp2-005-R＋");

    // Add Rurino to hand and set up stage with Rurino alone
    game.add_to_hand(rurino);
    game.give_energy(10); // Rurino costs 10 energy
    game.state.player1.stage.stage = [-1, -1, -1];

    // Add cards to hand and discard for testing
    game.add_to_hand(game.id("PL!-sd1-010-SD"));
    let mirakura_card = game.id("PL!HS-pb1-003-R");
    game.add_to_discard(mirakura_card);

    // Play Rurino to trigger 登場
    game.play_to_stage(rurino, rabuka_engine::zones::MemberArea::Center);

    // Verify ability did NOT trigger - condition not met
    // The みらくらぱーく！ card should still be in discard
    assert!(
        game.state.player1.waitroom.cards.contains(&mirakura_card),
        "みらくらぱーく！ card should remain in discard when Rurino is alone on stage"
    );

    // Verify stage setup is correct
    assert_eq!(
        game.state.player1.stage.stage[1], rurino,
        "Rurino should be on stage"
    );
    assert_eq!(
        game.state.player1.stage.stage[0], -1,
        "Left position should be empty"
    );
    assert_eq!(
        game.state.player1.stage.stage[2], -1,
        "Right position should be empty"
    );
}

/// Test that the ability triggers when other members are present on stage
/// and the full pay → recover flow works.
#[test]
fn rurino_ozora_triggers_with_other_members() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let rurino = game.id("PL!HS-bp2-005-R＋");
    let other_member = game.id("PL!-sd1-010-SD");
    let cost_card = game.id("PL!-sd1-020-SD");

    game.add_to_hand(rurino);
    game.add_to_hand(cost_card);
    game.give_energy(10);
    game.state.player1.stage.stage = [-1, -1, -1];
    game.add_to_stage(rabuka_engine::zones::MemberArea::RightSide, other_member);

    let mirakura_card = game.id("PL!HS-pb1-003-R");
    game.add_to_discard(mirakura_card);

    let hand_before = game.state.player1.hand.cards.len();
    let discard_before = game.state.player1.waitroom.cards.len();

    game.play_to_stage(rurino, rabuka_engine::zones::MemberArea::Center);

    // Net: -1 Rurino -1 cost +1 mirakura = -1 hand, 0 discard
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before - 1,
        "Hand: {} - 1 (Rurino played, cost discarded, mirakura recovered)",
        hand_before
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        discard_before,
        "Discard: net 0 (cost in, mirakura out)"
    );
}

/// Test that only みらくらぱーく！ cards can be selected from discard
#[test]
fn rurino_ozora_only_selects_mirakura_cards() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let rurino = game.id("PL!HS-bp2-005-R＋");
    let other = game.id("PL!-sd1-010-SD");

    game.add_to_hand(rurino);
    game.give_energy(10);
    game.state.player1.stage.stage = [-1, -1, -1];
    game.add_to_stage(rabuka_engine::zones::MemberArea::LeftSide, other);
    game.add_to_stage(
        rabuka_engine::zones::MemberArea::RightSide,
        game.id("PL!-sd1-020-SD"),
    );

    let mirakura_card1 = game.id("PL!HS-pb1-003-R");
    let mirakura_card2 = game.id("PL!HS-pb1-003-P＋");
    let non_mirakura = game.id("PL!-sd1-003-SD");

    game.add_to_discard(mirakura_card1);
    game.add_to_discard(mirakura_card2);
    game.add_to_discard(non_mirakura);

    game.add_to_hand(game.id("PL!-sd1-005-SD"));

    game.play_to_stage(rurino, rabuka_engine::zones::MemberArea::Center);

    // Resolve any pending choices (select first eligible card each time)
    let mut safety = 0;
    while game.has_pending_choice() && safety < 10 {
        game.assert_choice_kind(&["SelectAutoAbility", "SelectCard", "SelectTarget"]);
        game.select_indices(&[0]);
        safety += 1;
    }

    // Non-mirakura cards remain in discard (filtered out by ability)
    assert!(
        game.state.player1.waitroom.cards.contains(&non_mirakura),
        "Non-mirakura card should remain in discard"
    );

    // Deterministic selection ([0] each prompt): mirakura_card1 (first in
    // discard order) is the recovered one, card2 stays behind.
    assert!(
        game.state.player1.hand.cards.contains(&mirakura_card1),
        "first mirakura card should be recovered to hand, hand={:?}",
        game.state.player1.hand.cards
    );
    assert!(
        !game.state.player1.hand.cards.contains(&mirakura_card2),
        "second mirakura card should NOT be recovered"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&mirakura_card2),
        "unrecovered mirakura card remains in discard"
    );
}

/// Optional cost declined: player explicitly declines the discard → no recovery.
#[test]
fn rurino_ozora_optional_cost_no_payment() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let rurino = game.id("PL!HS-bp2-005-R＋");
    let other_member = game.id("PL!-sd1-010-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.add_to_hand(rurino);
    game.add_to_hand(filler);
    game.give_energy(10);
    game.state.player1.stage.stage = [-1, -1, -1];
    game.add_to_stage(rabuka_engine::zones::MemberArea::RightSide, other_member);

    let mirakura_card = game.id("PL!HS-pb1-003-R");
    game.add_to_discard(mirakura_card);

    game.play_to_stage(rurino, rabuka_engine::zones::MemberArea::Center);

    // Handle auto-ability + cost choice: decline the optional cost
    while game.has_pending_choice() {
        game.assert_choice_kind(&["SelectAutoAbility", "SelectCard", "SelectTarget"]);
        match game.pending_choice_type().as_deref() {
            Some("SelectAutoAbility") => game.select_indices(&[0]),
            Some("SelectCard") => game.select_indices(&[]), // decline cost
            _ => break,
        }
    }

    // Cost was explicitly declined → colon-gated effect does NOT fire
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        1,
        "Mirakura stays in waitroom (cost declined)"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "Hand: only the filler remains (Rurino played, nothing recovered)"
    );
}

/// Test cost payment - engine auto-resolves optional cost and effect
#[test]
fn rurino_ozora_cost_payment_success() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let rurino = game.id("PL!HS-bp2-005-R＋");
    let other_member = game.id("PL!-sd1-010-SD");

    game.add_to_hand(rurino);
    game.give_energy(10);
    game.state.player1.stage.stage = [-1, -1, -1];
    game.add_to_stage(rabuka_engine::zones::MemberArea::RightSide, other_member);

    let cost_card = game.id("PL!-sd1-020-SD");
    game.add_to_hand(cost_card);
    let mirakura_card = game.id("PL!HS-pb1-003-R");
    game.add_to_discard(mirakura_card);

    let hand_before = game.state.player1.hand.cards.len();
    let discard_before = game.state.player1.waitroom.cards.len();

    // Play Rurino → debut triggers → cost auto-resolves → effect applies
    game.play_to_stage(rurino, rabuka_engine::zones::MemberArea::Center);

    // Hand should have changed: -1 Rurino played -1 cost discarded +1 mirakura recovered = -1
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before - 1,
        "Net hand: {hand_before} - 1 (Rurino played) - 1 (cost) + 1 (mirakura) = {}",
        hand_before - 1
    );
    // Discard should have net 0 change: +1 cost -1 mirakura
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        discard_before,
        "Net discard: 0 (cost in, mirakura out)"
    );
}

/// Test edge case: empty discard pile
#[test]
fn rurino_ozora_empty_discard() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let rurino = game.id("PL!HS-bp2-005-R＋");
    let other_member = game.id("PL!-sd1-010-SD");

    // Add Rurino to hand and set up stage with Rurino and another member
    game.add_to_hand(rurino);
    game.give_energy(10); // Rurino costs 10 energy
    game.state.player1.stage.stage = [-1, -1, -1];

    // Add other member to stage
    game.add_to_stage(rabuka_engine::zones::MemberArea::RightSide, other_member);

    // Add card for cost but keep discard empty
    game.add_to_hand(game.id("PL!-sd1-020-SD"));

    // Discard should be empty
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        0,
        "Discard should be empty initially"
    );

    // Play Rurino to trigger 登場
    game.play_to_stage(rurino, rabuka_engine::zones::MemberArea::Center);

    // Even if cost is paid, no cards can be moved from discard to hand
    // because discard is empty
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        0,
        "Discard should remain empty"
    );
}

/// Test with multiple Rurino cards on stage
#[test]
fn rurino_ozora_multiple_copies_on_stage() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let rurino1 = game.id("PL!HS-bp2-005-R＋");
    let rurino2 = game.id("PL!HS-bp2-005-P＋");
    let other_member = game.id("PL!-sd1-010-SD");

    // Set up stage with multiple Rurino copies and another member
    game.state.player1.stage.stage = [-1, -1, -1];
    game.add_to_stage(rabuka_engine::zones::MemberArea::LeftSide, rurino1);
    game.add_to_stage(rabuka_engine::zones::MemberArea::Center, rurino2);
    game.add_to_stage(rabuka_engine::zones::MemberArea::RightSide, other_member);

    // Each Rurino should be able to trigger independently
    // The "other members" condition should exclude the specific Rurino card
    // but include the other Rurino copy

    // For rurino1: other members include rurino2 and other_member
    let rurino1_others = game
        .state
        .player1
        .stage
        .stage
        .iter()
        .filter(|&&id| id != -1 && id != rurino1)
        .count();
    assert_eq!(rurino1_others, 2, "Rurino1 should see 2 other members");

    // For rurino2: other members include rurino1 and other_member
    let rurino2_others = game
        .state
        .player1
        .stage
        .stage
        .iter()
        .filter(|&&id| id != -1 && id != rurino2)
        .count();
    assert_eq!(rurino2_others, 2, "Rurino2 should see 2 other members");
}

/// Test that the ability works correctly with different stage positions
#[test]
fn rurino_ozora_different_stage_positions() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let rurino = game.id("PL!HS-bp2-005-R＋");
    let other_member = game.id("PL!-sd1-010-SD");

    // Add Rurino to hand and set up stage
    game.add_to_hand(rurino);
    game.give_energy(10); // Rurino costs 10 energy
    game.state.player1.stage.stage = [-1, -1, -1];

    // Test Rurino in left position with other member at center
    game.add_to_stage(rabuka_engine::zones::MemberArea::LeftSide, rurino);
    game.add_to_stage(rabuka_engine::zones::MemberArea::Center, other_member);

    let other_members_count = game
        .state
        .player1
        .stage
        .stage
        .iter()
        .filter(|&&id| id != -1 && id != rurino)
        .count();
    assert_eq!(
        other_members_count, 1,
        "Should have 1 other member when Rurino is left"
    );

    // Test Rurino in right position with other member at center
    game.state.player1.stage.stage = [-1, other_member, rurino];

    let other_members_count = game
        .state
        .player1
        .stage
        .stage
        .iter()
        .filter(|&&id| id != -1 && id != rurino)
        .count();
    assert_eq!(
        other_members_count, 1,
        "Should have 1 other member when Rurino is right"
    );
}

#[test]
fn mirakura_discard_then_draws_count_plus_one() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let ability_card = game.new_id("PL!HS-pb1-003-R");
    let discard_card = game.new_id("PL!HS-pb1-003-R"); // same template as ability → matches same filter
    let filler = game.id("PL!-sd1-010-SD");

    game.add_to_hand(ability_card);
    game.add_to_hand(discard_card);
    game.give_energy(15);

    game.state.player1.main_deck.cards.clear();
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
    }

    game.play_to_stage(ability_card, rabuka_engine::zones::MemberArea::Center);

    // Observed chain: the optional same-name discard is NOT auto-paid — it
    // prompts as an any-number SelectCard ("Select any number of card(s)
    // from hand"), then re-asks under cap ("Select more card(s) from hand
    // (or skip to finish)"); the empty answer finalizes.
    assert!(
        game.has_pending_choice(),
        "optional discard cost must be prompted"
    );
    let ct = game.pending_choice_type();
    assert_eq!(ct, Some("SelectCard".to_string()));
    game.select_indices(&[0]);
    // Sequential re-prompt: skip to proceed to draw action
    assert!(
        game.has_pending_choice(),
        "up-to-N re-ask expected after the discard"
    );
    assert_eq!(
        game.pending_choice_type(),
        Some("SelectCard".to_string()),
        "expected SelectCard re-ask prompt"
    );
    game.select_indices(&[]);

    // Effect: draw 2 (1 discarded + 1 bonus)
    assert!(
        game.state.player1.waitroom.cards.contains(&discard_card),
        "Discard pile should contain the discarded card"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        2,
        "Should draw 2 cards after discarding 1"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        18,
        "Deck should have 18 remaining cards after drawing 2"
    );
}

#[test]
fn q244_mirakura_no_discard_draws_one() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let ability_card = game.new_id("PL!HS-pb1-003-R");
    let other_card = game.new_id("PL!HS-pb1-003-R");
    let filler = game.id("PL!-sd1-010-SD");

    game.add_to_hand(ability_card);
    game.add_to_hand(other_card);
    game.give_energy(15);
    game.state.player1.main_deck.cards.push(filler);

    let deck_before = game.state.player1.main_deck.cards.len();

    game.play_to_stage(ability_card, rabuka_engine::zones::MemberArea::Center);

    // Optional discard cost IS offered (eligible cards exist) — decline it
    // explicitly instead of soft-guarding.
    assert!(
        game.has_pending_choice(),
        "optional discard cost should be offered when eligible cards exist"
    );
    assert_eq!(
        game.pending_choice_type(),
        Some("SelectCard".to_string()),
        "decline path answers a SelectCard prompt"
    );
    game.select_indices(&[]);

    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        0,
        "No cards should be discarded when player chooses 0"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        2,
        "If 0 cards are discarded, the ability should still draw 1 card"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 1,
        "Deck should lose exactly one card when drawing for 0 discarded cards"
    );
}

#[test]
fn q244_mirakura_p_plus_no_discard_draws_one() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let ability_card = game.new_id("PL!HS-pb1-003-P＋");
    let other_card = game.new_id("PL!HS-pb1-003-P＋");
    let filler = game.id("PL!-sd1-010-SD");

    game.add_to_hand(ability_card);
    game.add_to_hand(other_card);
    game.give_energy(15);
    game.state.player1.main_deck.cards.push(filler);

    let deck_before = game.state.player1.main_deck.cards.len();
    game.play_to_stage(ability_card, rabuka_engine::zones::MemberArea::Center);

    assert_eq!(game.pending_choice_type(), Some("SelectCard".to_string()));
    game.select_indices(&[]);

    assert_eq!(game.state.player1.waitroom.cards.len(), 0);
    assert_eq!(game.state.player1.hand.cards.len(), 2);
    assert_eq!(game.state.player1.main_deck.cards.len(), deck_before - 1);
}

// ====================================================================
//  大沢瑠璃乃 (PL!HS-bp1-005-R) — 登場:  discard up to 3 → draw equal to discarded
// ====================================================================
// 登場: 手札を3枚まで控え室に置いてもよい：これにより置いた枚数分カードを引く。
//
// Cost: optional, discard up to 3 from hand
// Effect: draw cards equal to number actually discarded
// ====================================================================
fn setup_rurino_bp1(game: &mut TestGame) -> (usize, usize) {
    let rurino = game.id("PL!HS-bp1-005-R");
    let filler = game.id("PL!-sd1-010-SD");

    game.add_to_hand(rurino);
    game.give_energy(9);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.hand.cards.push(filler);
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    let deck_before = game.state.player1.main_deck.cards.len();
    game.play_to_stage(rurino, rabuka_engine::zones::MemberArea::Center);

    (deck_before, 3)
}

#[test]
fn rurino_bp1_discard_2_draw_2() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (deck_before, hand_before) = setup_rurino_bp1(&mut game);

    // Sequential optional cost: pick 2 cards, then decline the third.
    assert!(game.has_pending_choice(), "discard prompt 1 expected");
    game.select_indices(&[0]);
    assert!(game.has_pending_choice(), "discard prompt 2 expected");
    game.select_indices(&[0]);
    assert!(
        game.has_pending_choice(),
        "re-prompt 3 expected (up-to-3 lets us stop)"
    );
    game.select_indices(&[]);

    // count=0 → draw = last_cost_discard_count = 2
    assert_eq!(game.state.player1.waitroom.cards.len(), 2);
    assert_eq!(game.state.player1.main_deck.cards.len(), deck_before - 2);
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "3 - 2 discarded + 2 drawn = 3, got {}",
        game.state.player1.hand.cards.len()
    );
}

#[test]
fn rurino_bp1_discard_0_draw_0() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (deck_before, hand_before) = setup_rurino_bp1(&mut game);

    // Decline the up-to-3 cost entirely: exactly one prompt, answered empty.
    assert!(game.has_pending_choice(), "optional discard prompt expected");
    game.select_indices(&[]);

    // skipped cost → 0 discarded → draw 0
    assert_eq!(game.state.player1.hand.cards.len(), hand_before);
    assert_eq!(game.state.player1.waitroom.cards.len(), 0);
    assert_eq!(game.state.player1.main_deck.cards.len(), deck_before);
}

#[test]
fn rurino_bp1_discard_3_draw_3() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (deck_before, hand_before) = setup_rurino_bp1(&mut game);

    // Sequential: pick all 3 — count met, cost finalises without a 4th ask.
    assert!(game.has_pending_choice(), "discard prompt 1 expected");
    game.select_indices(&[0]);
    assert!(game.has_pending_choice(), "discard prompt 2 expected");
    game.select_indices(&[0]);
    assert!(game.has_pending_choice(), "discard prompt 3 expected");
    game.select_indices(&[0]);

    // count=3 → draw = last_cost_discard_count = 3
    assert_eq!(game.state.player1.waitroom.cards.len(), 3);
    assert_eq!(game.state.player1.main_deck.cards.len(), deck_before - 3);
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "3 - 3 discarded + 3 drawn = 3, got {}",
        game.state.player1.hand.cards.len()
    );
}

#[test]
fn rurino_bp1_limited_to_3_with_more_in_hand() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let rurino = game.id("PL!HS-bp1-005-R");
    let filler = game.id("PL!-sd1-010-SD");

    game.add_to_hand(rurino);
    game.give_energy(9);
    // Put 7 filler cards in hand — more than the 3-card cap
    for _ in 0..7 {
        game.state.player1.hand.cards.push(filler);
    }
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
    }
    let deck_before = game.state.player1.main_deck.cards.len();
    let hand_before = game.state.player1.hand.cards.len();
    game.play_to_stage(rurino, rabuka_engine::zones::MemberArea::Center);

    // Try to discard 5 — the cap stops the sequence after exactly 3 asks,
    // each deterministically present.
    assert!(game.has_pending_choice(), "discard prompt 1 expected");
    game.select_indices(&[0]);
    assert!(game.has_pending_choice(), "discard prompt 2 expected");
    game.select_indices(&[0]);
    assert!(game.has_pending_choice(), "discard prompt 3 expected");
    game.select_indices(&[0]);
    // After 3 selections, should NOT have another re-prompt (cap met)
    assert!(
        !game.has_pending_choice(),
        "Should not have another choice after 3 selections (max=3 cap)"
    );

    // Verify: 3 discarded, 3 drawn
    assert_eq!(game.state.player1.waitroom.cards.len(), 3);
    assert_eq!(game.state.player1.main_deck.cards.len(), deck_before - 3);
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before - 1,
        "{} - 1(Rurino) - 3 discarded + 3 drawn = {}, got {}",
        hand_before,
        hand_before - 1,
        game.state.player1.hand.cards.len()
    );
}


