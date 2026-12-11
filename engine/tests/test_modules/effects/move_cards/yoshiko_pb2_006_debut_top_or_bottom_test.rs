//! 津島善子 `PL!S-pb2-006-PP` ab#0 (登場, idx 595 — PBLS02 QA):
//! if the opponent has 6+ cards in hand, the opponent places 2 hand
//! cards in any order on the top OR bottom of their deck (the two
//! cards cannot be split between top and bottom).
//!
//! The destination used to parse missing entirely, so the two chosen
//! cards were discarded instead of placed (diag-proven).

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const YOSHIKO: &str = "PL!S-pb2-006-PP"; // cost 11
const FILLER: &str = "PL!-sd1-013-SD";

struct Staged {
    markers: Vec<i16>,
    deck_top_before: i16,
    deck_bottom_before: i16,
}

/// Play Yoshiko with `opp_n` cards in the opponent's hand (first two
/// are markers), answer the opponent's hand pick with the markers and
/// the top/bottom prompt with `pick_opt` (0 = deck_top, 1 = deck_bottom).
/// With `reverse_pick` the markers are answered in reverse order, so
/// the named order (group top-to-bottom) is [marker1, marker0].
/// Returns (saw hand prompt, saw top/bottom prompt).
fn play_and_answer(
    game: &mut TestGame,
    opp_n: usize,
    pick_opt: i16,
    reverse_pick: bool,
) -> (Staged, bool, bool) {
    fill_decks_default(game);
    let yoshi = game.id(YOSHIKO);
    game.assert_card_identity(yoshi, YOSHIKO);
    game.give_energy(20);
    game.state.player1.hand.cards.push(yoshi);

    let mut markers = Vec::new();
    for i in 0..opp_n {
        let id = game.new_id(FILLER);
        if i < 2 {
            markers.push(id);
        }
        game.state.player2.hand.cards.push(id);
    }
    assert_eq!(game.state.player2.hand.cards.len(), opp_n, "fixture: opponent hand size");
    let staged = Staged {
        markers,
        deck_top_before: game.state.player2.main_deck.cards[0],
        deck_bottom_before: *game.state.player2.main_deck.cards.last().unwrap(),
    };
    let deck_len_before = game.state.player2.main_deck.cards.len();
    assert_eq!(deck_len_before, 40, "fixture: default deck size");

    game.try_play_to_stage(yoshi, MemberArea::Center)
        .expect("yoshiko play");

    let mut saw_hand = false;
    let mut saw_topbottom = false;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 16, "debut placement chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard {
                zone,
                destination,
                filtered_indices,
                ..
            } if zone == "hand" && destination.as_deref() == Some("deck_top_or_bottom") => {
                saw_hand = true;
                let hand2 = game.state.player2.hand.cards.clone();
                let mut positions = Vec::new();
                let pick_order: Vec<i16> = if reverse_pick {
                    staged.markers.iter().rev().copied().collect()
                } else {
                    staged.markers.clone()
                };
                for &m in &pick_order {
                    let pos = match &filtered_indices {
                        Some(fi) => fi
                            .iter()
                            .position(|&hi| hand2.get(hi) == Some(&m))
                            .expect("marker must be among opponent hand options"),
                        None => hand2
                            .iter()
                            .position(|&c| c == m)
                            .expect("marker in opponent hand"),
                    };
                    positions.push(pos);
                }
                game.select_indices(&positions);
            }
            Choice::SelectTarget { target, .. } if target == "position|destination" => {
                saw_topbottom = true;
                game.select_option(pick_opt);
            }
            Choice::SelectCard { .. } => {
                panic!("unexpected SelectCard prompt in Yoshiko debut chain")
            }
            Choice::SelectTarget { .. } => game.select_option(0),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            Choice::SelectPosition { .. } => game.select_option(0),
            other => panic!("unexpected prompt in Yoshiko debut chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    (staged, saw_hand, saw_topbottom)
}

#[test]
fn yoshiko_pb2_006_opp_hand_six_places_both_on_deck_top_on_top_pick() {
    let mut game = TestGame::new(load_real_database());
    let (s, saw_hand, saw_tb) = play_and_answer(&mut game, 6, 0, false);

    assert!(saw_hand, "opponent hand pick must be offered at 6+ hand cards");
    assert!(saw_tb, "top-or-bottom prompt must appear");
    assert_eq!(game.state.player2.hand.cards.len(), 4, "two cards left the hand");
    let deck = &game.state.player2.main_deck.cards;
    assert_eq!(deck.len(), 42, "both cards reached the deck (not discarded)");
    assert_eq!(
        &deck[..2],
        s.markers.as_slice(),
        "both markers on deck top in selection order (cannot split)"
    );
    assert_eq!(
        *deck.last().unwrap(),
        s.deck_bottom_before,
        "deck bottom unchanged on a top pick"
    );
    for &m in &s.markers {
        assert!(
            !game.state.player2.hand.cards.contains(&m)
                && !game.state.player2.waitroom.cards.contains(&m),
            "marker {m} placed, not held or discarded"
        );
    }
}

#[test]
fn yoshiko_pb2_006_opp_hand_six_places_both_on_deck_bottom_on_bottom_pick() {
    let mut game = TestGame::new(load_real_database());
    let (s, saw_hand, saw_tb) = play_and_answer(&mut game, 6, 1, false);

    assert!(saw_hand && saw_tb, "both prompts appear at 6+ hand cards");
    assert_eq!(game.state.player2.hand.cards.len(), 4, "two cards left the hand");
    let deck = &game.state.player2.main_deck.cards;
    assert_eq!(deck.len(), 42, "both cards reached the deck");
    assert_eq!(
        &deck[deck.len() - 2..],
        &[s.markers[0], s.markers[1]],
        "bottom segment reads top-to-bottom in named order (first-named above second)"
    );
    assert_eq!(
        deck[0], s.deck_top_before,
        "deck top unchanged on a bottom pick"
    );
}

#[test]
fn yoshiko_pb2_006_opp_hand_five_places_nothing() {
    let mut game = TestGame::new(load_real_database());
    let (_s, saw_hand, saw_tb) = play_and_answer(&mut game, 5, 0, false);

    assert!(
        !saw_hand && !saw_tb,
        "opponent hand below 6 (相手の手札の枚数が6枚以上) -> no placement prompts"
    );
    assert_eq!(game.state.player2.hand.cards.len(), 5, "opponent hand untouched");
    assert_eq!(
        game.state.player2.main_deck.cards.len(),
        40,
        "opponent deck untouched"
    );
}

#[test]
fn yoshiko_pb2_006_opp_hand_seven_places_both_on_deck_top() {
    let mut game = TestGame::new(load_real_database());
    // 6枚以上: a 7-card hand also fires (gate is a lower bound, not equality).
    let (s, saw_hand, saw_tb) = play_and_answer(&mut game, 7, 0, false);

    assert!(saw_hand && saw_tb, "both prompts appear at 7 hand cards");
    assert_eq!(game.state.player2.hand.cards.len(), 5, "two cards left the hand");
    let deck = &game.state.player2.main_deck.cards;
    assert_eq!(deck.len(), 42, "both cards reached the deck");
    assert_eq!(
        &deck[..2],
        s.markers.as_slice(),
        "both markers on deck top in selection order"
    );
}

#[test]
fn yoshiko_pb2_006_reversed_pick_on_bottom_reverses_named_order() {
    let mut game = TestGame::new(load_real_database());
    // Answering the markers in reverse makes marker1 the first-named
    // (group top): the bottom segment must read [marker1, marker0].
    let (s, saw_hand, saw_tb) = play_and_answer(&mut game, 6, 1, true);

    assert!(saw_hand && saw_tb, "both prompts appear at 6 hand cards");
    let deck = &game.state.player2.main_deck.cards;
    assert_eq!(deck.len(), 42, "both cards reached the deck");
    assert_eq!(
        &deck[deck.len() - 2..],
        &[s.markers[1], s.markers[0]],
        "first-named (answered first) is above the second at deck_bottom"
    );
}
