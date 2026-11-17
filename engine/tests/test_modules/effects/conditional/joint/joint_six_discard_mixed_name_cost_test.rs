/// Tests for LL-bp3-001-R+ (園田海未&津島善子&天王寺璃奈) — Multi-name joint card
///
/// Ab#0 (起動/ターン1回): Move 6 cards from discard to deck bottom
///   → activate up to 6 energy.
///
/// Ab#1 (ライブ開始時): Optional pay 6E → gain 3 blade until live end.
///
/// Q165: Don't need all three characters — any combination totaling 6 works.
/// Q62:  Multi-name card — has individual names.
//=====================================================================
use crate::helpers::*;

/// Without 6+ cards in discard, the ability creates no choice prompt
#[test]
fn joint_cost_requires_six_cards() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let joint = game.id("LL-bp3-001-R\u{ff0b}");

    game.state.player1.stage.stage[1] = joint;
    game.give_energy(5);

    // Put only 3 cards in discard
    for _ in 0..3 {
        game.state
            .player1
            .waitroom
            .cards
            .push(game.id("PL!-sd1-010-SD"));
    }

    // With < 6 cards the mandatory discard cost is refused BEFORE the ability
    // is queued. `try_activate_ability` must surface that refusal; the old
    // `activate_ability` call silently succeeded because discard-sourced costs
    // were missing from upfront validation (FINDINGS W10-DCV).
    let err = game
        .try_activate_ability(joint)
        .expect_err("the exact six-card discard cost is unpayable");
    assert!(
        err.contains("discard") && err.contains("need 6"),
        "the refusal names the unpayable discard cost, got: {err}"
    );

    assert!(
        !game.has_pending_choice(),
        "No choice prompt with < 6 matching cards"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        3,
        "Cards should remain in discard"
    );
}

/// With 6+ cards in discard, cost creates a choice
#[test]
fn joint_cost_accepts_mixed_six_card_names() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let joint = game.id("LL-bp3-001-R\u{ff0b}");
    let umi = game.id("PL!-PR-014-PR");
    let yoshiko = game.id("PL!S-sd1-015-SD");
    let rino = game.id("PL!N-bp7-021-N");

    game.state.player1.stage.stage[1] = joint;
    for _ in 0..2 {
        game.state.player1.waitroom.cards.push(umi);
        game.state.player1.waitroom.cards.push(yoshiko);
        game.state.player1.waitroom.cards.push(rino);
    }

    game.activate_ability(joint);
    assert!(
        !game.has_pending_choice(),
        "exactly six valid mixed-name cards resolve without a choice"
    );

    assert!(game.state.player1.waitroom.cards.is_empty());
    assert_eq!(game.state.player1.main_deck.cards.len(), 6);
    assert_eq!(game.state.player1.main_deck.cards.iter().filter(|&&id| id == umi).count(), 2);
    assert_eq!(game.state.player1.main_deck.cards.iter().filter(|&&id| id == yoshiko).count(), 2);
    assert_eq!(game.state.player1.main_deck.cards.iter().filter(|&&id| id == rino).count(), 2);
}

#[test]
fn joint_cost_creates_choice_with_7_matching_cards() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let joint = game.id("LL-bp3-001-R\u{ff0b}");

    game.state.player1.stage.stage[1] = joint;
    game.give_energy(5);

    // Put 7 cards matching the character filter (more than count=6 -> creates a choice)
    let sonoda_umi = game.id("PL!-PR-014-PR");
    for _ in 0..7 {
        game.state.player1.waitroom.cards.push(sonoda_umi);
    }

    game.activate_ability(joint);

    // Should create a pending choice (SelectCard from discard)
    assert!(
        game.has_pending_choice(),
        "Should create a choice to select 6 cards from discard"
    );
}
