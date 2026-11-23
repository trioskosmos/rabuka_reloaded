//! Q331 — a DUO card counts as ONE of its printed names when SUNNY DAY SONG
//! excludes 「そのメンバーと名前の異なる」 members.
//!
//! Ruling (2026.11.11): select `PL!-pb2-000-R` 星空 凛&小泉花陽 with
//! `PL!-bp8-024-L`, while the opponent has one 星空 凛 and one 小泉花陽 on stage.
//! The DUO is treated as EITHER name (player's choice), so exactly one opponent
//! member differs from it and receives a blade — always 1, never 0 or 2.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const SUNNY: &str = "PL!-bp8-024-L";
/// The selected DUO — 星空 凛&小泉花陽 on ONE card.
const DUO: &str = "PL!-pb2-000-R";
/// The opponent's two separate, single-name members.
const RIN: &str = "PL!-pb1-023-N";
const HANAYO: &str = "PL!-pb1-026-N";
/// A second own μ's member so the select prompt has an unambiguous alternative.
const OTHER_OWN: &str = "PL!-PR-001-PR";
const FILLER: &str = "PL!-sd1-010-SD";

fn run() -> i16 {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    for _ in 0..12 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    let live = game.id(SUNNY);
    let duo = game.id(DUO);
    game.assert_card_identity(duo, DUO);
    game.add_to_stage(MemberArea::Center, duo);
    game.add_to_stage(MemberArea::LeftSide, game.id(OTHER_OWN));
    let rin = game.id(RIN);
    let hanayo = game.id(HANAYO);
    game.state.player2.stage.stage[0] = rin;
    game.state.player2.stage.stage[1] = hanayo;

    fire_live_start(&mut game, live);
    loop {
        if !game.has_pending_choice() {
            break;
        }
        match game.get_pending_choice().clone() {
            Choice::SelectCard { zone, .. } if zone == "stage" => {
                let idx = game
                    .state
                    .player1
                    .stage
                    .stage
                    .iter()
                    .position(|&id| id == duo)
                    .expect("the DUO is on my stage");
                game.select_indices(&[idx]);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in SUNNY DAY SONG: {other:?}"),
        }
    }
    let blades = game.state.mods.get_blade_modifier(duo);
    // The effect grants blades to the SELECTED member 「このメンバー」, not to the
    // opponent members it counts. Pin that the counting happened at all: with
    // the RULES treating the DUO as one name, exactly one of the two opponent
    // members is "different", so the selected DUO must end on exactly +1.
    assert!(
        game.state.mods.get_blade_modifier(rin) == 0
            && game.state.mods.get_blade_modifier(hanayo) == 0,
        "the opponent members are counted, they do not receive the blades"
    );
    blades
}

#[test]
fn q331_selecting_a_duo_excludes_exactly_one_of_its_names() {
    assert_eq!(
        run(),
        1,
        "Q331: the DUO is treated as either 星空 凛 or 小泉花陽, so exactly one of \
         the two opponent names differs → the selected member gains +1 blade"
    );
}
