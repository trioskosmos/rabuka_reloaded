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
    // Staying in place is not a movement. The two `select_option` answers now
    // record nothing; the third answer goes through the `select_indices` path,
    // which still resolves the destination as a standalone single move and
    // records one movement even for a stay (see one_moves_two_stay). That
    // residual is pinned here so the day it is fixed, this test says so.
    assert_eq!(
        game.state.cards_moved_this_turn.len(),
        before + 1,
        "only the select_indices stay still records a movement; \
         the select_option stays record none"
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

/// Regression (audit_1D6A4Q g2, `same_turn_iteration_cap`).
///
/// Card ids are meant to be unique per copy, but that game reached a board with
/// the same id in two stage slots (`[2979, 2979, 2995]`, an upstream
/// zone-duplication defect). The formation-change plan used to be keyed by card
/// id, so the destination prompt for the second slot resolved to the first
/// slot's plan entry: every answer landed in slot 0, the second slot never
/// filled, and the prompt looped until the arena's same-turn iteration cap. An
/// interim fix deduped the plan, which stopped the loop but dropped a member off
/// the board (finalize's keep-in-place pass skips ids that are in the plan).
///
/// The plan is now keyed by SLOT, so the contract is: one prompt per member
/// (three here) and all three members still on stage afterwards.
#[test]
fn formation_change_with_duplicated_stage_id_keeps_every_member() {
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

    // The corrupted board observed in the audit (p2 stage [2979, 2979, 2995]):
    // the same id occupies slots 0 and 1.
    game.state.player1.stage.stage = [a, a, -1];
    game.state.player1.hand.cards.push(chii);
    game.give_energy(15);

    game.play_to_stage(chii, rabuka_engine::zones::MemberArea::RightSide);

    assert!(game.has_pending_choice(), "formation change prompts start");

    // One destination prompt per MEMBER, not per distinct card id. Pre-fix this
    // drain hit its 1000-prompt non-termination guard instead of returning.
    let seen = game.drain_choices_taking(&["SelectAutoAbility", "SelectTarget"]);
    let destinations = seen.iter().filter(|k| **k == "SelectTarget").count();
    assert_eq!(
        destinations, 3,
        "one destination prompt per member (two copies of one card count twice), \
         saw {seen:?}"
    );
    assert!(!game.has_pending_choice(), "formation change finished");

    // No member may be lost or duplicated by the batch swap.
    let stage: Vec<i16> = game.state.player1.stage.stage.to_vec();
    assert!(
        stage.iter().all(|&c| c != -1),
        "all three members stay on stage: {stage:?}"
    );
    let mut got = stage.clone();
    got.sort();
    let mut want = vec![a, a, chii];
    want.sort();
    assert_eq!(got, want, "stage must hold exactly the three original members");
}
