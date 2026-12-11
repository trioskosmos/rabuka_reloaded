//! 桜小路きな子 `PL!SP-bp5-006-R` ab#0 (起動, idx 250 — Anniversary2026 QA):
//! cost mill 3 from deck top; position-change THIS member to another
//! area (occupant there swaps into her old area).

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const KINAKO: &str = "PL!SP-bp5-006-R"; // cost 11
const OCCUPANT: &str = "PL!-sd1-004-SD"; // 園田海未
const MILL_A: &str = "PL!-sd1-001-SD";
const MILL_B: &str = "PL!-sd1-002-SD";
const MILL_C: &str = "PL!-sd1-003-SD";
const BELOW: &str = "PL!-sd1-010-SD";

fn setup(game: &mut TestGame, occupant_at_left: bool) -> (i16, i16, Vec<i16>, i16) {
    fill_decks_default(game);
    let kinako = game.id(KINAKO);
    game.assert_card_identity(kinako, KINAKO);
    let mill: Vec<i16> = [MILL_A, MILL_B, MILL_C].iter().map(|no| game.id(no)).collect();
    let below = game.id(BELOW);
    game.state.player1.main_deck.cards.clear();
    for id in &mill {
        game.state.player1.main_deck.cards.push(*id);
    }
    game.state.player1.main_deck.cards.push(below);
    let filler = game.id(BELOW);
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
    }

    let occupant = game.id(OCCUPANT);
    game.add_to_stage(MemberArea::Center, kinako);
    if occupant_at_left {
        game.add_to_stage(MemberArea::LeftSide, occupant);
    }
    (kinako, occupant, mill, below)
}

/// Answer the destination prompt by option label ("left"/"right"
/// substring), else first option.
fn answer_destination(game: &mut TestGame, label: &str) {
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 12, "position-change chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectTarget { options, .. } => {
                let idx = options
                    .as_ref()
                    .and_then(|opts| opts.iter().position(|o| o.contains(label)))
                    .unwrap_or(0);
                game.select_option(idx as i16);
            }
            Choice::SelectPosition { position, .. } => {
                let parts: Vec<&str> = position.split(',').collect();
                let idx = parts
                    .iter()
                    .position(|o| o.contains(label))
                    .unwrap_or(0);
                game.select_option(idx as i16);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt in Kinako activation: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
}

#[test]
fn kinako_mill_three_swaps_with_occupant_of_destination() {
    let mut game = TestGame::new(load_real_database());
    let (kinako, occupant, mill, below) = setup(&mut game, true);

    game.activate_ability(kinako);
    answer_destination(&mut game, "left");

    for &milled in &mill {
        assert!(
            game.state.player1.waitroom.cards.contains(&milled),
            "exactly the top 3 milled as the cost"
        );
    }
    assert!(
        game.state.player1.main_deck.cards.contains(&below),
        "the fourth deck card was not milled"
    );
    assert_eq!(
        game.state.player1.stage.stage[MemberArea::LeftSide as usize],
        kinako,
        "Kinako position-changed into the left area"
    );
    assert_eq!(
        game.state.player1.stage.stage[MemberArea::Center as usize],
        occupant,
        "the occupant swapped into Kinako's old center area"
    );
}

#[test]
fn kinako_mill_three_moves_to_empty_area() {
    let mut game = TestGame::new(load_real_database());
    let (kinako, _occupant, mill, _below) = setup(&mut game, false);

    game.activate_ability(kinako);
    answer_destination(&mut game, "right");

    for &milled in &mill {
        assert!(
            game.state.player1.waitroom.cards.contains(&milled),
            "mill cost paid exactly"
        );
    }
    assert_eq!(
        game.state.player1.stage.stage[MemberArea::RightSide as usize],
        kinako,
        "Kinako moved into the empty right area"
    );
    assert_eq!(
        game.state.player1.stage.stage[MemberArea::Center as usize],
        -1,
        "center vacated"
    );
}
