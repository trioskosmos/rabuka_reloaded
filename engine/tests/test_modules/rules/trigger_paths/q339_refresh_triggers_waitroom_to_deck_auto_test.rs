//! Q339 — 日野下花帆 `PL!HS-bp8-001-R` ab#1:
//! 「【自動】【ターン1回】自分の控え室にあるカードがデッキに置かれたとき、
//!   ライブ終了時まで、[ブレード][ブレード][ブレード]を得る。」
//!
//! Official QA Q339: 「このメンバーの【自動】能力はリフレッシュによって誘発しますか？」
//! → はい、誘発します。
//!
//! A refresh (rule 10.2.2.1: main deck empty and waitroom non-empty → the
//! waitroom is shuffled onto the deck bottom) moves waitroom cards into the
//! deck.  The printed trigger clause does not care WHICH rule moved them, so
//! the refresh is an instance of 「控え室にあるカードがデッキに置かれた」.
//!
//! Three cases, because the interesting failure is not "does it fire" but
//! "does it fire on the right thing":
//!
//! * a real yell-driven refresh → +3 blades (Q339's literal case)
//! * no refresh (deck never empties) → no grant
//! * exactly ONE grant per refresh — the ability is 【ターン1回】

use crate::helpers::*;

/// 日野下花帆 — printed blade 3, so a granted [ブレード]×3 takes her to 6.
const HANAHO: &str = "PL!HS-bp8-001-R";

/// A member with no abilities at all, used to stock the waitroom.
const FILLER: &str = "PL!-sd1-010-SD";

/// A live card with no live-start ability, so the performance phase adds no
/// noise of its own.
const LIVE: &str = "PL!-sd1-022-SD";

/// Build a board where 花帆 sits in the centre and the yell is about to run.
///
/// `deck_cards` / `waitroom_cards` decide whether the yell forces a refresh.
/// 花帆 prints blade 3, so the yell reveals three cards; the engine refreshes
/// whenever it finds the main deck empty with a non-empty waitroom
/// (rule 10.2.2.1).  A one-card deck is therefore the exact knife edge: the
/// turn's draw step empties it, and the FIRST yell card triggers the refresh.
/// Starting from an empty deck would NOT work as a premise — the turn's own
/// draw step refreshes before the live ever starts, so the assertion would
/// pass with the yell playing no part.
fn board(deck_cards: usize, waitroom_cards: usize) -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let filler = game.new_id(FILLER);
    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..20 {
        game.state.player2.main_deck.cards.push(filler);
    }

    let hanaho = game.new_id(HANAHO);
    game.state.player1.stage.stage = [-1, hanaho, -1];

    for _ in 0..deck_cards {
        let c = game.new_id(FILLER);
        game.state.player1.main_deck.cards.push(c);
    }
    for _ in 0..waitroom_cards {
        let c = game.new_id(FILLER);
        game.state.player1.waitroom.cards.push(c);
    }

    // The live card the turn will run.
    let live = game.new_id(LIVE);
    game.state.player1.hand.cards.push(live);

    (game, hanaho)
}

/// Drive the turn through the yell so a refresh can happen, then drain
/// whatever the 自動 queued.
fn run_live(game: &mut TestGame) {
    let live = game.state.player1.hand.cards[0];
    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(rabuka_engine::game_state::Phase::FirstAttackerPerformance);
    // `advance_to_phase` stops ON the performance phase; the yell runs on the
    // pass that leaves it (`Phase::FirstAttackerPerformance` arm →
    // `execute_performance_phase`). Without this pass nothing is revealed and
    // the test would be asserting on a live that never happened.
    game.pass();
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
}

/// Q339 literal case: the main deck is empty and the waitroom is not, so the
/// yell forces a refresh — which must count as 「控え室にあるカードがデッキに
/// 置かれた」 and grant +3 blades.
#[test]
fn q339_refresh_during_yell_triggers_the_auto_ability() {
    let (mut game, hanaho) = board(3, 6);

    // Premise: the refresh is actually going to happen DURING THE YELL — a
    // one-card deck, stocked waitroom, and no refresh yet.  Without the last
    // clause the turn's own draw step could be the thing that refreshed, and
    // the test would pass or fail for the wrong reason.
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        3,
        "Q339 premise: the deck must hold exactly as many cards as the yell will \
         reveal (花帆 prints blade 3), so the LAST yell card is the one that \
         empties it and the refresh happens inside the yell"
    );
    assert!(
        !game.state.player1.waitroom.cards.is_empty(),
        "Q339 premise: the waitroom must hold cards for a refresh to happen"
    );
    assert!(
        !game.state.player1.deck_refreshed_this_turn,
        "Q339 premise: no refresh may have happened BEFORE the yell"
    );

    // Premise: no blade has been GRANTED yet (`assert_blade` reads the granted
    // modifier, not the printed 3).
    game.assert_blade(hanaho, 0, "Q339 premise: 花帆 starts with no granted blade");

    run_live(&mut game);

    assert!(
        game.state.player1.deck_refreshed_this_turn,
        "Q339 premise: a refresh must have happened during the yell"
    );
    game.assert_blade(
        hanaho,
        3,
        "Q339: a refresh moves waitroom cards into the deck, so the 自動 fires \
         and 花帆 gains [ブレード]×3",
    );
}

/// Q339 negative control: no refresh, no grant.  The deck never empties, so the
/// waitroom is never touched and the trigger condition never occurs.
#[test]
fn q339_no_refresh_means_no_grant() {
    let (mut game, hanaho) = board(20, 6);

    assert!(
        !game.state.player1.main_deck.cards.is_empty(),
        "Q339 control premise: a stocked deck must not refresh"
    );

    run_live(&mut game);

    assert!(
        !game.state.player1.deck_refreshed_this_turn,
        "Q339 control premise: no refresh may happen"
    );
    game.assert_blade(
        hanaho,
        0,
        "Q339 control: without a refresh the 自動 must not fire (no granted blade)",
    );
}

/// Q339 edge: the ability is 【ターン1回】, so a single refresh grants the
/// blades exactly ONCE — not once per card that moved.
#[test]
fn q339_one_grant_per_refresh_not_per_card() {
    let (mut game, hanaho) = board(3, 8);

    // Eight waitroom cards move at once.  If the engine paid per moved card the
    // member would gain 8×3 blades; the ruling and 【ターン1回】 allow one grant.
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        8,
        "Q339 premise: several cards must move in the one refresh"
    );

    run_live(&mut game);

    game.assert_blade(
        hanaho,
        3,
        "Q339: 【ターン1回】 — one refresh, one grant of [ブレード]×3, however \
         many cards moved",
    );
}
