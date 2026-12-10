//! 星空凛 `PL!-pb1-014-R` 常時 (idx 333):
//! 「自分の成功ライブカード置き場に『lily white』のカードがある場合、
//! 手札にあるこのメンバーカードのコストは2減る。」
//!
//! Self-cost constant: Rin in hand carries −2 while a lily-white card sits
//! in YOUR success zone. Branches (token-inline `recalculate_constants`):
//! condition met (−2 modifier + compute 13), empty success zone (0),
//! non-lily-white success card (0), revocation when the success card is
//! removed, and a staged Rin copy carries no hand discount.

use crate::helpers::*;
use rabuka_engine::ability::util::compute_play_cost;

const RIN: &str = "PL!-pb1-014-R"; // cost 15
const LILY_LIVE: &str = "PL!-bp4-025-L"; // 微熱からMystery, lily white, score 5
const NON_LILY_LIVE: &str = "PL!HS-bp1-023-L"; // ド！ド！ド！, not lily white

fn setup(game: &mut TestGame) -> i16 {
    fill_decks_default(game);
    let rin = game.id(RIN);
    game.assert_card_identity(rin, RIN);
    assert_eq!(
        game.db.get_card(rin).and_then(|c| c.cost),
        Some(15),
        "fixture: Rin printed cost 15"
    );
    game.add_to_hand(rin);
    rin
}

#[test]
fn rin_self_discount_live_with_lily_white_in_success_zone() {
    let mut game = TestGame::new(load_real_database());
    let rin = setup(&mut game);
    let live = game.new_id(LILY_LIVE);
    game.state.player1.success_live_card_zone.cards.push(live);

    game.state.recalculate_constants();

    assert_eq!(
        game.state.mods.get_cost_modifier(rin),
        -2,
        "condition met: hand Rin carries exactly -2"
    );
    assert_eq!(
        compute_play_cost(&game.state, rin, &game.db),
        13,
        "compute: 15 - 2"
    );
}

#[test]
fn rin_no_discount_without_success_zone_card() {
    let mut game = TestGame::new(load_real_database());
    let rin = setup(&mut game);

    game.state.recalculate_constants();

    assert_eq!(game.state.mods.get_cost_modifier(rin), 0, "empty success zone: no discount");
    assert_eq!(compute_play_cost(&game.state, rin, &game.db), 15);
}

#[test]
fn rin_no_discount_with_non_lily_white_success_card() {
    let mut game = TestGame::new(load_real_database());
    let rin = setup(&mut game);
    let live = game.new_id(NON_LILY_LIVE);
    game.state.player1.success_live_card_zone.cards.push(live);

    game.state.recalculate_constants();

    assert_eq!(
        game.state.mods.get_cost_modifier(rin),
        0,
        "success card is not lily white: group condition fails"
    );
    assert_eq!(compute_play_cost(&game.state, rin, &game.db), 15);
}

#[test]
fn rin_discount_revokes_when_success_card_removed() {
    let mut game = TestGame::new(load_real_database());
    let rin = setup(&mut game);
    let live = game.new_id(LILY_LIVE);
    game.state.player1.success_live_card_zone.cards.push(live);

    game.state.recalculate_constants();
    assert_eq!(game.state.mods.get_cost_modifier(rin), -2, "discount live");

    game.state.player1.success_live_card_zone.cards.retain(|c| *c != live);
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.get_cost_modifier(rin),
        0,
        "as_long_as: lily-white success card gone, discount revoked"
    );
}

#[test]
fn rin_staged_copy_carries_no_hand_discount() {
    let mut game = TestGame::new(load_real_database());
    let rin = setup(&mut game);
    let live = game.new_id(LILY_LIVE);
    game.state.player1.success_live_card_zone.cards.push(live);
    // Move Rin to stage: the discount is hand-scoped (「手札にある…」).
    game.state.player1.hand.cards.retain(|c| *c != rin);
    game.state.player1.stage.stage = [rin, -1, -1];

    game.state.recalculate_constants();

    assert_eq!(
        game.state.mods.get_cost_modifier(rin),
        0,
        "staged copy: no hand discount (owner-zone gate)"
    );
}
