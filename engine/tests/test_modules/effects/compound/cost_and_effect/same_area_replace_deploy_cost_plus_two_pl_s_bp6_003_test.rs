//! PL!S-bp6-003-P/R (起動, ターン1回): 「energy×2 と手札1枚を控え室に置く：
//! このメンバー以外の『Aqours』のメンバー1人を自分のステージから控え室に置く。
//! そうした場合、自分の控え室から、そのメンバーのコストに2を足した数に等しい
//! コストの『Aqours』のメンバーカードを1枚、そのメンバーがいたエリアに登場
//! させる。」
//!
//! Pins the replacement arithmetic (cost + 2 exactly), the Aqours filter on the
//! deploy pool, and the same-area destination.

use crate::helpers::*;

const ME: &str = "PL!S-bp6-003-P";
const COST5: &str = "PL!S-bp3-004-P"; // Aqours, cost 5
const COST7: &str = "PL!S-bp3-013-N"; // Aqours, cost 7 (= 5 + 2)
const NON_AQOURS: &str = "PL!-sd1-010-SD";

/// Stage ME at center and `victim` at left, put `waitroom` cards in the
/// waitroom, pay the cost, take the first offered member, and drain.
fn run(victim: &str, waitroom: &[&str]) -> TestGame {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let me = game.id(ME);
    game.assert_card_identity(me, ME);
    game.state.player1.stage.stage = [-1, me, -1];
    let victim_id = game.new_id(victim);
    game.state.player1.stage.stage[0] = victim_id;
    for card in waitroom {
        let id = game.new_id(card);
        game.state.player1.waitroom.cards.push(id);
    }
    game.add_to_hand(game.new_id(NON_AQOURS));
    game.give_energy(5);
    game.state.turn_number = 1;

    game.activate_ability(me);
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard < 20, "runaway: {:?}", game.pending_choice_summary());
        game.select_indices(&[0]);
    }
    game
}

fn waitroom_has(game: &TestGame, card: &str) -> bool {
    game.state
        .player1
        .waitroom
        .cards
        .iter()
        .any(|&c| game.db.get_card(c).is_some_and(|x| x.card_no == card))
}

fn stage_has(game: &TestGame, card: &str) -> Option<usize> {
    game.state.player1.stage.stage.iter().position(|&c| {
        c != -1 && game.db.get_card(c).is_some_and(|x| x.card_no == card)
    })
}

#[test]
fn replaces_a_cost_five_member_with_a_cost_seven_aqours_in_the_same_area() {
    let game = run(COST5, &[COST7]);
    assert!(
        waitroom_has(&game, COST5),
        "the staged member is the replacement cost and goes to the waitroom"
    );
    assert_eq!(
        stage_has(&game, COST7),
        Some(0),
        "the cost+2 Aqours member is deployed into the SAME area (left)"
    );
}

#[test]
fn a_cost_seven_waitroom_member_cannot_replace_a_cost_seven_member() {
    // 7 != 7 + 2, so the waitroom member does not match the arithmetic.
    let game = run(COST7, &[COST7]);
    assert!(
        waitroom_has(&game, COST7),
        "the staged member still left the stage"
    );
    assert_eq!(
        stage_has(&game, COST7),
        None,
        "no member of the required cost 9 was available -> nothing deployed"
    );
}

#[test]
fn a_non_aqours_waitroom_member_is_never_deployed() {
    // A non-Aqours member at cost 7 is offered to the cost-5 replacement only
    // if the group filter is ignored.
    let game = run(COST5, &[NON_AQOURS]);
    assert_eq!(
        stage_has(&game, NON_AQOURS),
        None,
        "the deploy pool is 『Aqours』 only"
    );
}
