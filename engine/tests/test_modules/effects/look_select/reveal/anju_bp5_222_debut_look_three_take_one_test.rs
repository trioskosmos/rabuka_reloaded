//! 優木あんじゅ `PL!-bp5-222-P＋` ab#0 (登場, idx 299 — Anniversary2026 QA):
//! optional sequential cost (wait this member + discard 1 from hand);
//! look at the top 3, take 1 to hand, rest to the waitroom.
//!
//! Same sequential-cost shape as Eli bp5-002 / Izumi bp5-008, minus the
//! reveal filter: ANY of the three looked cards may be taken.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const ANJU: &str = "PL!-bp5-222-P\u{ff0b}"; // cost 4
const SEED_A: &str = "PL!-sd1-001-SD";
const SEED_B: &str = "PL!-sd1-002-SD";
const SEED_C: &str = "PL!-sd1-003-SD";
const BELOW: &str = "PL!-sd1-004-SD";
const FILLER: &str = "PL!-sd1-010-SD";

fn setup_debut(game: &mut TestGame) -> (i16, i16, i16, Vec<i16>, i16) {
    fill_decks_default(game);
    let seeds: Vec<i16> = [SEED_A, SEED_B, SEED_C].iter().map(|no| game.id(no)).collect();
    let below = game.id(BELOW);
    game.state.player1.main_deck.cards.clear();
    for id in &seeds {
        game.state.player1.main_deck.cards.push(*id);
    }
    game.state.player1.main_deck.cards.push(below);
    let filler = game.id(FILLER);
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
    }

    let anju = game.id(ANJU);
    game.assert_card_identity(anju, ANJU);
    let fodder = game.id(FILLER);
    let spare = game.id(FILLER);
    game.add_to_hand(anju);
    game.add_to_hand(fodder);
    game.add_to_hand(spare);
    game.give_energy(15);
    game.play_to_stage(anju, MemberArea::Center);
    (anju, fodder, spare, seeds, below)
}

/// Answer the debut chain by structured prompt kind. Returns
/// (saw_cost, saw_look).
fn answer_chain(
    game: &mut TestGame,
    pay: bool,
    fodder: i16,
    want: Option<i16>,
) -> (bool, bool) {
    let mut saw_cost = false;
    let mut saw_look = false;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 12, "Anju debut chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard { zone, filtered_indices, allow_skip, .. } if zone == "hand" => {
                assert!(allow_skip, "the discard leg is optional");
                saw_cost = true;
                if pay {
                    let pos = match &filtered_indices {
                        Some(fi) => fi
                            .iter()
                            .position(|&hi| game.state.player1.hand.cards.get(hi) == Some(&fodder))
                            .expect("fodder must be among offered options"),
                        None => game
                            .state
                            .player1
                            .hand
                            .cards
                            .iter()
                            .position(|&c| c == fodder)
                            .expect("fodder in hand"),
                    };
                    game.select_indices(&[pos]);
                } else {
                    game.select_indices(&[]);
                }
            }
            Choice::SelectCard { zone, filtered_indices, .. } if zone == "looked_at" => {
                saw_look = true;
                match want {
                    Some(w) => {
                        let pos = match &filtered_indices {
                            Some(fi) => fi
                                .iter()
                                .position(|&li| game.state.looked_at_cards.get(li) == Some(&w))
                                .expect("chosen card must be among offered options"),
                            None => game
                                .state
                                .looked_at_cards
                                .iter()
                                .position(|&c| c == w)
                                .expect("chosen card among looked-at three"),
                        };
                        game.select_indices(&[pos]);
                    }
                    None => game.select_indices(&[]),
                }
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt in Anju debut chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    (saw_cost, saw_look)
}

#[test]
fn anju_debut_pay_looks_three_takes_chosen_rest_to_waitroom() {
    let mut game = TestGame::new(load_real_database());
    let (anju, fodder, spare, seeds, below) = setup_debut(&mut game);

    let (saw_cost, saw_look) = answer_chain(&mut game, true, fodder, Some(seeds[1]));

    assert!(saw_cost, "the optional discard cost must be offered");
    assert!(saw_look, "paying must open the look-3 prompt");
    assert_eq!(
        game.state.mods.get_orientation_modifier(anju),
        Some("wait"),
        "the wait leg of the cost was paid"
    );
    assert!(
        game.state.player1.hand.cards.contains(&seeds[1]),
        "the chosen looked card was taken to hand"
    );
    assert!(
        game.state.player1.hand.cards.contains(&spare),
        "spare hand card kept"
    );
    for &rest in [&seeds[0], &seeds[2]] {
        assert!(
            game.state.player1.waitroom.cards.contains(&rest),
            "unpicked looked cards go to the waitroom"
        );
    }
    assert!(
        game.state.player1.main_deck.cards.contains(&below),
        "the fourth deck card was never looked at"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&fodder),
        "the discard cost card is in the waitroom"
    );
}

#[test]
fn anju_debut_decline_skips_wait_discard_and_look() {
    let mut game = TestGame::new(load_real_database());
    let (anju, fodder, spare, seeds, _below) = setup_debut(&mut game);
    let deck_before = game.state.player1.main_deck.cards.len();

    let (saw_cost, saw_look) = answer_chain(&mut game, false, fodder, None);

    assert!(saw_cost, "the optional cost is offered before declining");
    assert!(!saw_look, "declining must skip the look entirely");
    assert!(
        game.state.mods.get_orientation_modifier(anju).is_none(),
        "declined wait leg: Anju stays active"
    );
    assert!(
        game.state.player1.hand.cards.contains(&fodder)
            && game.state.player1.hand.cards.contains(&spare),
        "declining keeps both hand cards"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before,
        "no look on decline (deck untouched)"
    );
    for &seen in &seeds {
        assert!(
            !game.state.player1.hand.cards.contains(&seen),
            "nothing taken on decline"
        );
    }
}
