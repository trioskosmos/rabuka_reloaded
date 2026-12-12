/// Tests for the harness drains themselves.
///
/// `drain_choices_taking` is the replacement for the suite's blind
/// `while has_pending_choice() { select_indices(&[0]) }` loops, so the three
/// things worth pinning are: it answers with the first option (not with a
/// decline), it returns the kinds it answered, and it fails on a kind the caller
/// did not name. The last one is the whole point — a drain that answers anything
/// cannot tell a mistyped prompt from a correct answer.
use crate::helpers::*;

/// 日野下花帆 PL!HS-PR-016-PR: `{{live_start.png|ライブ開始時}}` 手札の同じ
/// ユニット名を持つカード2枚を控え室に置いてもよい. Three Printemps plus one
/// lilywhite in hand, so a qualifying pair exists and the cost is optional.
///
/// Chosen as the fixture because it raises a prompt that is BOTH real (two
/// prompts, proven by the per-card test) and skippable — which is what makes the
/// take-vs-decline distinction observable. The Mia draw-2/discard-2 ability is
/// not usable here: with an empty hand the engine auto-resolves the discard, so a
/// drain over it answers nothing at all.
///
/// Returns the game standing on the cost prompt and the hand size at that moment.
fn hanano_at_optional_pair_cost() -> (TestGame, usize) {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let hanano = game.id("PL!HS-PR-016-PR");
    let live = game.id("PL!-sd1-019-SD");
    let p_a = game.id("PL!-sd1-010-SD"); // Printemps
    let p_b = game.id("PL!-sd1-008-SD"); // Printemps
    let p_c = game.id("PL!-sd1-003-SD"); // Printemps
    let lily = game.id("PL!-sd1-013-SD"); // lilywhite

    game.state.player1.stage.stage[0] = hanano;
    for c in [live, p_a, p_b, p_c, lily] {
        game.state.player1.hand.cards.push(c);
    }
    let filler = game.id("PL!-sd1-002-SD");
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    for _ in 0..5 {
        game.pass(); // → LiveCardSetP1
    }
    game.set_live_card(live);
    game.pass(); // → P2
    game.pass(); // → FirstAttackerPerf, triggers ライブ開始時

    assert!(
        game.has_pending_choice(),
        "3 same-unit cards must raise the optional pair-cost prompt"
    );
    let before = game.state.player1.hand.cards.len();
    (game, before)
}

#[test]
fn drain_choices_taking_answers_named_prompts_and_reports_the_kinds() {
    let (mut game, before) = hanano_at_optional_pair_cost();

    let kinds = game.drain_choices_taking(&["SelectCard"]);

    assert!(
        !kinds.is_empty(),
        "the pair cost must actually have prompted — an empty drain would mean the \
         helper reported success without answering anything"
    );
    assert!(
        kinds.iter().all(|k| *k == "SelectCard"),
        "every answered prompt must be one of the named kinds, got {kinds:?}"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        before - 2,
        "the drain took the first option at each prompt, paying the 2-card cost"
    );
    assert!(
        !game.has_pending_choice(),
        "the drain must terminate with nothing parked"
    );
}

/// The failure this helper exists to catch: naming the wrong kind.
///
/// A blind loop would have answered this `SelectCard` with index 0 and carried
/// on; the test would then have asserted whatever came out. The panic names the
/// prompt it actually saw, which is the only way to tell "the prompt I expected"
/// from "a prompt I did not".
#[test]
#[should_panic(expected = "unexpected prompt SelectCard")]
fn drain_choices_taking_panics_on_a_kind_the_caller_did_not_name() {
    let (mut game, _before) = hanano_at_optional_pair_cost();
    game.drain_choices_taking(&["SelectTarget"]);
}

/// Why this helper exists instead of reusing `drain_choices`.
///
/// The pair cost is optional ("置いてもよい"), so the first prompt is skippable.
/// `drain_choices` declines skippable prompts by design — it leaves the hand
/// untouched and silently measures a different scenario. The blind loop this
/// helper replaces answered `[0]`, which takes the card. The two are not
/// interchangeable, and this test is what pins that difference down.
#[test]
fn drain_choices_taking_pays_a_cost_that_drain_choices_would_decline() {
    let (mut taking, before) = hanano_at_optional_pair_cost();
    taking.drain_choices_taking(&["SelectCard"]);
    assert_eq!(
        taking.state.player1.hand.cards.len(),
        before - 2,
        "taking the first option at every prompt pays the optional 2-card cost"
    );

    let (mut declining, before2) = hanano_at_optional_pair_cost();
    let drained = declining.drain_choices();
    assert!(
        drained.iter().all(|k| matches!(*k, "SelectCard")),
        "unexpected prompt kinds: {drained:?}"
    );
    assert_eq!(
        declining.state.player1.hand.cards.len(),
        before2,
        "drain_choices declines the skippable cost — the hand is untouched, which \
         is exactly why it cannot be used as a drop-in for a `[0]` loop"
    );
}
