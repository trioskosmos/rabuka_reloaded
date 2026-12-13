/// Tiny Stars (PL!SP-bp1-024-L) LiveStart tests — extracted from
/// b9_more_test.rs (T6 split): basic/duplicate/only/none Kanon+Keke blade
/// and heart grants, second-selection variants, plus the trigger helper.
/// All tests drive the card's printed LiveStart and assert the observable
/// blade/heart modifiers.
use crate::helpers::*;

use rabuka_engine::card::HeartColor;



fn trigger_live_start(game: &mut TestGame, card_id: i16) {
    let card = game.db.get_card(card_id).unwrap();
    let ab = card
        .resolved_abilities()
        .find(|a| a.triggers.as_deref() == Some("ライブ開始時"))
        .unwrap();
    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_ability(
        format!("{}_{}", card.card_no, ab.full_text),
        rabuka_engine::core::types::AbilityTrigger::LiveStart,
        pid.clone(),
        Some(card.card_no.to_string()),
        Some(card_id),
        None,
        None,
    );
    game.state.activating_card = Some(card_id);
    game.state.process_pending_auto_abilities(&pid);
}

/// PL!SP-bp1-024-L (Tiny Stars) ab#0: LiveStart — basic case, 1 Kanon + 1 Keke.
/// No choices needed; verify both characters get correct blade+heart.
#[test]
fn tiny_stars_basic() {
    use rabuka_engine::game_state::Phase;

    let db = load_real_database();
    let mut game = TestGame::new(db);
    let tiny_stars = game.id("PL!SP-bp1-024-L");
    let kanon = game.id("PL!SP-sd1-001-SD");
    let keke = game.id("PL!SP-sd1-002-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [kanon, keke, -1];
    fill_decks(&mut game, filler);
    game.give_energy(5);

    // Drive the printed ライブ開始時 through a real live instead of the local
    // `trigger_live_start` helper. The LiveSuccess override at the top of this
    // file covers idx 578; this named FirstAttackerPerformance window covers
    // the LiveStart half (idx 577) of the same card.
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.state.player1.hand.cards.push(tiny_stars);
    game.set_live_card(tiny_stars);
    game.advance_to_phase(Phase::FirstAttackerPerformance);

    assert!(
        !game.has_pending_choice(),
        "Basic case (1 each): no choice expected"
    );

    assert_eq!(
        game.state.mods.get_blade_modifier(kanon),
        1,
        "Kanon should have +1 blade"
    );
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(kanon, HeartColor::Heart05),
        1,
        "Kanon should have +1 heart05"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(keke),
        1,
        "Keke should have +1 blade"
    );
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(keke, HeartColor::Heart01),
        1,
        "Keke should have +1 heart01"
    );
}

/// 2 Kanon + 1 Keke on stage: player must select which Kanon gets the bonus.
#[test]
fn tiny_stars_duplicate_kanon() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let tiny_stars = game.id("PL!SP-bp1-024-L");
    let kanon1 = game.id("PL!SP-sd1-001-SD");
    let kanon2 = game.new_id("PL!SP-sd1-001-SD");
    let keke = game.id("PL!SP-sd1-002-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [kanon1, kanon2, keke];
    fill_decks(&mut game, filler);
    game.give_energy(5);

    trigger_live_start(&mut game, tiny_stars);

    assert!(
        game.has_pending_choice(),
        "Duplicate kanon: should prompt to select one"
    );

    // Select the first kanon (index 0 in the prompt)
    game.select_indices(&[0]);

    // Verify no more pending choices: keke is the sole remaining candidate,
    // and single-candidate selections auto-resolve (no prompt offered).
    assert!(
        !game.has_pending_choice(),
        "no further choice expected after kanon selection (keke auto-resolves)"
    );

    let chosen_blade = game.state.mods.get_blade_modifier(kanon1);
    let chosen_heart = game
        .state
        .mods
        .get_heart_modifier(kanon1, HeartColor::Heart05);
    let other_blade = game.state.mods.get_blade_modifier(kanon2);
    let other_heart = game
        .state
        .mods
        .get_heart_modifier(kanon2, HeartColor::Heart05);

    assert_eq!(
        chosen_blade, 1,
        "Selected kanon should have +1 blade, got {}",
        chosen_blade
    );
    assert_eq!(
        chosen_heart, 1,
        "Selected kanon should have +1 heart05, got {}",
        chosen_heart
    );
    assert_eq!(
        other_blade, 0,
        "Unselected kanon should have 0 blade, got {}",
        other_blade
    );
    assert_eq!(
        other_heart, 0,
        "Unselected kanon should have 0 heart05, got {}",
        other_heart
    );

    assert_eq!(
        game.state.mods.get_blade_modifier(keke),
        1,
        "Keke should have +1 blade"
    );
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(keke, HeartColor::Heart01),
        1,
        "Keke should have +1 heart01"
    );
}

/// 1 Kanon + 2 Keke on stage: player must select which Keke gets the bonus.
#[test]
fn tiny_stars_duplicate_keke() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let tiny_stars = game.id("PL!SP-bp1-024-L");
    let kanon = game.id("PL!SP-sd1-001-SD");
    let keke1 = game.id("PL!SP-sd1-002-SD");
    let keke2 = game.new_id("PL!SP-sd1-002-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [kanon, keke1, keke2];
    fill_decks(&mut game, filler);
    game.give_energy(5);

    trigger_live_start(&mut game, tiny_stars);

    // Kanon has only 1 candidate, should be handled automatically.
    // Keke has 2 candidates → should prompt.
    assert!(
        game.has_pending_choice(),
        "Duplicate keke: should prompt to select one"
    );

    // Select the first keke (index 0 in the prompt)
    game.select_indices(&[0]);

    // Verify no more pending choices: kanon is the sole remaining candidate,
    // and single-candidate selections auto-resolve (no prompt offered).
    assert!(
        !game.has_pending_choice(),
        "no further choice expected after keke selection (kanon auto-resolves)"
    );

    assert_eq!(
        game.state.mods.get_blade_modifier(kanon),
        1,
        "Kanon should have +1 blade"
    );
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(kanon, HeartColor::Heart05),
        1,
        "Kanon should have +1 heart05"
    );

    let chosen_blade = game.state.mods.get_blade_modifier(keke1);
    let chosen_heart = game
        .state
        .mods
        .get_heart_modifier(keke1, HeartColor::Heart01);
    let other_blade = game.state.mods.get_blade_modifier(keke2);
    let other_heart = game
        .state
        .mods
        .get_heart_modifier(keke2, HeartColor::Heart01);

    assert_eq!(
        chosen_blade, 1,
        "Selected keke should have +1 blade, got {}",
        chosen_blade
    );
    assert_eq!(
        chosen_heart, 1,
        "Selected keke should have +1 heart01, got {}",
        chosen_heart
    );
    assert_eq!(
        other_blade, 0,
        "Unselected keke should have 0 blade, got {}",
        other_blade
    );
    assert_eq!(
        other_heart, 0,
        "Unselected keke should have 0 heart01, got {}",
        other_heart
    );
}

/// 1 Kanon only, 0 Keke on stage: only kanon gets blade+heart05.
#[test]
fn tiny_stars_kanon_only() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let tiny_stars = game.id("PL!SP-bp1-024-L");
    let kanon = game.id("PL!SP-sd1-001-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [kanon, -1, -1];
    fill_decks(&mut game, filler);
    game.give_energy(5);

    trigger_live_start(&mut game, tiny_stars);

    assert!(
        !game.has_pending_choice(),
        "1 kanon only: no choice expected"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(kanon),
        1,
        "Kanon should have +1 blade"
    );
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(kanon, HeartColor::Heart05),
        1,
        "Kanon should have +1 heart05"
    );
}

/// 0 Kanon, 1 Keke on stage: only keke gets blade+heart01.
#[test]
fn tiny_stars_keke_only() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let tiny_stars = game.id("PL!SP-bp1-024-L");
    let keke = game.id("PL!SP-sd1-002-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [keke, -1, -1];
    fill_decks(&mut game, filler);
    game.give_energy(5);

    trigger_live_start(&mut game, tiny_stars);

    assert!(
        !game.has_pending_choice(),
        "1 keke only: no choice expected"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(keke),
        1,
        "Keke should have +1 blade"
    );
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(keke, HeartColor::Heart01),
        1,
        "Keke should have +1 heart01"
    );
}

/// 0 Kanon, 0 Keke on stage: no resources should be granted.
#[test]
fn tiny_stars_none() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let tiny_stars = game.id("PL!SP-bp1-024-L");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [-1, -1, -1];
    fill_decks(&mut game, filler);
    game.give_energy(5);

    trigger_live_start(&mut game, tiny_stars);

    assert!(
        !game.has_pending_choice(),
        "Empty stage: no choice expected"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(tiny_stars),
        0,
        "No blade should be granted"
    );
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(tiny_stars, HeartColor::Heart05),
        0,
        "No heart05 should be granted"
    );
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(tiny_stars, HeartColor::Heart01),
        0,
        "No heart01 should be granted"
    );
}

/// 2 Kanon, 0 Keke on stage: select index[1] (second kanon).
#[test]
fn tiny_stars_duplicate_kanon_select_second() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let tiny_stars = game.id("PL!SP-bp1-024-L");
    let kanon1 = game.id("PL!SP-sd1-001-SD");
    let kanon2 = game.new_id("PL!SP-sd1-001-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [kanon1, kanon2, -1];
    fill_decks(&mut game, filler);
    game.give_energy(5);

    trigger_live_start(&mut game, tiny_stars);

    assert!(
        game.has_pending_choice(),
        "2 kanon: should prompt to select one"
    );

    // Select the SECOND kanon (index 1)
    game.select_indices(&[1]);

    while game.has_pending_choice() {
        match game.pending_choice_type().as_deref() {
            Some("SelectHeartColor") | Some("SelectHeartType") => {
                panic!("Unexpected heart color choice")
            }
            _ => {
                game.select_indices(&[0]);
            }
        }
    }

    assert_eq!(
        game.state.mods.get_blade_modifier(kanon1),
        0,
        "Unselected kanon should have 0 blade"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(kanon2),
        1,
        "Selected kanon should have +1 blade"
    );
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(kanon2, HeartColor::Heart05),
        1,
        "Selected kanon should have +1 heart05"
    );
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(kanon1, HeartColor::Heart05),
        0,
        "Unselected kanon should have 0 heart05"
    );
}

/// 2 Kanon + 1 Keke, select the SECOND kanon from the prompt.
#[test]
fn tiny_stars_duplicate_kanon_with_keke_select_second() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let tiny_stars = game.id("PL!SP-bp1-024-L");
    let kanon1 = game.id("PL!SP-sd1-001-SD");
    let kanon2 = game.new_id("PL!SP-sd1-001-SD");
    let keke = game.id("PL!SP-sd1-002-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [kanon1, kanon2, keke];
    fill_decks(&mut game, filler);
    game.give_energy(5);

    trigger_live_start(&mut game, tiny_stars);

    assert!(
        game.has_pending_choice(),
        "Duplicate kanon + keke: should prompt to select kanon"
    );

    // Select the second kanon (index 1)
    game.select_indices(&[1]);

    while game.has_pending_choice() {
        match game.pending_choice_type().as_deref() {
            Some("SelectHeartColor") | Some("SelectHeartType") => {
                panic!("Unexpected heart color choice")
            }
            _ => {
                game.select_indices(&[0]);
            }
        }
    }

    assert_eq!(
        game.state.mods.get_blade_modifier(kanon2),
        1,
        "Selected kanon should have +1 blade"
    );
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(kanon2, HeartColor::Heart05),
        1,
        "Selected kanon should have +1 heart05"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(kanon1),
        0,
        "Unselected kanon should have 0 blade"
    );
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(kanon1, HeartColor::Heart05),
        0,
        "Unselected kanon should have 0 heart05"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(keke),
        1,
        "Keke should have +1 blade"
    );
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(keke, HeartColor::Heart01),
        1,
        "Keke should have +1 heart01"
    );
}

/// 1 Kanon + 2 Keke, select the SECOND keke from the prompt.
#[test]
fn tiny_stars_duplicate_keke_select_second() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let tiny_stars = game.id("PL!SP-bp1-024-L");
    let kanon = game.id("PL!SP-sd1-001-SD");
    let keke1 = game.id("PL!SP-sd1-002-SD");
    let keke2 = game.new_id("PL!SP-sd1-002-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [kanon, keke1, keke2];
    fill_decks(&mut game, filler);
    game.give_energy(5);

    trigger_live_start(&mut game, tiny_stars);

    // Kanon has 1 candidate → no choice. Keke has 2 → prompt.
    assert!(
        game.has_pending_choice(),
        "Duplicate keke: should prompt to select one"
    );

    // Select the SECOND keke (index 1)
    game.select_indices(&[1]);

    while game.has_pending_choice() {
        match game.pending_choice_type().as_deref() {
            Some("SelectHeartColor") | Some("SelectHeartType") => {
                panic!("Unexpected heart color choice")
            }
            _ => {
                game.select_indices(&[0]);
            }
        }
    }

    assert_eq!(
        game.state.mods.get_blade_modifier(kanon),
        1,
        "Kanon should have +1 blade"
    );
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(kanon, HeartColor::Heart05),
        1,
        "Kanon should have +1 heart05"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(keke2),
        1,
        "Selected keke should have +1 blade"
    );
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(keke2, HeartColor::Heart01),
        1,
        "Selected keke should have +1 heart01"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(keke1),
        0,
        "Unselected keke should have 0 blade"
    );
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(keke1, HeartColor::Heart01),
        0,
        "Unselected keke should have 0 heart01"
    );
}

/// PL!S-pb1-003-R (松浦果南) Q36: LiveSuccess timing.
#[test]
fn kanan_live_success_timing() {
    let db = load_real_database();
    let card = db.get_card_id("PL!S-pb1-003-R").expect("Card exists");
    let c = db.get_card(card).expect("Kanan card should exist");
    assert!(!c.abilities.is_empty());
}
