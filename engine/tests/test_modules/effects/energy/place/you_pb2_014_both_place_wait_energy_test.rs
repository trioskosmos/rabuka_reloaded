//! 渡辺 曜 `PL!S-pb2-014-P＋` ab#0 (登場, idx 606 — PBLS02 QA):
//! if another 『CYaRon！』 member is on your stage, you AND the
//! opponent each place 1 energy card from your own energy decks in
//! WAIT state.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const YOU: &str = "PL!S-pb2-014-P＋";
const RUBY: &str = "PL!S-PR-021-PR"; // CYaRon! member
const MUS_MEMBER: &str = "PL!-sd1-001-SD";

fn setup_fire(game: &mut TestGame, other: Option<&str>) {
    fill_decks_default(game);
    fill_energy_deck(game, 0, 5);
    fill_energy_deck(game, 1, 5);
    let you = game.id(YOU);
    game.assert_card_identity(you, YOU);
    game.assert_card_in_group(you, "CYaRon！", "activator is CYaRon!");
    game.add_to_stage(MemberArea::Center, you);
    if let Some(no) = other {
        let id = game.new_id(no);
        game.assert_card_identity(id, no);
        game.add_to_stage(MemberArea::LeftSide, id);
    }
    assert_eq!(game.state.player1.energy_deck.cards.len(), 5, "fixture: p1 energy deck");
    assert_eq!(game.state.player2.energy_deck.cards.len(), 5, "fixture: p2 energy deck");

    fire_trigger(game, you, AbilityTrigger::Debut, "登場");
    game.drain_choices_strict(&[], &[]);
}

#[test]
fn you_pb2_014_other_cyaron_both_place_wait_energy() {
    let mut game = TestGame::new(load_real_database());
    setup_fire(&mut game, Some(RUBY));

    assert_eq!(game.state.player1.energy_zone.cards.len(), 1, "you place 1 energy");
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "your placed energy is WAIT"
    );
    assert_eq!(game.state.player1.energy_deck.cards.len(), 4, "your deck -1");
    assert_eq!(game.state.player2.energy_zone.cards.len(), 1, "opponent places 1 energy");
    assert_eq!(
        game.state.player2.energy_zone.active_count(),
        0,
        "opponent's placed energy is WAIT"
    );
    assert_eq!(game.state.player2.energy_deck.cards.len(), 4, "opponent deck -1");
}

#[test]
fn you_pb2_014_alone_places_nothing() {
    let mut game = TestGame::new(load_real_database());
    setup_fire(&mut game, None);

    assert_eq!(game.state.player1.energy_zone.cards.len(), 0, "no other CYaRon! — nothing placed");
    assert_eq!(game.state.player2.energy_zone.cards.len(), 0, "opponent places nothing");
    assert_eq!(game.state.player1.energy_deck.cards.len(), 5, "own deck untouched");
    assert_eq!(game.state.player2.energy_deck.cards.len(), 5, "opp deck untouched");
}

#[test]
fn you_pb2_014_cyaron_in_hand_not_on_stage_places_nothing() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    fill_energy_deck(&mut game, 0, 5);
    fill_energy_deck(&mut game, 1, 5);
    let you = game.id(YOU);
    game.assert_card_identity(you, YOU);
    game.add_to_stage(MemberArea::Center, you);
    // CYaRon! member in HAND, not on stage: 「ステージにいる」fails.
    let held = game.new_id(RUBY);
    game.assert_card_in_group(held, "CYaRon！", "held decoy is CYaRon!");
    game.state.player1.hand.cards.push(held);

    fire_trigger(&mut game, you, AbilityTrigger::Debut, "登場");
    game.drain_choices_strict(&[], &[]);

    assert_eq!(game.state.player1.energy_zone.cards.len(), 0, "hand-held CYaRon! does not arm the clause");
    assert_eq!(game.state.player2.energy_zone.cards.len(), 0, "opponent places nothing");
}

#[test]
fn you_pb2_014_mus_other_places_nothing() {
    let mut game = TestGame::new(load_real_database());
    let decoy = game.new_id(MUS_MEMBER);
    assert!(
        !rabuka_engine::ability::util::card_matches_group_str(
            &game.db,
            decoy,
            Some("CYaRon！")
        ),
        "precondition: decoy not CYaRon!"
    );
    setup_fire(&mut game, Some(MUS_MEMBER));

    assert_eq!(game.state.player1.energy_zone.cards.len(), 0, "μ's other does not satisfy ほかの『CYaRon！』");
    assert_eq!(game.state.player2.energy_zone.cards.len(), 0, "opponent places nothing");
}
