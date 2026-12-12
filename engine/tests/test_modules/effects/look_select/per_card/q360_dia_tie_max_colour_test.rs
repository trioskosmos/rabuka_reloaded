//! Q360 — 黒澤ダイヤ `PL!S-pb2-004-R` (ライブ成功時): look at N cards where
//! N is the largest SINGLE-colour heart count on the chosen member.
//! Official ruling: when two colours tie for the largest count (e.g.
//! 赤2 + 緑2), N is that count alone (2) — the tied colours are NOT
//! summed (never 4).
//!
//! Legs: Chika `PL!S-bp2-010-N` (heart02×2 + heart05×2, tie at 2) and
//! Dia's own bp2 print `PL!S-bp2-004-P` (heart02×2 + heart04×2 +
//! heart05×1, tie at 2 with a lower third colour). No Aqours print ties
//! at 3, so both legs pin the tie at 2 with different colour pairs.
//! Idiom copied from `dia_pb2_004_max_heart_look_test.rs`.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const DIA: &str = "PL!S-pb2-004-PP"; // activator, hearts 1/1/1
const TIE_CHIKA: &str = "PL!S-bp2-010-N"; // heart02×2 + heart04×1 + heart05×2
const TIE_DIA_P: &str = "PL!S-bp2-004-P"; // heart02×2 + heart04×2 + heart05×1
const MARKER: &str = "PL!S-sd1-020-SD"; // deck-top index 2 (the tie-sum trap)
const FILLER: &str = "PL!-sd1-013-SD";

struct Staged {
    dia: i16,
    chosen: i16,
    seq: Vec<i16>,
    marker: i16,
}

fn setup(game: &mut TestGame, chosen_no: &str) -> Staged {
    fill_decks_default(game);
    let dia = game.id(DIA);
    game.assert_card_identity(dia, DIA);
    let chosen = game.id(chosen_no);
    game.assert_card_identity(chosen, chosen_no);
    game.assert_card_in_group(chosen, "Aqours", "the chosen tie member");
    game.add_to_stage(MemberArea::Center, dia);
    game.add_to_stage(MemberArea::LeftSide, chosen);

    let marker = game.new_id(MARKER);
    game.assert_card_identity(marker, MARKER);
    let mut seq: Vec<i16> = Vec::new();
    for _ in 0..2 {
        seq.push(game.new_id(FILLER));
    }
    seq.push(marker);
    for _ in 0..3 {
        seq.push(game.new_id(FILLER));
    }
    for (i, id) in seq.iter().enumerate() {
        game.state.player1.main_deck.cards[i] = *id;
    }
    Staged { dia, chosen, seq, marker }
}

fn fire_and_answer(
    game: &mut TestGame,
    dia: i16,
    want_member: i16,
    want_looked: i16,
) -> Option<usize> {
    fire_trigger(game, dia, AbilityTrigger::LiveSuccess, "ライブ成功時");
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
    look_options
}

/// Shared tie assertions: look count is the tied value (2, never the
/// sum), the index-1 card is taken, the index-2 marker is never reached
/// and remains on deck top.
fn assert_tie_look2(game: &TestGame, s: &Staged, look_options: Option<usize>, what: &str) {
    assert_eq!(
        look_options,
        Some(2),
        "Q360: {what} ties at 2 — look exactly 2 cards, never the sum"
    );
    assert!(
        game.state.player1.hand.cards.contains(&s.seq[1]),
        "Q360: the second looked card taken to hand"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.seq[0]),
        "Q360: the unchosen looked card discarded"
    );
    assert_eq!(
        game.state.player1.main_deck.cards[0], s.marker,
        "Q360: the index-2 marker stays on deck top — a summed count (4) \
         would have looked at it"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&s.marker)
            && !game.state.player1.waitroom.cards.contains(&s.marker),
        "Q360: marker neither taken nor discarded"
    );
}

#[test]
fn q360_chika_tie_two_two_looks_two_not_four() {
    let mut game = TestGame::new(load_real_database());
    let s = setup(&mut game, TIE_CHIKA);
    let hearts = game
        .db
        .get_card(s.chosen)
        .and_then(|c| c.base_heart.as_ref())
        .expect("premise: Chika prints base hearts");
    assert_eq!(hearts.hearts.get(&rabuka_engine::card::HeartColor::Heart02), Some(&2));
    assert_eq!(hearts.hearts.get(&rabuka_engine::card::HeartColor::Heart05), Some(&2));
    assert_eq!(hearts.hearts.get(&rabuka_engine::card::HeartColor::Heart04), Some(&1));

    let look_options = fire_and_answer(&mut game, s.dia, s.chosen, s.seq[1]);

    assert_tie_look2(&game, &s, look_options, "Chika heart02×2+heart05×2");
}

#[test]
fn q360_dia_p_tie_two_two_one_looks_two_not_four() {
    let mut game = TestGame::new(load_real_database());
    let s = setup(&mut game, TIE_DIA_P);
    assert_ne!(
        s.chosen, s.dia,
        "premise: the chosen bp2 Dia print is a different instance from the PP activator"
    );
    let hearts = game
        .db
        .get_card(s.chosen)
        .and_then(|c| c.base_heart.as_ref())
        .expect("premise: Dia-P prints base hearts");
    assert_eq!(hearts.hearts.get(&rabuka_engine::card::HeartColor::Heart02), Some(&2));
    assert_eq!(hearts.hearts.get(&rabuka_engine::card::HeartColor::Heart04), Some(&2));
    assert_eq!(hearts.hearts.get(&rabuka_engine::card::HeartColor::Heart05), Some(&1));

    let look_options = fire_and_answer(&mut game, s.dia, s.chosen, s.seq[1]);

    assert_tie_look2(&game, &s, look_options, "Dia-P heart02×2+heart04×2+heart05×1");
}
