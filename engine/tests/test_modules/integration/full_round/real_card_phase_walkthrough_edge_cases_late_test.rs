//! Tail of `real_card_phase_walkthrough_edge_cases_test.rs` (T6 split):
//! Kanon choice-condition activation, Hanamaru score-icon filter, Ai Screaam
//! both-sides blade, Rise Up High turn gate, Kosuzu choose-number. Assertions
//! unchanged; advance helpers duplicated from that file.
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

// ── Kanon activation: choice_condition cost — discard option creates card selection ──

#[test]
fn kanon_activation_choice_condition_discard_flow() {
    use rabuka_engine::game_setup::ActionType;

    let db = load_real_database();
    let mut game = TestGame::new(db);

    let kanon = game.id("PL!SP-bp5-001-R+");
    let filler = game.id("PL!-sd1-010-SD");
    let cheap = game.id("PL!SP-sd1-019-SD");

    // Put kanon in hand and play to stage
    game.state.player1.hand.cards.push(kanon);
    // Add some cards to hand (one for the discard cost option)
    game.state.player1.hand.cards.push(cheap);
    game.state.player1.hand.cards.push(filler);

    // Put wait energy — make 5 of 15 wait
    game.give_energy(15);
    game.state.player1.energy_zone.set_active_count(10);

    // Manually place kanon on stage to avoid triggering debut ability
    game.state.player1.stage.stage[0] = kanon;
    game.state.player1.hand.cards.retain(|id| *id != kanon);

    // Activate kanon's 起動 ability
    game.activate_ability(kanon);

    // Should be a choice_condition with proper labels (not Yes/No)
    let actions = rabuka_engine::game_setup::generate_possible_actions(&game.state);
    let option_actions: Vec<_> = actions
        .iter()
        .filter(|a| a.action_type == ActionType::ChoiceOption)
        .collect();

    assert_eq!(
        option_actions.len(),
        2,
        "Two cost options should be shown with their labels"
    );
    // Verify we see one of the actual cost option texts
    let all_descriptions: String = option_actions
        .iter()
        .map(|a| a.description.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        all_descriptions.contains("ウェイト") || all_descriptions.contains("wait"),
        "Option labels should contain the actual cost text"
    );

    // Select the discard option (index 1 = 手札を1枚控え室に置く)
    game.select_option(1);

    // Should now show a SelectCard choice to pick which card to discard
    assert_eq!(
        game.pending_choice_type(),
        Some("SelectCard".to_string()),
        "Discard option should create a card selection prompt"
    );

    // Select the cheap card to discard
    game.select_indices(&[0]);

    // Effect should resolve: activate 1 energy
    assert!(
        !game.has_pending_choice(),
        "Effect should resolve after discard"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        11,
        "One wait energy should be activated"
    );
    // The selected card should be in discard (waitroom)
    assert!(
        game.state.player1.waitroom.cards.contains(&cheap),
        "Discarded card should be in waitroom"
    );
}

#[test]
fn kanon_activation_choice_condition_wait_option() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let kanon = game.id("PL!SP-bp5-001-R+");

    game.state.player1.hand.cards.push(kanon);
    game.give_energy(15);
    game.state.player1.energy_zone.set_active_count(10);

    // Manually place kanon on stage without triggering debut ability
    game.state.player1.stage.stage[0] = kanon;
    game.state.player1.hand.cards.retain(|id| *id != kanon);

    // Activate kanon's 起動 ability
    game.activate_ability(kanon);

    // Select the wait option (index 0 = このメンバーをウェイトにする)
    game.select_option(0);

    // Effect should resolve: activate 1 energy
    assert!(
        !game.has_pending_choice(),
        "Effect should resolve after paying wait cost"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        11,
        "One wait energy should be activated"
    );
    // Kanon should be in wait state
    assert_eq!(
        game.state.mods.get_orientation_modifier(kanon),
        Some("wait"),
        "Kanon should be in wait state"
    );
}

/// idx 171 (Anniversary2026 QA): NEITHER branch payable — Kanon
/// already waited AND hand empty. The activation must be refused
/// outright (no offer, no partial charge), not offered-and-fizzled.
#[test]
fn kanon_activation_neither_branch_payable_refused() {
    use rabuka_engine::game_setup::ActionType;

    let db = load_real_database();
    let mut game = TestGame::new(db);

    let kanon = game.id("PL!SP-bp5-001-R\u{ff0b}");
    game.assert_card_identity(kanon, "PL!SP-bp5-001-R\u{ff0b}");

    game.state.player1.stage.stage[0] = kanon;
    game.state.mods.orientation_modifiers.insert(
        kanon,
        rabuka_engine::core::game_modifiers::CardOrientation::Wait,
    );
    game.give_energy(15);
    game.state.player1.energy_zone.set_active_count(10);
    assert!(game.state.player1.hand.cards.is_empty(), "precondition: hand empty");

    let offers = rabuka_engine::game_setup::generate_possible_actions(&game.state)
        .iter()
        .filter(|a| {
            a.action_type == ActionType::UseAbility
                && a.parameters.as_ref().and_then(|p| p.card_id) == Some(kanon)
        })
        .count();
    assert_eq!(
        offers, 0,
        "waited self + empty hand: no choice branch is payable, activation must not be offered"
    );

    let result = game.try_activate_ability(kanon);
    assert!(result.is_err(), "activation refused outright, got {result:?}");
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        10,
        "nothing charged, nothing activated"
    );
}

/// idx 171 single-branch: Kanon waited but hand has a card — only
/// the discard branch is offered; paying it activates 1 energy.
#[test]
fn kanon_activation_waited_self_only_discard_branch_offered() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let kanon = game.id("PL!SP-bp5-001-R\u{ff0b}");
    game.assert_card_identity(kanon, "PL!SP-bp5-001-R\u{ff0b}");
    let cheap = game.id("PL!SP-sd1-019-SD");

    game.state.player1.stage.stage[0] = kanon;
    game.state.mods.orientation_modifiers.insert(
        kanon,
        rabuka_engine::core::game_modifiers::CardOrientation::Wait,
    );
    game.state.player1.hand.cards.push(cheap);
    game.give_energy(15);
    game.state.player1.energy_zone.set_active_count(10);

    game.activate_ability(kanon);
    assert!(game.has_pending_choice(), "choice prompt expected");

    // Only the discard branch is payable: exactly one option offered.
    let actions = rabuka_engine::game_setup::generate_possible_actions(&game.state);
    let option_actions: Vec<_> = actions
        .iter()
        .filter(|a| a.action_type == rabuka_engine::game_setup::ActionType::ChoiceOption)
        .collect();
    assert_eq!(
        option_actions.len(),
        1,
        "waited self: only the discard branch may be offered"
    );

    game.select_option(0);
    assert_eq!(
        game.pending_choice_type(),
        Some("SelectCard".to_string()),
        "discard branch prompts for the hand card"
    );
    game.select_indices(&[0]);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        11,
        "one wait energy activated via the discard branch"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&cheap),
        "discarded card in waitroom"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(kanon),
        Some("wait"),
        "Kanon remains waited (she did not pay the wait branch — already waited)"
    );
}

// ── Hanamaru: activation ability filters by score icon in discard ──

#[test]
fn hanamaru_score_icon_filter() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let hanamaru = game.id("PL!S-sd1-007-SD");
    let filler = game.id("PL!-sd1-010-SD");

    // Aqours live card WITH score icon → should be selectable
    let score_live = game.id("PL!S-bp2-024-L");
    // Aqours live card WITHOUT score icon → should NOT be selectable
    let no_score_live = game.id("PL!S-bp2-026-L");
    // Member card from same series → should NOT be selectable
    let member = game.id("PL!S-bp2-015-PR");

    // Hand: hanamaru + 2 cards to discard for cost
    game.state.player1.hand.cards.push(hanamaru);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.hand.cards.push(filler);

    // Discard: one score live, one non-score live, one member
    game.state.player1.waitroom.cards.push(score_live);
    game.state.player1.waitroom.cards.push(no_score_live);
    game.state.player1.waitroom.cards.push(member);

    game.give_energy(15);

    // Manually place hanamaru on stage
    game.state.player1.stage.stage[0] = hanamaru;
    game.state.player1.hand.cards.retain(|id| *id != hanamaru);

    // Verify the card has the ability with card_property: has_score_icon
    {
        let card_data = game.state.card_database.get_card(hanamaru).unwrap();
        let has_ability = card_data.resolved_abilities().any(|a| {
            a.effect
                .as_ref()
                .is_some_and(|e| e.filter().card_property.as_deref() == Some("has_score_icon"))
        });
        assert!(
            has_ability,
            "hanamaru must have ability with card_property=has_score_icon"
        );
    }

    // Activate 起動 ability
    game.activate_ability(hanamaru);

    // Cost: Select 2 cards from hand to discard
    assert_eq!(
        game.pending_choice_type(),
        Some("SelectCard".to_string()),
        "Cost: select 2 cards from hand"
    );
    game.select_indices(&[0, 1]);

    // No pending choice — exactly 1 candidate matched (score_live), so auto-selected.
    assert!(
        !game.has_pending_choice(),
        "Effect should auto-select when exactly 1 card matches filter"
    );

    // Verify: score_live moved from waitroom to hand
    assert!(
        !game.state.player1.waitroom.cards.contains(&score_live),
        "score icon live card should have been moved out of discard"
    );
    assert!(
        game.state.player1.hand.cards.contains(&score_live),
        "score icon live card should be in hand"
    );

    // Verify: non-score live and member remain in discard
    assert!(
        game.state.player1.waitroom.cards.contains(&no_score_live),
        "non-score live card should remain in discard"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&member),
        "member card should remain in discard"
    );
}

#[test]
fn ai_screeam_soreigai_all_members_on_both_sides_gain_blade() {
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
    let p1_a = game.id("PL!-sd1-013-SD");
    let p1_b = game.id("PL!-sd1-014-SD");
    let p1_c = game.id("PL!-sd1-015-SD");
    let p2_a = game.id("PL!-sd1-016-SD");
    let p2_b = game.id("PL!-sd1-017-SD");
    let p2_c = game.id("PL!-sd1-018-SD");

    // Full stage: 3 members each
    game.state.player1.stage.stage = [p1_a, p1_b, p1_c];
    game.state.player2.stage.stage = [p2_a, p2_b, p2_c];

    game.state.player1.hand.cards.push(screeam);
    game.state.player1.hand.cards.push(filler);
    game.state.player2.hand.cards.push(filler);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(screeam);
    advance_to_live_start(&mut game);
    assert!(game.has_pending_choice());

    // Option 2: それ以外 → all members on both sides gain blade
    game.select_option(2);

    assert!(
        !game.has_pending_choice(),
        "No more pending choices after blade gain"
    );

    // All 3 P1 members should have blade
    assert_eq!(game.state.mods.get_blade_modifier(p1_a), 1, "P1 left: exactly one blade");
    assert_eq!(game.state.mods.get_blade_modifier(p1_b), 1, "P1 center: exactly one blade");
    assert_eq!(game.state.mods.get_blade_modifier(p1_c), 1, "P1 right: exactly one blade");

    // All 3 P2 members should have blade
    assert_eq!(game.state.mods.get_blade_modifier(p2_a), 1, "P2 left: exactly one blade");
    assert_eq!(game.state.mods.get_blade_modifier(p2_b), 1, "P2 center: exactly one blade");
    assert_eq!(game.state.mods.get_blade_modifier(p2_c), 1, "P2 right: exactly one blade");
}

/// Rise Up High! (PL!N-bp4-029-L): Turn 1 live start → score +1 and
/// 虹ヶ咲 member gains blade.
#[test]
fn rise_up_high_turn1_score_and_blade() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!N-bp4-029-L");
    let niji_member = game.id("PL!N-bp1-016-N"); // 朝香果林 (DiverDiva, 虹ヶ咲)
    let filler = game.id("PL!-sd1-010-SD");

    // 虹ヶ咲 member on stage center
    game.state.player1.stage.stage = [-1, niji_member, -1];

    // Live card in hand, filler for deck
    game.state.player1.hand.cards.push(live);
    game.state.player1.hand.cards.push(filler);
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }

    // Advance to turn 1 live start
    assert_eq!(game.state.turn_number, 1);
    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live);
    advance_to_live_start(&mut game);

    // Ability should fire: condition checks turn_number == 1
    // Score +1
    let live_id = game.state.player1.live_card_zone.cards[0];
    assert_eq!(
        game.state.mods.get_score_modifier(live_id),
        1,
        "「このカードのスコアを＋１し」 — exactly +1"
    );

    // Blade gain on the 虹ヶ咲 member
    assert_eq!(
        game.state.mods.get_blade_modifier(niji_member),
        1,
        "one printed ブレード icon -> exactly one blade"
    );
}

/// Rise Up High! (PL!N-bp4-029-L) must NOT fire on turn 2 or later.
///
/// The companion test above only covers turn 1, where the ability firing is the
/// CORRECT outcome — so it cannot catch a gate that fails open. The card's text
/// is 「このゲームの1ターン目のライブフェイズの場合」, which the parser emits as
/// `condition.turn_number = 1`, and `evaluate_temporal_condition` gates on
/// `turn_number == 1`. This test is the negative half: same board, turn 2.
#[test]
fn rise_up_high_does_not_fire_on_turn_2() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!N-bp4-029-L");
    let niji_member = game.id("PL!N-bp1-016-N"); // 朝香果林 (DiverDiva, 虹ヶ咲)
    let filler = game.id("PL!-sd1-010-SD");

    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }

    // Ride out round 1 WITHOUT setting a live, so nothing from turn 1 can
    // contribute score or blade to the turn-2 baseline.
    for _ in 0..60 {
        if game.state.turn_number >= 2 && game.state.current_phase.to_string() == "Main" {
            break;
        }
        // `drain_auto_ability_choices` no-ops on an empty queue and stops on any
        // non-auto-ability prompt, so the `if has_pending_choice()` wrapper was
        // behaviourally dead.
        game.drain_auto_ability_choices();
        game.pass();
    }
    assert_eq!(
        game.state.turn_number, 2,
        "expected turn 2 Main, got turn {} phase {}",
        game.state.turn_number,
        game.state.current_phase
    );
    assert_eq!(game.state.mods.get_score_modifier(live), 0);
    assert_eq!(game.state.mods.get_blade_modifier(niji_member), 0);

    // Turn 2: the 虹ヶ咲 member is on stage, so the ONLY thing that can stop the
    // ability is the turn gate.
    game.state.player1.stage.stage = [-1, niji_member, -1];
    game.state.player1.hand.cards.push(live);
    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live);
    advance_to_live_start(&mut game);
    game.drain_auto_ability_choices();

    assert_eq!(
        game.state.mods.get_score_modifier(live), 0,
        "Rise Up High! must not add score on turn 2 (turn gate failed open)"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(niji_member), 0,
        "Rise Up High! must not grant a blade on turn 2 (turn gate failed open)"
    );
}

// ====================================================================
// Kosuzu choose number — live_start, reveal top deck, compare cost
// ====================================================================
fn setup_kosuzu_test(game: &mut TestGame, top_deck_card: Option<i16>) -> (i16, i16) {
    let fill = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(fill);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(fill);
    }
    let kosuzu = game.id("PL!HS-pb1-005-R");
    if let Some(tc) = top_deck_card {
        game.state.player1.main_deck.cards.insert(0, tc);
    }
    game.give_energy(11);
    game.state.player1.hand.cards.push(kosuzu);
    game.play_to_stage(kosuzu, rabuka_engine::zones::MemberArea::Center);
    (kosuzu, fill)
}

fn advance_to_live_start_from_main(game: &mut TestGame) {
    game.pass(); // Main→Active
    game.pass(); // Active→Energy
    game.pass(); // Energy→Draw
    game.pass(); // Draw→Main
    game.pass(); // Main→LiveCardSet
    game.pass(); // LiveCardSet→LiveCardSet2
    game.pass(); // LiveCardSet2→LiveStart
}

#[test]
fn kosuzu_choose_number_adds_to_hand() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let top_card = game.id("PL!HS-sd1-013-SD");
    let (kosuzu, _) = setup_kosuzu_test(&mut game, Some(top_card));
    advance_to_live_start_from_main(&mut game);
    assert!(game.has_pending_choice());
    game.select_generated(0);
    assert!(!game.has_pending_choice());
    assert!(game.state.player1.hand.cards.contains(&top_card));
    assert_eq!(game.state.mods.get_blade_modifier(kosuzu), 0);
}

#[test]
fn kosuzu_choose_number_gains_blade() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let top_card = game.id("PL!HS-sd1-013-SD");
    let (kosuzu, _) = setup_kosuzu_test(&mut game, Some(top_card));
    advance_to_live_start_from_main(&mut game);
    assert!(game.has_pending_choice());
    game.select_generated(9);
    assert!(!game.has_pending_choice());
    assert!(!game.state.player1.hand.cards.contains(&top_card));
    assert_eq!(
        game.state.player1.main_deck.cards[0], top_card,
        "card returned to top of deck"
    );
    // The printed clause carries TWO ブレード icons, so exactly 2 — `> 0`
    // would pass for a single icon and hide a dropped duplicate.
    assert_eq!(game.state.mods.get_blade_modifier(kosuzu), 2);
}

#[test]
fn kosuzu_equal_choice_both_effects() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let top_card = game.id("PL!-sd1-010-SD");
    let (kosuzu, _) = setup_kosuzu_test(&mut game, Some(top_card));
    advance_to_live_start_from_main(&mut game);
    assert!(game.has_pending_choice());
    game.select_generated(3);
    assert!(!game.has_pending_choice());
    assert!(game.state.player1.hand.cards.contains(&top_card));
    // The printed clause carries TWO ブレード icons, so exactly 2 — `> 0`
    // would pass for a single icon and hide a dropped duplicate.
    assert_eq!(game.state.mods.get_blade_modifier(kosuzu), 2);
}
