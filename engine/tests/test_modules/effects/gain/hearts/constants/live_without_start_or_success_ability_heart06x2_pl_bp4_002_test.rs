//! 絢瀬絵里 `PL!-bp4-002-P` ab#0 (常時):
//! 「自分のライブ中のライブカードに、ライブ開始時能力もライブ成功時能力も持たない
//!   カードがあるかぎり、{{heart06}}{{heart06}}を得る。」
//!
//! The condition is an EXISTENTIAL over the live-card zone, filtered on the
//! card's ability triggers -- not on its name or score. Branches covered:
//!   * an inert live in the live zone grants exactly heart06 x2;
//!   * a live WITH a ライブ開始時 ability does not;
//!   * a live with only a ライブ成功時 ability does not either (both triggers
//!     are excluded);
//!   * one qualifying live among others is enough (exists, not all);
//!   * an empty live zone grants nothing.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;

const ERI: &str = "PL!-bp4-002-P";
/// Abilityless live -- it has neither a ライブ開始時 nor a ライブ成功時 ability.
const INERT_LIVE: &str = "PL!-sd1-020-SD";
/// ジョーショーキリュー -- a live WITH a ライブ開始時 ability.
const LIVE_START_LIVE: &str = "PL!HS-bp5-021-L";
/// Niji live WITH a ライブ成功時 ability (and no ライブ開始時).
const LIVE_SUCCESS_LIVE: &str = "PL!N-bp1-026-L";

fn setup() -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    let eri = game.id(ERI);
    game.assert_card_identity(eri, ERI);
    fill_decks_default(&mut game);
    game.state.player1.stage.stage[1] = eri;
    (game, eri)
}

fn heart06(game: &TestGame, eri: i16) -> i16 {
    game.state.mods.get_heart_modifier(eri, HeartColor::Heart06)
}

#[test]
fn an_inert_live_in_the_live_zone_grants_two_heart06() {
    let (mut game, eri) = setup();
    let live = game.id(INERT_LIVE);
    game.state.player1.live_card_zone.cards.push(live);
    game.state.recalculate_constants();

    assert_eq!(
        heart06(&game, eri),
        2,
        "a live with neither ライブ開始時 nor ライブ成功時 satisfies the condition"
    );
}

#[test]
fn a_live_with_a_live_start_ability_grants_nothing() {
    let (mut game, eri) = setup();
    let live = game.id(LIVE_START_LIVE);
    game.state.player1.live_card_zone.cards.push(live);
    game.state.recalculate_constants();

    assert_eq!(heart06(&game, eri), 0, "a ライブ開始時 ability disqualifies the live");
}

#[test]
fn a_live_with_only_a_live_success_ability_grants_nothing() {
    let (mut game, eri) = setup();
    let live = game.id(LIVE_SUCCESS_LIVE);
    game.state.player1.live_card_zone.cards.push(live);
    game.state.recalculate_constants();

    assert_eq!(
        heart06(&game, eri),
        0,
        "「ライブ開始時能力もライブ成功時能力も持たない」 excludes BOTH triggers"
    );
}

#[test]
fn one_qualifying_live_among_others_is_enough() {
    let (mut game, eri) = setup();
    let armed = game.id(LIVE_START_LIVE);
    let inert = game.id(INERT_LIVE);
    game.state.player1.live_card_zone.cards.push(armed);
    game.state.player1.live_card_zone.cards.push(inert);
    game.state.recalculate_constants();

    assert_eq!(
        heart06(&game, eri),
        2,
        "「あるかぎり」 -- one qualifying live suffices, it is not an all-lives condition"
    );
}

#[test]
fn an_empty_live_zone_grants_nothing() {
    let (mut game, eri) = setup();
    game.state.recalculate_constants();

    assert_eq!(heart06(&game, eri), 0, "no live in the zone -> no card without both abilities");
}
