//! 国木田花丸 `PL!S-pb2-016-P＋` ab#0 (登場, idx 608 — PBLS02 QA):
//! if 『AZALEA』 members on your stage hold 5+ heart04 in total,
//! place 1 energy card from your energy deck in WAIT state.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const HANA: &str = "PL!S-pb2-016-P＋"; // heart04 3
const DIA1: &str = "PL!S-PR-016-PR"; // AZALEA heart04 2
const KANAN1: &str = "PL!S-PR-015-PR"; // AZALEA heart04 1

fn setup_fire(game: &mut TestGame, other: Option<&str>) -> (usize, usize, usize) {
    fill_decks_default(game);
    fill_energy_deck(game, 0, 5);
    let hana = game.id(HANA);
    game.assert_card_identity(hana, HANA);
    game.add_to_stage(MemberArea::Center, hana);
    if let Some(no) = other {
        let id = game.new_id(no);
        game.assert_card_identity(id, no);
        game.add_to_stage(MemberArea::LeftSide, id);
    }

    fire_trigger(game, hana, AbilityTrigger::Debut, "登場");
    game.drain_choices_strict(&[], &[]);

    (
        game.state.player1.energy_zone.cards.len(),
        game.state.player1.energy_zone.active_count() as usize,
        game.state.player1.energy_deck.cards.len(),
    )
}

#[test]
fn hanamaru_pb2_016_heart04_five_places_wait_energy() {
    let mut game = TestGame::new(load_real_database());
    // 3 (Hana herself) + 2 = exactly 5.
    let (zone_n, active_n, deck_n) = setup_fire(&mut game, Some(DIA1));

    assert_eq!(zone_n, 1, "one energy placed");
    assert_eq!(active_n, 0, "placed in WAIT state");
    assert_eq!(deck_n, 4, "energy deck -1");
}

#[test]
fn hanamaru_pb2_016_heart04_four_places_nothing() {
    let mut game = TestGame::new(load_real_database());
    // 3 + 1 = 4 < 5.
    let (zone_n, _active_n, deck_n) = setup_fire(&mut game, Some(KANAN1));

    assert_eq!(zone_n, 0, "below 5 heart04 — no energy");
    assert_eq!(deck_n, 5, "energy deck untouched");
}

#[test]
fn hanamaru_pb2_016_non_azalea_heart04_not_counted() {
    let mut game = TestGame::new(load_real_database());
    // AZALEA total stays 3 (Hana alone); スリーズブーケ decoy heart04=4.
    fill_decks_default(&mut game);
    fill_energy_deck(&mut game, 0, 5);
    let hana = game.id(HANA);
    game.assert_card_identity(hana, HANA);
    game.add_to_stage(MemberArea::Center, hana);
    let decoy = game.new_id("PL!HS-PR-016-PR");
    game.assert_card_identity(decoy, "PL!HS-PR-016-PR");
    assert!(
        !rabuka_engine::ability::util::card_matches_group_str(
            &game.db,
            decoy,
            Some("AZALEA")
        ),
        "precondition: decoy not AZALEA"
    );
    game.add_to_stage(MemberArea::LeftSide, decoy);
    fire_trigger(&mut game, hana, AbilityTrigger::Debut, "登場");
    game.drain_choices_strict(&[], &[]);
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        0,
        "non-AZALEA heart04 excluded — total stays 3 < 5"
    );
    assert_eq!(game.state.player1.energy_deck.cards.len(), 5, "energy deck untouched");
}

#[test]
fn hanamaru_pb2_016_alone_places_nothing() {
    let mut game = TestGame::new(load_real_database());
    // Hana alone = 3 heart04.
    let (zone_n, _active_n, deck_n) = setup_fire(&mut game, None);

    assert_eq!(zone_n, 0, "own 3 heart04 alone is below the gate");
    assert_eq!(deck_n, 5, "energy deck untouched");
}
