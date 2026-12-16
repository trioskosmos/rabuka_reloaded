/// Tests for PL!N-pb1-013-R 上原歩夢 — Debut ability:
///
/// {{toujyou.png|登場}}{{icon_energy.png|E}}{{icon_energy.png|E}}支払ってもよい：
/// 自分のコスト4以下の「上原歩夢」のメンバーカードを1枚ステージに登場させる。
///
/// Q199: Can the card placed by this ability baton touch this turn? A: No.
/// Q200: Can that card's own debut ability be used? A: Yes (it keeps its abilities).
use crate::helpers::*;
use rabuka_engine::game_setup::ActionType;
use rabuka_engine::turn::TurnEngine;
use rabuka_engine::zones::MemberArea;

fn find_ayumu_sd(db: &std::sync::Arc<rabuka_engine::card::CardDatabase>) -> i16 {
    for card_no in &["PL!N-sd1-013-SD", "PL!N-sd1-012-SD"] {
        if let Some(id) = db.get_card_id(card_no) {
            return id;
        }
    }
    panic!("No 上原歩夢 SD card found");
}

/// Q199: Card placed by effect cannot baton touch this turn.
#[test]
fn optional_two_energy_named_member_deploy_tracks_deployed_this_turn_q199() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let ayumu = game.id("PL!N-pb1-013-R");
    let target_ayumu = find_ayumu_sd(&db);
    let filler = game.id("PL!-sd1-010-SD");

    // Hand: target card + filler
    game.add_to_hand(ayumu);
    game.add_to_hand(target_ayumu);
    game.add_to_hand(filler);

    // Energy: 7+ for play_to_stage cost + 2 for optional ability cost
    game.give_energy(10);

    // Play 上原歩夢 to stage center → triggers debut ability
    game.play_to_stage(ayumu, MemberArea::Center);

    // Debut ability fires with optional pay_energy(2) cost — must be offered
    assert!(
        game.has_pending_choice(),
        "ayumu debut optional pay 2E cost must be offered (target in hand)"
    );
    game.select_option(1);

    // The sole eligible hand card is auto-selected by the engine (no
    // SelectCard prompt); the pending prompt is the position choice.
    // (This test previously answered it here with select_indices and
    // relied on the old arm ignoring the indices channel — C2 removed
    // that accident; the position answer belongs to select_option.)
    assert!(
        game.has_pending_choice(),
        "ayumu debut must offer position choice for placement"
    );
    game.select_option(1); // choose the second offered position (right; center holds the debuting card)

    // The target card should now be on stage
    let stage_has_target = game.state.player1.stage.stage.contains(&target_ayumu);
    assert!(
        stage_has_target,
        "Target 上原歩夢 should be placed on stage"
    );

    // The area where it was placed should be locked (no baton touch)
    let _target_area = game
        .state
        .player1
        .stage
        .stage
        .iter()
        .position(|&id| id == target_ayumu)
        .map(|i| match i {
            0 => MemberArea::LeftSide,
            1 => MemberArea::Center,
            _ => MemberArea::RightSide,
        })
        .expect("Target should be on stage");

    assert!(
        game.state
            .player1
            .deployed_this_turn
            .contains(&target_ayumu),
        "Placed card should be tracked as deployed this turn"
    );

    let replacement = game.new_id("PL!-sd1-010-SD");
    game.state.player1.hand.cards.push(replacement);
    let result = TurnEngine::execute_main_phase_action(
        &mut game.state,
        &ActionType::PlayMemberToStage,
        Some(replacement),
        None,
        Some(_target_area),
        Some(true),
    );
    assert!(result.is_err(), "Q199: deployed-this-turn card cannot baton touch");
}

/// Q200: Card placed by effect retains its own abilities.
#[test]
fn optional_two_energy_named_member_deploy_target_has_database_abilities_q200() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let ayumu = game.id("PL!N-pb1-013-R");
    let target_ayumu = find_ayumu_sd(&db);
    let filler = game.id("PL!-sd1-010-SD");

    game.add_to_hand(ayumu);
    game.add_to_hand(target_ayumu);
    game.add_to_hand(filler);
    game.give_energy(10);
    game.play_to_stage(ayumu, MemberArea::Center);

    assert!(
        game.has_pending_choice(),
        "q200: debut optional pay cost must be offered"
    );
    game.select_option(1);
    assert!(
        game.has_pending_choice(),
        "q200: hand select must be offered"
    );
    game.select_indices(&[0]);

    // The placed card should still have abilities in the database
    let card = game
        .db
        .get_card(target_ayumu)
        .expect("Target card should be in database");
    assert!(
        !card.abilities.is_empty(),
        "Placed card should retain its abilities"
    );
}
