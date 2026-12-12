//! 松浦果南 `PL!S-pb2-021-N` ab#0 (常時, idx 1036 — PBLS02 QA):
//! while 『AZALEA』 members on your stage hold 10+ heart04 in
//! total, gain 2 blades.
//!
//! Printed hearts cap at 9 with Kanan on stage (1+5+3 — see the
//! precondition assert), so the threshold case adds one gained
//! heart04 fixture modifier, the same way real heart gains would.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::zones::MemberArea;

const KANAN: &str = "PL!S-pb2-021-N"; // heart04 1
const DIA5: &str = "PL!S-pb2-013-P＋"; // AZALEA heart04 5
const HANA3: &str = "PL!S-pb2-016-P＋"; // AZALEA heart04 3

fn printed_heart04(game: &TestGame, id: i16) -> i16 {
    game.db
        .get_card(id)
        .and_then(|c| c.base_heart.as_ref())
        .and_then(|h| h.hearts.get(&HeartColor::Heart04))
        .copied()
        .unwrap_or(0) as i16
}

/// Kanan center + Dia left + Hana right; optional +1 heart04
/// modifier on Kanan; recalculate constants.
fn setup(game: &mut TestGame, extra_heart04_mod: i16) -> i16 {
    fill_decks_default(game);
    let kanan = game.id(KANAN);
    game.assert_card_identity(kanan, KANAN);
    game.add_to_stage(MemberArea::Center, kanan);
    let dia = game.new_id(DIA5);
    game.assert_card_identity(dia, DIA5);
    game.add_to_stage(MemberArea::LeftSide, dia);
    let hana = game.new_id(HANA3);
    game.assert_card_identity(hana, HANA3);
    game.add_to_stage(MemberArea::RightSide, hana);
    if extra_heart04_mod != 0 {
        game.state
            .mods
            .add_heart_modifier(kanan, HeartColor::Heart04, extra_heart04_mod);
    }
    game.state.recalculate_constants();
    kanan
}

#[test]
fn kanan_pb2_021_heart04_total_ten_grants_two_blades() {
    let mut game = TestGame::new(load_real_database());
    let kanan = setup(&mut game, 1);
    // Precondition arithmetic, computed from printed data:
    // Kanan 1 + Dia 5 + Hana 3 = 9 printed, +1 gained = 10.
    let printed: i16 = game
        .state
        .player1
        .stage
        .stage
        .iter()
        .filter(|&&c| c != -1)
        .map(|&c| printed_heart04(&game, c))
        .sum();
    assert_eq!(printed, 9, "fixture: printed heart04 total is 9 (gate needs a gain)");
    assert_eq!(
        game.state.mods.get_blade_modifier(kanan),
        2,
        "合計10以上 — gain 2 blades"
    );
}

#[test]
fn kanan_pb2_021_heart04_total_nine_grants_nothing() {
    let mut game = TestGame::new(load_real_database());
    let kanan = setup(&mut game, 0);
    assert_eq!(
        game.state.mods.get_blade_modifier(kanan),
        0,
        "printed total 9 < 10 — no blades"
    );
}

#[test]
fn kanan_pb2_021_blades_lapse_when_member_leaves() {
    let mut game = TestGame::new(load_real_database());
    let kanan = setup(&mut game, 1);
    assert_eq!(
        game.state.mods.get_blade_modifier(kanan),
        2,
        "precondition: threshold met"
    );
    // Remove Hana (heart04 3): total drops to 1+1+5 = 7.
    let right_id = game.state.player1.stage.stage[2];
    game.assert_card_identity(right_id, HANA3);
    game.state.player1.stage.stage[2] = -1;
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.get_blade_modifier(kanan),
        0,
        "かぎり — dropping below 10 lapses the blades"
    );
}
