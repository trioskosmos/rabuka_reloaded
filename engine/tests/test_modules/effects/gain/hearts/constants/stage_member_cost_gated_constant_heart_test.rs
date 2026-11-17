use crate::helpers::*;

const FILLER: &str = "PL!-sd1-010-SD"; // μ's member, cost 4

#[test]
fn sp_sd2_008_constant_cost13_or_higher_stage_member_grants_heart03() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let me = game.id("PL!SP-sd2-008-SD2");
    let big = game.id("PL!HS-bp5-004-R"); // cost 15
    game.state.player1.stage.stage[0] = me;
    game.state.player1.stage.stage[1] = big;

    game.state.recalculate_constants();

    const H03: rabuka_engine::card::HeartColor = rabuka_engine::card::HeartColor::Heart03;
    let h03 = game.state.mods.get_heart_modifier(me, H03);
    // The printed clause carries ONE heart03 icon, so the grant is exactly 1 —
    // `> 0` would pass for a duplicated constant-layer grant.
    assert_eq!(h03, 1, "cost-15 member on stage -> self gains exactly one heart03");
}

/// The print says 「コスト13以上」. Cost 15 and cost 4 bracket a threshold
/// anywhere from 5 to 15, so the exact bound has never been staged. This
/// fixture costs exactly 13.
#[test]
fn sp_sd2_008_constant_cost_exactly_thirteen_grants_one_heart03() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let me = game.id("PL!SP-sd2-008-SD2");
    let at_bound = game.id("PL!-bp5-008-R"); // 小泉花陽, cost 13
    game.state.player1.stage.stage[0] = me;
    game.state.player1.stage.stage[1] = at_bound;

    assert_eq!(
        game.db.get_card(at_bound).and_then(|c| c.cost),
        Some(13),
        "the fixture must be exactly cost 13 for this to be the printed bound"
    );
    game.state.recalculate_constants();

    const H03: rabuka_engine::card::HeartColor = rabuka_engine::card::HeartColor::Heart03;
    assert_eq!(
        game.state.mods.get_heart_modifier(me, H03),
        1,
        "「13以上」 includes cost exactly 13 -> exactly one heart03"
    );
}

#[test]
fn sp_sd2_008_constant_no_cost13_or_higher_stage_member_grants_no_heart03() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let me = game.id("PL!SP-sd2-008-SD2");
    let small = game.id(FILLER); // cost 4
    game.state.player1.stage.stage[0] = me;
    game.state.player1.stage.stage[1] = small;

    game.state.recalculate_constants();

    const H03: rabuka_engine::card::HeartColor = rabuka_engine::card::HeartColor::Heart03;
    let h03 = game.state.mods.get_heart_modifier(me, H03);
    assert_eq!(
        h03, 0,
        "no cost-13+ member -> no heart03 granted"
    );
}
