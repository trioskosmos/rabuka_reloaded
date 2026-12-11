//! 鹿角理亞 `PL!S-bp5-222-P＋` ab#1 (自動, idx 542 — Anniversary2026 QA):
//! 「このメンバーがエリアを移動したとき、エネルギーを2枚アクティブ
//! にする」 — when THIS member moves areas, activate 2 energy.
//!
//! Driven through Dia's real debut position change (the Saint Snow
//! source search moves Ria), with energy state set before the move.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

/// Answer every remaining prompt, TRIGGERING auto abilities
/// (index 0) — `drain_auto_ability_choices` would DECLINE them,
/// which is how a first version of this test silently ate Ria's
/// auto. Records whether Ria's own auto was among the offered
/// options (card_name match).
fn answer_all(game: &mut TestGame) -> bool {
    let mut saw_ria_auto = false;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 12, "chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectAutoAbility { options, .. } => {
                if options.iter().any(|o| o.card_name == "鹿角理亞") {
                    saw_ria_auto = true;
                }
                game.select_indices(&[0]);
            }
            Choice::SelectCard { .. } => game.select_indices(&[0]),
            Choice::SelectTarget { .. } => game.select_option(0),
            other => panic!("unexpected prompt after Dia debut: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    saw_ria_auto
}

const DIA: &str = "PL!S-bp5-004-R"; // debut: choice blade / position-change a Saint Snow member
const RIA: &str = "PL!S-bp5-222-P\u{ff0b}";
const FILLER: &str = "PL!-sd1-010-SD";

fn setup(game: &mut TestGame) -> (i16, i16, i16) {
    let filler_deck = game.id(FILLER);
    for p in [&mut game.state.player1, &mut game.state.player2] {
        p.main_deck.cards.clear();
        for _ in 0..50 {
            p.main_deck.cards.push(filler_deck);
        }
    }
    let dia = game.id(DIA);
    game.assert_card_identity(dia, DIA);
    let ria = game.id(RIA);
    game.assert_card_identity(ria, RIA);
    let filler = game.id(FILLER);

    game.state.player1.stage.stage = [ria, filler, -1];
    game.state.player1.hand.cards.push(dia);
    game.give_energy(10);
    // Exactly the debut cost active; everything else waited, so the
    // auto's +2 is readable as 0 -> 2.
    game.state.player1.energy_zone.set_active_count(2);
    game.play_to_stage(dia, MemberArea::RightSide);
    (dia, ria, filler)
}

fn generated_area_index(game: &TestGame, area: &str) -> usize {
    game.generated_actions()
        .iter()
        .position(|a| {
            a.parameters
                .as_ref()
                .and_then(|p| p.stage_area.as_deref())
                == Some(area)
        })
        .expect("expected generated action for area")
}

#[test]
fn ria_area_move_activates_two_energy() {
    let mut game = TestGame::new(load_real_database());
    let (dia, ria, filler) = setup(&mut game);
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "precondition: Dia's debut cost (2) paid, no active energy left"
    );

    // Dia's debut choice: position change (option 1).
    assert!(game.has_pending_choice(), "Dia debut choice expected");
    game.select_option(1);

    // Source: only Ria (Saint Snow) is selectable — left.
    assert!(game.has_pending_choice(), "source selection expected");
    let src_idx = generated_area_index(&game, "left");
    game.select_generated(src_idx);

    // Destination: center (swap with the filler).
    assert!(game.has_pending_choice(), "destination selection expected");
    let dst_idx = generated_area_index(&game, "center");
    game.select_generated(dst_idx);
    // Ria's auto may resolve without a prompt (sole pending auto):
    // the energy delta below is the observable proof it fired.
    let _ = answer_all(&mut game);

    // Precondition: Ria really moved (left -> center, filler swapped).
    assert_eq!(game.state.player1.stage.stage[0], filler, "filler swapped to left");
    assert_eq!(game.state.player1.stage.stage[1], ria, "Ria moved to center");
    assert_eq!(game.state.player1.stage.stage[2], dia, "Dia stays right");

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        2,
        "Ria moved areas -> 自動 activates exactly 2 energy (0 -> 2)"
    );
}

#[test]
fn ria_not_moved_no_energy_activation() {
    let mut game = TestGame::new(load_real_database());
    let (_dia, ria, _filler) = setup(&mut game);
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "precondition: no active energy after debut cost"
    );

    // Dia chooses the BLADE branch instead: Ria never moves.
    assert!(game.has_pending_choice(), "Dia debut choice expected");
    game.select_option(0);
    let saw_ria_auto = answer_all(&mut game);
    assert!(!saw_ria_auto, "Ria never moved: her auto must not be offered");

    assert_eq!(
        game.state.player1.stage.stage[0], ria,
        "Ria never moved (still left)"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "no area move by Ria -> no energy activation"
    );
}
