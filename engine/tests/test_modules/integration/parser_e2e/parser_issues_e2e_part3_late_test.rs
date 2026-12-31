//! Tail of `parser_issues_e2e_part3_test.rs` (T6 split): Issue 11 score
//! floor, Issue 12 COMPASS replays (Q243), Q206 baton cost, Issue 13 Mia
//! shared-colour blade, Saikou score edges. Assertions unchanged;
//! `fill_decks` + advance pair duplicated from that file.
use crate::helpers::*;
use rabuka_engine::game_setup::ActionType;
use rabuka_engine::turn::TurnEngine;
use rabuka_engine::zones::MemberArea;

fn fill_decks(game: &mut TestGame) {
    let f = game.id_ref("PL!-sd1-010-SD");
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(f);
        game.state.player2.main_deck.cards.push(f);
    }
}

fn advance_to_live_card_set_p1(game: &mut TestGame) {
    for _ in 0..5 {
        game.pass();
    }
}

fn advance_to_live_start(game: &mut TestGame) {
    game.pass();
    game.pass();
}

// ====================================================================
// Issue 11 (Manual Guide): PL!N-bp5-010-R (三船栞子)
// Floor limit — score cannot go below 0.
// ====================================================================

#[test]
fn issue11_shizuku_score_floor_at_zero() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let shizuku = game.id("PL!N-bp5-010-R");
    let live = game.id("PL!-sd1-019-SD");

    game.state.player1.stage.stage[0] = shizuku;
    game.state.player1.hand.cards.push(live);
    fill_decks(&mut game);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live);
    advance_to_live_start(&mut game);

    while game.has_pending_choice() {
        game.assert_choice_kind(&["SelectAutoAbility", "SelectCard", "SelectTarget", "SelectHeartColor"]);
        if game.pending_choice_type().as_deref() == Some("SelectAutoAbility") {
            game.select_option(0);
        } else {
            game.select_indices(&[0]);
        }
    }

    assert!(
        game.state.player1.stage.stage.contains(&shizuku),
        "11: shizuku stays on stage"
    );
}

// ====================================================================
// Issue 12 (Manual Guide): PL!HS-pb1-028-L (COMPASS)
// Activate ability — select cost 10+ DOLLCHESTRA member,
// then activate 1 of their LiveStart abilities.
// ====================================================================

#[test]
fn issue12_compass_activate_dollchestra_live_start() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let compass = game.id("PL!HS-pb1-028-L");
    let doll = game.id("PL!HS-pb1-001-R");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [doll, filler, -1];
    game.state.player1.hand.cards.push(compass);
    fill_decks(&mut game);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(compass);
    advance_to_live_start(&mut game);

    while game.has_pending_choice() {
        game.assert_choice_kind(&["SelectAutoAbility", "SelectCard", "SelectTarget", "SelectHeartColor"]);
        if game.pending_choice_type().as_deref() == Some("SelectAutoAbility") {
            game.select_option(0);
        } else {
            game.select_indices(&[0]);
        }
    }

    assert!(
        game.state.player1.stage.stage.contains(&doll),
        "12: DOLLCHESTRA member stays"
    );
}

#[test]
fn issue12_compass_can_activate_sayaka_live_start_again_q243() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let compass = game.id("PL!HS-pb1-028-L");
    let sayaka = game.id("PL!HS-pb1-002-R");

    game.state.player1.stage.stage[1] = sayaka;
    for _ in 0..3 {
        let under = game.new_id("PL!HS-pb1-002-R");
        game.state
            .player1
            .stage
            .place_under_card(rabuka_engine::zones::MemberArea::Center, under);
    }
    game.state.player1.hand.cards.push(compass);
    fill_decks(&mut game);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(compass);
    advance_to_live_start(&mut game);

    let mut guard = 0;
    while game.has_pending_choice() && guard < 20 {
        game.assert_choice_kind(&["SelectAutoAbility", "SelectCard", "SelectTarget", "SelectHeartColor"]);
        guard += 1;
        if game.pending_choice_type().as_deref() == Some("SelectAutoAbility") {
            game.select_option(1);
        } else {
            game.select_indices(&[0]);
        }
    }

    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(sayaka, rabuka_engine::card::HeartColor::Heart05),
        3
    );
    assert_eq!(
        game.state
            .player1
            .stage
            .get_under_cards(rabuka_engine::zones::MemberArea::Center)
            .len(),
        3
    );
    assert_eq!(guard, 1, "COMPASS selected Sayaka and resolved her LiveStart");
}

#[test]
fn issue12_compass_can_activate_sayaka_p_plus_live_start_again_q243() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let compass = game.id("PL!HS-pb1-028-L");
    let sayaka = game.id("PL!HS-pb1-002-P＋");

    game.state.player1.stage.stage[1] = sayaka;
    for _ in 0..3 {
        let under = game.new_id("PL!HS-pb1-002-P＋");
        game.state
            .player1
            .stage
            .place_under_card(rabuka_engine::zones::MemberArea::Center, under);
    }
    game.state.player1.hand.cards.push(compass);
    fill_decks(&mut game);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(compass);
    advance_to_live_start(&mut game);

    let mut guard = 0;
    while game.has_pending_choice() && guard < 20 {
        game.assert_choice_kind(&["SelectAutoAbility", "SelectCard", "SelectTarget", "SelectHeartColor"]);
        guard += 1;
        if game.pending_choice_type().as_deref() == Some("SelectAutoAbility") {
            game.select_option(1);
        } else {
            game.select_indices(&[0]);
        }
    }

    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(sayaka, rabuka_engine::card::HeartColor::Heart05),
        3
    );
    assert_eq!(
        game.state
            .player1
            .stage
            .get_under_cards(rabuka_engine::zones::MemberArea::Center)
            .len(),
        3
    );
    assert_eq!(guard, 1, "COMPASS selected Sayaka P+ and resolved her LiveStart");
}

/// COMPASS only re-activates a cost>=10 DOLLCHESTRA member. A cost-4 one is
/// not a candidate, so no LiveStart replay happens at all.
#[test]
fn issue12_compass_cost_four_dollchestra_member_is_not_replayed() {
    let mut game = TestGame::new(load_real_database());
    let compass = game.id("PL!HS-pb1-028-L");
    let cheap = game.id("PL!HS-bp2-008-R"); // DOLLCHESTRA, cost 4 < 10
    game.assert_card_identity(cheap, "PL!HS-bp2-008-R");

    game.state.player1.stage.stage[1] = cheap;
    game.state.player1.hand.cards.push(compass);
    fill_decks(&mut game);
    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(compass);
    advance_to_live_start(&mut game);

    let mut replays = 0;
    let mut guard = 0;
    while game.has_pending_choice() && guard < 20 {
        guard += 1;
        if game.pending_choice_type().as_deref() == Some("SelectAutoAbility") {
            replays += 1;
        }
        game.drain_choices_taking(&["SelectAutoAbility", "SelectCard", "SelectTarget", "SelectHeartColor"]);
    }
    assert_eq!(replays, 0, "no cost>=10 DOLLCHESTRA member → no ability replay");
    assert_eq!(
        game.state.mods.get_heart_modifier(cheap, rabuka_engine::card::HeartColor::Heart05),
        0,
        "and the cheap member gains no hearts"
    );
}

#[test]
fn q206_waited_emma_reduces_baton_cost_to_fifteen() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let emma = game.id("PL!N-pb1-008-P＋");
    let waited_emma = game.id("PL!N-pb1-008-R");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage[1] = waited_emma;
    game.state.mods.add_orientation_modifier(waited_emma, "wait");
    game.state.player1.hand.cards.push(emma);
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.give_energy(15);
    // Official FAQ Q206: with a wait-state 『虹ヶ咲』 member on stage, エマ's
    // cost is evaluated as 15 (17 − 2), BEFORE the baton swap. The old
    // assertion was a bare delta (`waited == normal − 2`), which passed for
    // 17/15 just as happily as for the engine's then-wrong 15/13 — it could
    // not see the condition-blind payment or the staged-copy double-count.
    // Pin the printed number exactly.
    let cost = rabuka_engine::ability::util::compute_play_cost(&game.state, emma, &game.db);
    assert_eq!(
        cost, 15,
        "wait-state 『虹ヶ咲』 member on stage -> exactly 15 (17 − 2) per Q206"
    );
    TurnEngine::execute_main_phase_action(
        &mut game.state,
        &ActionType::PlayMemberToStage,
        Some(emma),
        None,
        Some(MemberArea::Center),
        Some(true),
    )
    .expect("Q206 15-energy baton touch should succeed");

    // Baton replacement: 15 − 17 (the waited copy's cost) saturates at 0, so
    // the play itself is free; the 15 energy stays. What the FAQ settles is
    // the COST (15), asserted above.
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        15,
        "baton replacement covers the 15-cost payment entirely (15 − 17 -> 0)"
    );
    assert_eq!(game.state.player1.stage.stage[1], emma);
    assert!(game.state.player1.waitroom.cards.contains(&waited_emma));
}

// ====================================================================
// Issue 13 (Manual Guide): PL!N-bp3-011-R (ミア・テイラー)
// Multi-part IF-THEN: 3 independent checks for blade.
// ====================================================================

/// Heart01..heart06 icons a card PRINTS (its own `base_heart`), which is what
/// ミア・テイラー's 登場 compares: 「そのメンバーが持つハートと、このメンバーが
/// 持つハートの中に同じ色のハートがある場合」.
fn printed_notes(game: &TestGame, card_id: i16) -> Vec<(rabuka_engine::core::card::HeartColor, u8)> {
    let card = game.db.get_card(card_id).expect("card is in the database");
    let hearts = card
        .base_heart
        .as_ref()
        .unwrap_or_else(|| panic!("{} prints hearts", card.card_no));
    hearts
        .hearts
        .iter()
        .filter(|(color, count)| *count > 0 && (1..=6).contains(&color.index()))
        .map(|(color, count)| (*color, *count))
        .collect()
}

/// Blade ミア's 登場: one ブレード when the chosen opponent member shares a
/// heart colour with her (gate 1). Gates 2 (equal cost) and 3 (equal printed
/// blade) are alternative triggers for the same gain and are pinned separately
/// in `effects/gain/blades/per_card/mia_debut_three_gates_..._test.rs`.
///
/// The fixture below is chosen to satisfy gate 1 ONLY — PL!N-sd1-010-SD prints
/// heart03 (shared with ミア's heart03), cost 11 (≠ ミア's 7) and 3 blade
/// (≠ ミア's 1) — so the expected total is exactly one ブレード.
///
/// HISTORY: this test used to expect 2, derived by counting ミア's hearts of a
/// shared colour. That number was fitted to defect D22: both gain legs fired
/// unconditionally, and the shared-colour sum happened to equal their 1 + 1.
/// With the gates fixed the printed count is the clause's one ブレード icon.
#[test]
fn issue13_mia_shared_colour_grants_one_blade() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = game.id("PL!N-bp3-011-R");
    let target = game.id("PL!N-sd1-010-SD");
    let filler = game.id("PL!-sd1-010-SD");

    // Preconditions, from the card data: gate 1 true, gates 2 and 3 false.
    assert!(
        printed_notes(&game, mia)
            .iter()
            .any(|(c, _)| printed_notes(&game, target).iter().any(|(tc, _)| tc == c)),
        "precondition: the fixture shares a heart colour with ミア"
    );
    assert_ne!(
        game.db.get_card(target).unwrap().cost,
        game.db.get_card(mia).unwrap().cost,
        "precondition: cost gate (2) is false"
    );
    assert_ne!(
        game.db.get_card(target).unwrap().blade,
        game.db.get_card(mia).unwrap().blade,
        "precondition: printed-blade gate (3) is false"
    );

    game.state.player2.stage.stage[0] = target;
    game.state.player1.hand.cards.push(mia);
    game.state.player1.hand.cards.push(filler);
    game.give_energy(7);
    fill_decks(&mut game);

    game.play_to_stage(mia, MemberArea::Center);

    while game.has_pending_choice() {
        game.assert_choice_kind(&["SelectAutoAbility", "SelectCard", "SelectTarget", "SelectHeartColor"]);
        if game.pending_choice_type().as_deref() == Some("SelectAutoAbility") {
            game.select_option(0);
        } else {
            game.select_indices(&[0]);
        }
    }

    // 「同じ色のハートがある場合、ブレードを得る」 — one ブレード icon on the
    // printed clause, so exactly 1. A `>= 0` assertion would pass for every
    // blade modifier in the game; this is the exact printed value.
    assert_eq!(
        game.state.mods.get_blade_modifier(mia),
        1,
        "13: shared heart colour grants one ブレード (live_end)"
    );
}

// ====================================================================
// サイコーハート (PL!N-bp3-026-L) ab#0: LiveStart conditional alternative.
// If success zone has score 1 or 5 → +1 score. If both exist → +2.
// ====================================================================

fn saikou_drain(game: &mut TestGame) {
    let mut safety = 0;
    while game.has_pending_choice() && safety < 20 {
        game.assert_choice_kind(&["SelectAutoAbility", "SelectCard", "SelectTarget", "SelectHeartColor"]);
        safety += 1;
        // Decline skippable prompts, answer mandatory ones with their first
        // option (§4.6).
        let _ = game.drain_choices();
    }
}

// No cards in success zone → no bonus.
#[test]
fn saikou_edge_no_cards() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let saikou = game.id("PL!N-bp3-026-L");

    game.state.player1.hand.cards.push(saikou);
    fill_decks(&mut game);
    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(saikou);
    advance_to_live_start(&mut game);
    saikou_drain(&mut game);

    let score_mod = game.state.mods.get_score_modifier(saikou);
    assert_eq!(score_mod, 0, "no cards: score unchanged");
}

// Score-1 card only in success zone → +1.
#[test]
fn saikou_edge_score1_only() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let saikou = game.id("PL!N-bp3-026-L");
    let score1 = game.id("PL!-sd1-019-SD"); // score 1

    game.state.player1.hand.cards.push(saikou);
    game.state.player1.success_live_card_zone.cards.push(score1);
    fill_decks(&mut game);
    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(saikou);
    advance_to_live_start(&mut game);
    saikou_drain(&mut game);

    let score_mod = game.state.mods.get_score_modifier(saikou);
    assert_eq!(score_mod, 1, "score1: +1 bonus");
}

// Score-5 card only in success zone → +1.
#[test]
fn saikou_edge_score5_only() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let saikou = game.id("PL!N-bp3-026-L");
    let score5 = game.id("PL!-bp3-022-L"); // score 5

    game.state.player1.hand.cards.push(saikou);
    game.state.player1.success_live_card_zone.cards.push(score5);
    fill_decks(&mut game);
    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(saikou);
    advance_to_live_start(&mut game);
    saikou_drain(&mut game);

    let score_mod = game.state.mods.get_score_modifier(saikou);
    assert_eq!(score_mod, 1, "score5: +1 bonus");
}

// Both score-1 and score-5 in success zone → +2.
#[test]
fn saikou_edge_both_scores() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let saikou = game.id("PL!N-bp3-026-L");
    let score1 = game.id("PL!-sd1-019-SD"); // score 1
    let score5 = game.id("PL!-bp3-022-L"); // score 5

    game.state.player1.hand.cards.push(saikou);
    game.state.player1.success_live_card_zone.cards.push(score1);
    game.state.player1.success_live_card_zone.cards.push(score5);
    fill_decks(&mut game);
    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(saikou);
    advance_to_live_start(&mut game);
    saikou_drain(&mut game);

    let score_mod = game.state.mods.get_score_modifier(saikou);
    assert_eq!(score_mod, 2, "both 1&5: +2 bonus");
}

// Score-2 card (non-matching) in success zone → no bonus.
#[test]
fn saikou_edge_score2_only() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let saikou = game.id("PL!N-bp3-026-L");
    let score2 = game.id("PL!-sd1-020-SD"); // score 2, not 1 or 5

    game.state.player1.hand.cards.push(saikou);
    game.state.player1.success_live_card_zone.cards.push(score2);
    fill_decks(&mut game);
    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(saikou);
    advance_to_live_start(&mut game);
    saikou_drain(&mut game);

    let score_mod = game.state.mods.get_score_modifier(saikou);
    assert_eq!(score_mod, 0, "score2: no bonus (not 1 or 5)");
}
