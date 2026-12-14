//! 徒町小鈴 `PL!HS-PR-044-PR` ab#0 (常時): 「自分のステージにコスト13以上の
//! メンバーがいるかぎり、このメンバーがブレードの数は3つになる」.
//! Printed blade is 1, so the constant appears as a +2 blade modifier
//! while a cost-13+ member is on your stage, and revokes when it leaves.

use crate::helpers::*;

const SUBJECT: &str = "PL!HS-PR-044-PR"; // cost 4, printed blade 1
const EXPENSIVE: &str = "PL!HS-PR-039-PR"; // cost 15
const CHEAP: &str = "PL!HS-PR-040-PR"; // cost 4

fn blade(game: &TestGame, card: i16) -> i16 {
    game.state.mods.get_blade_modifier(card)
}

#[test]
fn hs_pr044_blade_count_set_to_three_with_cost13_member() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let subject = game.id(SUBJECT);
    game.assert_card_identity(subject, SUBJECT);
    let big = game.id(EXPENSIVE);
    game.assert_card_identity(big, EXPENSIVE);

    game.state.player1.stage.stage = [big, subject, -1];
    game.state.recalculate_constants();

    assert_eq!(
        blade(&game, subject),
        2,
        "cost-15 member on stage: blade count set to 3 (printed 1 -> +2 modifier)"
    );
    assert_eq!(
        blade(&game, big),
        0,
        "the set is self-scoped: the expensive member gains nothing"
    );
}

#[test]
fn hs_pr044_no_blade_set_without_cost13_member() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let subject = game.id(SUBJECT);
    game.assert_card_identity(subject, SUBJECT);
    let cheap = game.id(CHEAP);
    game.assert_card_identity(cheap, CHEAP);

    game.state.player1.stage.stage = [cheap, subject, -1];
    game.state.recalculate_constants();

    assert_eq!(
        blade(&game, subject),
        0,
        "only a cost-4 peer on stage: condition unmet, printed blade unchanged"
    );
}

#[test]
fn hs_pr044_blade_set_revokes_when_cost13_member_leaves() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let subject = game.id(SUBJECT);
    game.assert_card_identity(subject, SUBJECT);
    let big = game.id(EXPENSIVE);
    game.assert_card_identity(big, EXPENSIVE);

    game.state.player1.stage.stage = [big, subject, -1];
    game.state.recalculate_constants();
    assert_eq!(blade(&game, subject), 2, "precondition: constant on");

    game.state.player1.stage.stage = [-1, subject, -1];
    game.state.recalculate_constants();

    assert_eq!(
        blade(&game, subject),
        0,
        "「いるかぎり」: the cost-13+ member leaving revokes the set"
    );
}
