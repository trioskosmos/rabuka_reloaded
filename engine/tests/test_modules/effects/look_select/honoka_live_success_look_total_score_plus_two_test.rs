//! 高坂穂乃果 `PL!-bp5-001-R＋` ab#0 (ライブ成功時, idx 35 — Anniversary2026 QA):
//! optional discard 1: look at (total live score + 2) cards from deck
//! top, take 1 to hand, rest to waitroom.
//!
//! Real winning-live walks (the parser_e2e synthetic-dispatch tests pin
//! the dynamic-count parse; this file pins the same behaviour through
//! the public phase pipeline, incl. the decline and unpayable branches
//! they lack).
//!
//! Fixture notes (measured against the debug trace, 2026-12-11):
//! - The live cards are ABILITY-FREE (`PL!-bp4-026-L` score 1,
//!   `PL!-sd1-020-SD` score 2): a live with its own ライブ成功時 would
//!   enqueue a second look chain and steal the prompts.
//! - Two-member stage (Honoka blades 2 + provider blades 4): the yell
//!   reveals the top 6 deck cards into the waitroom before the
//!   LiveSuccess look, so the 12 distinct-prototype seeds sit below
//!   those 6 — seeds[6..] are the cards the look actually sees.
//!   Distinct prototypes because same-prototype `new_id` copies alias
//!   past the physical-copy pool depth.
//! - The walk uses `advance_to_phase` (the setsuna real-live idiom):
//!   a shield card on the deck top absorbs the Draw-phase draw, and
//!   in the unpayable branch the hand is staged empty at the
//!   determination window.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::game_state::Phase;
use rabuka_engine::zones::MemberArea;

const HONOKA: &str = "PL!-bp5-001-R\u{ff0b}";
const LIVE1: &str = "PL!-bp4-026-L"; // score 1, need h03+h06+h0, no abilities
const LIVE2: &str = "PL!-sd1-020-SD"; // score 2, need h01+h03+h0x3, no abilities
const PROVIDER: &str = "PL!-PR-004-PR"; // heart01x3, heart06x2, blades 4
const FILLER: &str = "PL!-sd1-010-SD"; // fill_decks_default prototype + cost fodder
/// 12 distinct prototypes (sd1-010 excluded: it is the fill prototype).
const SEED_NOS: [&str; 12] = [
    "PL!-sd1-001-SD",
    "PL!-sd1-002-SD",
    "PL!-sd1-003-SD",
    "PL!-sd1-004-SD",
    "PL!-sd1-005-SD",
    "PL!-sd1-006-SD",
    "PL!-sd1-007-SD",
    "PL!-sd1-008-SD",
    "PL!-sd1-009-SD",
    "PL!-sd1-011-SD",
    "PL!-sd1-012-SD",
    "PL!-sd1-013-SD",
];
/// Yell reveals this many deck-top cards (total stage blades 2 + 4).
const YELL_REVEALS: usize = 6;

fn advance_to_live_card_set_p1(game: &mut TestGame) {
    // The phase-advance helper drives the real pipeline (incl. the
    // Draw-phase draw for the active player) — hand-rolled pass()
    // sequences draw for the wrong seat.
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
}

/// Stage Honoka + one provider, seed the deck top, walk the set live
/// to victory determination. Returns (seeds, fodder_opt, live) where
/// the look sees `seeds[YELL_REVEALS..]`.
fn setup_walk(
    game: &mut TestGame,
    live_no: &str,
    with_fodder: bool,
) -> (Vec<i16>, Option<i16>, i16) {
    fill_decks_default(game);
    let seeds: Vec<i16> = SEED_NOS.iter().map(|no| game.id(no)).collect();
    for &id in seeds.iter().rev() {
        put_on_deck_top(game, 0, id);
    }
    // Shield on the very top: the Draw phase takes it into the hand
    // during the walk, leaving the seeds below untouched.
    let shield = game.id("PL!-sd1-014-SD");
    put_on_deck_top(game, 0, shield);
    let live = game.id(live_no);
    game.assert_card_identity(live, live_no);
    game.add_to_hand(live);

    let honoka = game.id(HONOKA);
    game.assert_card_identity(honoka, HONOKA);
    game.add_to_stage(MemberArea::LeftSide, honoka);
    let prov = game.id(PROVIDER);
    game.add_to_stage(MemberArea::Center, prov);

    let fodder = with_fodder.then(|| {
        let f = game.id(FILLER);
        game.add_to_hand(f);
        f
    });

    advance_to_live_card_set_p1(game);
    game.set_live_card(live);
    game.advance_to_phase(Phase::LiveVictoryDetermination);
    if !with_fodder {
        // Unpayable branch: stage an empty hand at the determination
        // window (the Draw-phase shield card goes to the waitroom).
        let drained: Vec<i16> = game.state.player1.hand.cards.drain(..).collect();
        game.state.player1.waitroom.cards.extend(drained);
    }
    game.pass();

    // Precondition pins: the yell consumed the top-6 seeds, so the
    // look targets are seeds[YELL_REVEALS..].
    assert!(
        game.state.player1.waitroom.cards.contains(&seeds[0]),
        "precondition: yell reveal moved the top seed to the waitroom"
    );
    assert!(
        game.state.player1.main_deck.cards.contains(&seeds[YELL_REVEALS]),
        "precondition: first look target survived the yell on the deck"
    );
    (seeds, fodder, live)
}

/// Answer the LiveSuccess chain by structured prompt kind:
/// hand-zone skippable SelectCard = the optional cost (pay picks the
/// fodder by identity; decline skips), looked_at SelectCard = the
/// look pick (by identity in `looked_at_cards`).
/// Returns (saw_cost_prompt, saw_look_prompt).
fn answer_chain(game: &mut TestGame, pay: bool, fodder: Option<i16>, want: Option<i16>) -> (bool, bool) {
    let mut saw_cost = false;
    let mut saw_look = false;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 12, "LiveSuccess chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard {
                zone,
                allow_skip,
                ..
            } if zone == "hand" => {
                assert!(allow_skip, "the optional cost must be skippable");
                saw_cost = true;
                if pay {
                    let fodder = fodder.expect("pay requires a seeded fodder");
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
            Choice::SelectCard { zone, .. } if zone == "looked_at" => {
                saw_look = true;
                let want = want.expect("look pick requires a target");
                let pos = game
                    .state
                    .looked_at_cards
                    .iter()
                    .position(|&c| c == want)
                    .expect("chosen seed must be among the looked-at cards");
                game.select_indices(&[pos]);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt in Honoka LiveSuccess chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    (saw_cost, saw_look)
}

#[test]
fn honoka_live_success_pay_looks_score_plus_two_takes_chosen() {
    let mut game = TestGame::new(load_real_database());
    let (seeds, fodder, _live) = setup_walk(&mut game, LIVE1, true);
    let fodder = fodder.expect("fodder seeded");
    let deck_before = game.state.player1.main_deck.cards.len();
    // Look sees seeds[6], seeds[7], seeds[8]; take the middle one.
    let (saw_cost, saw_look) =
        answer_chain(&mut game, true, Some(fodder), Some(seeds[YELL_REVEALS + 1]));

    assert!(saw_cost, "the optional discard cost must be offered");
    assert!(saw_look, "paying must open the look prompt");
    assert!(
        game.state.player1.hand.cards.contains(&seeds[YELL_REVEALS + 1]),
        "chosen looked card taken to hand"
    );
    for &rest in [&seeds[YELL_REVEALS], &seeds[YELL_REVEALS + 2]] {
        assert!(
            game.state.player1.waitroom.cards.contains(&rest),
            "unpicked looked cards go to the waitroom"
        );
    }
    assert!(
        game.state.player1.main_deck.cards.contains(&seeds[YELL_REVEALS + 3]),
        "4th seed was never looked at (score1+2 = look 3)"
    );
    assert!(!game.state.player1.waitroom.cards.contains(&seeds[YELL_REVEALS + 3]),
        "4th seed must not reach the waitroom");
    assert!(game.state.player1.waitroom.cards.contains(&fodder), "cost fodder discarded");
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 3,
        "exactly score+2 = 3 cards left the deck"
    );
}

#[test]
fn honoka_live_success_score_two_looks_four() {
    let mut game = TestGame::new(load_real_database());
    let (seeds, fodder, _live) = setup_walk(&mut game, LIVE2, true);
    let fodder = fodder.expect("fodder seeded");
    let deck_before = game.state.player1.main_deck.cards.len();

    let (saw_cost, saw_look) =
        answer_chain(&mut game, true, Some(fodder), Some(seeds[YELL_REVEALS + 2]));

    assert!(saw_cost && saw_look, "paying opens cost then look");
    assert!(
        game.state.player1.hand.cards.contains(&seeds[YELL_REVEALS + 2]),
        "chosen card taken"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 4,
        "score2+2 = look 4"
    );
    assert!(
        game.state.player1.main_deck.cards.contains(&seeds[YELL_REVEALS + 4]),
        "5th seed untouched (look was exactly 4)"
    );
}

#[test]
fn honoka_live_success_decline_pays_no_cost_no_look() {
    let mut game = TestGame::new(load_real_database());
    let (seeds, fodder, _live) = setup_walk(&mut game, LIVE1, true);
    let fodder = fodder.expect("fodder seeded");
    let deck_before = game.state.player1.main_deck.cards.len();
    let hand_before = game.state.player1.hand.cards.len();

    let (saw_cost, saw_look) = answer_chain(&mut game, false, Some(fodder), None);

    assert!(saw_cost, "the optional cost is offered before declining");
    assert!(!saw_look, "declining must skip the look entirely");
    assert!(
        game.state.player1.hand.cards.contains(&fodder),
        "declining keeps the would-be cost fodder in hand"
    );
    assert_eq!(game.state.player1.hand.cards.len(), hand_before, "no draw on decline");
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before,
        "no look on decline (deck untouched)"
    );
    assert!(game.state.player1.main_deck.cards.contains(&seeds[YELL_REVEALS]));
}

#[test]
fn honoka_live_success_no_fodder_cannot_pay_no_look() {
    let mut game = TestGame::new(load_real_database());
    let (seeds, fodder, _live) = setup_walk(&mut game, LIVE1, false);
    assert!(fodder.is_none());
    assert!(
        game.state.player1.hand.cards.is_empty(),
        "precondition: hand is empty at LiveSuccess (the drawn live was set)"
    );
    let deck_before = game.state.player1.main_deck.cards.len();

    let (saw_cost, saw_look) = answer_chain(&mut game, true, None, None);

    assert!(!saw_cost, "unpayable optional cost is never offered");
    assert!(!saw_look, "unpayable optional cost skips the look");
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before,
        "no look without paying"
    );
    assert!(!game.state.player1.hand.cards.contains(&seeds[YELL_REVEALS]));
}
