//! 高海千歌 `PL!S-bp6-001-P` ab#0 (登場, idx 559):
//!
//!   控え室から登場している場合、相手のステージの右サイドエリアか左サイドエリアにいる
//!   コスト13以上のメンバー1人をウェイトにする。
//!
//! Three parts of the printed gate are easy to lose, so each gets a test:
//! the appearance SOURCE (waitroom, not hand), the TARGET AREA (sides only,
//! not centre), and the cost bound (`>= 13`, so 11 does not qualify).
//!
//! `hand_debut_no_wait_pl_s_bp6_001_r_test.rs` pins the hand-source refusal;
//! this file pins the waitroom-source positive branch and the two filters.
//!
//! The position pair on the effect (left/right) is a TARGET filter. It used to
//! be overlaid onto 千歌's own appearance condition, so her own area decided
//! the outcome (POSITION-OVERLAY-TARGET-FILTER in docs/FINDINGS.md).
use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const SHION: &str = "PL!S-bp6-001-P";
const FILLER: &str = "PL!-sd1-010-SD";
const COST_13: &str = "PL!-bp3-001-P"; // cost 13: inside the bound
const COST_11: &str = "PL!SP-sd1-001-SD"; // cost 11: below the bound

fn setup() -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let shion = game.id(SHION);
    game.assert_card_identity(shion, SHION);
    game.state.player1.stage.stage[1] = shion;
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    (game, shion)
}

/// Drive the real 登場 dispatch with `source` as the recorded appearance
/// origin ("discard" = waitroom, "hand" = hand).
fn debut(game: &mut TestGame, shion: i16, source: &str) {
    game.state.record_card_appearance(shion, source);
    fire_trigger(game, shion, AbilityTrigger::Debut, "登場");
}

fn is_waited(game: &TestGame, card: i16) -> bool {
    game.state.mods.get_orientation_modifier(card) == Some(&"wait".to_string())
}

/// Waitroom debut + cost-13 member on the LEFT side: waited.
#[test]
fn waitroom_debut_waits_cost13_left_side() {
    let (mut game, shion) = setup();
    let big = game.new_id(COST_13);
    game.state.player2.stage.stage[0] = big;

    debut(&mut game, shion, "discard");

    assert!(
        is_waited(&game, big),
        "控え室から登場 + コスト13以上の左サイドメンバー → wait"
    );
}

/// Waitroom debut + cost-13 member on the RIGHT side: waited (the other side
/// of the printed 「右サイドエリアか左サイドエリア」).
#[test]
fn waitroom_debut_waits_cost13_right_side() {
    let (mut game, shion) = setup();
    let big = game.new_id(COST_13);
    game.state.player2.stage.stage[2] = big;

    debut(&mut game, shion, "discard");

    assert!(
        is_waited(&game, big),
        "控え室から登場 + コスト13以上の右サイドメンバー → wait"
    );
}

/// Waitroom debut + cost-13 member in CENTRE: the area filter excludes it.
#[test]
fn waitroom_debut_ignores_cost13_centre() {
    let (mut game, shion) = setup();
    let big = game.new_id(COST_13);
    game.state.player2.stage.stage[1] = big;

    debut(&mut game, shion, "discard");

    assert!(
        !is_waited(&game, big),
        "センターエリアは対象外 (右サイドか左サイドのみ)"
    );
}

/// Waitroom debut + cost-11 member on a side: below the cost bound.
#[test]
fn waitroom_debut_ignores_cost11_side() {
    let (mut game, shion) = setup();
    let small = game.new_id(COST_11);
    game.state.player2.stage.stage[0] = small;

    debut(&mut game, shion, "discard");

    assert!(
        !is_waited(&game, small),
        "コスト11はコスト13以上ではない → no wait"
    );
}

/// Hand debut + cost-13 member on a side: the appearance-source gate is shut.
#[test]
fn hand_debut_ignores_cost13_side() {
    let (mut game, shion) = setup();
    let big = game.new_id(COST_13);
    game.state.player2.stage.stage[0] = big;

    debut(&mut game, shion, "hand");

    assert!(
        !is_waited(&game, big),
        "手札から登場 (not 控え室) → no wait"
    );
}
