use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::game_state::Phase;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!N-sd1-010-SD";

fn pl_hs_bp6_013_r_wait_flow(game: &mut TestGame, _trig: &str, trigger: AbilityTrigger) -> i16 {
    let filler = game.new_id(FILLER);
    fill_decks(game, filler);
    let me = game.id("PL!HS-bp6-013-R");
    game.state.player1.stage.stage[1] = me;
    let victim = game.new_id(FILLER);
    game.state.player2.stage.stage[1] = victim;
    let ability_id = {
        let card = game.db.get_card(me).unwrap();
        let ab = card
            .resolved_abilities()
            .find(|a| a.triggers.as_deref().is_some_and(|t| t.contains("登場")))
            .expect("bp6-013-R lacks a 登場-triggered ability");
        format!("{}_{}", card.card_no, ab.full_text)
    };
    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_ability(
        ability_id,
        trigger,
        pid.clone(),
        Some(game.db.get_card(me).unwrap().card_no.to_string()),
        Some(me),
        None,
        None,
    );
    game.state.activating_card = Some(me);
    game.state.process_pending_auto_abilities(&pid);
    let mut guard = 0;
    while game.has_pending_choice() && guard < 10 {
        game.assert_choice_kind(&["SelectAutoAbility"]);
        guard += 1;
        game.select_indices(&[0]);
    }
    victim
}

#[test]
fn pl_hs_bp6_013_r_live_start_waits_low_blade_opponent_member() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let victim = pl_hs_bp6_013_r_wait_flow(&mut game, "ライブ開始時", AbilityTrigger::LiveStart);
    assert_eq!(
        game.state.mods.get_orientation_modifier(victim),
        Some("wait"),
        "opponent low-blade member waited"
    );
}

#[test]
fn pl_hs_bp6_013_r_empty_opponent_stage_is_a_noop() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let me = game.id("PL!HS-bp6-013-R");
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    game.state.player1.stage.stage[1] = me;
    let ability_id = {
        let card = game.db.get_card(me).unwrap();
        let ability = card
            .resolved_abilities()
            .find(|ability| ability.full_text.contains("DOLLCHESTRA"))
            .unwrap();
        format!("{}_{}", card.card_no, ability.full_text)
    };
    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_ability(
        ability_id,
        AbilityTrigger::LiveStart,
        pid.clone(),
        Some(game.db.get_card(me).unwrap().card_no.to_string()),
        Some(me),
        None,
        None,
    );
    game.state.activating_card = Some(me);
    game.state.process_pending_auto_abilities(&pid);

    assert!(!game.has_pending_choice());
    assert!(game.state.player2.stage.stage.iter().all(|card_id| *card_id == -1));
}

/// Real ライブ開始時 half of the dual-trigger print (baseline idx 787).
/// The synthetic helper above proves the target filter; this test names the
/// live phase window that actually dispatches the ability.
#[test]
fn real_live_start_waits_low_blade_opponent_member() {
    let mut game = TestGame::new(load_real_database());
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    let me = game.id("PL!HS-bp6-013-R");
    let victim = game.new_id(FILLER);
    game.state.player1.stage.stage[1] = me;
    game.state.player2.stage.stage[1] = victim;

    let live = game.new_id("PL!-sd1-020-SD");
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.state.player1.hand.cards.push(live);
    game.set_live_card(live);
    game.advance_to_phase(Phase::FirstAttackerPerformance);
    game.drain_choices_strict(&["SelectAutoAbility", "SelectCard"], &[0]);

    assert_eq!(
        game.state.mods.get_orientation_modifier(victim),
        Some("wait"),
        "real ライブ開始時 must wait the low-blade opponent member"
    );
}

/// Real 登場 half of the same dual-trigger print. Without this, the scanner
/// sees the ability's ライブ開始時 but not its debut path.
#[test]
fn real_debut_waits_low_blade_opponent_member() {
    let mut game = TestGame::new(load_real_database());
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    let me = game.id("PL!HS-bp6-013-R");
    let victim = game.new_id(FILLER);
    game.state.player2.stage.stage[1] = victim;
    game.give_energy(15); // the debut costs 15

    game.state.player1.hand.cards.push(me);
    game.play_to_stage(me, MemberArea::Center);
    game.drain_choices_strict(&["SelectAutoAbility", "SelectCard"], &[0]);

    assert_eq!(
        game.state.mods.get_orientation_modifier(victim),
        Some("wait"),
        "real 登場 must wait the low-blade opponent member"
    );
}

