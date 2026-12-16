//! §9 pinning: check-timing cascade 9.5, play-procedure 9.6, auto 9.7, replacement 9.10, LKI 9.11, source 9.12.
//! Plus timestamp ordering and replacement choose-order.

use crate::helpers::*;
use rabuka_engine::ability::enums::{ActionType, ZoneId};
use rabuka_engine::ability::resolver::AbilityResolver;
use rabuka_engine::card::AbilityEffect;
use rabuka_engine::zones::MemberArea;

// 9.5 heart computation shared by the 8.3.13 grant step and the 8.3.14
// requirement check: a granted heart must be visible in the counts the
// check reads. Discriminating pin (the previous version asserted
// `check || !check` — a tautology): PL!-sd1-008-SD prints heart01+heart03;
// PL!N-sd1-025-SD needs heart0 x4. A +1 heart01 modifier moves the heart01
// count 1 -> 2 in BOTH pipelines while the requirement correctly stays
// false (heart00 still missing) — visible grant, honest verdict.
#[test]
fn s9_heart_modifier_visible_to_requirement_and_both_pipelines() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let m = game.id("PL!-sd1-008-SD");
    let live = game.id("PL!N-sd1-025-SD");
    game.state.player1.stage.stage = [m, -1, -1];
    game.state.player1.live_card_zone.cards.push(live);
    let need = db.get_card(live).unwrap().need_heart.clone().unwrap();
    let h01 = rabuka_engine::card::HeartColor::Heart01;
    let h03 = rabuka_engine::card::HeartColor::Heart03;
    let h00 = rabuka_engine::card::HeartColor::Heart00;

    // Before the grant: printed hearts only; requirement unmet (no heart00).
    let hearts = game.state.player1.stage.get_available_hearts(&db, &game.state.mods.heart_override, &game.state.mods.heart_modifiers, &game.state.mods.heart_color_multiplier, &game.state.mods.heart_copy);
    assert_eq!(hearts.hearts.get(&h01).copied().unwrap_or(0), 1, "printed heart01 before grant");
    assert_eq!(hearts.hearts.get(&h03).copied().unwrap_or(0), 1, "printed heart03 before grant");
    assert!(
        !rabuka_engine::card::check_heart_requirement(&need, &hearts),
        "heart0 x4 unmet with zero heart00 before grant"
    );

    // Grant +1 heart01 (the 8.3.13-style step), then read again (8.3.14).
    game.state.mods.add_heart_modifier(m, h01, 1);
    let hearts = game.state.player1.stage.get_available_hearts(&db, &game.state.mods.heart_override, &game.state.mods.heart_modifiers, &game.state.mods.heart_color_multiplier, &game.state.mods.heart_copy);
    assert_eq!(hearts.hearts.get(&h01).copied().unwrap_or(0), 2, "granted heart01 must be visible to the check");
    assert_eq!(hearts.hearts.get(&h03).copied().unwrap_or(0), 1, "heart03 unchanged by the grant");
    assert_eq!(hearts.hearts.get(&h00).copied().unwrap_or(0), 0, "still no heart00");
    assert!(
        !rabuka_engine::card::check_heart_requirement(&need, &hearts),
        "verdict stays honestly false: the grant did not conjure heart00"
    );

    // Both pipelines share the one computation (stage_hearts is the single
    // source get_available_hearts delegates to) — pin they cannot diverge.
    let via_pipeline = rabuka_engine::core::stats_pipeline::stage_hearts(&game.state.player1.stage.stage, &db, &game.state.mods.heart_override, &game.state.mods.heart_copy, &game.state.mods.heart_color_multiplier, &game.state.mods.heart_modifiers);
    assert_eq!(hearts.hearts, via_pipeline.hearts, "heart pipelines agree colour-for-colour");
}

// 9.10 movement recording substrate: sequential moves are recorded in
// submission order with distinct moved ids — the ordering a replacement
// choice would present. Driven through a real resolver MoveCards effect
// (one stage candidate at a time, so selection auto-resolves), not
// hand-pushed events.
#[test]
fn s9_two_movements_recorded_in_submission_order() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let a = game.id("PL!-sd1-010-SD");
    let b = game.new_id("PL!-sd1-010-SD");
    // Subject/causer stays in hand (mirrors s9_source_identification_tracked):
    // each mover leaves every zone before placement, so the activating card
    // itself must be a different, still-locatable P1 card.
    let causer = game.id("PL!-sd1-008-SD");
    game.state.player1.hand.cards.push(causer);
    game.state.activating_card = Some(causer);
    let mut resolver = AbilityResolver::new(game.state.card_database.clone(), Some(causer));
    let move_effect = || AbilityEffect {
        action: ActionType::MoveCards,
        source: Some(ZoneId::Stage),
        destination: Some(ZoneId::Waitroom),
        count: Some(1),
        ..Default::default()
    };

    game.state.player1.stage.stage = [a, -1, -1];
    resolver.execute_effect(&mut game.state, &move_effect()).unwrap();
    game.state.player1.stage.stage = [b, -1, -1];
    resolver.execute_effect(&mut game.state, &move_effect()).unwrap();

    assert!(
        game.state.player1.waitroom.cards.contains(&a)
            && game.state.player1.waitroom.cards.contains(&b),
        "both real moves landed in the waitroom"
    );
    let order: Vec<i16> = game
        .state
        .turn_movements
        .iter()
        .map(|e| e.moved_card_id)
        .filter(|id| *id == a || *id == b)
        .collect();
    assert_eq!(order, vec![a, b], "movements recorded in submission order");
}

// 9.11 LKI — last known information: a member that leaves stage still has last known blade/heart for trigger
#[test]
fn s9_lki_survives_sequential_stage_move_and_ignores_current_stage_card() {
    let mut game = TestGame::new(load_real_database());
    let member = game.id("PL!HS-bp1-005-P");
    assert_eq!(game.db.get_card(member).unwrap().blade, 3);
    game.state.player1.stage.stage = [member, -1, -1];
    game.state.mods.add_blade_modifier(member, 2);
    // Subject/causer stays in hand (mirrors s9_source_identification_tracked):
    // the member leaves every zone before placement, so the activating card
    // itself must be a different, still-locatable P1 card.
    let causer = game.id("PL!-sd1-008-SD");
    game.state.player1.hand.cards.push(causer);
    game.state.activating_card = Some(causer);

    let move_stage_member = AbilityEffect {
        action: ActionType::MoveCards,
        source: Some(ZoneId::Stage),
        destination: Some(ZoneId::Waitroom),
        count: Some(1),
        ..Default::default()
    };
    let mut sequential = AbilityEffect {
        action: ActionType::Sequential,
        ..Default::default()
    };
    sequential.compound_branch_mut().actions = Some(vec![rabuka_engine::Arc::new(move_stage_member)]);
    let mut resolver = AbilityResolver::new(game.state.card_database.clone(), Some(causer));
    resolver
        .execute_effect(&mut game.state, &sequential)
        .unwrap();

    assert_eq!(game.state.player1.stage.stage, [-1, -1, -1]);
    assert_eq!(
        resolver.last_known_member_info(&game.state, member),
        Some(rabuka_engine::ability::resolver::LastKnownMemberInfo {
            blades: 5,
            area: MemberArea::LeftSide,
        })
    );

    let waitroom = game
        .state
        .player1
        .waitroom
        .cards
        .iter()
        .position(|&id| id == member)
        .unwrap();
    game.state.player1.waitroom.cards.remove(waitroom);
    game.state.player1.stage.stage = [-1, member, -1];
    assert_eq!(resolver.last_known_member_info(&game.state, member), None);

    game.state.player1.stage.stage = [-1, -1, -1];
    assert_eq!(
        resolver.last_known_member_info(&game.state, member),
        Some(rabuka_engine::ability::resolver::LastKnownMemberInfo {
            blades: 5,
            area: MemberArea::LeftSide,
        })
    );
}

// 9.12 source identification — the cause card is tracked on a REAL move:
// the causer (activating card, in hand) moves the sole stage member; the
// recorded movement event names the causer, not the mover itself.
#[test]
fn s9_source_identification_tracked() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mover = game.id("PL!-sd1-010-SD");
    let causer = game.id("PL!-sd1-008-SD");
    game.state.player1.stage.stage = [mover, -1, -1];
    game.state.player1.hand.cards.push(causer);
    game.state.activating_card = Some(causer);

    let move_effect = AbilityEffect {
        action: ActionType::MoveCards,
        source: Some(ZoneId::Stage),
        destination: Some(ZoneId::Waitroom),
        count: Some(1),
        ..Default::default()
    };
    let mut resolver = AbilityResolver::new(game.state.card_database.clone(), Some(causer));
    resolver.execute_effect(&mut game.state, &move_effect).unwrap();

    assert!(
        game.state.player1.waitroom.cards.contains(&mover),
        "the real move landed the mover in the waitroom"
    );
    let ev = game
        .state
        .turn_movements
        .iter()
        .find(|e| e.moved_card_id == mover)
        .expect("movement event recorded for the real move");
    assert_eq!(
        ev.cause_card_id,
        Some(causer),
        "cause is the activating card, not the mover"
    );
    assert_eq!(
        ev.dest_zone,
        rabuka_engine::types::ZoneId::Waitroom,
        "recorded destination matches the executed move"
    );
}
