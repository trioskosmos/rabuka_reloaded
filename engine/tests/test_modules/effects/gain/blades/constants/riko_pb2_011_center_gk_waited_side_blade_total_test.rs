//! 桜内梨子 `PL!S-pb2-011-P＋` ab#0 (常時・センター, idx 601 — PBLS02 QA):
//! while every card in your live card zone is 『Guilty Kiss』, gain
//! blades equal to the total blades of the WAIT-state 『Aqours』
//! members on your left and right side areas.
//!
//! The dynamic count used to canonicalize to
//! opponent_waited_member_count (any waited/stage/member prose), and
//! the condition lacked all_members — the constant was dead
//! (diag-proven: 0 in every configuration).

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const RIKO: &str = "PL!S-pb2-011-P＋"; // center, blade 4
const GK_LIVE: &str = "PL!S-bp6-024-L"; // Guilty Kiss live
const MUS_LIVE: &str = "PL!-sd1-020-SD";
const CHIKA_SIDE: &str = "PL!S-PR-013-PR"; // Aqours member, blade 3
const MARI_SIDE: &str = "PL!S-PR-020-PR"; // Aqours member, blade 3
const MUS_MEMBER: &str = "PL!-sd1-001-SD";

struct Staged {
    riko: i16,
    left: i16,
    right: i16,
}

/// Riko at `riko_area`; side members staged + orientation set; live
/// zone seeded; constants recalculated. Returns the staged ids.
fn setup(
    game: &mut TestGame,
    riko_area: MemberArea,
    lives: &[&str],
    left: (&str, bool),
    right: (&str, bool),
) -> Staged {
    fill_decks_default(game);
    let riko = game.id(RIKO);
    game.assert_card_identity(riko, RIKO);
    game.add_to_stage(riko_area, riko);
    let left_id = game.new_id(left.0);
    game.assert_card_identity(left_id, left.0);
    let right_id = game.new_id(right.0);
    game.assert_card_identity(right_id, right.0);
    game.add_to_stage(MemberArea::LeftSide, left_id);
    game.add_to_stage(MemberArea::RightSide, right_id);
    if left.1 {
        game.state.mods.add_orientation_modifier(left_id, "wait");
    }
    if right.1 {
        game.state.mods.add_orientation_modifier(right_id, "wait");
    }
    for no in lives {
        game.state.player1.live_card_zone.cards.push(game.new_id(no));
    }
    if lives.contains(&GK_LIVE) {
        let gk = game.state.player1.live_card_zone.cards[0];
        game.assert_card_in_group(gk, "Guilty Kiss", "seeded live is Guilty Kiss");
    }
    game.state.recalculate_constants();
    Staged {
        riko,
        left: left_id,
        right: right_id,
    }
}

fn blade_mod(game: &TestGame, id: i16) -> i16 {
    game.state.mods.get_blade_modifier(id)
}

#[test]
fn riko_pb2_011_all_gk_live_both_sides_waited_grants_blade_total() {
    let mut game = TestGame::new(load_real_database());
    let s = setup(
        &mut game,
        MemberArea::Center,
        &[GK_LIVE],
        (CHIKA_SIDE, true),
        (MARI_SIDE, true),
    );
    assert_eq!(
        game.db.get_card(s.left).map(|c| c.blade),
        Some(3),
        "precondition: left member blade 3"
    );
    assert_eq!(
        game.db.get_card(s.right).map(|c| c.blade),
        Some(3),
        "precondition: right member blade 3"
    );
    assert_eq!(
        blade_mod(&game, s.riko),
        6,
        "waited side Aqours blades 3+3 -> Riko gains 6"
    );
}

#[test]
fn riko_pb2_011_non_gk_live_breaks_the_gate() {
    let mut game = TestGame::new(load_real_database());
    let s = setup(
        &mut game,
        MemberArea::Center,
        &[GK_LIVE, MUS_LIVE],
        (CHIKA_SIDE, true),
        (MARI_SIDE, true),
    );
    assert_eq!(
        blade_mod(&game, s.riko),
        0,
        "one μ's live in the zone breaks すべて『Guilty Kiss』"
    );
}

#[test]
fn riko_pb2_011_active_side_member_not_counted() {
    let mut game = TestGame::new(load_real_database());
    let s = setup(
        &mut game,
        MemberArea::Center,
        &[GK_LIVE],
        (CHIKA_SIDE, false),
        (MARI_SIDE, true),
    );
    assert_eq!(
        blade_mod(&game, s.riko),
        3,
        "only the WAITED side member's blades count (right 3)"
    );
}

#[test]
fn riko_pb2_011_non_aqours_waited_side_member_not_counted() {
    let mut game = TestGame::new(load_real_database());
    let s = setup(
        &mut game,
        MemberArea::Center,
        &[GK_LIVE],
        (CHIKA_SIDE, true),
        (MUS_MEMBER, true),
    );
    assert!(
        !rabuka_engine::ability::util::card_matches_group_str(
            &game.db,
            s.right,
            Some("Aqours")
        ),
        "precondition: right member is not Aqours"
    );
    assert_eq!(
        blade_mod(&game, s.riko),
        3,
        "waited μ's member excluded by the 『Aqours』 filter (left 3)"
    );
}

#[test]
fn riko_pb2_011_off_center_grants_nothing() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let riko = game.id(RIKO);
    game.assert_card_identity(riko, RIKO);
    game.add_to_stage(MemberArea::LeftSide, riko);
    let right = game.new_id(MARI_SIDE);
    game.assert_card_identity(right, MARI_SIDE);
    game.add_to_stage(MemberArea::RightSide, right);
    game.state.mods.add_orientation_modifier(right, "wait");
    game.state
        .player1
        .live_card_zone
        .cards
        .push(game.new_id(GK_LIVE));
    game.state.recalculate_constants();
    assert_eq!(
        blade_mod(&game, riko),
        0,
        "constant requires Riko at center (センター)"
    );
}

#[test]
fn riko_pb2_011_empty_live_zone_grants_vacuously() {
    let mut game = TestGame::new(load_real_database());
    // Settled repo reading: the universal is vacuously true over an
    // empty pool (pb2-024 empty-stage and pb2-037-L empty-reveal pins).
    let s = setup(
        &mut game,
        MemberArea::Center,
        &[],
        (CHIKA_SIDE, true),
        (MARI_SIDE, true),
    );
    assert_eq!(
        game.state.player1.live_card_zone.cards.len(),
        0,
        "fixture: empty live zone"
    );
    assert_eq!(
        blade_mod(&game, s.riko),
        6,
        "empty live zone vacuously satisfies すべて『Guilty Kiss』"
    );
}

#[test]
fn riko_pb2_011_center_slot_never_counts_even_when_waited() {
    let mut game = TestGame::new(load_real_database());
    let s = setup(
        &mut game,
        MemberArea::Center,
        &[GK_LIVE],
        (CHIKA_SIDE, true),
        (MARI_SIDE, true),
    );
    // Riko herself waited at CENTER (blade 4): printed clause covers
    // the SIDE areas only, so the total stays 3+3.
    game.state.mods.add_orientation_modifier(s.riko, "wait");
    game.state.recalculate_constants();
    assert_eq!(
        blade_mod(&game, s.riko),
        6,
        "center slot excluded from the side-area total"
    );
}

#[test]
fn riko_pb2_011_opponent_side_waited_aqours_not_counted() {
    let mut game = TestGame::new(load_real_database());
    let s = setup(
        &mut game,
        MemberArea::Center,
        &[GK_LIVE],
        (CHIKA_SIDE, true),
        (MARI_SIDE, true),
    );
    let opp_side = game.new_id(MARI_SIDE);
    game.state.player2.stage.set_area(MemberArea::RightSide, opp_side);
    game.state.mods.add_orientation_modifier(opp_side, "wait");
    game.state.recalculate_constants();
    assert_eq!(
        blade_mod(&game, s.riko),
        6,
        "opponent's waited Aqours never enters the sum"
    );
}

#[test]
fn riko_pb2_011_side_member_blade_modifier_counts_effective() {
    let mut game = TestGame::new(load_real_database());
    let s = setup(
        &mut game,
        MemberArea::Center,
        &[GK_LIVE],
        (CHIKA_SIDE, true),
        (MARI_SIDE, true),
    );
    // Left member gains +2 blade: effective total 5+3.
    game.state.mods.add_blade_modifier(s.left, 2);
    game.state.recalculate_constants();
    assert_eq!(
        blade_mod(&game, s.riko),
        8,
        "「持つブレード」 is effective: (3+2) + 3 = 8"
    );
}
