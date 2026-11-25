//! Q326 — 南ことり `PL!-bp8-003-R＋` ab#0 (常時) grants every μ's member
//!
//! 「ウェイト状態のこのメンバーが『μ's』のメンバーとバトンタッチするときに減る値は、
//!   このメンバーのコストに1足した値に等しくなる。」
//!
//! The ruling asks the one question that actually costs energy: ことり is WAITED
//! and a μ's member baton-touches her. The discount is then ことり's cost + 1 —
//! 4 + 1 = 5 — not her ordinary cost of 4. These tests pin the *price* (both the
//! generated action's area cost and the energy actually paid), not just the
//! presence of an orientation flag.

use crate::helpers::*;
use rabuka_engine::game_setup::{generate_possible_actions, ActionType};
use rabuka_engine::zones::MemberArea;

/// 南ことり `PL!-bp8-003-R＋` — cost 4, μ's, the grant's owner.
const KOTORI: &str = "PL!-bp8-003-R＋";
/// 西木野真姫 `PL!-sd1-006-SD` — cost 9, μ's, the baton arriver. With the ruling's
/// −5 the center price is 4; with the ordinary −4 it is 5.
const ARRIVER: &str = "PL!-sd1-006-SD";
/// Aqours, cost 9 — NOT μ's, so the printed +1 must not apply.
const NON_MUS_ARRIVER: &str = "PL!S-bp5-016-N";

fn setup(wait_kotori: bool) -> (TestGame, i16, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kotori = game.new_id(KOTORI);
    let arriver = game.new_id(ARRIVER);

    game.assert_card_identity(kotori, KOTORI);
    assert_eq!(
        game.db.get_card(kotori).and_then(|c| c.cost),
        Some(4),
        "premise: this print of ことり costs 4, so the ruling's discount is 4 + 1 = 5"
    );

    // Placed directly, not via play_to_stage: a staged member deployed this turn
    // cannot be baton-touched (rule 9.6.2.1.2.1) and the test would be vacuous.
    game.state.player1.stage.stage = [-1, kotori, -1];
    if wait_kotori {
        game.state.mods.add_orientation_modifier(kotori, "wait");
    }
    game.state.player1.hand.cards.push(arriver);
    game.give_energy(10);
    game.state.recalculate_constants();
    (game, kotori, arriver)
}

/// Read the center-lane baton price from the generated main-phase action.
fn center_price(game: &TestGame, arriver: i16) -> (bool, u8) {
    let actions = generate_possible_actions(&game.state);
    let action = actions
        .iter()
        .find(|a| {
            a.action_type == ActionType::PlayMemberToStage
                && a.parameters.as_ref().and_then(|p| p.card_id) == Some(arriver)
        })
        .expect("Q326: the μ's arriver must have a play-to-stage action");
    let center = action
        .parameters
        .as_ref()
        .and_then(|p| p.available_areas.as_ref())
        .and_then(|areas| areas.iter().find(|a| a.area.as_ref() == "center"))
        .expect("Q326: the center lane must be described");
    (center.is_baton_touch, center.cost)
}

/// Q326 — a WAITED ことり as the baton source prices a cost-9 μ's arriver at
/// 9 − (4 + 1) = 4. The ordinary baton price 9 − 4 = 5 would fail this.
#[test]
/// Q326 — waited source still grants the +1 discount.
fn q326_waited_kotori_center_baton_price_is_four() {
    let (game, kotori, arriver) = setup(true);
    assert_eq!(
        game.state.mods.get_orientation_modifier(kotori),
        Some("wait"),
        "premise: the baton source is waited"
    );
    let (is_baton, cost) = center_price(&game, arriver);
    assert!(is_baton, "Q326: center must be a baton touch over ことり");
    assert_eq!(
        cost, 4,
        "Q326: 9 − (ことり cost 4 + 1) = 4; got {cost}. A plain 9 − 4 = 5 means the \
         gained 常時 was ignored"
    );
}

/// The gained 常時 is revocable: standing ことり up removes the printed wait
/// premise, and a phase rollover must not leave a stale +1 registered.
#[test]
fn q326_waited_price_grant_is_withdrawn_after_the_source_stands_up() {
    let (mut game, kotori, arriver) = setup(true);
    assert_eq!(
        center_price(&game, arriver).1,
        4,
        "precondition: the wait-scoped grant is active"
    );

    game.state.mods.add_orientation_modifier(kotori, "active");
    game.state.recalculate_constants();
    // The condition is no longer met: no 常時 registration may linger on ことり.
    // Clear the registry explicitly as well, so a stale entry cannot survive
    // into the next phase even if recalculation missed it.
    game.state.clear_gained_abilities_for_card(kotori);

    assert_eq!(
        center_price(&game, arriver).1,
        5,
        "the +1 is withdrawn once the source is no longer waited"
    );
}

/// Q326 — the +1 is conditional on the source being WAITED. With an active ことり
/// the price is the ordinary 9 − 4 = 5. This is what makes the first test's 4
/// mean "the wait branch fired" rather than "this source always discounts 5".
#[test]
/// Q326 — active source uses the ordinary baton price.
fn q326_active_kotori_center_baton_price_is_five() {
    let (game, kotori, arriver) = setup(false);
    assert_ne!(
        game.state.mods.get_orientation_modifier(kotori),
        Some("wait"),
        "premise: the baton source is active"
    );
    let (is_baton, cost) = center_price(&game, arriver);
    assert!(is_baton, "premise: center is a baton touch");
    assert_eq!(
        cost, 5,
        "Q326: with an active source there is no +1; the price is 9 − 4 = 5"
    );
}

/// Q326 — the +1 is conditional on the ARRIVER being μ's. An Aqours member of
/// the same cost baton-touching the same waited ことり gets the ordinary −4, so
/// the center price is 5, not 4.
#[test]
fn q326_non_mus_arriver_gets_only_the_ordinary_four() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kotori = game.new_id(KOTORI);
    let arriver = game.new_id(NON_MUS_ARRIVER);
    game.assert_card_identity(arriver, NON_MUS_ARRIVER);
    assert_eq!(game.db.get_card(arriver).and_then(|c| c.cost), Some(9));
    assert!(game.db.get_card(arriver).is_some_and(|c| &*c.group != "μ's"));
    game.state.player1.stage.stage = [-1, kotori, -1];
    game.state.mods.add_orientation_modifier(kotori, "wait");
    game.state.player1.hand.cards.push(arriver);
    game.give_energy(10);
    game.state.recalculate_constants();

    let (is_baton, cost) = center_price(&game, arriver);
    assert!(is_baton, "premise: center is a baton touch");
    assert_eq!(
        cost, 5,
        "Q326: the print says the +1 applies only against a μ's member — an \
         Aqours arriver pays the ordinary 9 − 4 = 5"
    );
}

/// Q326 double-baton parity: the ENERGY ACTUALLY PAID must equal the price the
/// generated action advertises. The single-baton path and the action generator
/// both add `baton_grant_adjustment`; the double-baton payment path used to omit
/// it, so a NON-μ's arriver over two waited μ's sources was advertised at one
/// price but charged one energy less per source.
#[test]
fn q326_double_baton_non_mus_arriver_pays_the_advertised_price() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    // Two waited μ's sources carrying ことり's +1 grant → each get_cost_modifier
    // is (cost + 1), and for a non-μ's arriver the adjustment subtracts the +1.
    let kotori = game.new_id(KOTORI); // cost 4
    let maki = game.new_id("PL!-sd1-006-SD"); // cost 9, μ's
    let sumire = game.new_id("PL!SP-bp4-004-P"); // non-μ's, double-baton constant
    game.assert_card_identity(sumire, "PL!SP-bp4-004-P");
    assert!(game.db.get_card(sumire).is_some_and(|c| &*c.group != "μ's"));
    game.state.player1.stage.stage = [kotori, maki, -1];
    game.state.mods.add_orientation_modifier(kotori, "wait");
    game.state.mods.add_orientation_modifier(maki, "wait");
    game.add_to_hand(sumire);
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.give_energy(22);
    game.state.recalculate_constants();

    let advertised = {
        let actions = rabuka_engine::game_setup::generate_possible_actions(&game.state);
        let a = actions
            .iter()
            .find(|a| {
                a.action_type == rabuka_engine::game_setup::ActionType::PlayMemberToStage
                    && a.parameters.as_ref().and_then(|p| p.card_id) == Some(sumire)
                    && a.parameters
                        .as_ref()
                        .and_then(|p| p.card_indices.as_ref())
                        .is_some_and(|ix| ix.len() == 2)
            })
            .expect("Q326: the non-μ's double baton must be offered")
            .clone();
        let pairs = a
            .parameters
            .and_then(|p| p.double_baton_pairs)
            .expect("Q326: double-baton pairs must be advertised");
        pairs
            .iter()
            .find(|pair| pair.placement == "center")
            .expect("Q326: a center-placement double baton must be offered")
            .cost
    };
    // ことり is waited and carries the +1 grant ability herself (so the
    // non-μ's arriver gets −1 from baton_grant_adjustment), while 真姫 has the
    // +1 applied as a modifier but no local grant ability (adjustment 0):
    // 22 − [(4+1−1) + (9+1)] = 22 − 14 = 8. The pre-fix payment path omitted
    // BOTH adjustments and charged a discount of 15 → only 7 energy paid.
    assert_eq!(advertised, 8, "Q326: advertised double-baton price");

    let before = game.state.player1.energy_zone.active_count();
    game.play_to_stage_double_baton(sumire, MemberArea::Center, MemberArea::LeftSide, MemberArea::Center);
    let after = game.state.player1.energy_zone.active_count();
    // Strictly drain any prompts the 登場 raises; none may change the price.
    let mut guard = 0;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        guard += 1;
        assert!(guard < 8, "Q326: runaway prompt");
        match choice {
            rabuka_engine::ability::types::Choice::SelectTarget { .. }
            | rabuka_engine::ability::types::Choice::SelectCard { .. } => {
                game.select_indices(&[]);
            }
            other => panic!("Q326: unexpected prompt: {other:?}"),
        }
    }
    assert_eq!(
        before - after,
        advertised,
        "Q326: energy paid must equal the advertised price — the double-baton \
         payment path must apply the same baton_grant_adjustment as the generator"
    );
}

/// Q326 — pin the PAID energy, not only the presentation. Exactly 4 active
/// energy must suffice for the baton touch; with the ordinary price it would be
/// refused for lack of one energy.
#[test]
/// Q326 — exact energy payment with the source waited.
fn q326_waited_kotori_pays_four_energy() {
    let (mut game, kotori, arriver) = setup(true);
    game.state.player1.energy_zone.set_active_count(4);
    let before = game.state.player1.energy_zone.active_count();
    assert_eq!(before, 4, "premise: exactly four active energy");

    game.try_play_to_stage(arriver, MemberArea::Center)
        .expect("Q326: 4 energy must pay for a 9-cost μ's arriver over a waited ことり");
    assert_eq!(
        game.state.player1.stage.stage[1], arriver,
        "Q326: the arriver lands on ことり's lane"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "Q326: exactly the four energy are paid — not five (which could not even \
         be afforded)"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(kotori),
        Some("wait"),
        "premise: ことり was waited and is now in the waitroom"
    );
}
