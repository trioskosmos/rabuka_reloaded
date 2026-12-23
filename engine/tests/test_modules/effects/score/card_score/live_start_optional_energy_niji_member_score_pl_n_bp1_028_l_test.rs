//! Butterfly `PL!N-bp1-028-L` ab#0 (ライブ開始時, idx 903):
//! {{icon_energy}} {{icon_energy}} 支払ってもよい：自分のステージに『虹ヶ咲』の
//! メンバーがいる場合、このカードのスコアを＋１する。
//!
//! The cost is a real optional energy payment: paying spends exactly two energy
//! (even when the condition then fails, because the cost precedes the effect),
//! declining spends nothing, and with fewer than two energy there is no prompt.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::AbilityTrigger;

const LIVE: &str = "PL!N-bp1-028-L";
const NIJI_MEMBER: &str = "PL!N-bp4-001-R"; // 上原歩夢
const NON_NIJI: &str = "PL!-sd1-010-SD"; // μ's filler

/// Put LIVE in the live zone, stage `member` in the centre and hand out
/// `energy` active energy.
fn setup(member: &str, energy: usize) -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.state.player1.live_card_zone.cards.push(live);
    let member = game.id(member);
    game.state.player1.stage.stage[1] = member;
    game.give_energy(energy);
    (game, live)
}

/// Fire ライブ開始時, assert the pay/skip prompt's printed shape, and answer it.
fn fire_and_answer(game: &mut TestGame, live: i16, pay: bool) {
    fire_trigger(game, live, AbilityTrigger::LiveStart, "ライブ開始時");
    match game.get_pending_choice() {
        Choice::SelectTarget {
            allow_skip,
            description,
            ..
        } => {
            assert!(
                *allow_skip,
                "E E 支払ってもよい must be skippable: {description:?}"
            );
            assert!(
                !description.is_empty(),
                "the pay/skip prompt must describe what it is buying"
            );
        }
        other => panic!("expected the pay/skip SelectTarget, got {other:?}"),
    }
    game.select_option(if pay { 1 } else { 0 });
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no remaining prompts, got {drained:?}"
    );
}

#[test]
fn paying_two_energy_with_a_niji_member_grants_one_score() {
    let (mut game, live) = setup(NIJI_MEMBER, 4);
    fire_and_answer(&mut game, live, true);

    assert_eq!(
        game.state.mods.get_score_modifier(live),
        1,
        "『虹ヶ咲』 member on stage -> this card's score +1"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        2,
        "E E 支払ってもよい - exactly two energy were spent"
    );
}

#[test]
fn declining_the_cost_grants_no_score_and_spends_nothing() {
    let (mut game, live) = setup(NIJI_MEMBER, 4);
    fire_and_answer(&mut game, live, false);

    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "declining the optional cost declines the effect"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        4,
        "no energy is spent when the cost is declined"
    );
}

/// The cost precedes the effect: paying without the 虹ヶ咲 member still spends
/// the two energy, but the condition then fails so no score is granted.
#[test]
fn paying_without_a_niji_member_spends_the_cost_but_grants_no_score() {
    let (mut game, live) = setup(NON_NIJI, 4);
    fire_and_answer(&mut game, live, true);

    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "「『虹ヶ咲』のメンバーがいる場合」 - a μ's member does not satisfy it"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        2,
        "the cost was paid before the condition was evaluated"
    );
}

#[test]
fn exactly_two_energy_is_still_payable() {
    let (mut game, live) = setup(NIJI_MEMBER, 2);
    fire_and_answer(&mut game, live, true);

    assert_eq!(
        game.state.mods.get_score_modifier(live),
        1,
        "two energy is exactly the printed cost"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "both energy were spent"
    );
}

#[test]
fn with_one_energy_there_is_no_pay_prompt() {
    let (mut game, live) = setup(NIJI_MEMBER, 1);
    fire_trigger(&mut game, live, AbilityTrigger::LiveStart, "ライブ開始時");

    assert!(
        !game.has_pending_choice(),
        "E E cannot be paid with one energy, so the cost is not offered"
    );
    assert_eq!(game.state.mods.get_score_modifier(live), 0);
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        1,
        "nothing was spent"
    );
}
