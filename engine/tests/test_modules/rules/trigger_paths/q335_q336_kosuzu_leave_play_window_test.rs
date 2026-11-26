//! Q335/Q336 — 徒町小鈴 `PL!HS-bp8-005-R` ab#1 (自動):
//! 「自分のステージにほかの『DOLLCHESTRA』のメンバーがいないとき、
//!   このメンバーを控え室に置く。」
//!
//! Q335: 夕霧綴理 baton-touches to another DOLLCHESTRA member. The ruling
//! (answer はい) hinges on the transient window: old member leaves first,
//! new one lands second, and for that instant no OTHER DOLLCHESTRA member is
//! on stage, so 小鈴's 自動 fires.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const KOSUZU: &str = "PL!HS-bp8-005-R";
const TSUZURI: &str = "PL!HS-bp1-013-N";
const TSUZURI_ARRIVER: &str = "PL!HS-bp2-004-R";

fn drain(game: &mut TestGame) {
    let mut guard = 0;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        guard += 1;
        assert!(guard < 8, "Q335: runaway prompt");
        match choice {
            Choice::SelectTarget { .. } | Choice::SelectCard { .. } => {
                game.select_indices(&[]);
            }
            other => panic!("Q335/Q336: unexpected prompt: {other:?}"),
        }
    }
    game.state.process_pending_auto_abilities("p1");
}

#[test]
fn q335_baton_touch_of_last_other_dollchestra_sends_kosuzu_to_waitroom() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kosuzu = game.new_id(KOSUZU);
    let tsuzuri = game.new_id(TSUZURI);
    let arriver = game.new_id(TSUZURI_ARRIVER);
    game.assert_card_identity(kosuzu, KOSUZU);
    game.state.player1.stage.stage = [kosuzu, tsuzuri, -1];
    game.add_to_hand(arriver);
    game.give_energy(20);
    game.play_to_stage_baton(arriver, MemberArea::Center);
    drain(&mut game);
    assert!(!game.state.player1.stage.stage.contains(&tsuzuri), "premise: 綴理 left");
    assert!(game.state.player1.stage.stage.contains(&arriver), "premise: arriver landed");
    assert!(
        game.state.player1.waitroom.cards.contains(&kosuzu),
        "Q335: 小鈴 goes to the waiting room — the baton swap observes a moment \
         with no other DOLLCHESTRA member"
    );
}

/// Q336 — the complement of Q335: deploying another DOLLCHESTRA member into
/// 綴理's occupied area WITHOUT baton touch (paying full cost, rule 10.5.1
/// sending 綴理 to the waitroom after the arriver lands) creates NO transient
/// window without another DOLLCHESTRA member, so 小鈴 MUST stay on stage.
#[test]
fn q336_non_baton_occupied_deploy_keeps_kosuzu_on_stage() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kosuzu = game.new_id(KOSUZU);
    let tsuzuri = game.new_id(TSUZURI);
    let arriver = game.new_id(TSUZURI_ARRIVER);
    game.assert_card_identity(kosuzu, KOSUZU);
    game.assert_card_identity(arriver, TSUZURI_ARRIVER);

    let arriver_cost = game
        .db
        .get_card(arriver)
        .and_then(|c| c.cost)
        .expect("premise: arriver must have a printed cost");
    game.state.player1.stage.stage = [kosuzu, tsuzuri, -1];
    game.add_to_hand(arriver);
    game.give_energy(20);
    let active_energy_before = game.state.player1.energy_zone.active_count();

    // Verify the engine's action generator offers the non-baton occupied-area
    // play (`use_baton_touch == Some(false)`) at full cost, and execute it.
    let actions = rabuka_engine::game_setup::generate_possible_actions(&game.state);
    let no_baton_action = actions
        .into_iter()
        .find(|a| {
            a.action_type == rabuka_engine::game_setup::ActionType::PlayMemberToStage
                && a.parameters.as_ref().is_some_and(|p| {
                    p.card_id == Some(arriver)
                        && p.stage_area_index == Some(MemberArea::Center.to_index() as u8)
                        && p.use_baton_touch == Some(false)
                })
        })
        .expect("Q336: get_available_actions must offer a non-baton occupied-area play");
    assert_eq!(
        no_baton_action.parameters.as_ref().and_then(|p| p.final_cost),
        Some(arriver_cost),
        "Q336: non-baton play into an occupied area must be priced at full cost (no baton discount)"
    );

    rabuka_engine::game_setup::execute_action(&mut game.state, &no_baton_action)
        .expect("Q336: non-baton occupied-area play must succeed");
    drain(&mut game);

    assert_eq!(
        active_energy_before - game.state.player1.energy_zone.active_count(),
        arriver_cost,
        "Q336: full energy cost must be paid (not discounted by 綴理's cost)"
    );
    assert!(
        !game.state.player1.stage.stage.contains(&tsuzuri)
            && game.state.player1.waitroom.cards.contains(&tsuzuri),
        "premise: 綴理 was sent to the waitroom by rule 10.5.1"
    );
    assert!(
        game.state.player1.stage.stage.contains(&arriver),
        "premise: arriver landed in Center"
    );
    assert!(
        game.state.player1.stage.stage.contains(&kosuzu)
            && !game.state.player1.waitroom.cards.contains(&kosuzu),
        "Q336: 小鈴 must STAY on stage — deploying without baton touch never \
         creates a state with no other DOLLCHESTRA member on stage"
    );
}

/// Q336 edge — non-baton play into an occupied area still recycles the old
/// occupant's under-cards (Rule 10.5.3 member → waitroom, Rule 10.5.4 energy →
/// energy deck) while leaving `baton_touch_count_p1 == 0` and keeping 小鈴 on stage.
#[test]
fn q336_non_baton_occupied_play_recycles_under_cards_without_baton_count() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kosuzu = game.new_id(KOSUZU);
    let tsuzuri = game.new_id(TSUZURI);
    let arriver = game.new_id(TSUZURI_ARRIVER);
    let under_member = game.new_id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [kosuzu, tsuzuri, -1];
    game.state.player1.stage.under_cards[MemberArea::Center.to_index()].push(under_member);
    game.add_to_hand(arriver);
    game.give_energy(20);

    game.play_to_stage_no_baton(arriver, MemberArea::Center);
    drain(&mut game);

    assert_eq!(
        game.state.baton_touch_count_p1, 0,
        "Q336: non-baton occupied play must not increment baton_touch_count"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&under_member),
        "Rule 10.5.3: member under replaced occupant must recycle to waitroom"
    );
    assert!(
        game.state.player1.stage.stage.contains(&kosuzu),
        "Q336: 小鈴 must remain on stage"
    );
}

/// Q336 edge — Rule 9.6.2.1.2.1 still forbids specifying an occupied area whose
/// current occupant was deployed THIS turn, even without baton touch.
#[test]
fn q336_non_baton_occupied_play_still_blocked_on_deployed_this_turn_slot() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kosuzu = game.new_id(KOSUZU);
    let tsuzuri = game.new_id(TSUZURI);
    let arriver = game.new_id(TSUZURI_ARRIVER);
    game.state.player1.stage.stage = [kosuzu, tsuzuri, -1];
    game.state.player1.track_deployment(tsuzuri);
    game.add_to_hand(arriver);
    game.give_energy(20);

    let res = rabuka_engine::turn::TurnEngine::execute_main_phase_action(
        &mut game.state,
        &rabuka_engine::game_setup::ActionType::PlayMemberToStage,
        Some(arriver),
        None,
        Some(MemberArea::Center),
        Some(false),
    );
    assert!(
        res.is_err(),
        "Rule 9.6.2.1.2.1: cannot play into an occupied area deployed this turn"
    );
    assert!(game.state.player1.stage.stage.contains(&tsuzuri));
    assert!(game.state.player1.hand.cards.contains(&arriver));
}
