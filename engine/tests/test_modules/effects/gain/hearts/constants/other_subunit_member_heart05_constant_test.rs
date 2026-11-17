use crate::helpers::*;
use crate::test_modules::support::ability_trigger_and_deck_setup::*;

#[test]
fn other_subunit_member_grants_exactly_one_heart05_and_excludes_self() {
    let db = load_real_database();
    let mut g = TestGame::new(db);
    let c = g.id("PL!-bp5-111-R");
    let f = g.id("PL!-sd1-010-SD");
    g.state.player1.stage.stage = [-1, c, -1];
    fill_both_main_decks(&mut g, f);
    g.give_energy(5);
    g.state.recalculate_constants();
    use rabuka_engine::card::HeartColor;
    // No other A-RISE member → no heart05 bonus.
    assert_eq!(
        g.state.mods.get_heart_modifier(c, HeartColor::Heart05),
        0,
        "no other A-RISE means no heart05"
    );
    // Another A-RISE member on stage → +1 heart05 per such member.
    let anju = g.id("PL!-bp5-222-R"); // 優木あんじゅ, A-RISE
    g.state.player1.stage.stage = [anju, c, -1];
    g.state.recalculate_constants();
    assert_eq!(
        g.state.mods.get_heart_modifier(c, HeartColor::Heart05),
        1,
        "1 other A-RISE member must grant exactly 1 heart05"
    );
}

/// The printed unit is 「このメンバー以外の『A-RISE』のメンバー」, not merely
/// 「ほかのメンバー」. The 0/1 fixtures above stage only A-RISE members, so a
/// unit counter with no group filter passes them. This outsider is Printemps and
/// satisfies every other part of the clause; only the group is wrong.
#[test]
fn other_subunit_constant_ignores_a_non_a_rise_member() {
    let db = load_real_database();
    let mut g = TestGame::new(db);
    let c = g.id("PL!-bp5-111-R");
    let outsider = g.id("PL!-sd1-010-SD"); // 小泉花陽, Printemps
    fill_both_main_decks(&mut g, outsider);
    g.give_energy(5);
    g.state.player1.stage.stage = [outsider, c, -1];
    g.state.recalculate_constants();
    use rabuka_engine::card::HeartColor;

    assert_eq!(
        g.state.mods.get_heart_modifier(c, HeartColor::Heart05),
        0,
        "a non-A-RISE neighbour must not count as an A-RISE unit"
    );

    // Keep the outsider in place and add one qualifying member: the bonus must
    // come from that member alone, not from the stage member count.
    let anju = g.id("PL!-bp5-222-R"); // 優木あんじゅ, A-RISE
    g.state.player1.stage.stage = [outsider, c, anju];
    g.state.recalculate_constants();
    assert_eq!(
        g.state.mods.get_heart_modifier(c, HeartColor::Heart05),
        1,
        "only the A-RISE neighbour may contribute, even with an outsider beside her"
    );
}
