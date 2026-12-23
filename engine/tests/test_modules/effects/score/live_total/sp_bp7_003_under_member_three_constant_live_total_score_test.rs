use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

/// PL!SP-bp7-003-P 嵐 千砂都 ab#1 (常時):
/// 「このメンバーの下にメンバーカードが3枚以上置かれているかぎり、
///  ライブの合計スコアを＋１する。」
///
/// かぎり is a CONDITION, not a latch, and the payoff is a FLAT +1, not one per
/// card. Both wrong readings are distinguishable only by moving the under-stack
/// across the boundary in BOTH directions.
const CHISATO: &str = "PL!SP-bp7-003-P";
const MEMBER_A: &str = "PL!SP-sd1-001-SD";
const MEMBER_B: &str = "PL!SP-sd1-004-SD";
const ENERGY: &str = "LL-E-001-SD";

fn put_under(game: &mut TestGame, player: u8, area: MemberArea, card_no: &str) -> i16 {
    let id = game.id(card_no);
    match player {
        1 => game.state.player1.stage.under_cards[area.to_index()].push(id),
        _ => game.state.player2.stage.under_cards[area.to_index()].push(id),
    }
    id
}

#[test]
fn sp_bp7_003_three_member_cards_under_grants_flat_live_total_score() {
    let mut game = TestGame::new(load_real_database());
    let chisato = game.id(CHISATO);
    game.assert_card_identity(chisato, CHISATO);
    game.state.player1.stage.stage = [-1, chisato, -1];

    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus, 0,
        "empty under-stack grants nothing"
    );

    put_under(&mut game, 1, MemberArea::Center, MEMBER_A);
    put_under(&mut game, 1, MemberArea::Center, MEMBER_B);
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus, 0,
        "2 member cards under is below the printed 「3枚以上」"
    );

    put_under(&mut game, 1, MemberArea::Center, MEMBER_A);
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus, 1,
        "the 3rd member card crosses 「3枚以上」 → live total score +1"
    );

    put_under(&mut game, 1, MemberArea::Center, MEMBER_B);
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus, 1,
        "a 4th card adds nothing: the payoff is a flat +1, not per card"
    );

    // かぎり: once the count drops back below 3 the grant must be WITHDRAWN,
    // not latched. Popping twice takes the stack from 4 to 2.
    game.state.player1.stage.under_cards[MemberArea::Center.to_index()].pop();
    game.state.player1.stage.under_cards[MemberArea::Center.to_index()].pop();
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus, 0,
        "dropping back to 2 under-cards withdraws the +1"
    );
}

#[test]
fn sp_bp7_003_energy_under_does_not_count_as_member_card() {
    let mut game = TestGame::new(load_real_database());
    let chisato = game.id(CHISATO);
    game.assert_card_identity(chisato, CHISATO);
    game.state.player1.stage.stage = [-1, chisato, -1];

    // Energy cards under a member are a normal board state, but the printed
    // condition counts MEMBER cards only.
    put_under(&mut game, 1, MemberArea::Center, MEMBER_A);
    put_under(&mut game, 1, MemberArea::Center, MEMBER_B);
    put_under(&mut game, 1, MemberArea::Center, ENERGY);
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus, 0,
        "2 members + 1 energy is not 「メンバーカードが3枚以上」"
    );

    put_under(&mut game, 1, MemberArea::Center, MEMBER_A);
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus, 1,
        "the 3rd MEMBER crosses the threshold; the energy under her never counted"
    );
}

#[test]
fn sp_bp7_003_counts_only_her_own_under_stack() {
    let mut game = TestGame::new(load_real_database());
    let chisato = game.id(CHISATO);
    let ally = game.id(MEMBER_A);
    let opponent = game.id(MEMBER_B);
    game.assert_card_identity(chisato, CHISATO);
    game.state.player1.stage.stage = [ally, chisato, -1];
    game.state.player2.stage.stage = [opponent, -1, -1];

    for _ in 0..3 {
        put_under(&mut game, 1, MemberArea::LeftSide, MEMBER_A);
    }
    for _ in 0..3 {
        put_under(&mut game, 2, MemberArea::LeftSide, MEMBER_B);
    }
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus, 0,
        "cards under ANOTHER member (own ally or opponent) are not 「このメンバーの下」"
    );

    for _ in 0..3 {
        put_under(&mut game, 1, MemberArea::Center, MEMBER_A);
    }
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus, 1,
        "her own 3 under-cards do count"
    );
}
