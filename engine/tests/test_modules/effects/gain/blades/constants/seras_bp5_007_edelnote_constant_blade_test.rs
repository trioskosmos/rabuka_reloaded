//! セラス・柳田・リリエンフェルト `PL!HS-bp5-007-R` ab#1 (常時, idx 216 —
//! Anniversary2026 QA): 「自分のステージにこのメンバー以外の
//! 『Edel Note』のメンバーがいるかぎり」 +2 blades (exclude_self).

use crate::helpers::*;

const SERAS: &str = "PL!HS-bp5-007-R";
const OTHER_EDEL: &str = "PL!HS-bp5-008-R"; // 桂城泉, Edel Note

fn blade(game: &TestGame, card: i16) -> i16 {
    game.state.mods.get_blade_modifier(card)
}

#[test]
fn seras_gains_two_blades_with_another_edelnote_member() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let seras = game.id(SERAS);
    game.assert_card_identity(seras, SERAS);
    let izumi = game.id(OTHER_EDEL);
    game.assert_card_identity(izumi, OTHER_EDEL);

    game.state.player1.stage.stage = [izumi, seras, -1];
    game.state.recalculate_constants();

    assert_eq!(
        blade(&game, seras),
        2,
        "another Edel Note member on stage: +2 blades"
    );
    assert_eq!(
        blade(&game, izumi),
        0,
        "the constant is Seras-scoped: Izumi gains nothing from it"
    );
}

#[test]
fn seras_alone_gains_no_blades() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let seras = game.id(SERAS);
    game.assert_card_identity(seras, SERAS);

    game.state.player1.stage.stage = [-1, seras, -1];
    game.state.recalculate_constants();

    assert_eq!(
        blade(&game, seras),
        0,
        "exclude_self: Seras alone does not satisfy her own condition"
    );
}

/// Same-work distractor (idx 216, Anniversary2026 QA): a
/// 『DOLLCHESTRA』 peer — same 蓮ノ空 series, different group — does
/// NOT satisfy 「『Edel Note』のメンバーがいる」. A series-matching
/// group predicate would wrongly grant +2 here.
#[test]
fn seras_no_blades_with_same_series_non_edelnote_peer() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let seras = game.id(SERAS);
    game.assert_card_identity(seras, SERAS);
    let doll = game.id("PL!HS-bp2-008-R"); // 藤島慈, DOLLCHESTRA (蓮ノ空 series)
    game.assert_card_identity(doll, "PL!HS-bp2-008-R");

    game.state.player1.stage.stage = [doll, seras, -1];
    game.state.recalculate_constants();

    assert_eq!(
        blade(&game, seras),
        0,
        "DOLLCHESTRA peer (same series, different group) does not trigger the Edel Note constant"
    );
}

#[test]
fn seras_constant_revokes_when_edelnote_member_leaves() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let seras = game.id(SERAS);
    game.assert_card_identity(seras, SERAS);
    let izumi = game.id(OTHER_EDEL);
    game.assert_card_identity(izumi, OTHER_EDEL);

    game.state.player1.stage.stage = [izumi, seras, -1];
    game.state.recalculate_constants();
    assert_eq!(blade(&game, seras), 2, "precondition: constant on");

    game.state.player1.stage.stage = [-1, seras, -1];
    game.state.recalculate_constants();

    assert_eq!(
        blade(&game, seras),
        0,
        "「いるかぎり」: the other Edel Note member leaving revokes the gain"
    );
}
