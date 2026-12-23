//! 矢澤にこ `PL!-bp3-009-P` ab#0 (登場):
//! 「自分のステージにコスト13以上のメンバーがいる場合、カードを1枚引く。」
//!
//! Branches covered:
//!   * a cost-13 member on YOUR stage (exact boundary) triggers exactly one draw;
//!   * a cost-4 member only does not;
//!   * a cost-13 member on the OPPONENT's stage does not (「自分のステージに」);
//!   * two qualifying members still draw exactly one card.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const NICO: &str = "PL!-bp3-009-P";
/// 南ことり -- cost 13, the exact printed boundary.
const COST13: &str = "PL!-sd1-003-SD";
/// 高坂穂乃果 -- cost 4, clearly below.
const COST4: &str = "PL!-sd1-010-SD";

fn setup() -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    let nico = game.id(NICO);
    game.assert_card_identity(nico, NICO);
    fill_decks_default(&mut game);
    game.add_to_stage(MemberArea::Center, nico);
    (game, nico)
}

fn hand_and_deck(game: &TestGame) -> (usize, usize) {
    (
        game.state.player1.hand.cards.len(),
        game.state.player1.main_deck.cards.len(),
    )
}

fn fire_debut(game: &mut TestGame, nico: i16) {
    fire_trigger(game, nico, AbilityTrigger::Debut, "登場");
    game.drain_choices_strict(&[], &[]);
}

#[test]
fn cost13_member_on_own_stage_draws_one() {
    let (mut game, nico) = setup();
    let big = game.id(COST13);
    game.assert_card_cost(big, 13);
    game.add_to_stage(MemberArea::LeftSide, big);
    let (hand0, deck0) = hand_and_deck(&game);

    fire_debut(&mut game, nico);

    assert_eq!(hand_and_deck(&game), (hand0 + 1, deck0 - 1), "cost 13 (exact boundary) draws exactly one card");
}

#[test]
fn only_a_cheap_member_does_not_draw() {
    let (mut game, nico) = setup();
    let cheap = game.id(COST4);
    game.assert_card_cost(cheap, 4);
    game.add_to_stage(MemberArea::LeftSide, cheap);
    let (hand0, deck0) = hand_and_deck(&game);

    fire_debut(&mut game, nico);

    assert_eq!(hand_and_deck(&game), (hand0, deck0), "「コスト13以上」 -- a cost-4 member does not qualify");
}

#[test]
fn cost13_member_on_the_opponent_stage_does_not_draw() {
    let (mut game, nico) = setup();
    let big = game.id(COST13);
    game.state.player2.stage.stage[0] = big;
    let (hand0, deck0) = hand_and_deck(&game);

    fire_debut(&mut game, nico);

    assert_eq!(
        hand_and_deck(&game),
        (hand0, deck0),
        "「自分のステージに」 -- the opponent's cost-13 member is not mine"
    );
}

#[test]
fn two_qualifying_members_still_draw_exactly_one() {
    let (mut game, nico) = setup();
    let big_a = game.id(COST13);
    let big_b = game.new_id(COST13);
    game.add_to_stage(MemberArea::LeftSide, big_a);
    game.add_to_stage(MemberArea::RightSide, big_b);
    let (hand0, deck0) = hand_and_deck(&game);

    fire_debut(&mut game, nico);

    assert_eq!(hand_and_deck(&game), (hand0 + 1, deck0 - 1), "the clause draws ONE card, not one per member");
}
