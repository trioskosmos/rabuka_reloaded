//! 津島善子 `PL!S-pb2-015-P＋` ab#0 (登場, idx 607 — PBLS02 QA):
//! for each OTHER 『Guilty Kiss』 member on your stage, look at the
//! top 2 cards of your deck, take 1 into hand, discard the rest.
//!
//! The clause used to parse as move_cards (deck_top -> hand) and
//! never executed (diag-proven: no look, no take, no prompt).
//!
//! Execution is the single scaled pool for the LOOK only (look 2N);
//! the take stays at the printed 1. (Cycle134 originally scaled the
//! take too; official Q362 settles it: with 2 others, look 4 and take
//! 1 — see `q362_yoshiko_two_others_look_four_take_one_test.rs`.)

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const YOSHIKO: &str = "PL!S-pb2-015-P＋";
const RIKO: &str = "PL!S-PR-014-PR"; // Guilty Kiss
const MARI: &str = "PL!S-PR-020-PR"; // Guilty Kiss
const MUS_MEMBER: &str = "PL!-sd1-001-SD";
const FILLER: &str = "PL!-sd1-013-SD";

struct Staged {
    top: Vec<i16>, // distinct deck-top identities [0..4]
}

/// Stage Yoshiko (center) + `others`, seed distinct deck-top ids,
/// fire Debut, answer the looked-at prompt by taking the first
/// `take` options the engine offers (the prompt count itself is the
/// scaled LOOK count; the take stays 1 per Q362). Returns staged ids
/// + (saw, options).
fn setup_fire(
    game: &mut TestGame,
    others: &[&str],
) -> (Staged, bool, Option<usize>) {
    fill_decks_default(game);
    let yoshi = game.id(YOSHIKO);
    game.assert_card_identity(yoshi, YOSHIKO);
    game.assert_card_in_group(yoshi, "Guilty Kiss", "activator is Guilty Kiss");
    game.add_to_stage(MemberArea::Center, yoshi);
    let areas = [MemberArea::LeftSide, MemberArea::RightSide];
    for (i, no) in others.iter().enumerate() {
        let id = game.new_id(no);
        game.assert_card_identity(id, no);
        if *no != MUS_MEMBER {
            game.assert_card_in_group(id, "Guilty Kiss", "staged other is Guilty Kiss");
        }
        game.add_to_stage(areas[i], id);
    }
    let mut top = Vec::new();
    for i in 0..4 {
        let id = game.new_id(FILLER);
        game.state.player1.main_deck.cards[i] = id;
        top.push(id);
    }

    fire_trigger(game, yoshi, AbilityTrigger::Debut, "登場");

    let mut saw = false;
    let mut options: Option<usize> = None;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 16, "look chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard {
                zone,
                count,
                ..
            } if zone == "looked_at" => {
                saw = true;
                if options.is_none() {
                    options = game.pending_choice_option_count();
                }
                let picks: Vec<usize> = (0..count.max(1)).collect();
                game.select_indices(&picks);
            }
            other => panic!("unexpected prompt in Yoshiko look chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    (Staged { top }, saw, options)
}

#[test]
fn yoshiko_pb2_015_one_other_gk_looks_two_takes_one_discards_rest() {
    let mut game = TestGame::new(load_real_database());
    let (s, saw, options) = setup_fire(&mut game, &[RIKO]);

    assert!(saw, "looked-at prompt must appear with 1 other GK member");
    assert_eq!(options, Some(2), "exactly 2 cards looked at, all offered");
    assert!(
        game.state.player1.hand.cards.contains(&s.top[0]),
        "first looked-at card taken (prompt position 0)"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.top[1]),
        "the other looked-at card discarded"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&s.top[2])
            && !game.state.player1.waitroom.cards.contains(&s.top[2]),
        "third deck card never reached (look is 2 per other GK member)"
    );
    assert_eq!(
        game.state.player1.main_deck.cards[0], s.top[2],
        "deck top is the first unlooked card"
    );
}

#[test]
fn yoshiko_pb2_015_two_other_gk_looks_four_takes_one_q362() {
    let mut game = TestGame::new(load_real_database());
    let (s, saw, options) = setup_fire(&mut game, &[RIKO, MARI]);

    assert!(saw, "looked-at prompt must appear with 2 other GK members");
    assert_eq!(
        options,
        Some(4),
        "look count scales: 2 per other GK member"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "Q362: the take does NOT scale — exactly 1 card taken with 2 others"
    );
    assert!(
        game.state.player1.hand.cards.contains(&s.top[0]),
        "Q362: prompt position 0 taken"
    );
    for &id in &s.top[1..] {
        assert!(
            game.state.player1.waitroom.cards.contains(&id),
            "Q362: every other looked-at card discarded"
        );
    }
}

#[test]
fn yoshiko_pb2_015_no_other_gk_looks_nothing() {
    let mut game = TestGame::new(load_real_database());
    let (s, saw, _options) = setup_fire(&mut game, &[]);

    assert!(!saw, "no other GK member -> no look (self excluded)");
    assert_eq!(game.state.player1.hand.cards.len(), 0, "nothing taken");
    assert_eq!(
        game.state.player1.main_deck.cards[0], s.top[0],
        "deck untouched"
    );
}

#[test]
fn yoshiko_pb2_015_mus_other_does_not_count() {
    let mut game = TestGame::new(load_real_database());
    let decoy = game.new_id(MUS_MEMBER);
    assert!(
        !rabuka_engine::ability::util::card_matches_group_str(
            &game.db,
            decoy,
            Some("Guilty Kiss")
        ),
        "precondition: decoy is not Guilty Kiss"
    );
    let (s, saw, _options) = setup_fire(&mut game, &[MUS_MEMBER]);

    assert!(!saw, "μ's other member does not arm the per-unit look");
    assert_eq!(s.top.len(), 4, "fixture sanity");
    assert_eq!(game.state.player1.hand.cards.len(), 0, "nothing taken");
}
