//! 黒澤ダイヤ `PL!S-pb2-004-PP` ab#0 (ライブ成功時, idx 592 — PBLS02 QA):
//! choose 1 『Aqours』 member on your stage; look at the top N cards of
//! your deck, where N is the largest single-colour printed heart count
//! on the CHOSEN member; take 1 into hand, discard the rest.
//!
//! The look count used to be a fixed 1 with no member choice at all
//! (diag-proven), so choosing Dia herself (max colour count 1) is the
//! discriminating negative against choosing Hanamaru (heart04 x6).

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const DIA: &str = "PL!S-pb2-004-PP"; // hearts 02/04/05 x1 each -> max 1
const HANA: &str = "PL!S-pb2-007-PP"; // heart04 x6 -> max 6
const MUS_MEMBER: &str = "PL!-sd1-001-SD"; // μ's decoy for the stage pool
const MARKER: &str = "PL!S-sd1-020-SD"; // Aqours live at deck-top index 5
const FILLER: &str = "PL!-sd1-013-SD";

struct Staged {
    dia: i16,
    hana: i16,
    seq: Vec<i16>, // deck-top sequence (index 5 = marker)
    marker: i16,
}

fn setup(game: &mut TestGame, with_decoy: bool) -> Staged {
    fill_decks_default(game);
    let dia = game.id(DIA);
    game.assert_card_identity(dia, DIA);
    let hana = game.id(HANA);
    game.assert_card_identity(hana, HANA);
    game.assert_card_in_group(dia, "Aqours", "candidate Dia");
    game.assert_card_in_group(hana, "Aqours", "candidate Hanamaru");
    game.add_to_stage(MemberArea::Center, dia);
    game.add_to_stage(MemberArea::LeftSide, hana);
    if with_decoy {
        let decoy = game.new_id(MUS_MEMBER);
        game.assert_card_identity(decoy, MUS_MEMBER);
        assert!(
            !rabuka_engine::ability::util::card_matches_group_str(&game.db, decoy, Some("Aqours")),
            "precondition: stage decoy is not Aqours"
        );
        game.add_to_stage(MemberArea::RightSide, decoy);
    }

    let marker = game.new_id(MARKER);
    game.assert_card_identity(marker, MARKER);
    let mut seq: Vec<i16> = Vec::new();
    for _ in 0..5 {
        seq.push(game.new_id(FILLER));
    }
    seq.push(marker);
    for _ in 0..2 {
        seq.push(game.new_id(FILLER));
    }
    for (i, id) in seq.iter().enumerate() {
        game.state.player1.main_deck.cards[i] = *id;
    }
    Staged {
        dia,
        hana,
        seq,
        marker,
    }
}

/// Fire Dia's LiveSuccess and answer: stage prompt picks `want_member`
/// by identity, look prompt picks `want_looked` by identity. Returns
/// (stage option count, look option count).
fn fire_and_answer(game: &mut TestGame, dia: i16, want_member: i16, want_looked: i16) -> (Option<usize>, Option<usize>) {
    fire_trigger(game, dia, AbilityTrigger::LiveSuccess, "ライブ成功時");
    let mut stage_options: Option<usize> = None;
    let mut look_options: Option<usize> = None;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 16, "LiveSuccess look chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard {
                zone,
                filtered_indices,
                ..
            } if zone == "stage" => {
                if stage_options.is_none() {
                    stage_options = game.pending_choice_option_count();
                }
                let stage = game.state.player1.stage.stage;
                let pos = match &filtered_indices {
                    Some(fi) => fi
                        .iter()
                        .position(|&slot| stage.get(slot) == Some(&want_member))
                        .expect("want member must be among stage options"),
                    None => stage
                        .iter()
                        .position(|&c| c == want_member)
                        .expect("want member on stage"),
                };
                game.select_indices(&[pos]);
            }
            Choice::SelectCard {
                zone,
                filtered_indices,
                ..
            } if zone == "looked_at" => {
                if look_options.is_none() {
                    look_options = game.pending_choice_option_count();
                }
                let looked = game.state.looked_at_cards.clone();
                let pos = match &filtered_indices {
                    Some(fi) => fi
                        .iter()
                        .position(|&li| looked.get(li) == Some(&want_looked))
                        .expect("want card must be among looked-at options"),
                    None => looked
                        .iter()
                        .position(|&c| c == want_looked)
                        .expect("want card in looked pool"),
                };
                game.select_indices(&[pos]);
            }
            other => panic!("unexpected prompt in Dia look chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    (stage_options, look_options)
}

#[test]
fn dia_pb2_004_hanamaru_chosen_looks_six_takes_marker_rest_discarded() {
    let mut game = TestGame::new(load_real_database());
    let s = setup(&mut game, true);

    let (stage_options, look_options) = fire_and_answer(&mut game, s.dia, s.hana, s.marker);

    assert_eq!(
        stage_options,
        Some(2),
        "only the two Aqours stage members offered (μ's decoy excluded by group filter)"
    );
    assert_eq!(
        look_options,
        Some(6),
        "look count = Hanamaru's largest single-colour heart count (heart04 x6)"
    );
    assert!(
        game.state.player1.hand.cards.contains(&s.marker),
        "chosen looked card (index-5 marker) taken to hand"
    );
    for &id in &s.seq[..5] {
        assert!(
            game.state.player1.waitroom.cards.contains(&id),
            "unselected looked card {id} discarded to waitroom"
        );
    }
    assert_eq!(
        game.state.player1.main_deck.cards[0], s.seq[6],
        "deck top is the first unlooked card"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&s.marker),
        "taken marker not in waitroom"
    );
}

#[test]
fn dia_pb2_004_dia_chosen_looks_one_takes_top_card() {
    let mut game = TestGame::new(load_real_database());
    let s = setup(&mut game, false);

    let (stage_options, look_options) = fire_and_answer(&mut game, s.dia, s.dia, s.seq[0]);

    assert_eq!(stage_options, Some(2), "both Aqours members offered");
    assert_eq!(
        look_options,
        Some(1),
        "Dia's largest single-colour count is 1 — exactly one card looked at"
    );
    assert!(
        game.state.player1.hand.cards.contains(&s.seq[0]),
        "the single looked-at top card taken to hand"
    );
    assert_eq!(
        game.state.player1.main_deck.cards[0], s.seq[1],
        "second card stays on deck top (never looked at)"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&s.marker),
        "index-5 marker never reached (look count, not a flat take)"
    );
}
