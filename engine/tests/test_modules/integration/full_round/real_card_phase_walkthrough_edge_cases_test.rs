//! Edge-case tail of `real_card_phase_walkthrough_and_ability_suite_test.rs`,
//! split out (T6): energy-zone capacity, Umi/Dia real-card flows, revealed-card
//! ownership filtering, choice_condition labels, Kanon/Hanamaru activation
//! filters, Rise Up High turn gate, Kosuzu choose-number. Assertions unchanged.
use crate::helpers::*;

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

// ====================================================================
//  Edge case: energy zone capacity
// ====================================================================

#[test]
fn energy_zone_capacity_handled() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    // Start at 0 energy
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        0,
        "Should start with 0 energy"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "0 active energy"
    );

    // Give maximum energy
    game.give_energy(20);
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        20,
        "Should have max energy"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        20,
        "All should be active"
    );

    // Spend energy (simulate paying a cost)
    game.state.player1.energy_zone.sub_active(5);
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        15,
        "Should have 15 energy after spending 5"
    );
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        20,
        "Total energy cards unchanged"
    );

    // Spend all remaining
    game.state.player1.energy_zone.sub_active(15);
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "Should be 0 after spending all"
    );

    // Try to spend below 0 (should not crash, saturating)
    game.state.player1.energy_zone.sub_active(1);
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "Should stay at 0 (saturating)"
    );
}

#[test]
fn umi_pr014_appear_reveal_and_draw_when_no_live_card() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let umi = game.id("PL!-PR-014-PR");
    let filler = game.id("PL!-sd1-010-SD");

    // Give P1 3 energy and Umi in hand, populate deck
    game.give_energy(3);
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(umi);
    game.state.player1.main_deck.cards.clear();
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    let deck_before = game.state.player1.main_deck.cards.len();

    // Opponent has exactly 3 non-live cards in hand
    game.state.player2.hand.cards.clear();
    game.state.player2.hand.cards.push(filler);
    game.state.player2.hand.cards.push(filler);
    game.state.player2.hand.cards.push(filler);

    // Play Umi to stage (cost 2, 登場 trigger fires)
    game.state.player1.stage.stage = [-1, -1, -1];
    game.play_to_stage(umi, rabuka_engine::zones::MemberArea::LeftSide);

    // 登場 trigger: reveal 3 from opponent's hand → no live cards → draw 1.
    // The reveal resolves automatically — no prompts.
    assert!(!game.has_pending_choice(), "reveal must not prompt");

    // Umi cost is 2, we had 3 energy
    let energy_after = game.state.player1.energy_zone.active_count();
    assert_eq!(
        energy_after, 1,
        "Should have 1 active energy after paying cost 2"
    );

    // P1 should have drawn 1 card (no live cards in opponent's revealed hand)
    assert_eq!(
        game.state.player1.hand.len(),
        1,
        "P1 should draw 1 card when no live card revealed"
    );

    // Deck decreased by 1
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 1,
        "Deck should have 1 less card"
    );

    // Revealed cards should be in game state
    assert_eq!(
        game.state.revealed_cards.len(),
        3,
        "3 cards should be in revealed_cards"
    );

    // Opponent hand still has 3 cards (reveal doesn't remove from hand)
    assert_eq!(
        game.state.player2.hand.len(),
        3,
        "P2 should still have 3 cards in hand (revealed, not removed)"
    );
    assert!(!game.has_pending_choice(), "No pending choices expected");
}

#[test]
fn umi_pr014_appear_reveal_no_draw_when_live_card_present() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let umi = game.id("PL!-PR-014-PR");
    let filler = game.id("PL!-sd1-010-SD");
    let live_card = game.id("PL!-bp3-026-L"); // LovePeace live card

    // Give P1 3 energy and Umi in hand, populate deck
    game.give_energy(3);
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(umi);
    game.state.player1.main_deck.cards.clear();
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }

    // Opponent has 3 cards: 2 non-live + 1 live card
    game.state.player2.hand.cards.clear();
    game.state.player2.hand.cards.push(filler);
    game.state.player2.hand.cards.push(live_card);
    game.state.player2.hand.cards.push(filler);

    // Play Umi to stage
    game.state.player1.stage.stage = [-1, -1, -1];
    game.play_to_stage(umi, rabuka_engine::zones::MemberArea::LeftSide);

    // Reveal resolves automatically — no prompts even when a live card
    // is among the revealed cards (the draw is simply suppressed).
    assert!(!game.has_pending_choice(), "reveal must not prompt");

    // P1 should NOT draw because a live card was among the revealed cards
    assert_eq!(
        game.state.player1.hand.len(),
        0,
        "P1 should NOT draw when live card revealed"
    );

    // Revealed cards should contain the live card
    assert!(
        game.state.revealed_cards.contains(&live_card),
        "Live card should be among revealed cards"
    );

    assert!(!game.has_pending_choice(), "No pending choices expected");
}

#[test]
fn umi_pr014_appear_reveal_with_choice_when_more_cards_than_count() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let umi = game.id("PL!-PR-014-PR");
    let filler = game.id("PL!-sd1-010-SD");

    // Give P1 3 energy and Umi in hand, populate deck
    game.give_energy(3);
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(umi);
    game.state.player1.main_deck.cards.clear();
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }

    // Opponent has 5 cards (more than count=3, forces choice)
    game.state.player2.hand.cards.clear();
    for _ in 0..5 {
        game.state.player2.hand.cards.push(filler);
    }

    // Play Umi to stage
    game.state.player1.stage.stage = [-1, -1, -1];
    game.play_to_stage(umi, rabuka_engine::zones::MemberArea::LeftSide);

    // Should have a pending choice to select 3 cards from opponent's hand
    assert!(
        game.has_pending_choice(),
        "Should have a choice to select 3 from opponent's hand"
    );

    let choice = game.state.get_pending_choice().unwrap();
    match choice {
        rabuka_engine::ability::types::Choice::SelectCard {
            count: c,
            blind,
            is_reveal: reveal,
            zone,
            ..
        } => {
            assert_eq!(*c, 3, "Should select 3 cards");
            assert!(*blind, "Choice should be blind (can't see card identities)");
            assert!(*reveal, "Choice should be marked as reveal");
            assert_eq!(zone, "hand", "Zone should be opponent's hand");
        }
        _ => panic!("Expected SelectCard choice, got {:?}", choice),
    }

    // Select 3 cards sequentially to test re-prompt preserves blind, is_reveal, target
    // Pick card at index 0
    game.select_indices(&[0]);

    // Re-prompt should preserve blind/is_reveal/target
    assert!(
        game.has_pending_choice(),
        "Sequential re-prompt should appear"
    );
    let re_prompt_choice = game.state.get_pending_choice().unwrap();
    match &re_prompt_choice {
        rabuka_engine::ability::types::Choice::SelectCard {
            count: c,
            blind: b,
            is_reveal: r,
            zone: z,
            target_player_id: t,
            ..
        } => {
            assert_eq!(*c, 2, "Re-prompt should ask for 2 more cards");
            assert!(*b, "Re-prompt should preserve blind=true");
            assert!(*r, "Re-prompt should preserve is_reveal=true");
            assert_eq!(z, "hand", "Re-prompt should still target hand");
            assert_eq!(
                t.as_deref(),
                Some("opponent"),
                "Re-prompt should target opponent, got {:?}",
                t
            );
        }
        _ => panic!("Expected SelectCard re-prompt, got {:?}", re_prompt_choice),
    }

    // Pick another card
    game.select_indices(&[1]);

    // Another re-prompt for the last card
    assert!(game.has_pending_choice(), "Second re-prompt should appear");
    let re_prompt2 = game.state.get_pending_choice().unwrap();
    match &re_prompt2 {
        rabuka_engine::ability::types::Choice::SelectCard {
            count: c, blind: b, ..
        } => {
            assert_eq!(*c, 1, "Second re-prompt should ask for 1 more");
            assert!(*b, "Second re-prompt should preserve blind");
        }
        _ => panic!("Expected SelectCard re-prompt, got {:?}", re_prompt2),
    }

    // Pick the third card
    game.select_indices(&[2]);

    // No live cards among the 3 selected → should draw 1
    assert_eq!(
        game.state.player1.hand.len(),
        1,
        "P1 should draw 1 when no live card in selected 3"
    );
    assert_eq!(
        game.state.revealed_cards.len(),
        3,
        "Exactly 3 cards should be revealed"
    );
    assert!(!game.has_pending_choice(), "No pending choices expected");
}

// ====================================================================
//  黒澤ダイヤ (PL!S-sd1-004-SD) — LiveStart: optional draw, conditional deck_top
// ====================================================================
// ライブ開始時: カードを1枚引いてもよい。そうした場合、手札2枚を好きな順番で
//   デッキの上に置く。(conditional sequential: draw optional, move_cards hand→deck_top)
// ====================================================================

#[test]
fn dia_sd1_optional_draw_skip_skips_movement() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let dia = game.id("PL!S-sd1-004-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [-1, -1, -1];
    game.add_to_hand(dia);
    // Two extra fillers in hand for deck_top placement test
    game.state.player1.hand.cards.push(filler);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.hand.cards.push(filler); // one more filler as live card
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.give_energy(13);
    game.play_to_stage(dia, rabuka_engine::zones::MemberArea::Center);
    // Deck: 10 fillers, Hand after play_to_stage: [filler, filler, filler] (3)

    // Advance to LiveCardSet (passes through Draw phase which draws 1 card → deck=9, hand=4)
    game.pass();
    game.pass();
    game.pass();
    game.pass();
    game.pass();

    game.set_live_card(filler); // removes 1 filler from hand → hand=3
    game.pass();
    game.pass();

    assert!(
        game.has_pending_choice(),
        "Dia's optional draw should appear"
    );
    game.select_option(0); // skip draw

    assert!(!game.has_pending_choice());
    // Deck: 10 - 1 (Draw phase) = 9 (no draw from skipped ability)
    assert_eq!(game.state.player1.main_deck.len(), 9, "Deck should be 9");
    // Hand: 3 (after play_to_stage) + 1 (Draw) - 1 (set_live_card) = 3
    assert_eq!(game.state.player1.hand.len(), 3, "Hand unchanged");
}

#[test]
fn dia_sd1_optional_draw_pay_then_deck_top() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let dia = game.id("PL!S-sd1-004-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [-1, -1, -1];
    game.add_to_hand(dia);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.hand.cards.push(filler); // one more as live card
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.give_energy(13);
    game.play_to_stage(dia, rabuka_engine::zones::MemberArea::Center);
    // Hand: [filler,filler,filler] (3), Deck: 10

    game.pass();
    game.pass();
    game.pass();
    game.pass();
    game.pass();
    // Draw phase draws 1 → Deck=9, Hand=4
    game.set_live_card(filler); // Hand=3
    game.pass();
    game.pass();

    assert_eq!(game.pending_choice_type(), Some("SelectTarget".to_string()));
    game.select_option(1); // pay (draw) → Deck=8, Hand=4

    assert_eq!(game.pending_choice_type(), Some("SelectCard".to_string()));
    assert!(!game.state.player1.hand.cards.is_empty());

    game.try_select_indices(&[0, 1]).unwrap(); // place 2 on deck → Deck=10, Hand=2
    assert_eq!(game.pending_choice_type(), Some("SelectTarget".to_string()));
    game.select_option(0);

    assert!(!game.has_pending_choice());

    // Final: 10 - 1 - 1 + 2 = 10
    assert_eq!(game.state.player1.main_deck.len(), 10);
    // Hand: 3 + 1 - 1 + 1 - 2 = 2
    assert_eq!(game.state.player1.hand.len(), 2);
}

// ── Revealed_cards filtered by player ownership when cheer_buf is empty ──

#[test]
fn revealed_cards_filtered_by_player_ownership() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let p1_card = game.id("PL!SP-sd1-019-SD");
    let p2_card = game.id("PL!SP-sd1-020-SD");

    // Put both players' cards into their own discard so zone-ownership check passes
    game.state.player1.waitroom.cards.push(p1_card);
    game.state.player2.waitroom.cards.push(p2_card);

    // Populate revealed_cards with both players' cards
    // Leave per-player cheer_bufs empty to force the fallback path
    game.state.push_revealed_card(p1_card, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    game.state.push_revealed_card(p2_card, None, false, Some(1), rabuka_engine::game_state::RevealType::Yell);

    // Inject a SelectCard choice for the revealed_cards zone targeting self
    let choice = rabuka_engine::ability::types::Choice::select_cards(
        "revealed_cards",
        1,
        "Select 1 card",
        false,
    )
    .target_player_id(Some("self".to_string()))
    .build();
    game.state.ability_queue.pause_for_choice(choice);

    // Set choice_player_id so generate_possible_actions resolves "self" to P1
    if let Some(entry) = game.state.ability_queue.current_entry_mut() {
        entry.choice_player_id = Some("p1".into());
    }

    // Generate possible actions and check which cards are selectable
    let actions = rabuka_engine::game_setup::generate_possible_actions(&game.state);
    let select_actions: Vec<_> = actions
        .iter()
        .filter(|a| a.action_type == rabuka_engine::game_setup::ActionType::ChoiceSelect)
        .collect();

    // Only P1's card should be selectable (p2_card is not in P1's zones)
    assert_eq!(
        select_actions.len(),
        1,
        "Only P1's card should be selectable"
    );
    assert_eq!(
        select_actions[0]
            .parameters
            .as_ref()
            .and_then(|p| p.card_id),
        Some(p1_card),
        "P1's card should be selectable"
    );
}

// ── choice_condition cost shows proper option labels ──

#[test]
fn choice_condition_shows_proper_labels_in_actions() {
    use rabuka_engine::ability::types::Choice;
    use rabuka_engine::game_setup::{generate_possible_actions, ActionType};

    let db = load_real_database();
    let mut game = TestGame::new(db);

    // Inject a choice_condition SelectTarget with option labels
    let choice = Choice::SelectTarget {
        target: "choice_condition".to_string(),
        description: "Choose cost option: このメンバーをウェイトにする OR 手札を1枚控え室に置く"
            .to_string(),
        description_en: None,
        description_ja: None,
        allow_skip: false,
        options: Some(vec![
            "このメンバーをウェイトにする".to_string(),
            "手札を1枚控え室に置く".to_string(),
        ]),
    };
    game.state.ability_queue.pause_for_choice(choice);

    // Generate actions and verify they show the actual option labels
    let actions = generate_possible_actions(&game.state);
    let option_actions: Vec<_> = actions
        .iter()
        .filter(|a| a.action_type == ActionType::ChoiceOption)
        .collect();

    assert_eq!(option_actions.len(), 2, "Two option buttons");
    assert!(
        option_actions[0].description.contains("ウェイトにする"),
        "First option should be 'wait this member'"
    );
    assert!(
        option_actions[1].description.contains("控え室に置く"),
        "Second option should be 'discard from hand'"
    );
}


