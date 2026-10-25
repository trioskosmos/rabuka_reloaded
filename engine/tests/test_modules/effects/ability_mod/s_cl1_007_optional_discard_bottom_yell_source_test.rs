//! PL!S-cl1-007-CL 国木田花丸 — ライブ開始時, an optional discard cost that switches
//! the yell source to the deck bottom.
//!
//! {{live_start.png|ライブ開始時}}手札を1枚控え室に置いてもよい：ライブ終了時まで、自分の
//! エールは、デッキの上から行う代わりにデッキの下から行う。
//!
//! The modifier itself (「自分のエールは、デッキの上から行う代わりにデッキの下から
//! 行う」) is the same mechanic as the 常時 on PL!S-bp7-022-L 恋になりたいAQUARIUM,
//! which `ability_mod/constant_deck_bottom_yell_source_test.rs` already pins
//! exhaustively (six tests: bottom-reveal, top default, opponent scoping, short
//! deck, two consecutive yells, zone-leave revert, success-zone application).
//!
//! What is unique here — and what this file pins — is the LiveStart *cost-gated*
//! shape: the modifier only exists if the optional discard was PAID. The two
//! branches are the whole point:
//!
//! - pay  → the yell reveals from the deck BOTTOM (and the cost card is in the 控え室)
//! - decline → the yell reveals from the TOP, byte-identical to no ability at all
//!
//! A cost implementation that grants the modifier unconditionally, or that pays but
//! forgets the modifier, fails exactly one arm each.
//!
//! Interaction model (observed): the optional cost is a `SelectCard` over the hand
//! with `allow_skip`; paying is `select_indices(&[0])`, declining is
//! `select_indices(&[])`.
use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const MARU: &str = "PL!S-cl1-007-CL";
/// Deck-top filler (Aqours member).
const DECK_TOP: &str = "PL!S-sd1-001-SD";
/// Deck-bottom filler (虹ヶ咲 member — a different card so the reveal is visible).
const DECK_BOTTOM: &str = "PL!N-bp1-001-R";
/// The hand card that pays the optional cost.
const COST_CARD: &str = "PL!S-sd1-019-SD";

/// The reveal pool is set-based — the yell must reveal the bottom N cards (the
/// reveal order within the pool has no game semantics). Compare as sets.
fn same_set(a: &[i16], b: &[i16]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut sa = a.to_vec();
    let mut sb = b.to_vec();
    sa.sort_unstable();
    sb.sort_unstable();
    sa == sb
}

/// Stage 花丸, one cost card in hand, a 6-card deck: indices 0-2 TOP, 3-5 BOTTOM.
/// Returns `(maru, cost_card, top_three, bottom_three)` — every id the tests need,
/// because `TestGame::id` advances a per-card pool and a second `id(DECK_TOP)`
/// would be a DIFFERENT instance from the ones staged in the deck.
fn setup(game: &mut TestGame) -> (i16, i16, Vec<i16>, Vec<i16>) {
    let maru = game.id(MARU);
    let cost_card = game.id(COST_CARD);
    let top = [game.id(DECK_TOP), game.id(DECK_TOP), game.id(DECK_TOP)];
    let bottom = [game.id(DECK_BOTTOM), game.id(DECK_BOTTOM), game.id(DECK_BOTTOM)];
    game.state.player1.main_deck.cards.clear();
    game.state.player1.main_deck.cards.extend_from_slice(&top);
    game.state.player1.main_deck.cards.extend_from_slice(&bottom);
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(cost_card);
    game.state.player1.stage.stage[1] = maru;
    (maru, cost_card, top.to_vec(), bottom.to_vec())
}

fn yell_revealed(game: &mut TestGame, count: u8) -> Vec<i16> {
    let pid = game.state.player1.id.clone();
    // Snapshot the deck: the yell CONSUMES the revealed cards (deck -> resolution),
    // so a second observation must see the same deck or it reads a shifted pool.
    let deck_before = game.state.player1.main_deck.cards.clone();
    game.state.perform_cheer_check(&pid, count).unwrap();
    let revealed = game.state.resolution_zone.cards.iter().copied().collect();
    game.state.player1.main_deck.cards = deck_before;
    game.state.resolution_zone.cards.clear();
    revealed
}

#[test]
fn cl1_007_paid_cost_yells_from_the_deck_bottom() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let (maru, cost_card, _top, bottom) = setup(&mut game);

    fire_trigger(&mut game, maru, AbilityTrigger::LiveStart, "ライブ開始時");
    assert!(
        game.has_pending_choice(),
        "the optional discard cost must be offered"
    );
    game.select_indices(&[0]); // pay
    game.drain_auto_ability_choices();

    // The cost card is in the 控え室, not under the deck — this cost discards.
    let waitroom: Vec<i16> = game.state.player1.waitroom.cards.iter().copied().collect();
    assert!(
        waitroom.contains(&cost_card),
        "this cost DISCARDS to the 控え室 (unlike cl1-006's bottoming cost)"
    );

    let revealed = yell_revealed(&mut game, 3);
    assert!(
        same_set(&revealed, &bottom),
        "after paying, the yell must reveal the 3 BOTTOM cards, got {:?}",
        revealed
    );
}

#[test]
fn cl1_007_declined_cost_yells_from_the_deck_top() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let (maru, cost_card, top, _bottom) = setup(&mut game);

    fire_trigger(&mut game, maru, AbilityTrigger::LiveStart, "ライブ開始時");
    game.select_indices(&[]); // decline
    game.drain_auto_ability_choices();

    let hand: Vec<i16> = game.state.player1.hand.cards.iter().copied().collect();
    assert!(
        hand.contains(&cost_card),
        "declining leaves the cost card in hand"
    );

    let revealed = yell_revealed(&mut game, 3);
    assert_eq!(
        revealed,
        top,
        "with the cost declined there is no yell-source modifier: the yell reveals the \
         TOP cards, exactly as with no ability at all"
    );
}

/// EDGE: the modifier expires at live end. After `check_expired_effects` sees a
/// non-Live turn phase, the timed flag is dropped and the yell is back on the TOP.
#[test]
fn cl1_007_expiry_returns_the_yell_to_the_deck_top() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let (maru, _cost_card, top, bottom) = setup(&mut game);
    // Keep the modifier alive until we choose to expire it.
    game.state.current_turn_phase = rabuka_engine::core::types::TurnPhase::Live;

    fire_trigger(&mut game, maru, AbilityTrigger::LiveStart, "ライブ開始時");
    game.select_indices(&[0]); // pay
    game.drain_auto_ability_choices();
    let revealed = yell_revealed(&mut game, 3);
    assert!(
        same_set(&revealed, &bottom),
        "precondition: the paid modifier bottoms the yell"
    );

    // Live ends → the LiveEnd temporary effect expires.
    game.state.current_turn_phase =
        rabuka_engine::core::types::TurnPhase::FirstAttackerNormal;
    game.state.check_expired_effects();

    let revealed = yell_revealed(&mut game, 3);
    assert!(
        same_set(&revealed, &top),
        "after the modifier expires the yell must return to the TOP, got {:?}",
        revealed
    );
}

/// EDGE: the 常時 printing (PL!S-bp7-022-L 恋になりたいAQUARIUM) is ALSO live. The
/// timed flag expiring must not silence the constant: `revert_expired_effect`
/// returning true forces the recalculate, whose constant scan re-applies the 常時.
/// A revert that just clears both flags without the re-scan fails exactly here.
#[test]
fn cl1_007_expiry_does_not_silence_a_co_present_constant_source() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let (maru, _cost_card, top, bottom) = setup(&mut game);
    game.state.current_turn_phase = rabuka_engine::core::types::TurnPhase::Live;
    // The constant live sits in the success zone — refresh_yell_sources scans it.
    let constant = game.id("PL!S-bp7-022-L");
    game.state
        .player1
        .success_live_card_zone
        .cards
        .push(constant);

    fire_trigger(&mut game, maru, AbilityTrigger::LiveStart, "ライブ開始時");
    game.select_indices(&[0]); // pay
    game.drain_auto_ability_choices();
    let revealed = yell_revealed(&mut game, 3);
    assert!(
        same_set(&revealed, &bottom),
        "precondition: bottom while the timed modifier (or the constant) is active"
    );

    game.state.current_turn_phase =
        rabuka_engine::core::types::TurnPhase::FirstAttackerNormal;
    game.state.check_expired_effects();
    // The flags alone prove the fix: timed gone, constant re-applied by the
    // recalculate the revert's `true` triggered.
    assert!(
        !game.state.player1.timed_yell_from_bottom
            && game.state.player1.yell_from_bottom,
        "after expiry: timed must be false, the 常時 card's bottom must survive \
         (timed={:?}, yfb={:?})",
        game.state.player1.timed_yell_from_bottom,
        game.state.player1.yell_from_bottom
    );

    let revealed = yell_revealed(&mut game, 3);
    assert!(
        same_set(&revealed, &bottom),
        "the 常時 card still bottoms the yell after the timed modifier expires — \
         a revert that clears the constant too: revealed={:?} bottom={:?}",
        revealed,
        bottom
    );
    let _ = top; // the top pool is only a counterweight here
}
