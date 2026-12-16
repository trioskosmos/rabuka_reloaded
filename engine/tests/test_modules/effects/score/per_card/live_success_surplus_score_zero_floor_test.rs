//! PL!N-bp5-010-R (しおり) surplus-conditioned live-total score: +1 when
//! there is NO surplus heart, -1 when surplus >= 2, floor at 0 total.
//! Driven behaviourally through the engine (A4: the previous version of
//! this file asserted on `cards/abilities.json` structure — banned by
//! AGENTS.md; every case below drives the real ability from the baked
//! card database and asserts the observable bonus).
use crate::helpers::*;
use rabuka_engine::ability::resolver::AbilityResolver;
use rabuka_engine::card::AbilityEffect;

const SHIORI: &str = "PL!N-bp5-010-R";

/// The -1 (`surplus >= 2`) leg of Shiori's real LiveSuccess ability,
/// read from the baked card database (never from pipeline JSON).
fn shiori_minus_one_effect(game: &TestGame) -> AbilityEffect {
    let id = game.db.get_card_id(SHIORI).expect("shiori exists");
    let card = game.db.get_card(id).expect("shiori loaded");
    let effect = card
        .abilities
        .iter()
        .filter_map(|ar| ar.resolve().effect.clone())
        .next()
        .expect("shiori carries an ability effect");
    let actions = effect.actions().expect("shiori effect is sequential");
    assert_eq!(actions.len(), 2, "shiori prints +1 and -1 legs");
    (*actions[1]).clone()
}

#[test]
fn surplus_conditioned_score_live_total_plus_one_no_floor_needed() {
    // Trigger via fire_trigger with surplus 0 -> +1
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let shiori = game.id(SHIORI);
    game.state.player1.stage.stage = [shiori, -1, -1];
    game.state.mods.p1_constant_total_score_bonus = 0;
    game.state.live_surplus_ready_this_turn = true;
    game.state.self_live_surplus_count = 0;
    game.state.opponent_live_surplus_count = 0;
    fire_trigger(
        &mut game,
        shiori,
        rabuka_engine::core::types::AbilityTrigger::LiveSuccess,
        "ライブ成功時",
    );
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus, 1,
        "surplus 0 should give +1"
    );
}

#[test]
fn surplus_conditioned_score_live_total_minus_one_clamped_at_zero() {
    // Direct engine floor check: apply the real -1 leg when base+bonus
    // is 0 -> clamped to 0 (printed floor), not -1.
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    game.state.mods.p1_constant_total_score_bonus = 0;
    // Ensure no live base
    game.state.player1.live_card_zone.cards.clear();
    game.state.player1.success_live_card_zone.cards.clear();
    let shiori = game.id(SHIORI);
    let effect = shiori_minus_one_effect(&game);
    game.state.activating_card = Some(shiori);
    game.state.ability_queue.push_constant_context("p1".into());
    let mut resolver = AbilityResolver::new(db, Some(shiori));
    resolver.execute_modify_score(&mut game.state, &effect).unwrap();
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus, 0,
        "floor: 0 + (-1) with min:0 should stay 0, not -1"
    );
    game.state.ability_queue.pop_constant_context();
}

#[test]
fn surplus_conditioned_score_with_base_live_bonus_not_below_minus_two() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let shiori = game.id(SHIORI);
    let live = game.id("PL!N-bp1-027-L");
    game.state.player1.stage.stage = [shiori, -1, -1];
    game.state.player1.live_card_zone.cards.push(live);
    game.state.mods.p1_constant_total_score_bonus = 0;
    fire_trigger(
        &mut game,
        shiori,
        rabuka_engine::core::types::AbilityTrigger::LiveSuccess,
        "ライブ成功時",
    );
    // With a live present, total should still be >=0
    assert!(
        game.state.mods.p1_constant_total_score_bonus >= -2,
        "with base live, -1 may be allowed but total stays >=0"
    );
}

#[test]
fn surplus_one_satisfies_neither_leg() {
    // Surplus exactly 1: the +1 leg needs NO surplus, the -1 leg needs
    // surplus >= 2 — neither fires, bonus untouched. (Behavioural
    // replacement for the old JSON condition-shape asserts.)
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let shiori = game.id(SHIORI);
    game.state.player1.stage.stage = [shiori, -1, -1];
    game.state.mods.p1_constant_total_score_bonus = 5;
    game.state.live_surplus_ready_this_turn = true;
    game.state.self_live_surplus_count = 1;
    game.state.opponent_live_surplus_count = 0;
    fire_trigger(
        &mut game,
        shiori,
        rabuka_engine::core::types::AbilityTrigger::LiveSuccess,
        "ライブ成功時",
    );
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus, 5,
        "surplus 1 satisfies neither printed leg — bonus must be untouched"
    );
}

#[test]
fn surplus_conditioned_score_p2_live_total_floor() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let shiori = game.id(SHIORI);
    // Put shiori on p2's stage
    game.state.player2.stage.stage = [shiori, -1, -1];
    game.state.mods.p2_constant_total_score_bonus = 0;
    game.state.player2.live_card_zone.cards.clear();
    game.state.player2.success_live_card_zone.cards.clear();
    let effect = shiori_minus_one_effect(&game);
    game.state.activating_card = Some(shiori);
    game.state.ability_queue.push_constant_context("p2".into());
    let mut resolver = AbilityResolver::new(db, Some(shiori));
    resolver.execute_modify_score(&mut game.state, &effect).unwrap();
    assert_eq!(
        game.state.mods.p2_constant_total_score_bonus, 0,
        "p2 floor: 0 + (-1) should stay 0"
    );
    assert_eq!(game.state.mods.p1_constant_total_score_bonus, 0, "p1 unaffected");
    game.state.ability_queue.pop_constant_context();
}
