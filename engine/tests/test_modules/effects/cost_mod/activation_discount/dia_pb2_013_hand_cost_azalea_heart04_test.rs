//! 黒澤ダイヤ `PL!S-pb2-013-P＋` ab#0 (常時, idx 604 — PBLS02 QA):
//! while 『AZALEA』 members on your stage hold 5+ heart04 in total,
//! this card in hand costs 3 less.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const DIA: &str = "PL!S-pb2-013-P＋"; // cost 20, heart04 5
const HANA2: &str = "PL!S-pb2-016-P＋"; // AZALEA heart04 3
const KANAN2: &str = "PL!S-pb2-012-P＋"; // AZALEA heart04 2
const KANAN1: &str = "PL!S-PR-015-PR"; // AZALEA heart04 1

fn bonus(game: &TestGame, dia: i16) -> i16 {
    game.state
        .mods
        .constant_cost_bonuses
        .get(&dia)
        .copied()
        .unwrap_or(0)
}

/// Dia in hand; `others` staged left-to-right; recalculate constants.
fn setup(game: &mut TestGame, others: &[&str]) -> i16 {
    fill_decks_default(game);
    let dia = game.id(DIA);
    game.assert_card_identity(dia, DIA);
    game.state.player1.hand.cards.push(dia);
    let areas = [
        MemberArea::LeftSide,
        MemberArea::Center,
        MemberArea::RightSide,
    ];
    for (i, no) in others.iter().enumerate() {
        let id = game.new_id(no);
        game.assert_card_identity(id, no);
        game.assert_card_in_group(id, "AZALEA", "staged member is AZALEA");
        game.add_to_stage(areas[i], id);
    }
    game.state.recalculate_constants();
    dia
}

#[test]
fn dia_pb2_013_azalea_heart04_total_five_reduces_hand_cost_by_three() {
    let mut game = TestGame::new(load_real_database());
    // 3 + 2 = exactly 5 heart04.
    let dia = setup(&mut game, &[HANA2, KANAN2]);
    assert_eq!(
        bonus(&game, dia),
        -3,
        "合計5つ以上 — this card in hand costs 3 less"
    );
    assert_eq!(
        game.state.mods.get_cost_modifier(dia),
        -3,
        "cost modifier agrees"
    );
}

#[test]
fn dia_pb2_013_below_five_heart04_no_reduction() {
    let mut game = TestGame::new(load_real_database());
    let dia = setup(&mut game, &[KANAN1]); // heart04 total 1
    assert_eq!(bonus(&game, dia), 0, "below 5 heart04 — no reduction");
}

#[test]
fn dia_pb2_013_four_heart04_no_reduction() {
    let mut game = TestGame::new(load_real_database());
    // 3 + 1 = 4, one short of the gate.
    let dia = setup(&mut game, &[HANA2, KANAN1]);
    assert_eq!(bonus(&game, dia), 0, "total 4 < 5 — no reduction");
}

#[test]
fn dia_pb2_013_non_azalea_heart04_not_counted() {
    let mut game = TestGame::new(load_real_database());
    // AZALEA total is only 3 (Hana2); the スリーズブーケ decoy's
    // heart04=4 must not lift the AZALEA aggregate over the gate.
    let dia = setup(&mut game, &[HANA2]);
    let decoy = game.new_id("PL!HS-PR-016-PR");
    game.assert_card_identity(decoy, "PL!HS-PR-016-PR");
    assert!(
        !rabuka_engine::ability::util::card_matches_group_str(
            &game.db,
            decoy,
            Some("AZALEA")
        ),
        "precondition: decoy is not AZALEA"
    );
    game.add_to_stage(MemberArea::RightSide, decoy);
    game.state.recalculate_constants();
    assert_eq!(
        bonus(&game, dia),
        0,
        "non-AZALEA heart04 excluded from the 合計"
    );
}

#[test]
fn dia_pb2_013_empty_stage_no_reduction() {
    let mut game = TestGame::new(load_real_database());
    let dia = setup(&mut game, &[]);
    assert_eq!(bonus(&game, dia), 0, "no AZALEA hearts on stage — no reduction");
}

#[test]
fn dia_pb2_013_on_stage_no_hand_reduction() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let dia = game.id(DIA);
    game.assert_card_identity(dia, DIA);
    // Dia ON STAGE (heart04 5 meets the gate herself) — but the
    // reduction is for the card IN HAND (手札にあるこのメンバーカード).
    game.add_to_stage(MemberArea::Center, dia);
    game.state.recalculate_constants();
    assert_eq!(
        bonus(&game, dia),
        0,
        "staged Dia gets no hand-cost reduction"
    );
}
