//! 松浦果南 `PL!S-pb2-030-N` ab#0 (起動 ターン1回, idx 1043 — PBLS02 QA):
//! pay 1 energy: until end of live, gain heart04 x2.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::zones::MemberArea;

const KANAN: &str = "PL!S-pb2-030-N";

fn setup(game: &mut TestGame, energy: usize) -> i16 {
    fill_decks_default(game);
    let kanan = game.id(KANAN);
    game.assert_card_identity(kanan, KANAN);
    game.add_to_stage(MemberArea::Center, kanan);
    game.give_energy(energy);
    assert_eq!(
        game.state.player1.energy_zone.active_count() as usize,
        energy,
        "fixture: active energy"
    );
    kanan
}

#[test]
fn kanan_pb2_030_pay_one_energy_gains_heart04x2() {
    let mut game = TestGame::new(load_real_database());
    let kanan = setup(&mut game, 3);

    game.try_activate_ability_index(kanan, 0)
        .expect("activation must be accepted with energy available (positive path)");
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        2,
        "exactly 1 energy paid"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(kanan, HeartColor::Heart04),
        2,
        "gain heart04 x2 until live end"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(kanan, HeartColor::Heart02),
        0,
        "only heart04 granted"
    );
}

#[test]
fn kanan_pb2_030_turn_limit_second_activation_refused() {
    let mut game = TestGame::new(load_real_database());
    let kanan = setup(&mut game, 3);
    game.try_activate_ability_index(kanan, 0)
        .expect("first activation accepted");
    game.drain_choices_strict(&[], &[]);

    let res = game.try_activate_ability_index(kanan, 0);
    assert!(res.is_err(), "ターン1回： second activation refused ({res:?})");
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        2,
        "refusal pays nothing"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(kanan, HeartColor::Heart04),
        2,
        "still exactly the first gain (no double)"
    );
}

#[test]
fn kanan_pb2_030_no_energy_refused() {
    let mut game = TestGame::new(load_real_database());
    let kanan = setup(&mut game, 0);

    let res = game.try_activate_ability_index(kanan, 0);
    assert!(res.is_err(), "no energy to pay — refused ({res:?})");
    assert_eq!(
        game.state.mods.get_heart_modifier(kanan, HeartColor::Heart04),
        0,
        "no gain without payment"
    );
}
