//! Q363 — Braveheart Coaster `PL!S-pb2-040-L` (ライブ開始時): with 2+
//! 『CYaRon！』 members on stage, EACH leg (combined hands ≥12, combined
//! energies ≥15) independently grants +1 score and +1 heart02 required.
//! The ruled scenario: hands total BELOW 12 with energies at 15 → only
//! the energy leg fires (+1 score, +1 heart02 need).
//!
//! `braveheart_pb2_040_both_totals_score_need_test.rs` pins the base
//! legs; these legs pin the boundaries the ruling turns on: hands at
//! exactly 11 does not block the energy leg, energies at exactly 14
//! does not block the hands leg, and a third CYaRon! member does not
//! multiply either leg (the stage clause is a ≥2 gate, not per-unit).

use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const LIVE: &str = "PL!S-pb2-040-L";
const CY1: &str = "PL!S-PR-013-PR";
const CY2: &str = "PL!S-PR-017-PR";
const CY3: &str = "PL!S-PR-021-PR"; // 黒澤ルビィ — third CYaRon! member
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
    let areas = [MemberArea::LeftSide, MemberArea::Center, MemberArea::RightSide];
    for (i, no) in [CY1, CY2, CY3].iter().take(cy_n).enumerate() {
        let id = game.new_id(no);
        game.assert_card_identity(id, no);
        game.assert_card_in_group(id, "CYaRon！", "staged member is CYaRon!");
        game.add_to_stage(areas[i], id);
    }
    for _ in 0..h1 {
        game.state.player1.hand.cards.push(game.new_id(FILLER));
    }
    for _ in 0..h2 {
        game.state.player2.hand.cards.push(game.new_id(FILLER));
    }
    for _ in 0..e1 {
        game.state.player1.energy_zone.cards.push(game.new_id(ENERGY));
    }
    for _ in 0..e2 {
        game.state.player2.energy_zone.cards.push(game.new_id(ENERGY));
    }
    assert_eq!(
        game.state.player1.hand.cards.len() + game.state.player2.hand.cards.len(),
        h1 + h2,
        "fixture: combined hands"
    );
    assert_eq!(
        game.state.player1.energy_zone.cards.len()
            + game.state.player2.energy_zone.cards.len(),
        e1 + e2,
        "fixture: combined energies"
    );

    fire_trigger(game, live, AbilityTrigger::LiveStart, "ライブ開始時");
    game.drain_choices_strict(&[], &[]);

    Outcome {
        score: game.state.mods.get_score_modifier(live),
        need02: game.state.mods.get_need_heart_modifier(live, HeartColor::Heart02),
    }
}

/// Q363 — the ruled shape at the boundary: hands 11 (one short), energies
/// exactly 15 → energy leg only: +1 score, +1 heart02 need.
#[test]
fn q363_hands_eleven_energies_fifteen_energy_leg_only() {
    let mut game = TestGame::new(load_real_database());
    // Hands 6+5=11 (<12), energies 8+7=15 (exact).
    let o = setup_fire(&mut game, 2, 6, 5, 8, 7);
    assert_eq!(o.score, 1, "Q363: energy leg fires alone at hands=11");
    assert_eq!(o.need02, 1, "Q363: heart02 need +1 from the energy leg only");
}

/// Q363 boundary mirror — energies 14 (one short) with hands exactly 12:
/// hands leg only.
#[test]
fn q363_energies_fourteen_hands_twelve_hands_leg_only() {
    let mut game = TestGame::new(load_real_database());
    // Hands 6+6=12 (exact), energies 8+6=14 (<15).
    let o = setup_fire(&mut game, 2, 6, 6, 8, 6);
    assert_eq!(o.score, 1, "Q363: hands leg fires alone at energies=14");
    assert_eq!(o.need02, 1, "Q363: heart02 need +1 from the hands leg only");
}

/// Q363 gate leg — THREE CYaRon! members do not multiply the legs: the
/// stage clause is a ≥2 gate, so both totals met still grant exactly
/// +2 score / +2 heart02 need.
#[test]
fn q363_three_cyaron_members_do_not_multiply_legs() {
    let mut game = TestGame::new(load_real_database());
    // Hands 12 exact, energies 15 exact, three CYaRon! members staged.
    let o = setup_fire(&mut game, 3, 6, 6, 8, 7);
    assert_eq!(o.score, 2, "Q363: gate is ≥2 members, not per-member — still +2");
    assert_eq!(o.need02, 2, "Q363: heart02 need still +2, not +3");
}
