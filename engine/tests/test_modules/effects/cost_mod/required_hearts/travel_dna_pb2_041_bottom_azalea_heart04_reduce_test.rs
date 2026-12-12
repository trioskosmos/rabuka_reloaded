//! Amazing Travel DNA `PL!S-pb2-041-L` ab#0 (ライブ開始時, idx 1052
//! — PBLS02 QA): if your stage members are all 『AZALEA』, you may
//! put 1 cost<=20 『AZALEA』 member from your waitroom on the bottom
//! of your deck; reduce this card's heart04 need by 1 per heart04
//! the placed member has.
//!
//! The per-heart decrement used to read value=2 (icon count of the
//! clause), doubling the reduction (diag-proven: -10 for 5 hearts).

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const LIVE: &str = "PL!S-pb2-041-L";
const KANAN1: &str = "PL!S-PR-015-PR"; // AZALEA stage member
const DIA5: &str = "PL!S-pb2-013-P＋"; // AZALEA member, cost 20, heart04 5
const DIA2: &str = "PL!S-PR-016-PR"; // AZALEA member, cost <=20 (offered), heart04 2
const MUS: &str = "PL!-sd1-001-SD";

struct Staged {
    live: i16,
    pick: i16,
    mus: i16,
    saw_prompt: bool,
}

/// Stage `stage_nos`, seed waitroom (pick + mus decoy), fire
/// LiveStart, answer the optional bottom prompt by taking `pick`
/// (accept) or skipping it (decline).
fn setup_fire(
    game: &mut TestGame,
    stage_nos: &[&str],
    pick_no: &str,
    accept: bool,
) -> Staged {
    fill_decks_default(game);
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.state.player1.live_card_zone.cards.push(live);
    let areas = [
        MemberArea::LeftSide,
        MemberArea::Center,
        MemberArea::RightSide,
    ];
    for (i, no) in stage_nos.iter().enumerate() {
        let id = game.new_id(no);
        game.assert_card_identity(id, no);
        game.add_to_stage(areas[i], id);
    }
    let pick = game.new_id(pick_no);
    game.assert_card_identity(pick, pick_no);
    let mus = game.new_id(MUS);
    game.assert_card_identity(mus, MUS);
    game.state.player1.waitroom.cards.push(pick);
    game.state.player1.waitroom.cards.push(mus);

    fire_trigger(game, live, AbilityTrigger::LiveStart, "ライブ開始時");

    let mut saw_prompt = false;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 16, "travel-dna chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard {
                zone,
                filtered_indices,
                ..
            } if zone == "discard" => {
                saw_prompt = true;
                if accept {
                    let wr = game.state.player1.waitroom.cards.clone();
                    let pos = match &filtered_indices {
                        Some(fi) => fi
                            .iter()
                            .position(|&wi| wr.get(wi) == Some(&pick))
                            .expect("pick among bottom options"),
                        None => wr
                            .iter()
                            .position(|&c| c == pick)
                            .expect("pick in waitroom"),
                    };
                    game.select_indices(&[pos]);
                } else {
                    game.select_indices(&[]);
                }
            }
            other => panic!("unexpected prompt in travel-dna chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    Staged {
        live,
        pick,
        mus,
        saw_prompt,
    }
}

#[test]
fn travel_dna_pb2_041_bottom_dia5_reduces_heart04_need_by_five() {
    let mut game = TestGame::new(load_real_database());
    let printed = game
        .db
        .get_card(game.id(DIA5))
        .and_then(|c| c.base_heart.as_ref())
        .and_then(|h| h.hearts.get(&HeartColor::Heart04))
        .copied();
    assert_eq!(printed, Some(5), "precondition: Dia prints heart04 x5");
    let s = setup_fire(&mut game, &[KANAN1], DIA5, true);

    assert!(s.saw_prompt, "optional bottom prompt must appear");
    let deck = &game.state.player1.main_deck.cards;
    assert_eq!(
        deck.last(),
        Some(&s.pick),
        "chosen AZALEA member placed on deck bottom"
    );
    assert_eq!(deck.len(), 41, "deck gains the placed card");
    assert_eq!(
        game.state.player1.waitroom.cards.contains(&s.mus),
        true,
        "μ's decoy stays in waitroom (group filter)"
    );
    assert_eq!(
        game.state
            .mods
            .get_need_heart_modifier(s.live, HeartColor::Heart04),
        -5,
        "need heart04 reduced by 1 per placed member's heart04 (5 x -1)"
    );
}

#[test]
fn travel_dna_pb2_041_decline_bottoms_nothing_reduces_nothing() {
    let mut game = TestGame::new(load_real_database());
    let s = setup_fire(&mut game, &[KANAN1], DIA5, false);

    assert!(s.saw_prompt, "optional prompt offered before decline");
    assert!(
        game.state.player1.waitroom.cards.contains(&s.pick),
        "declined: pick stays in waitroom"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        40,
        "declined: deck unchanged"
    );
    assert_eq!(
        game.state
            .mods
            .get_need_heart_modifier(s.live, HeartColor::Heart04),
        0,
        "declined: need unchanged"
    );
}

#[test]
fn travel_dna_pb2_041_mixed_stage_gate_fails() {
    let mut game = TestGame::new(load_real_database());
    // CYaRon! Chika on stage breaks 『AZALEA』のみ.
    let s = setup_fire(&mut game, &[KANAN1, "PL!S-PR-013-PR"], DIA5, true);

    assert!(!s.saw_prompt, "mixed stage — no bottom prompt");
    assert!(
        game.state.player1.waitroom.cards.contains(&s.pick),
        "nothing bottomed"
    );
    assert_eq!(
        game.state
            .mods
            .get_need_heart_modifier(s.live, HeartColor::Heart04),
        0,
        "need unchanged"
    );
}

#[test]
fn travel_dna_pb2_041_heart04_two_reduces_by_two() {
    let mut game = TestGame::new(load_real_database());
    let s = setup_fire(&mut game, &[KANAN1], DIA2, true);

    assert!(s.saw_prompt, "optional bottom prompt must appear");
    assert_eq!(
        game.state.player1.main_deck.cards.last(),
        Some(&s.pick),
        "Dia-PR placed at bottom"
    );
    assert_eq!(
        game.state
            .mods
            .get_need_heart_modifier(s.live, HeartColor::Heart04),
        -2,
        "2 printed heart04 -> -2 need (per-heart, not per-card)"
    );
}
