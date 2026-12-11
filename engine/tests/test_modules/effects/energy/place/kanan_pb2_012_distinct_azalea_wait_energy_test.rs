//! 松浦果南 `PL!S-pb2-012-P＋` ab#1 (ライブ成功時, idx 603 — PBLS02 QA):
//! if your stage has 3+ 『AZALEA』 members with DIFFERENT names, place
//! 1 energy card from your energy deck in WAIT state.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const KANAN: &str = "PL!S-pb2-012-P＋"; // AZALEA, name 松浦果南
const DIA: &str = "PL!S-PR-016-PR"; // AZALEA, name 黒澤ダイヤ
const HANA: &str = "PL!S-PR-019-PR"; // AZALEA, name 国木田花丸
const KANAN_PR: &str = "PL!S-PR-015-PR"; // AZALEA, name 松浦果南 (same name)
const KANAN_PR2: &str = "PL!S-PR-027-PR"; // AZALEA, name 松浦果南 (same name)
const MUS_MEMBER: &str = "PL!-sd1-001-SD";

/// Stage Kanan (center) + `others`, fill p1's energy deck with 5,
/// fire LiveSuccess. Returns (energy zone len, active count, energy
/// deck len) after resolution.
fn setup_fire(game: &mut TestGame, others: &[&str]) -> (usize, usize, usize) {
    fill_decks_default(game);
    fill_energy_deck(game, 0, 5);
    let kanan = game.id(KANAN);
    game.assert_card_identity(kanan, KANAN);
    game.assert_card_in_group(kanan, "AZALEA", "activator is AZALEA");
    game.add_to_stage(MemberArea::Center, kanan);
    let areas = [MemberArea::LeftSide, MemberArea::RightSide];
    for (i, no) in others.iter().enumerate() {
        let id = game.new_id(no);
        game.assert_card_identity(id, no);
        game.add_to_stage(areas[i], id);
    }
    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        5,
        "fixture: energy deck size"
    );

    fire_trigger(game, kanan, AbilityTrigger::LiveSuccess, "ライブ成功時");
    game.drain_choices_strict(&[], &[]);

    (
        game.state.player1.energy_zone.cards.len(),
        game.state.player1.energy_zone.active_count() as usize,
        game.state.player1.energy_deck.cards.len(),
    )
}

#[test]
fn kanan_pb2_012_three_distinct_azalea_places_one_wait_energy() {
    let mut game = TestGame::new(load_real_database());
    // Kanan + Dia + Hanamaru = 3 distinct AZALEA names.
    let (zone_n, active_n, deck_n) = setup_fire(&mut game, &[DIA, HANA]);

    assert_eq!(zone_n, 1, "one energy card placed");
    assert_eq!(active_n, 0, "placed energy arrives in WAIT state");
    assert_eq!(deck_n, 4, "energy deck lost the placed card");
}

#[test]
fn kanan_pb2_012_two_distinct_azalea_places_nothing() {
    let mut game = TestGame::new(load_real_database());
    // Kanan + Kanan-PR = only 1 distinct AZALEA name on stage.
    let (zone_n, _active_n, deck_n) = setup_fire(&mut game, &[KANAN_PR]);

    assert_eq!(zone_n, 0, "fewer than 3 distinct AZALEA names -> no energy");
    assert_eq!(deck_n, 5, "energy deck untouched");
}

#[test]
fn kanan_pb2_012_three_same_name_azalea_places_nothing() {
    let mut game = TestGame::new(load_real_database());
    // Three 松浦果南 prints: 3 members, 1 distinct name.
    let (zone_n, _active_n, deck_n) = setup_fire(&mut game, &[KANAN_PR, KANAN_PR2]);

    assert_eq!(
        zone_n, 0,
        "名前の異なる3人 — same-name copies count once"
    );
    assert_eq!(deck_n, 5, "energy deck untouched");
}

#[test]
fn kanan_pb2_012_non_azalea_third_member_places_nothing() {
    let mut game = TestGame::new(load_real_database());
    // Kanan + Dia + μ's decoy = 2 distinct AZALEA names.
    let decoy = game.new_id(MUS_MEMBER);
    assert!(
        !rabuka_engine::ability::util::card_matches_group_str(
            &game.db,
            decoy,
            Some("AZALEA")
        ),
        "precondition: decoy is not AZALEA"
    );
    let (zone_n, _active_n, deck_n) = setup_fire(&mut game, &[DIA, MUS_MEMBER]);

    assert_eq!(zone_n, 0, "non-AZALEA member does not reach the 3-name gate");
    assert_eq!(deck_n, 5, "energy deck untouched");
}

#[test]
fn kanan_pb2_012_opponent_stage_azalea_not_counted() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    fill_energy_deck(&mut game, 0, 5);
    let kanan = game.id(KANAN);
    game.assert_card_identity(kanan, KANAN);
    game.add_to_stage(MemberArea::Center, kanan);
    let dia = game.new_id(DIA);
    game.assert_card_identity(dia, DIA);
    game.add_to_stage(MemberArea::LeftSide, dia);
    // Opponent's Hanamaru: distinct AZALEA name, wrong stage.
    let opp_hana = game.new_id(HANA);
    game.assert_card_identity(opp_hana, HANA);
    game.assert_card_in_group(opp_hana, "AZALEA", "opponent decoy is AZALEA");
    game.state
        .player2
        .stage
        .set_area(MemberArea::LeftSide, opp_hana);

    fire_trigger(&mut game, kanan, AbilityTrigger::LiveSuccess, "ライブ成功時");
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        0,
        "own stage holds only 2 distinct AZALEA names -> no energy"
    );
    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        5,
        "energy deck untouched"
    );
}
