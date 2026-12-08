//! PL!-bp3-007-P 東條 希 — ライブ開始時 optional discard-2 cost → look 3, split
//! 1 to hand, 1 to deck top, 1 to waitroom.
//!
//! {{live_start.png|ライブ開始時}}手札を2枚控え室に置いてもよい：自分のデッキの上からカードを
//! 3枚見る。その中から1枚を手札に加え、1枚をデッキの上に置き、1枚を控え室に置く。
use crate::helpers::*;
use rabuka_engine::game_state::Phase;

const NOZOMI: &str = "PL!-bp3-007-P";
/// Ability-free live card used to enter FirstAttackerPerformance naturally.
const LIVE: &str = "PL!HS-bp1-019-SECL";
const FILLER: &str = "PL!-sd1-010-SD";

/// Stage Nozomi on player1's stage, advance to LiveCardSetFirstAttacker, set
/// `LIVE`, then leave deck & hand ready for the caller to seed exact cards
/// before entering `FirstAttackerPerformance` (which fires `LiveStart`).
fn setup_at_live_card_set() -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let nozomi = game.id(NOZOMI);
    game.assert_card_identity(nozomi, NOZOMI);
    let live = game.id(LIVE);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    game.state.player1.stage.stage = [nozomi, -1, -1];
    game.state.player1.hand.cards.push(live);

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    // Pass LiveCardSetFirstAttacker so the Rule 8.2.2 live-set draw happens
    // BEFORE the test seeds exact hand & deck-top cards.
    game.advance_to_phase(Phase::LiveCardSetSecondAttacker);
    game.state.player1.hand.cards.clear();
    (game, nozomi)
}

/// Enter `FirstAttackerPerformance` (firing Nozomi's real `LiveStart` window)
/// and answer the optional 2-card hand-discard cost.
fn enter_live_start_and_answer_cost(game: &mut TestGame, pay_with: Option<[usize; 2]>) {
    // Pass LiveCardSetSecondAttacker to enter FirstAttackerPerformance, which
    // triggers LiveStart.
    game.pass();
    assert_eq!(
        game.state.current_phase,
        Phase::FirstAttackerPerformance,
        "passing LiveCardSetSecondAttacker must enter FirstAttackerPerformance"
    );
    assert!(
        game.has_pending_choice(),
        "optional cost 「手札を2枚控え室に置いてもよい」 must be offered at LiveStart"
    );
    let ct = game.pending_choice_type().unwrap_or_default();
    assert_eq!(ct, "SelectCard", "cost is paid by selecting hand cards");
    if let Some(indices) = pay_with {
        game.select_indices(&indices);
    } else {
        game.select_indices(&[]); // decline
    }
}

#[test]
fn bp3_007_declining_optional_cost_does_nothing() {
    let (mut game, _nozomi) = setup_at_live_card_set();
    // Give the player enough hand cards that the optional cost is actually offered.
    let cost1 = game.new_id("PL!-sd1-010-SD");
    let cost2 = game.new_id("PL!-sd1-011-SD");
    game.state.player1.hand.cards.push(cost1);
    game.state.player1.hand.cards.push(cost2);

    let deck_before: Vec<i16> = game.state.player1.main_deck.cards.iter().copied().collect();
    let hand_before: Vec<i16> = game.state.player1.hand.cards.iter().copied().collect();
    let wr_before = game.state.player1.waitroom.cards.len();

    enter_live_start_and_answer_cost(&mut game, None);
    game.drain_choices_strict(&[], &[]);

    // Note: after LiveStart completes, performance proceeds to yell (Nozomi has
    // blade=3), so check hand (untouched) and waitroom (cost cards not discarded).
    assert_eq!(
        game.state.player1.hand.cards.iter().copied().collect::<Vec<i16>>(),
        hand_before,
        "declining the optional cost must not discard hand cards or add a looked card"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&cost1)
            && !game.state.player1.waitroom.cards.contains(&cost2),
        "declining the optional cost must not move cost cards to waitroom"
    );
    // Deck lost only the 3 yell cards from performance (or 0 if paused before yell),
    // never a card moved to hand.
    let deck_after_len = game.state.player1.main_deck.cards.len();
    assert!(
        deck_after_len == deck_before.len() || deck_after_len + 3 == deck_before.len(),
        "declining must not look-and-take from deck (before={}, after={}, wr_before={})",
        deck_before.len(),
        deck_after_len,
        wr_before
    );
    assert!(!game.has_pending_choice());
}

#[test]
fn bp3_007_paid_cost_looks_3_splits_to_hand_deck_top_and_waitroom() {
    let (mut game, _nozomi) = setup_at_live_card_set();

    // Three known cards on top of deck (index 0 = top).
    let top_a = game.new_id("PL!-sd1-001-SD"); // will go to hand
    let top_b = game.new_id("PL!-sd1-002-SD"); // will go to deck top (and be yelled first!)
    let top_c = game.new_id("PL!-sd1-003-SD"); // will go to waitroom (remaining)
    put_on_deck_top(&mut game, 0, top_c);
    put_on_deck_top(&mut game, 0, top_b);
    put_on_deck_top(&mut game, 0, top_a);
    // deck top is now [top_a, top_b, top_c, ...]

    // Two hand cards to pay the optional cost.
    let cost1 = game.new_id("PL!-sd1-010-SD");
    let cost2 = game.new_id("PL!-sd1-011-SD");
    game.state.player1.hand.cards.push(cost1);
    game.state.player1.hand.cards.push(cost2);

    enter_live_start_and_answer_cost(&mut game, Some([0, 1]));

    // After cost paid and look_at resolved, we should be asked to pick 1 to hand
    // from the looked-at cards.
    assert!(
        game.has_pending_choice(),
        "after paying cost and looking at 3, a selection for hand must be offered"
    );
    assert_eq!(game.pending_choice_type().as_deref(), Some("SelectCard"));
    // Pick top_a (index 0 in the looked-at set) for hand.
    game.select_indices(&[0]);

    // Now pick 1 to deck top from the remaining 2 looked-at cards.
    assert!(
        game.has_pending_choice(),
        "after picking hand card, a selection for deck top must be offered"
    );
    assert_eq!(game.pending_choice_type().as_deref(), Some("SelectCard"));
    // Remaining looked-at should be [top_b, top_c] (in order they were looked at).
    // Pick index 0 = top_b to go to deck top.
    game.select_indices(&[0]);

    game.drain_choices_strict(&[], &[]);

    // top_a went to hand; cost1 & cost2 left hand for waitroom.
    assert!(
        game.state.player1.hand.cards.contains(&top_a),
        "chosen card must move to hand"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&cost1)
            && !game.state.player1.hand.cards.contains(&cost2),
        "cost cards must be in waitroom, not hand"
    );
    assert!(game.state.player1.waitroom.cards.contains(&cost1));
    assert!(game.state.player1.waitroom.cards.contains(&cost2));
    assert!(
        game.state.player1.waitroom.cards.contains(&top_c),
        "remaining looked-at card must go to waitroom"
    );

    // Because LiveStart runs inside FirstAttackerPerformance, performance yells
    // immediately after LiveStart finishes: top_b (placed on deck top) is the
    // very first card yelled, or sits on deck top if performance hasn't yelled yet.
    if let Some(snap) = game.state.performance_snapshots.first() {
        assert_eq!(
            snap.yell_cards.first().map(|y| y.card_id),
            Some(top_b),
            "card placed on deck top during LiveStart must be the first card yelled"
        );
    } else {
        assert_eq!(
            game.state.player1.main_deck.cards.first().copied(),
            Some(top_b),
            "chosen card must be placed on top of deck"
        );
    }
    assert!(
        !game.has_pending_choice(),
        "no stray prompts after full resolution"
    );
}
