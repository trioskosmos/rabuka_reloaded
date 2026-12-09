use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::game_state::Phase;

const FILLER: &str = "PL!-sd1-010-SD";

/// Drive the printed ライブ開始時 through a real set-live walk instead of a
/// hand-pushed ability. The named `FirstAttackerPerformance` window is the
/// real trigger point the scanner needs to see.
fn fire_pl_s_bp7_024_l_live_start(game: &mut TestGame, cid: i16) {
    let filler = game.new_id(FILLER);
    fill_decks(game, filler);
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.state.player1.hand.cards.push(cid);
    game.set_live_card(cid);
    game.advance_to_phase(Phase::FirstAttackerPerformance);
}

fn has_pl_s_bp7_024_l_heart04_transform(game: &TestGame, cid: i16) -> bool {
    game.state.mods.heart_color_multiplier.get(&cid).copied() == Some(HeartColor::Heart04)
}

#[test]
fn pl_s_bp7_024_l_lone_aqours_member_hearts_become_heart04() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!S-bp7-024-L");

    let aqours = game.id("PL!S-bp5-007-R");
    game.state.player1.stage.stage[0] = aqours;
    let other = game.new_id(FILLER);
    game.state.player1.stage.stage[1] = other;

    fire_pl_s_bp7_024_l_live_start(&mut game, live);
    game.drain_choices_taking(&["SelectCard"]);

    assert!(
        has_pl_s_bp7_024_l_heart04_transform(&game, aqours),
        "the lone Aqours member's hearts become heart04"
    );
    assert!(
        !has_pl_s_bp7_024_l_heart04_transform(&game, other),
        "non-Aqours member untouched"
    );
}

/// The print selects 『Aqours』メンバー**1人**, but the positive fixture has
/// only one Aqours member on stage. An implementation that transforms every
/// Aqours member passes it. This stages two and pins the unselected one.
#[test]
fn pl_s_bp7_024_l_only_one_of_two_aqours_members_is_transformed() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!S-bp7-024-L");

    let first = game.id("PL!S-bp5-007-R");
    let second = game.id("PL!S-bp5-009-R");
    game.state.player1.stage.stage = [first, second, game.new_id(FILLER)];

    game.assert_card_identity(second, "PL!S-bp5-009-R");
    fire_pl_s_bp7_024_l_live_start(&mut game, live);
    game.drain_choices_strict(&["SelectAutoAbility", "SelectCard"], &[0]);

    assert!(
        has_pl_s_bp7_024_l_heart04_transform(&game, first),
        "the selected Aqours member's hearts become heart04"
    );
    assert!(
        !has_pl_s_bp7_024_l_heart04_transform(&game, second),
        "the print says 1人 — the unselected Aqours member must be untouched"
    );
}

#[test]
fn pl_s_bp7_024_l_no_aqours_member_no_transform() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!S-bp7-024-L");

    let other = game.new_id(FILLER);
    game.state.player1.stage.stage[0] = other;

    fire_pl_s_bp7_024_l_live_start(&mut game, live);
    game.drain_choices_taking(&["SelectCard"]);

    assert!(
        !has_pl_s_bp7_024_l_heart04_transform(&game, other),
        "no Aqours member -> nothing transformed"
    );
}
