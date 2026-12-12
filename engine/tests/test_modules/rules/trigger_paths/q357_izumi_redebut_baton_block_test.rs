//! Q357 — 桂城泉 `PL!HS-bp8-008-R＋`'s 【起動】 redebuts the sacrificed
//! 『Edel Note』 member from the waitroom into the area it left. The ruling:
//! that member is treated as having DEBUTED THIS TURN, so it cannot be put
//! to the waitroom for a baton touch later in the same turn (rule
//! 9.6.2.1.2.1 deployed-this-turn block), even though it had originally
//! entered play on an earlier turn.
//!
//! Controls isolate the block to the redebut itself: the same partner
//! staged directly (never redebuted) CAN be baton-touched immediately, and
//! the redebuted partner can be baton-touched once the deployed-this-turn
//! window has cleared. Idiom copied from ver109's bp8-008 section.

use crate::helpers::*;
use rabuka_engine::game_setup::{generate_possible_actions, ActionType};
use rabuka_engine::zones::MemberArea;

const IZUMI: &str = "PL!HS-bp8-008-R＋"; // cost 9, Edel Note
const PARTNER: &str = "PL!HS-bp5-008-P"; // Edel Note, cost 4 — the sacrifice/redebut
const ARRIVER: &str = "PL!-sd1-006-SD"; // 西木野真姫, cost 9, no debut prompts
const FODDER: &str = "PL!-sd1-010-SD";

/// Izumi centre, partner LEFT, fodder + arriver in hand, 20 energy.
/// Does NOT activate Izumi — callers decide.
fn setup() -> (TestGame, i16, i16, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let izumi = game.new_id(IZUMI);
    game.assert_card_identity(izumi, IZUMI);
    let partner = game.new_id(PARTNER);
    game.assert_card_identity(partner, PARTNER);
    assert_eq!(
        game.db.get_card(partner).and_then(|c| c.cost),
        Some(4),
        "premise: the partner costs 4 (baton price 9 − 4 = 5 when legal)"
    );
    let arriver = game.new_id(ARRIVER);
    game.assert_card_identity(arriver, ARRIVER);
    assert_eq!(game.db.get_card(arriver).and_then(|c| c.cost), Some(9));

    game.add_to_stage(MemberArea::Center, izumi);
    game.add_to_stage(MemberArea::LeftSide, partner);
    game.add_to_hand(game.new_id(FODDER));
    game.add_to_hand(arriver);
    game.give_energy(20);
    game.state.recalculate_constants();
    (game, izumi, partner, arriver)
}

/// Activate Izumi and settle her prompts strictly (the sacrifice pick).
fn activate_izumi(game: &mut TestGame, izumi: i16, partner: i16) {
    game.activate_ability(izumi);
    game.drain_choices_strict(&["SelectCard"], &[0]);
    assert_eq!(
        game.state.player1.stage.stage[MemberArea::LeftSide.to_index()],
        partner,
        "premise: the sacrificed partner was redebuted into the area it left"
    );
    assert!(
        game.state.player1.deployed_this_turn.contains(&partner),
        "premise: the redebut tracked the partner as deployed this turn"
    );
    assert!(
        game.state.player1.stage.stage.contains(&izumi),
        "premise: Izumi herself stayed on stage through her own activation"
    );
}

/// Q357 — the ruling itself: after the redebut, baton-touching the
/// redebuted partner (LeftSide) this turn is refused — no generated baton
/// offer for that lane, the play attempt errors, nothing moves or pays.
#[test]
fn q357_redebuted_member_cannot_be_baton_touched_same_turn() {
    let (mut game, izumi, partner, arriver) = setup();
    activate_izumi(&mut game, izumi, partner);

    // Generation must not offer a baton touch over the redebuted partner.
    let actions = generate_possible_actions(&game.state);
    let left_baton_offered = actions.iter().any(|a| {
        a.action_type == ActionType::PlayMemberToStage
            && a.parameters.as_ref().is_some_and(|p| {
                p.card_id == Some(arriver)
                    && p.available_areas.as_ref().is_some_and(|areas| {
                        areas.iter().any(|area| {
                            area.area.as_ref() == "left" && area.is_baton_touch
                        })
                    })
            })
    });
    assert!(
        !left_baton_offered,
        "Q357: no baton-touch action may be generated over the redebuted member"
    );

    // And the direct attempt is a documented refusal: error, no payment,
    // no movement (the neighbouring asserts pin that refusal).
    let energy_before = game.state.player1.energy_zone.active_count();
    let r = game.try_play_to_stage(arriver, MemberArea::LeftSide);
    assert!(
        r.is_err(),
        "Q357: baton-touching a member debuted this turn (via the redebut) \
         must be refused, got Ok"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        energy_before,
        "Q357: a refused play pays nothing"
    );
    assert!(
        game.state.player1.hand.cards.contains(&arriver),
        "Q357: the arriver never left the hand"
    );
    assert_eq!(
        game.state.player1.stage.stage[MemberArea::LeftSide.to_index()],
        partner,
        "Q357: the redebuted partner is still on stage"
    );
}

/// Q357 control — once the deployed-this-turn window clears (next turn),
/// the same baton touch is legal and pays 9 − 4 = 5.
#[test]
fn q357_baton_is_legal_after_the_deployment_window_clears() {
    let (mut game, izumi, partner, arriver) = setup();
    activate_izumi(&mut game, izumi, partner);

    // Simulate the turn boundary: the deployed-this-turn set resets
    // (LiveVictoryDetermination arm clears it each round).
    game.state.player1.deployed_this_turn.clear();

    let energy_before = game.state.player1.energy_zone.active_count();
    game.try_play_to_stage(arriver, MemberArea::LeftSide)
        .expect("Q357 control: after the window clears the baton touch is legal");
    assert_eq!(
        game.state.player1.stage.stage[MemberArea::LeftSide.to_index()],
        arriver,
        "Q357 control: the arriver lands in the partner's area"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&partner),
        "Q357 control: the partner went to the waitroom via the baton touch"
    );
    assert_eq!(
        energy_before - game.state.player1.energy_zone.active_count(),
        5,
        "Q357 control: baton price 9 − 4 = 5 paid"
    );
}

/// Q357 control B — the same partner staged directly (no Izumi redebut)
/// CAN be baton-touched in the same turn: the block follows the redebut,
/// not the card identity.
#[test]
fn q357_directly_staged_partner_can_be_baton_touched_same_turn() {
    let (mut game, _izumi, partner, arriver) = setup();

    let energy_before = game.state.player1.energy_zone.active_count();
    game.try_play_to_stage(arriver, MemberArea::LeftSide)
        .expect("Q357 control: a directly staged member is baton-able at once");
    assert_eq!(
        game.state.player1.stage.stage[MemberArea::LeftSide.to_index()],
        arriver,
        "Q357 control B: the arriver lands in the partner's area"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&partner),
        "Q357 control B: the partner went to the waitroom via the baton touch"
    );
    assert_eq!(
        energy_before - game.state.player1.energy_zone.active_count(),
        5,
        "Q357 control B: baton price 9 − 4 = 5 paid"
    );
}
