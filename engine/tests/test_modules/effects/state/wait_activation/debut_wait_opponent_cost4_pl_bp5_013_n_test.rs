//! PL!-bp5-013-N 園田海未 (登場):
//! 相手のステージにいるコスト4以下のメンバー1人をウェイトにする。
//!
//! The コスト4以下 gate is inclusive and reads the PRINTED cost: a cost-4
//! opponent member is a target, a cost-5 one is not even a candidate. 「1人」
//! is exactly one target even when several qualify, and 相手のステージ means
//! our own members are never candidates.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const UMI: &str = "PL!-bp5-013-N";
const COST_4: &str = "PL!-sd1-008-SD"; // 小泉花陽, cost 4
const COST_5: &str = "PL!-bp5-010-N"; // 高坂穂乃果, cost 5

/// Play Umi with `opponents` on the opponent's stage and return (game, umi, ids).
fn play_umi(opponents: &[&str]) -> (TestGame, i16, Vec<i16>) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let opp: Vec<i16> = opponents.iter().map(|c| game.id(c)).collect();
    game.state.player2.stage.stage = [-1, -1, -1];
    for (i, &id) in opp.iter().enumerate() {
        game.state.player2.stage.stage[i] = id;
    }
    let umi = game.id(UMI);
    game.assert_card_identity(umi, UMI);
    game.add_to_hand(umi);
    game.give_energy(20);
    game.play_to_stage(umi, MemberArea::Center);
    game.drain_auto_ability_choices();
    (game, umi, opp)
}

#[test]
fn cost_four_is_the_inclusive_boundary() {
    let (game, _umi, opp) = play_umi(&[COST_4]);
    game.assert_card_cost(opp[0], 4);
    assert_eq!(
        game.state.mods.get_orientation_modifier(opp[0]),
        Some("wait"),
        "コスト4以下 is inclusive: a cost-4 member is the boundary target"
    );
}

#[test]
fn cost_five_is_not_a_candidate() {
    let (game, _umi, opp) = play_umi(&[COST_5]);
    game.assert_card_cost(opp[0], 5);
    assert_eq!(
        game.state.mods.get_orientation_modifier(opp[0]),
        None,
        "コスト4以下 only: a cost-5 opponent member gets no orientation modifier"
    );
    assert_eq!(
        game.state.player2.stage.stage[0],
        opp[0],
        "the ineligible member stays on the opponent's stage"
    );
}

#[test]
fn our_own_cost_four_member_is_not_a_target() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let ally = game.id(COST_4);
    game.assert_card_cost(ally, 4);
    game.state.player1.stage.stage = [ally, -1, -1];
    let umi = game.id(UMI);
    game.add_to_hand(umi);
    game.give_energy(20);
    game.play_to_stage(umi, MemberArea::Center);
    game.drain_auto_ability_choices();

    assert!(
        !game.has_pending_choice(),
        "相手のステージ has no candidate, so no choice may be offered"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(ally),
        None,
        "相手のステージ excludes our own cost-4 member"
    );
}

#[test]
fn two_eligible_members_ask_for_exactly_one() {
    let (mut game, _umi, opp) = play_umi(&[COST_4, COST_4]);

    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "メンバー1人 with two candidates must ask which one: {}",
        game.pending_choice_summary()
    );
    assert_eq!(game.pending_choice_count(), 1, "メンバー1人 — exactly one");
    game.select_indices(&[1]);
    game.drain_auto_ability_choices();

    assert_eq!(
        game.state.mods.get_orientation_modifier(opp[0]),
        None,
        "the unselected member is not waited"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(opp[1]),
        Some("wait"),
        "the chosen member is waited"
    );
}
