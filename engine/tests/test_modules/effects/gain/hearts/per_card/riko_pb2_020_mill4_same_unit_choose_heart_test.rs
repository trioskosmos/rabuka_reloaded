//! 桜内梨子 `PL!S-pb2-020-N` ab#0 (登場, idx 1035 — PBLS02 QA):
//! mill the top 4 cards of your deck to the waitroom; if they all
//! share one unit name, choose heart02/heart04/heart05 and gain 1
//! of the chosen heart until end of live.
//!
//! The gain leg used to be dropped by the conditional handler,
//! leaving a bare select whose answer CONVERTED hearts instead of
//! gaining one (diag-proven: all modifiers 0 after answering).

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const RIKO: &str = "PL!S-pb2-020-N";
const MUS_MEMBER: &str = "PL!-sd1-001-SD"; // unit μ's
const AQ_MEMBER: &str = "PL!S-PR-013-PR"; // unit CYaRon!

struct Staged {
    riko: i16,
    top: Vec<i16>,
}

/// Stage Riko, seed distinct deck-top ids from `top_nos`, fire Debut,
/// answer the heart-color prompt with `pick_color` (by option text).
/// Returns staged ids + whether the color prompt appeared.
fn setup_fire(
    game: &mut TestGame,
    top_nos: &[&str],
    pick_color: &str,
) -> (Staged, bool) {
    fill_decks_default(game);
    let riko = game.id(RIKO);
    game.assert_card_identity(riko, RIKO);
    game.add_to_stage(MemberArea::Center, riko);
    let mut top = Vec::new();
    for (i, no) in top_nos.iter().enumerate() {
        let id = game.new_id(no);
        game.assert_card_identity(id, no);
        game.state.player1.main_deck.cards[i] = id;
        top.push(id);
    }
    let fifth = game.state.player1.main_deck.cards[4];

    fire_trigger(game, riko, AbilityTrigger::Debut, "登場");

    let mut saw = false;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 16, "mill/choose chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectHeartColor { options, .. } => {
                saw = true;
                let pos = options
                    .iter()
                    .position(|o| o == pick_color)
                    .unwrap_or_else(|| panic!("{pick_color} not among {options:?}"));
                game.select_option(pos as i16);
            }
            other => panic!("unexpected prompt in Riko mill chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    assert_eq!(
        game.state.player1.main_deck.cards[0], fifth,
        "the four milled cards left the deck top"
    );
    (Staged { riko, top }, saw)
}

#[test]
fn riko_pb2_020_same_unit_mill_choose_heart05_gains_one() {
    let mut game = TestGame::new(load_real_database());
    let (s, saw) = setup_fire(
        &mut game,
        &[MUS_MEMBER, MUS_MEMBER, MUS_MEMBER, MUS_MEMBER],
        "heart05",
    );

    assert!(saw, "same-unit mill offers the heart choice");
    for &id in &s.top {
        assert!(
            game.state.player1.waitroom.cards.contains(&id),
            "milled card {id} in waitroom"
        );
    }
    assert_eq!(
        game.state.mods.get_heart_modifier(s.riko, HeartColor::Heart05),
        1,
        "chosen heart05 gained (1つ得る — additive, not a conversion)"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(s.riko, HeartColor::Heart02),
        0,
        "unchosen colours gain nothing"
    );
    assert_eq!(
        game.state
            .mods
            .heart_color_multiplier
            .get(&s.riko)
            .copied(),
        None,
        "no heart conversion override is installed"
    );
}

#[test]
fn riko_pb2_020_choose_heart02_gains_heart02() {
    let mut game = TestGame::new(load_real_database());
    let (s, saw) = setup_fire(
        &mut game,
        &[MUS_MEMBER, MUS_MEMBER, MUS_MEMBER, MUS_MEMBER],
        "heart02",
    );

    assert!(saw, "same-unit mill offers the heart choice");
    assert_eq!(
        game.state.mods.get_heart_modifier(s.riko, HeartColor::Heart02),
        1,
        "heart02 chosen and gained"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(s.riko, HeartColor::Heart04),
        0,
        "heart04 not gained"
    );
}

#[test]
fn riko_pb2_020_choose_heart04_gains_heart04() {
    let mut game = TestGame::new(load_real_database());
    let (s, saw) = setup_fire(
        &mut game,
        &[MUS_MEMBER, MUS_MEMBER, MUS_MEMBER, MUS_MEMBER],
        "heart04",
    );

    assert!(saw, "same-unit mill offers the heart choice");
    assert_eq!(
        game.state.mods.get_heart_modifier(s.riko, HeartColor::Heart04),
        1,
        "heart04 chosen and gained"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(s.riko, HeartColor::Heart05),
        0,
        "heart05 not gained"
    );
}

#[test]
fn riko_pb2_020_mixed_units_mills_without_choice() {
    let mut game = TestGame::new(load_real_database());
    let (s, saw) = setup_fire(
        &mut game,
        &[MUS_MEMBER, MUS_MEMBER, MUS_MEMBER, AQ_MEMBER],
        "heart02",
    );

    assert!(!saw, "mixed unit names — すべて同じユニット名 fails, no choice");
    for &id in &s.top {
        assert!(
            game.state.player1.waitroom.cards.contains(&id),
            "mill still happens"
        );
    }
    assert_eq!(
        game.state.mods.get_heart_modifier(s.riko, HeartColor::Heart02),
        0,
        "no heart gained"
    );
}
