/// Tests for 葉月 恋 (PL!SP-bp5-005-R＋) ab#0
///
/// ab#0 (起動/ターン1): Cost: discard 3 from deck top.
///   Until live end, for each discarded Liella! member, gain 1 blade.
use crate::helpers::*;
use rabuka_engine::game_setup::ActionType;
use rabuka_engine::turn::TurnEngine;

/// ab#0: Activate, discard 3 from deck. 2 are Liella! members → gain 2 blade.
#[test]
fn hazuki_activate_two_liella_discarded_gain_2_blade() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let hazuki = game.id("PL!SP-bp5-005-R＋");
    let filler = game.id("PL!-sd1-010-SD");
    let liella = game.id("PL!SP-bp1-004-R");

    game.state.player1.stage.stage[1] = hazuki;
    game.state.player1.hand.cards.push(filler);
    game.state.player1.main_deck.cards.clear();
    game.state.player1.main_deck.cards.push(liella);
    game.state.player1.main_deck.cards.push(liella);
    game.state.player1.main_deck.cards.push(filler);
    game.give_energy(13);

    TurnEngine::execute_main_phase_action(
        &mut game.state,
        &ActionType::UseAbility,
        Some(hazuki),
        None,
        None,
        None,
    )
    .expect("activate");

    let blade_val = game
        .state
        .mods
        .blade_modifiers
        .get(&hazuki)
        .map_or(0, rabuka_engine::core::game_modifiers::ModifierEntry::total);
    assert_eq!(
        blade_val, 2,
        "2 Liella! members discarded → 2 blade on activating card"
    );
}

/// ab#0: 0 Liella! members discarded → 0 blade gained.
#[test]
fn hazuki_activate_no_liella_discarded_gain_0_blade() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let hazuki = game.id("PL!SP-bp5-005-R＋");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage[1] = hazuki;
    game.state.player1.hand.cards.push(filler);
    game.state.player1.main_deck.cards.clear();
    for _ in 0..3 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.give_energy(13);

    TurnEngine::execute_main_phase_action(
        &mut game.state,
        &ActionType::UseAbility,
        Some(hazuki),
        None,
        None,
        None,
    )
    .expect("activate");

    let blade_val = game
        .state
        .mods
        .blade_modifiers
        .get(&hazuki)
        .map_or(0, rabuka_engine::core::game_modifiers::ModifierEntry::total);
    assert_eq!(blade_val, 0, "0 Liella! members discarded → 0 blade");
}

/// ab#0: Not enough cards in deck — cost fails, ability is not applied.
#[test]
fn hazuki_activate_not_enough_deck_no_blade() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let hazuki = game.id("PL!SP-bp5-005-R＋");

    game.state.player1.stage.stage[1] = hazuki;
    game.state.player1.main_deck.cards.clear(); // 0 cards
    game.give_energy(13);

    let result = TurnEngine::execute_main_phase_action(
        &mut game.state,
        &ActionType::UseAbility,
        Some(hazuki),
        None,
        None,
        None,
    );
    assert!(
        result.is_err(),
        "mill-3 cost with an empty deck must be refused outright, got {result:?}"
    );
    assert!(
        game.state.player1.waitroom.cards.is_empty(),
        "nothing milled on refusal"
    );

    let blade_val = game
        .state
        .mods
        .blade_modifiers
        .get(&hazuki)
        .map_or(0, rabuka_engine::core::game_modifiers::ModifierEntry::total);
    assert_eq!(blade_val, 0, "Cost failed → no blade applied");
}

/// idx 176 use_limit (Anniversary2026 QA): ターン1回 — a second
/// activation the same turn is not offered and does not mill again.
#[test]
fn hazuki_activate_use_limit_blocks_second_activation() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let hazuki = game.id("PL!SP-bp5-005-R＋");
    let filler = game.id("PL!-sd1-010-SD");
    let liella = game.id("PL!SP-bp1-004-R");

    game.state.player1.stage.stage[1] = hazuki;
    game.state.player1.main_deck.cards.clear();
    for _ in 0..3 {
        game.state.player1.main_deck.cards.push(liella);
    }
    for _ in 0..6 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.give_energy(13);

    TurnEngine::execute_main_phase_action(
        &mut game.state,
        &ActionType::UseAbility,
        Some(hazuki),
        None,
        None,
        None,
    )
    .expect("first activation");
    let blade_val = game
        .state
        .mods
        .blade_modifiers
        .get(&hazuki)
        .map_or(0, rabuka_engine::core::game_modifiers::ModifierEntry::total);
    assert_eq!(blade_val, 3, "first activation: 3 Liella! milled -> 3 blades");
    let deck_after_first = game.state.player1.main_deck.cards.len();

    let offers = rabuka_engine::game_setup::generate_possible_actions(&game.state)
        .iter()
        .filter(|a| {
            a.action_type == ActionType::UseAbility
                && a.parameters.as_ref().and_then(|p| p.card_id) == Some(hazuki)
        })
        .count();
    assert_eq!(offers, 0, "ターン1回: not offered a second time this turn");

    let result = game.try_activate_ability(hazuki);
    assert!(result.is_err(), "second activation refused, got {result:?}");
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_after_first,
        "no second mill"
    );
}

#[test]
fn q233_declined_optional_energy_allows_second_trigger_same_turn() {
    for suffix in ["AR", "P", "R＋", "SEC"] {
        let db = load_real_database();
        let mut game = TestGame::new(db);
        let card_no = format!("PL!SP-bp5-005-{suffix}");
        let hazuki = game.id(&card_no);
        let first = game.new_id("PL!-sd1-010-SD");
        let second = game.new_id("PL!-sd1-010-SD");

        game.state.player1.stage.stage[1] = hazuki;
        game.give_energy(2);

        game.state.player1.hand.cards.push(first);
        game.state.player1.hand.cards.retain(|id| *id != first);
        game.state.player1.waitroom.cards.push(first);
        game.state.set_recently_moved_cards(vec![first]);
        game.state.recently_moved_from_zone = Some("hand".to_string());
        fire_trigger(
            &mut game,
            hazuki,
            rabuka_engine::core::types::AbilityTrigger::Auto,
            "自動",
        );

        assert!(game.has_pending_choice(), "{card_no}: first trigger prompt");
        game.select_option(0);
        assert!(!game.has_pending_choice());
        assert_eq!(game.state.player1.energy_zone.active_count(), 2);
        assert_eq!(game.state.ability_uses_used(hazuki, 1), 0);

        game.state.player1.hand.cards.push(second);
        game.state.player1.hand.cards.retain(|id| *id != second);
        game.state.player1.waitroom.cards.push(second);
        game.state.set_recently_moved_cards(vec![second]);
        game.state.recently_moved_from_zone = Some("hand".to_string());
        fire_trigger(
            &mut game,
            hazuki,
            rabuka_engine::core::types::AbilityTrigger::Auto,
            "自動",
        );

        assert!(game.has_pending_choice(), "{card_no}: second trigger prompt");
        game.select_option(1);
        while game.has_pending_choice() {
        game.assert_choice_kind(&["SelectCard", "SelectTarget"]);
            game.select_indices(&[0]);
        }

        assert_eq!(game.state.player1.energy_zone.active_count(), 1);
        assert_eq!(game.state.ability_uses_used(hazuki, 1), 1);
    }
}
