//! Wake up, Challenger!! `PL!S-pb2-037-L` ab#0 (ライブ開始時, idx 1048
//! — PBLS02 QA): activate ALL of your members with cost <= 4.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const LIVE: &str = "PL!S-pb2-037-L";
const COST4: &str = "PL!S-pb2-015-P＋"; // cost 4
const COST7: &str = "PL!S-pb2-024-N"; // cost 7

#[test]
fn wake_challenger_pb2_037_activates_own_cost4_only() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    let cheap = game.new_id(COST4);
    game.assert_card_identity(cheap, COST4);
    assert_eq!(
        game.db.get_card(cheap).and_then(|c| c.cost),
        Some(4),
        "precondition: cheap member costs exactly 4"
    );
    let pricey = game.new_id(COST7);
    game.assert_card_identity(pricey, COST7);
    assert_eq!(
        game.db.get_card(pricey).and_then(|c| c.cost),
        Some(7),
        "precondition: pricey member costs 7"
    );
    game.add_to_stage(MemberArea::LeftSide, cheap);
    game.add_to_stage(MemberArea::Center, live);
    game.add_to_stage(MemberArea::RightSide, pricey);
    game.state.mods.add_orientation_modifier(cheap, "wait");
    game.state.mods.add_orientation_modifier(pricey, "wait");
    let opp_cheap = game.new_id(COST4);
    game.state.player2.stage.set_area(MemberArea::LeftSide, opp_cheap);
    game.state.mods.add_orientation_modifier(opp_cheap, "wait");

    fire_trigger(&mut game, live, AbilityTrigger::LiveStart, "ライブ開始時");
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.mods.get_orientation_modifier(cheap),
        Some("active"),
        "own cost-4 member activated"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(pricey),
        Some("wait"),
        "own cost-7 member stays waited (above the ≤4 bound)"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(opp_cheap),
        Some("wait"),
        "opponent's cost-4 member untouched (own stage only)"
    );
}

#[test]
fn wake_challenger_pb2_037_cost5_stays_waited_bound_exact() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    let cheap = game.new_id(COST4);
    game.assert_card_identity(cheap, COST4);
    let cost5 = game.new_id("PL!-pb1-021-N");
    game.assert_card_identity(cost5, "PL!-pb1-021-N");
    assert_eq!(
        game.db.get_card(cost5).and_then(|c| c.cost),
        Some(5),
        "precondition: decoy costs exactly 5 (one above the bound)"
    );
    game.add_to_stage(MemberArea::LeftSide, cheap);
    game.add_to_stage(MemberArea::Center, live);
    game.add_to_stage(MemberArea::RightSide, cost5);
    game.state.mods.add_orientation_modifier(cheap, "wait");
    game.state.mods.add_orientation_modifier(cost5, "wait");

    fire_trigger(&mut game, live, AbilityTrigger::LiveStart, "ライブ開始時");
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.mods.get_orientation_modifier(cheap),
        Some("active"),
        "cost-4 member activated"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(cost5),
        Some("wait"),
        "cost-5 stays waited — bound is ≤4 exactly, not ≤5/≤6"
    );
}
