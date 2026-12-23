//! PL!SP-bp1-012-N 澁谷かのん ab#0 (登場, idx 252):
//! {{icon_energy.png|E}}支払ってもよい：自分のデッキの上からカードを3枚見る。
//! その中から1枚を手札に加え、残りを控え室に置く。
//!
//! One optional energy cost gates a look-3-take-1. Both ends are pinned:
//! paying opens the look and moves exactly the chosen card to hand while the
//! other two go to the waitroom; declining leaves deck and hand untouched.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const KANON: &str = "PL!SP-bp1-012-N";
const SEED_A: &str = "PL!-sd1-001-SD";
const SEED_B: &str = "PL!-sd1-002-SD";
const SEED_C: &str = "PL!-sd1-003-SD";
const BELOW: &str = "PL!-sd1-004-SD";
const FILLER: &str = "PL!-sd1-010-SD";

/// Stage a known top-3 over a fourth card the look must never reach.
fn setup(game: &mut TestGame) -> (Vec<i16>, i16) {
    fill_decks_default(game);
    let seeds: Vec<i16> = [SEED_A, SEED_B, SEED_C]
        .iter()
        .map(|no| game.id(no))
        .collect();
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
    game.give_energy(12);
    (seeds, below)
}

/// Answer the debut chain by prompt identity. `pay` decides the optional
/// energy gate; `want` is the looked-at card taken to hand.
/// Returns (saw_cost_gate, saw_look_prompt).
fn answer_chain(game: &mut TestGame, pay: bool, want: Option<i16>) -> (bool, bool) {
    let mut saw_cost = false;
    let mut saw_look = false;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 12, "Kanon debut chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectTarget { target, .. } if target.contains("pay_optional_cost") => {
                saw_cost = true;
                game.select_choice_option(if pay { 1 } else { 0 });
            }
            Choice::SelectCard {
                zone,
                filtered_indices,
                ..
            } if zone == "looked_at" => {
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
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in Kanon debut chain: {other:?}"),
        }
    }
    (saw_cost, saw_look)
}

#[test]
fn kanon_debut_pay_energy_looks_three_takes_chosen_rest_to_waitroom() {
    let mut game = TestGame::new(load_real_database());
    let (seeds, below) = setup(&mut game);
    let kanon = game.id(KANON);
    game.assert_card_identity(kanon, KANON);
    game.add_to_hand(kanon);
    game.play_to_stage(kanon, MemberArea::Center);
    let energy_before = game.state.player1.energy_zone.active_count();

    let (saw_cost, saw_look) = answer_chain(&mut game, true, Some(seeds[1]));

    assert!(saw_cost, "the optional energy cost must be offered");
    assert!(saw_look, "paying must open the look-3 prompt");
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        energy_before - 1,
        "exactly one energy was paid"
    );
    assert!(
        game.state.player1.hand.cards.contains(&seeds[1]),
        "the chosen looked card was taken to hand"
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
}

#[test]
fn kanon_debut_decline_energy_skips_look() {
    let mut game = TestGame::new(load_real_database());
    let (seeds, _below) = setup(&mut game);
    let kanon = game.id(KANON);
    game.assert_card_identity(kanon, KANON);
    game.add_to_hand(kanon);
    game.play_to_stage(kanon, MemberArea::Center);
    let energy_before = game.state.player1.energy_zone.active_count();
    let deck_before = game.state.player1.main_deck.cards.clone();

    let (saw_cost, saw_look) = answer_chain(&mut game, false, None);

    assert!(saw_cost, "the optional cost is offered before declining");
    assert!(!saw_look, "declining must skip the look entirely");
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        energy_before,
        "declining pays nothing"
    );
    assert_eq!(
        game.state.player1.main_deck.cards, deck_before,
        "declining leaves the deck exactly unchanged"
    );
    for &seen in &seeds {
        assert!(
            !game.state.player1.hand.cards.contains(&seen),
            "nothing taken on decline"
        );
    }
}
