//! 村野さやか `PL!HS-bp2-002-P` ab#1 (常時):
//! 「自分のステージに、このメンバーよりコストの大きいメンバーがいる場合、
//!   {{ブレード}}{{ブレード}}{{ブレード}}を得る。」
//!
//! The comparison is STRICTLY greater and scoped to YOUR stage. Sayaka is
//! cost 13, so the +3 can only come from a cost 14+ member. Branches covered:
//!   * alone -> 0;
//!   * a cost-15 member on the same stage -> exactly 3;
//!   * an EQUAL-cost (13) member -> 0 (strictly greater, not >=);
//!   * a cheaper member -> 0;
//!   * a cost-15 member on the OPPONENT's stage -> 0 (「自分のステージに」).

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const SAYAKA: &str = "PL!HS-bp2-002-P";
/// ウィーン・マルガレーテ -- cost 15, greater than Sayaka's 13.
const COST15: &str = "PL!SP-pb2-022-R";
/// 南ことり -- cost 13, EQUAL to Sayaka's.
const COST13: &str = "PL!-sd1-003-SD";
/// 高坂穂乃果 -- cost 4, lower.
const COST4: &str = "PL!-sd1-010-SD";

fn setup() -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    let me = game.id(SAYAKA);
    game.assert_card_identity(me, SAYAKA);
    game.assert_card_cost(me, 13);
    fill_decks_default(&mut game);
    game.state.player1.stage.stage[1] = me;
    (game, me)
}

fn blade(game: &TestGame, cid: i16) -> i16 {
    game.state.mods.get_blade_modifier(cid)
}

#[test]
fn alone_on_stage_grants_nothing() {
    let (mut game, me) = setup();
    game.state.recalculate_constants();

    assert_eq!(blade(&game, me), 0, "no member is costlier than herself");
}

#[test]
fn a_greater_cost_member_grants_exactly_three_blades() {
    let (mut game, me) = setup();
    let big = game.id(COST15);
    game.assert_card_cost(big, 15);
    game.add_to_stage(MemberArea::LeftSide, big);
    game.state.recalculate_constants();

    assert_eq!(blade(&game, me), 3, "a cost-15 member is greater than cost 13 -> exactly +3");
}

#[test]
fn an_equal_cost_member_grants_nothing() {
    let (mut game, me) = setup();
    let equal = game.id(COST13);
    game.assert_card_cost(equal, 13);
    game.add_to_stage(MemberArea::LeftSide, equal);
    game.state.recalculate_constants();

    assert_eq!(blade(&game, me), 0, "「コストの大きい」 is strictly greater, not >=");
}

#[test]
fn a_cheaper_member_grants_nothing() {
    let (mut game, me) = setup();
    let cheap = game.id(COST4);
    game.assert_card_cost(cheap, 4);
    game.add_to_stage(MemberArea::LeftSide, cheap);
    game.state.recalculate_constants();

    assert_eq!(blade(&game, me), 0, "cost 4 is not greater than cost 13");
}

#[test]
fn a_greater_cost_member_on_the_opponent_stage_grants_nothing() {
    let (mut game, me) = setup();
    let big = game.id(COST15);
    game.state.player2.stage.stage[0] = big;
    game.state.recalculate_constants();

    assert_eq!(blade(&game, me), 0, "「自分のステージに」 -- the opponent's member does not count");
}
