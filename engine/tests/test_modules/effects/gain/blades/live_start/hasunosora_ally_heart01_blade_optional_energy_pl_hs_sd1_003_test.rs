//! 大沢瑠璃乃 `PL!HS-sd1-003-SD` ab#0 (ライブ開始時):
//! 「{{E}}支払ってもよい：ライブ終了時まで、自分のステージにいるこのメンバー以外の
//!   『蓮ノ空』のメンバー1人は、{{heart01}}{{ブレード}}を得る。」
//!
//! Branches covered:
//!   * paying E grants heart01 + blade to exactly ONE other 『蓮ノ空』 member;
//!   * the outsider next to her gets nothing, and she gets nothing herself
//!     (「このメンバー以外」);
//!   * declining the optional cost grants nothing and spends no energy.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;

const RURINO: &str = "PL!HS-sd1-003-SD";
/// 安養寺姫芽 -- 蓮ノ空 (みらくらぱーく！), the eligible ally.
const ALLY: &str = "PL!HS-bp5-014-N";
/// 高坂穂乃果 -- μ's, NOT 蓮ノ空.
const OUTSIDER: &str = "PL!-sd1-010-SD";

fn setup() -> (TestGame, i16, i16, i16) {
    let mut game = TestGame::new(load_real_database());
    let me = game.id(RURINO);
    game.assert_card_identity(me, RURINO);
    let ally = game.id(ALLY);
    game.assert_card_in_group(ally, "蓮ノ空", "fixture: the ally is 蓮ノ空");
    let outsider = game.id(OUTSIDER);
    fill_decks_default(&mut game);
    game.state.player1.stage.stage = [ally, me, outsider];
    game.give_energy(5);
    (game, me, ally, outsider)
}

fn heart01(game: &TestGame, cid: i16) -> i16 {
    game.state.mods.get_heart_modifier(cid, HeartColor::Heart01)
}

fn blade(game: &TestGame, cid: i16) -> i16 {
    game.state.mods.get_blade_modifier(cid)
}

#[test]
fn paying_energy_grants_heart01_and_blade_to_the_other_hasunosora_member() {
    let (mut game, me, ally, outsider) = setup();
    let energy0 = game.state.player1.energy_zone.active_count();

    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");

    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "the optional E cost is offered as a pay/skip gate"
    );
    game.select_option(1); // pay
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "the effect then asks which 『蓮ノ空』 member receives the grant"
    );
    game.select_indices(&[0]);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        energy0 - 1,
        "the printed cost is exactly one energy"
    );
    assert_eq!(heart01(&game, ally), 1, "the ally gains heart01");
    assert_eq!(blade(&game, ally), 1, "the ally gains one blade");
    assert_eq!(heart01(&game, me), 0, "「このメンバー以外」 -- she cannot target herself");
    assert_eq!(blade(&game, me), 0, "「このメンバー以外」 -- no blade on herself");
    assert_eq!(heart01(&game, outsider), 0, "a non-蓮ノ空 member gets no heart");
    assert_eq!(blade(&game, outsider), 0, "a non-蓮ノ空 member gets no blade");
}

#[test]
fn declining_the_cost_grants_nothing_and_spends_no_energy() {
    let (mut game, me, ally, outsider) = setup();
    let energy0 = game.state.player1.energy_zone.active_count();

    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
    assert_eq!(game.pending_choice_type().as_deref(), Some("SelectTarget"));
    game.select_option(0); // skip
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        energy0,
        "declining the optional cost must not spend energy"
    );
    assert_eq!(heart01(&game, ally), 0);
    assert_eq!(blade(&game, ally), 0);
    assert_eq!(heart01(&game, outsider), 0);
    assert_eq!(blade(&game, outsider), 0);
}

#[test]
fn only_one_eligible_member_is_chosen_when_two_are_on_stage() {
    let (mut game, me, ally, _outsider) = setup();
    // A second 『蓮ノ空』 member in the right slot, replacing the outsider.
    let ally2 = game.new_id(ALLY);
    game.state.player1.stage.stage[2] = ally2;

    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
    game.select_option(1); // pay

    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "two eligible members -- the effect must ask WHICH one"
    );
    game.select_indices(&[0]);
    game.drain_choices_strict(&[], &[]);

    let total = (heart01(&game, ally) + heart01(&game, ally2)) as u32
        + (blade(&game, ally) + blade(&game, ally2)) as u32;
    assert_eq!(
        (heart01(&game, ally), heart01(&game, ally2)),
        (1, 0),
        "「1人」 -- exactly one member is chosen, not all eligible ones"
    );
    assert_eq!(
        (blade(&game, ally), blade(&game, ally2)),
        (1, 0),
        "the chosen member gets the one blade, the other none"
    );
    assert_eq!(total, 2, "heart01 x1 + blade x1 on exactly one member");
}
