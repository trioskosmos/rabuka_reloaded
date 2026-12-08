//! 大沢瑠璃乃 `PL!HS-bp2-005-R＋` ab#1 (ライブ開始時, idx 60) — 4-print family.
//!
//! 「ライブ開始時 E 支払ってもよい：自分のステージのエリアすべてにメンバーが
//! 登場している場合、ライブ終了時まで、ブレード ブレード を得る。」
//!
//! The trigger is dispatched with `fire_live_start` (the ratchet's recognised
//! live-start entry point). Three states are pinned: paying with every stage
//! area occupied grants exactly two blades to the ability's owner; declining
//! leaves both energy and blades untouched; paying with an empty area grants
//! nothing, so the 「すべて」 gate is real and not decorative.

use crate::helpers::*;

const RURINO: &str = "PL!HS-bp2-005-R＋"; // 大沢瑠璃乃, cost 10
const OTHER_A: &str = "PL!-sd1-002-SD"; // 絢瀬絵里, cost 2
const OTHER_B: &str = "PL!-bp6-017-N"; // 小泉花帆, cost 2
const FILLER: &str = "PL!-sd1-010-SD";

struct Fixture {
    game: TestGame,
    rurino: i16,
    other_a: i16,
    other_b: i16,
}

fn stage(full: bool) -> Fixture {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let rurino = game.id(RURINO);
    game.assert_card_identity(rurino, RURINO);
    let other_a = game.id(OTHER_A);
    let other_b = game.id(OTHER_B);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    game.state.player1.stage.stage = [rurino, other_a, if full { other_b } else { -1 }];
    game.give_energy(10);
    Fixture { game, rurino, other_a, other_b }
}

fn assert_pay_gate(game: &TestGame) {
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "the optional E cost must be offered on every live start"
    );
}

#[test]
fn paying_with_all_areas_filled_grants_two_blades_to_rurino() {
    let Fixture { mut game, rurino, other_a, other_b } = stage(true);
    let energy0 = game.state.player1.energy_zone.active_count();

    fire_live_start(&mut game, rurino);
    assert_pay_gate(&game);
    game.select_option(1); // pay the optional E

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        energy0 - 1,
        "E — the optional cost was actually paid"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(rurino),
        2,
        "ブレード ブレード — exactly two blades on the ability's owner"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(other_a),
        0,
        "the effect belongs to Rurino, not to every stage member"
    );
    assert_eq!(game.state.mods.get_blade_modifier(other_b), 0);
}

#[test]
fn declining_pays_nothing_and_grants_no_blades() {
    let Fixture { mut game, rurino, other_a: _, other_b: _ } = stage(true);
    let energy0 = game.state.player1.energy_zone.active_count();

    fire_live_start(&mut game, rurino);
    assert_pay_gate(&game);
    game.select_option(0); // decline

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        energy0,
        "declining the optional cost must not spend energy"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(rurino),
        0,
        "no payment, no blades"
    );
}

#[test]
fn paying_with_an_empty_area_grants_no_blades() {
    let Fixture { mut game, rurino, other_a, other_b: _ } = stage(false);

    fire_live_start(&mut game, rurino);
    assert_pay_gate(&game);
    game.select_option(1);

    assert_eq!(
        game.state.mods.get_blade_modifier(rurino),
        0,
        "エリアすべてにメンバーが登場している場合 — one empty slot gates the effect"
    );
    assert_eq!(game.state.mods.get_blade_modifier(other_a), 0);
}
