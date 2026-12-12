//! Q349 — two WAITED 南ことり `PL!-bp8-003-R＋` (cost 4) are on the stage.
//! Baton-touching one of them into an 11-cost 『μ's』 member costs **6**:
//! 11 − (4 + 1) = 6. Even though the +1 grant is applied by both copies (and
//! each ことり also *gains* it from the other), the baton reduction is a
//! single 「このメンバーのコストに1足した値」, never the sum of every grant
//! standing on the board. See the sibling `q326_…_test.rs` for the one-copy
//! price (9 − 5 = 4) this ruling generalises.
//!
//! Hard edges pinned here, one by one:
//! * two waited ことり → advertised price AND energy actually paid are 6;
//! * one waited ことり + one waited non-ことり μ's member (who only *gains*
//!   the grant) → still 6 — a gained copy does not stack either;
//! * a non-μ's 11-cost arriver over two waited ことり → 7 (ordinary −4);
//! * both ことり ACTIVE → 7 (the grant needs a waited source).

use crate::helpers::*;
use rabuka_engine::game_setup::{generate_possible_actions, ActionType};
use rabuka_engine::zones::MemberArea;

/// 南ことり `PL!-bp8-003-R＋` — cost 4, μ's, prints the +1 baton grant.
const KOTORI: &str = "PL!-bp8-003-R＋";
/// 高坂穂乃果 `PL!-bp8-001-R` — cost 11, μ's, the baton arriver of Q349.
/// 11 − (4 + 1) = 6 with the grant; 11 − 4 = 7 without it.
const ARRIVER: &str = "PL!-bp8-001-R";
/// 日野下花帆 `PL!HS-bp1-001-R` — cost 11, NOT μ's (スリーズブーケ).
const NON_MUS_ARRIVER: &str = "PL!HS-bp1-001-R";
/// 西木野真姫 `PL!-sd1-006-SD` — cost 9, μ's, gains the grant but does not print it.
const MAKI: &str = "PL!-sd1-006-SD";

fn mus_arriver(game: &TestGame) -> i16 {
    let id = game.new_id(ARRIVER);
    game.assert_card_identity(id, ARRIVER);
    assert_eq!(
        game.db.get_card(id).and_then(|c| c.cost),
        Some(11),
        "premise: the Q349 arriver costs 11"
    );
    assert_eq!(
        game.db.get_card(id).map(|c| c.group.as_ref()),
        Some("μ's"),
        "premise: the Q349 arriver is μ's — the grant's group gate"
    );
    id
}

fn kotori(game: &TestGame) -> i16 {
    let id = game.new_id(KOTORI);
    game.assert_card_identity(id, KOTORI);
    assert_eq!(
        game.db.get_card(id).and_then(|c| c.cost),
        Some(4),
        "premise: ことり costs 4, so the grant's reduction value is 4 + 1 = 5"
    );
    id
}

/// Centre-lane baton price for `arriver` from the generated main-phase action.
fn center_price(game: &TestGame, arriver: i16) -> (bool, u8) {
    let actions = generate_possible_actions(&game.state);
    let action = actions
        .iter()
        .find(|a| {
            a.action_type == ActionType::PlayMemberToStage
                && a.parameters.as_ref().and_then(|p| p.card_id) == Some(arriver)
        })
        .expect("Q349: the arriver must have a play-to-stage action");
    let center = action
        .parameters
        .as_ref()
        .and_then(|p| p.available_areas.as_ref())
        .and_then(|areas| areas.iter().find(|a| a.area.as_ref() == "center"))
        .expect("Q349: the center lane must be described");
    (center.is_baton_touch, center.cost)
}

/// Left lane: `left_no` (waited iff `left_waited`); centre lane: a second
/// waited ことり, the baton source under test.
fn setup_two_kotori(left_waited: bool, centre_waited: bool) -> (TestGame, i16, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let left = kotori(&game);
    let source = kotori(&game);
    let arriver = mus_arriver(&game);
    game.state.player1.stage.stage = [left, source, -1];
    if left_waited {
        game.state.mods.add_orientation_modifier(left, "wait");
    }
    if centre_waited {
        game.state.mods.add_orientation_modifier(source, "wait");
    }
    game.state.player1.hand.cards.push(arriver);
    game.give_energy(20);
    game.state.recalculate_constants();
    (game, source, arriver)
}

/// Q349 — the ruling itself: two waited ことり, baton one into an 11-cost
/// μ's member. Price 6. A stacked grant would read 11 − 5 − 5 = 1 (or, if the
/// source's own double-gain stacked, 11 − 6 = 5); both fail here.
#[test]
fn q349_two_waited_kotori_price_is_six_not_stacked() {
    let (game, source, arriver) = setup_two_kotori(true, true);
    let (is_baton, cost) = center_price(&game, arriver);
    assert!(is_baton, "Q349: centre must be a baton touch over the waited ことり");
    assert_eq!(
        cost, 6,
        "Q349: 11 − (4 + 1) = 6 even with the grant applied twice; got {cost}"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(source),
        Some("wait"),
        "premise: the baton source is waited"
    );
}

/// Q349 control — the second μ's member on stage is not another ことり but
/// 真姫, who only *gains* the grant from ことり. The price of baton-touching
/// ことり herself is still 6: a gained grant is the same single +1, not an
/// extra one.
#[test]
fn q349_one_kotori_plus_a_grant_gaining_member_is_still_six() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let maki = game.new_id(MAKI);
    game.assert_card_identity(maki, MAKI);
    let source = kotori(&game);
    let arriver = mus_arriver(&game);
    game.state.player1.stage.stage = [maki, source, -1];
    game.state.mods.add_orientation_modifier(maki, "wait");
    game.state.mods.add_orientation_modifier(source, "wait");
    game.state.player1.hand.cards.push(arriver);
    game.give_energy(20);
    game.state.recalculate_constants();

    let (is_baton, cost) = center_price(&game, arriver);
    assert!(is_baton, "premise: centre is a baton touch over ことり");
    assert_eq!(
        cost, 6,
        "Q349: 真姫 gaining the grant does not stack a second +1 onto ことり's \
         own baton price; got {cost}"
    );
}

/// Q349 — pin the PAID energy, not only the advertised price. Exactly 6
/// active energy pays for the baton touch over two waited ことり.
#[test]
fn q349_two_waited_kotori_actually_pay_six_energy() {
    let (mut game, source, arriver) = setup_two_kotori(true, true);
    game.state.player1.energy_zone.set_active_count(6);
    let before = game.state.player1.energy_zone.active_count();
    assert_eq!(before, 6, "premise: exactly six active energy");

    game.try_play_to_stage(arriver, MemberArea::Center)
        .expect("Q349: 6 energy must pay for an 11-cost μ's arriver over a waited ことり");
    assert!(
        !game.has_pending_choice(),
        "Q349: the arriver prints no debut prompt; any pending choice is a bug"
    );
    assert_eq!(
        game.state.player1.stage.stage[1], arriver,
        "Q349: the arriver lands on the discarded ことり's lane"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "Q349: exactly the six energy are paid — the printed price and the \
         charged price agree"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(source),
        Some("wait"),
        "premise: the baton source was waited (and is now in the waitroom)"
    );
}

/// Q349 edge — the grant's group gate with TWO sources standing: a non-μ's
/// 11-cost arriver over two waited ことり pays the ordinary 11 − 4 = 7. If
/// either copy's +1 leaked across groups the price would read 6 or less.
#[test]
fn q349_non_mus_arriver_over_two_kotori_pays_seven() {
    let (mut game, _source, _arriver) = setup_two_kotori(true, true);
    let arriver = game.new_id(NON_MUS_ARRIVER);
    game.assert_card_identity(arriver, NON_MUS_ARRIVER);
    assert_eq!(game.db.get_card(arriver).and_then(|c| c.cost), Some(11));
    assert!(game.db.get_card(arriver).is_some_and(|c| &*c.group != "μ's"));
    game.state.player1.hand.cards.push(arriver);
    game.state.recalculate_constants();

    let (is_baton, cost) = center_price(&game, arriver);
    assert!(is_baton, "premise: centre is a baton touch");
    assert_eq!(
        cost, 7,
        "Q349: the +1 applies only against a μ's arriver — 11 − 4 = 7; got {cost}"
    );
}

/// Q349 edge — the wait premise with two copies: both ことり ACTIVE, so no
/// grant stands at all and the price is the ordinary 7. Guards against a
/// grant that keys on mere presence of the print rather than its state.
#[test]
fn q349_active_kotori_pair_pays_seven() {
    let (game, _source, arriver) = setup_two_kotori(false, false);
    let (is_baton, cost) = center_price(&game, arriver);
    assert!(is_baton, "premise: centre is a baton touch");
    assert_eq!(
        cost, 7,
        "Q349: active sources grant nothing — 11 − 4 = 7; got {cost}"
    );
}

/// Q349 mixed state — the GRANTOR (ことり) stands ACTIVE while the baton
/// SOURCE (真姫, who gained the grant) is waited. The registration keys on
/// the source's wait state, not the grantor's orientation, so pricing
/// baton-touching 真姫 into the 11-cost μ's arriver is still 11 − (9 + 1)
/// … no: baton over 真姫 (cost 9, waited, granted) = 11 − (9 + 1) = 1.
/// That distinguishes "grant keys on source wait" from "grant keys on
/// grantor wait" — the latter would price 11 − 9 = 2.
#[test]
fn q349_active_grantor_waited_source_still_grants() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let grantor = kotori(&game);
    let maki = game.new_id(MAKI);
    game.assert_card_identity(maki, MAKI);
    assert_eq!(
        game.db.get_card(maki).and_then(|c| c.cost),
        Some(9),
        "premise: 真姫 costs 9"
    );
    let arriver = mus_arriver(&game);
    game.state.player1.stage.stage = [grantor, maki, -1];
    game.state.mods.add_orientation_modifier(maki, "wait");
    game.state.player1.hand.cards.push(arriver);
    game.give_energy(20);
    game.state.recalculate_constants();
    assert_ne!(
        game.state.mods.get_orientation_modifier(grantor),
        Some("wait"),
        "premise: the grantor herself is ACTIVE"
    );

    let (is_baton, cost) = center_price(&game, arriver);
    assert!(is_baton, "premise: centre is a baton touch over 真姫");
    assert_eq!(
        cost, 1,
        "Q349: 11 − (真姫 cost 9 + 1) = 1 — an active grantor still grants \
         a waited source; got {cost}"
    );
}
