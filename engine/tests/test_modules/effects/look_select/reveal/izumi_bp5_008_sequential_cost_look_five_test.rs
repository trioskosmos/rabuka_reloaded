//! 桂城泉 `PL!HS-bp5-008-R` ab#0 (登場, idx 69 — Anniversary2026 QA):
//! cost (optional): wait this member + discard 1 from hand; effect:
//! look at top 5, may reveal 1 『蓮ノ空』 member with cost ≥ 9 to hand,
//! rest to waitroom.
//!
//! Same sequential-cost shape as Eli bp5-002 (pinned by
//! `sequential_cost_look_five_take_cost9_member_test`); this file pins
//! the Hasunosora group half and the cost-9 bound from below with a
//! Hasunosora member that fails ONLY the cost.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const IZUMI: &str = "PL!HS-bp5-008-R"; // 桂城泉, cost 4
const COST15_HASU: &str = "PL!HS-bp5-002-R\u{ff0b}"; // 村野さやか, cost 15, 蓮ノ空
const COST2_HASU: &str = "PL!HS-bp5-003-R\u{ff0b}"; // 大沢瑠璃乃, cost 2, 蓮ノ空 (< 9)
const FILLER: &str = "PL!-sd1-010-SD";

fn setup_debut(game: &mut TestGame, top5: Vec<i16>) -> (i16, i16, Vec<i16>, i16) {
    fill_decks_default(game);
    let below = game.id(FILLER);
    game.state.player1.main_deck.cards.clear();
    for id in &top5 {
        game.state.player1.main_deck.cards.push(*id);
    }
    game.state.player1.main_deck.cards.push(below);
    let filler = game.id(FILLER);
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
    }

    let izumi = game.id(IZUMI);
    game.assert_card_identity(izumi, IZUMI);
    game.assert_card_cost(izumi, 4);
    let fodder = game.id(FILLER);
    let spare = game.id(FILLER);
    game.add_to_hand(izumi);
    game.add_to_hand(fodder);
    game.add_to_hand(spare);
    game.give_energy(10);
    game.play_to_stage(izumi, MemberArea::Center);
    (izumi, fodder, vec![spare], below)
}

/// Answer the debut cost chain by structured prompt kind: hand-zone
/// SelectCard is the optional discard (pay picks `fodder` by identity,
/// decline skips); looked_at SelectCard is the take (by identity when
/// `want` is given). Returns (saw_cost, saw_look).
fn answer_chain(
    game: &mut TestGame,
    pay: bool,
    fodder: i16,
    want: Option<i16>,
) -> (bool, bool, Option<usize>) {
    let mut saw_cost = false;
    let mut saw_look = false;
    let mut look_options: Option<usize> = None;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 12, "Izumi debut chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard { zone, allow_skip, .. } if zone == "hand" => {
                assert!(allow_skip, "the discard leg is optional");
                saw_cost = true;
                if pay {
                    let pos = game
                        .state
                        .player1
                        .hand
                        .cards
                        .iter()
                        .position(|&c| c == fodder)
                        .expect("fodder must be among the offered hand cards");
                    game.select_indices(&[pos]);
                } else {
                    game.select_indices(&[]);
                }
            }
            Choice::SelectCard {
                zone,
                filtered_indices,
                ..
            } if zone == "looked_at" => {
                saw_look = true;
                look_options = Some(game.pending_choice_count());
                match want {
                    Some(w) => {
                        // Filtered prompts take OPTION indices (position
                        // within filtered_indices), not looked-at positions:
                        // passing the looked position selects nothing.
                        let pos = match &filtered_indices {
                            Some(fi) => fi
                                .iter()
                                .position(|&li| {
                                    game.state.looked_at_cards.get(li) == Some(&w)
                                })
                                .expect("chosen card must be among the offered options"),
                            None => game
                                .state
                                .looked_at_cards
                                .iter()
                                .position(|&c| c == w)
                                .expect("chosen card must be among the looked-at five"),
                        };
                        game.select_indices(&[pos]);
                    }
                    None => game.select_indices(&[]),
                }
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt in Izumi debut chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    (saw_cost, saw_look, look_options)
}

#[test]
fn izumi_debut_pay_looks_five_takes_cost15_hasunosora_revealed() {
    let mut game = TestGame::new(load_real_database());
    let big = game.id(COST15_HASU);
    game.assert_card_identity(big, COST15_HASU);
    game.assert_card_cost(big, 15);
    let cheap = game.id(COST2_HASU);
    game.assert_card_identity(cheap, COST2_HASU);
    game.assert_card_cost(cheap, 2);
    let f1 = game.id("PL!-sd1-001-SD");
    let f2 = game.id("PL!-sd1-002-SD");
    let f3 = game.id("PL!-sd1-003-SD");
    let top5 = vec![cheap, f1, big, f2, f3];

    let (izumi, fodder, spare, below) = setup_debut(&mut game, top5.clone());
    let (saw_cost, saw_look, look_options) = answer_chain(&mut game, true, fodder, Some(big));
    let spare = spare[0];

    assert!(saw_cost, "the optional discard cost must be offered");
    assert!(saw_look, "paying must open the look-5 prompt");
    assert_eq!(
        look_options,
        Some(1),
        "exactly one of the five is selectable: the cost>=9 蓮ノ空 member \
         (the cost-2 蓮ノ空 fails the bound; the μ's members fail the group leg)"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(izumi),
        Some("wait"),
        "the wait leg of the cost was paid"
    );
    assert!(
        game.state.player1.hand.cards.contains(&big),
        "the cost>=9 蓮ノ空 member is revealed into the hand"
    );
    assert!(game.state.player1.hand.cards.contains(&spare), "spare hand card kept");
    assert!(
        game.state.player1.waitroom.cards.contains(&fodder),
        "the discard cost card is in the waitroom"
    );
    for &rest in top5.iter().filter(|&&c| c != big) {
        assert!(
            game.state.player1.waitroom.cards.contains(&rest),
            "unpicked looked cards go to the waitroom"
        );
    }
    assert!(
        game.state.player1.main_deck.cards.contains(&below),
        "the sixth card below the look window stays on the deck"
    );
}

#[test]
fn izumi_debut_decline_skips_wait_discard_and_look() {
    let mut game = TestGame::new(load_real_database());
    let big = game.id(COST15_HASU);
    let top5 = vec![
        big,
        game.id("PL!-sd1-001-SD"),
        game.id("PL!-sd1-002-SD"),
        game.id("PL!-sd1-003-SD"),
        game.id("PL!-sd1-004-SD"),
    ];
    let (izumi, fodder, spare, _below) = setup_debut(&mut game, top5);
    let spare = spare[0];
    let deck_before = game.state.player1.main_deck.cards.len();

    let (saw_cost, saw_look, look_options) = answer_chain(&mut game, false, fodder, None);

    assert!(saw_cost, "the optional cost is offered before declining");
    assert!(!saw_look, "declining must skip the look entirely");
    assert_eq!(look_options, None, "no look prompt was ever offered");
    assert!(
        game.state.mods.get_orientation_modifier(izumi).is_none(),
        "declined wait leg: Izumi stays active"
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
    assert!(!game.state.player1.hand.cards.contains(&big), "nothing taken");
}

#[test]
fn izumi_debut_below_cost_nine_hasunosora_is_not_selectable() {
    let mut game = TestGame::new(load_real_database());
    let cheap = game.id(COST2_HASU);
    game.assert_card_cost(cheap, 2);
    // Top 5: a Hasunosora member below the bound + four non-Hasunosora —
    // no card satisfies BOTH halves, so the look finds nothing to take.
    let top5 = vec![
        cheap,
        game.id("PL!-sd1-001-SD"),
        game.id("PL!-sd1-002-SD"),
        game.id("PL!-sd1-003-SD"),
        game.id("PL!-sd1-004-SD"),
    ];
    let (izumi, fodder, spare, _below) = setup_debut(&mut game, top5.clone());
    let spare = spare[0];

    let (saw_cost, _saw_look, look_options) = answer_chain(&mut game, true, fodder, None);

    assert!(saw_cost, "cost offered and paid");
    assert!(
        matches!(look_options, None | Some(0)),
        "no card in the top 5 may be selectable (got look_options={look_options:?}): \
         the cost-2 蓮ノ空 member fails ONLY the >=9 bound, so an engine that \
         dropped the bound would offer exactly 1 option here"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&cheap),
        "cost-2 Hasunosora member fails the >=9 bound: not taken"
    );
    assert!(
        game.state.player1.hand.cards.contains(&spare),
        "hand keeps only the spare after paying"
    );
    for &milled in &top5 {
        assert!(
            game.state.player1.waitroom.cards.contains(&milled),
            "all five looked cards go to the waitroom when nothing is selectable"
        );
    }
    assert_eq!(
        game.state.mods.get_orientation_modifier(izumi),
        Some("wait"),
        "cost was still paid (wait leg)"
    );
}
