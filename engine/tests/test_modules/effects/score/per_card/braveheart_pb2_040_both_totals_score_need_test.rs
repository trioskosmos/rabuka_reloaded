//! Braveheart Coaster `PL!S-pb2-040-L` ab#0 (ライブ開始時, idx 1051
//! — PBLS02 QA): if 2+ 『CYaRon！』 members are on your stage: for
//! each of (combined hands >= 12) and (combined energies >= 15),
//! +1 score and +1 heart02 required heart. Legs are independent.
//!
//! The both-sum legs used to read a flat 0: their conditions carry
//! resource_type with NO location, so the zone-count path returned 0
//! without ever reaching the both-sum arms.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const LIVE: &str = "PL!S-pb2-040-L";
const CY1: &str = "PL!S-PR-013-PR";
const CY2: &str = "PL!S-PR-017-PR";
const FILLER: &str = "PL!-sd1-013-SD";
const ENERGY: &str = "LL-E-001-SD";

struct Outcome {
    score: i16,
    need02: i16,
}

fn setup_fire(
    game: &mut TestGame,
    cy_n: usize,
    h1: usize,
    h2: usize,
    e1: usize,
    e2: usize,
) -> Outcome {
    fill_decks_default(game);
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.state.player1.live_card_zone.cards.push(live);
    for (i, no) in [CY1, CY2].iter().take(cy_n).enumerate() {
        let id = game.new_id(no);
        game.assert_card_identity(id, no);
        game.assert_card_in_group(id, "CYaRon！", "staged member is CYaRon!");
        game.add_to_stage(
            [MemberArea::LeftSide, MemberArea::Center][i],
            id,
        );
    }
    for _ in 0..h1 {
        let id = game.new_id(FILLER);
        game.state.player1.hand.cards.push(id);
    }
    for _ in 0..h2 {
        let id = game.new_id(FILLER);
        game.state.player2.hand.cards.push(id);
    }
    for _ in 0..e1 {
        let id = game.new_id(ENERGY);
        game.state.player1.energy_zone.cards.push(id);
    }
    for _ in 0..e2 {
        let id = game.new_id(ENERGY);
        game.state.player2.energy_zone.cards.push(id);
    }
    assert_eq!(
        game.state.player1.hand.cards.len()
            + game.state.player2.hand.cards.len(),
        h1 + h2,
        "fixture: combined hands"
    );
    assert_eq!(
        game.state.player1.energy_zone.cards.len()
            + game.state.player2.energy_zone.cards.len(),
        e1 + e2,
        "fixture: combined energies (zone totals)"
    );

    fire_trigger(game, live, AbilityTrigger::LiveStart, "ライブ開始時");
    game.drain_choices_strict(&[], &[]);

    Outcome {
        score: game.state.mods.get_score_modifier(live),
        need02: game.state.mods.get_need_heart_modifier(live, HeartColor::Heart02),
    }
}

#[test]
fn braveheart_pb2_040_both_totals_met_grants_both_legs() {
    let mut game = TestGame::new(load_real_database());
    // Hands 6+6=12 (exact), energies 8+7=15 (exact).
    let o = setup_fire(&mut game, 2, 6, 6, 8, 7);
    assert_eq!(o.score, 2, "+1 per met leg");
    assert_eq!(o.need02, 2, "heart02 need +1 per met leg");
}

#[test]
fn braveheart_pb2_040_hands_leg_only() {
    let mut game = TestGame::new(load_real_database());
    let o = setup_fire(&mut game, 2, 6, 6, 0, 0);
    assert_eq!(o.score, 1, "hands leg only");
    assert_eq!(o.need02, 1, "hands leg heart02");
}

#[test]
fn braveheart_pb2_040_energy_leg_only() {
    let mut game = TestGame::new(load_real_database());
    let o = setup_fire(&mut game, 2, 0, 0, 8, 7);
    assert_eq!(o.score, 1, "energy leg only");
    assert_eq!(o.need02, 1, "energy leg heart02");
}

#[test]
fn braveheart_pb2_040_neither_leg() {
    let mut game = TestGame::new(load_real_database());
    let o = setup_fire(&mut game, 2, 0, 0, 0, 0);
    assert_eq!(o.score, 0, "no totals met — nothing");
    assert_eq!(o.need02, 0, "need unchanged");
}

#[test]
fn braveheart_pb2_040_gate_fails_with_one_cyaron() {
    let mut game = TestGame::new(load_real_database());
    // Both totals met but only ONE CYaRon! member: the stage gate fails.
    let o = setup_fire(&mut game, 1, 6, 6, 8, 7);
    assert_eq!(o.score, 0, "stage gate (<2 CYaRon!) blocks both legs");
    assert_eq!(o.need02, 0, "need unchanged");
}

#[test]
fn braveheart_pb2_040_eleven_hands_fourteen_energy_miss_both() {
    let mut game = TestGame::new(load_real_database());
    // One short on each total.
    let o = setup_fire(&mut game, 2, 6, 5, 8, 6);
    assert_eq!(o.score, 0, "11 hands and 14 energies miss both gates");
    assert_eq!(o.need02, 0, "need unchanged");
}
