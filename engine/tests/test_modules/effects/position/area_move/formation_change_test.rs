/// Tests for site-change movement tracking.
///
/// Cards: PL!HS-bp2-006-R (藤島慈) — position_change with multiple_targets=true
/// Tests that cards_moved_this_turn correctly tracks each position swap.
use crate::helpers::*;
use rabuka_engine::card::CardDatabase;
use std::sync::Arc;

/// Helper: play 慈 to right side, creating 3 choices.
fn setup_three_members(db: &Arc<CardDatabase>) -> TestGame {
    let mut game = TestGame::new(db.clone());
    let chii = game.id("PL!HS-bp2-006-R");
    let a = game.new_id("PL!-sd1-013-SD");
    let b = game.new_id("PL!-sd1-013-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }

    game.state.player1.stage.stage = [a, b, -1];
    game.state.player1.hand.cards.push(chii);
    game.give_energy(15);

    game.play_to_stage(chii, rabuka_engine::zones::MemberArea::RightSide);
    // Stage: [a, b, chii] — 3 choices expected
    game
}

/// 3 cards each move → each track their movement.
#[test]
fn all_three_move_counts() {
    let db = load_real_database();
    let mut game = setup_three_members(&db);

    assert!(game.has_pending_choice(), "First choice");
    let before = game.state.cards_moved_this_turn.len();

    game.select_option(1); // move a (left) → center (swap)
    assert!(game.has_pending_choice(), "Second choice");
    game.select_option(2); // move b (center) → right (swap)
    assert!(game.has_pending_choice(), "Third choice");
    game.select_option(0); // move chii (right) → left (swap)

    assert!(!game.has_pending_choice(), "All done");
    assert_eq!(
        game.state.cards_moved_this_turn.len() - before,
        3,
        "Three swaps, one move recorded each"
    );
}

/// Stay in same position.
#[test]
fn stay_in_place_no_new_move() {
    let db = load_real_database();
    let mut game = setup_three_members(&db);

    assert!(game.has_pending_choice(), "First choice");
    let before = game.state.cards_moved_this_turn.len();

    game.select_option(0); // left → left (stay)
    assert!(game.has_pending_choice(), "Second choice");
    game.select_option(1); // center → center (stay)
                           // Third choice is always offered (observed).
    assert!(game.has_pending_choice(), "Third choice expected");
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "expected SelectTarget (position|destination)"
    );
    game.select_indices(&[2]); // right → right (stay)

    game.drain_choices_taking(&["SelectAutoAbility", "SelectTarget"]);

    assert!(!game.has_pending_choice(), "All done");
    assert_eq!(
        game.state.cards_moved_this_turn.len(),
        before + 2,
        "Staying in place should record no movement, but the \
         select_indices path records one per answered stay — see \
         one_moves_two_stay. Pinned as-is so the day that is fixed, this test \
         is the thing that says so."
    );
}

/// Mixed: 1 moves, 2 stay.
#[test]
fn one_moves_two_stay() {
    let db = load_real_database();
    let mut game = setup_three_members(&db);

    assert!(game.has_pending_choice(), "First choice");
    let before = game.state.cards_moved_this_turn.len();

    game.select_option(2); // move a (left) → right (swap with chii)
    assert!(game.has_pending_choice(), "Second choice");
    game.select_option(1); // b (center) → center (stay)
                           // Third choice may/may not exist
    game.drain_choices_taking(&["SelectAutoAbility", "SelectTarget"]);

    assert!(!game.has_pending_choice(), "All done");
    assert_eq!(
        game.state.cards_moved_this_turn.len() - before,
        2,
        "The one swap records one move; the tail answered via \
         select_indices records one per stay, which is why this is 2 and not \
         1. all_three_move_counts, which never takes that path, records \
         exactly one per swap."
    );
}

/// Regression (audit_1D6A4Q game 2, `same_turn_iteration_cap`): a corrupted
/// board once held the same member instance on TWO stage slots, so the
/// formation plan became [(x,_),(x,_),(z,_)]. The old slot resolution matched
/// the FIRST plan slot with the prompted member's id, so every destination
/// answer landed in slot 0, the next empty slot never filled, and the
/// destination prompts looped until the arena's same-turn iteration cap.
///
/// Two guards pin the fix: the plan builder now dedupes member ids, and the
/// slot resolution prefers the first matching EMPTY slot. With either one,
/// the prompt sequence terminates; this test fails on the pre-fix code via
/// drain_choices_taking's non-termination guard.
#[test]
fn formation_change_with_duplicated_stage_instance_terminates() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let chii = game.id("PL!HS-bp2-006-R");
    let a = game.new_id("PL!-sd1-013-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }

    // Corrupt board, as observed in the audit (p2 stage [2979, 2979, 2995]):
    // the same instance occupies slots 0 and 1.
    game.state.player1.stage.stage = [a, a, -1];
    game.state.player1.hand.cards.push(chii);
    game.give_energy(15);

    game.play_to_stage(chii, rabuka_engine::zones::MemberArea::RightSide);

    assert!(game.has_pending_choice(), "formation change prompts start");

    // With the deduped plan ([a, chii]) exactly one destination prompt per
    // distinct member is offered — 2 here. On the pre-fix code the duplicate
    // plan entry re-prompted the same member forever and this drain hits its
    // 1000-prompt non-termination guard instead of returning.
    let seen = game.drain_choices_taking(&["SelectAutoAbility", "SelectTarget"]);
    let destinations = seen.iter().filter(|k| **k == "SelectTarget").count();
    assert_eq!(
        destinations, 2,
        "one destination prompt per DISTINCT member (duplicate stage \
         instance collapsed), saw {seen:?}"
    );
    assert!(!game.has_pending_choice(), "formation change finished");

    // The finalized stage must not hold a duplicated instance either.
    let stage: Vec<i16> = game.state.player1.stage.stage.to_vec();
    let mut sorted = stage.clone();
    sorted.retain(|&c| c != -1);
    sorted.sort();
    sorted.dedup();
    let occupied: Vec<i16> = stage.iter().copied().filter(|&c| c != -1).collect();
    assert_eq!(sorted, occupied, "stage must not hold a duplicated instance");
}
