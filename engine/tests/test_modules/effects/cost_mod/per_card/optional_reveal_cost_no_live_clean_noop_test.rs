//! PL!S-bp2-007-P 国木田花丸 (ab#1)
//! {{live_start.png|ライブ開始時}}手札のライブカードを1枚公開し、デッキの一番下に置いてもよい：
//! 自分のデッキの上からカードを2枚見る。その中から好きな枚数を好きな順番でデッキの上に置き、
//! 残りを控え室に置く。
//!
//! The reveal is an optional cost. With no live card in hand it cannot be paid,
//! which is a clean decline — not a failed ability resolution.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const HANAMARU: &str = "PL!S-bp2-007-P";

#[test]
fn live_start_optional_reveal_without_live_in_hand_is_clean_noop() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let hanamaru = game.id(HANAMARU);

    game.add_to_stage(MemberArea::Center, hanamaru);
    game.state.player1.hand.cards.clear();

    fire_live_start(&mut game, hanamaru);

    assert!(
        !game.has_pending_choice(),
        "an unpayable optional reveal is auto-declined, not prompted"
    );
    assert!(
        game.state.rule_log.iter().any(|l| l.contains("log_cost_skip:reason=no_cards_to_reveal")),
        "the auto-decline should be logged as a cost skip"
    );
    assert!(
        !game.event_trace_contains(&format!(
            "resolve FAIL card=Some({hanamaru}) idx=1 err=No cards to reveal"
        )),
        "an auto-declined optional reveal is a clean no-op, not a resolution failure"
    );
}

/// Drive the printed optional cost to completion. OBSERVED flow (measured):
/// no pay/skip gate — the optional reveal is a skippable SelectCard over the
/// hand (empty answer declines), followed by the look-and-reorder effect's
/// SelectCard prompts. The first prompt is answered per `pay`; later
/// SelectCard prompts take index 0. An unexpected prompt kind panics with
/// the live choice rather than being drained. Returns the prompt kinds seen.
fn drive_hanamaru_optional_cost(game: &mut TestGame, pay: bool) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut answered = 0usize;
    loop {
        let Some(choice) = game.state.get_pending_choice().cloned() else {
            break;
        };
        let first = answered == 0;
        seen.push(game.pending_choice_type().unwrap_or_default());
        answered += 1;
        assert!(
            answered <= 20,
            "runaway prompts while resolving Hanamaru LiveStart: {}",
            game.pending_choice_summary()
        );
        match choice {
            rabuka_engine::ability::types::Choice::SelectAutoAbility { .. } => {
                game.select_indices(&[])
            }
            rabuka_engine::ability::types::Choice::SelectCard { .. } => {
                if first && !pay {
                    game.select_indices(&[]); // decline the optional reveal
                } else {
                    game.select_indices(&[0]);
                }
            }
            other => panic!(
                "unexpected prompt while resolving Hanamaru LiveStart: {other:?}\n{}",
                game.pending_choice_summary()
            ),
        }
    }
    seen
}

#[test]
fn live_start_pay_reveal_puts_revealed_live_at_deck_bottom_then_looks() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let hanamaru = game.id(HANAMARU);
    let revealed_live = game.id("PL!-sd1-019-SD"); // simple live card for the hand
    let filler = game.id("PL!-sd1-010-SD");

    game.add_to_stage(MemberArea::Center, hanamaru);
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(revealed_live);
    game.state.player1.hand.cards.push(filler);

    // Known deck: two distinct top cards over a bottom sentinel.
    let top1 = game.new_id("PL!-sd1-014-SD");
    let top2 = game.new_id("PL!-sd1-015-SD");
    let bottom_sentinel = game.new_id("PL!-sd1-016-SD");
    game.state.player1.main_deck.cards = vec![top1, top2, bottom_sentinel].into();
    let waitroom_before = game.state.player1.waitroom.cards.len();

    fire_live_start(&mut game, hanamaru);
    let seen = drive_hanamaru_optional_cost(&mut game, true);
    assert!(
        seen.first().map(String::as_str) == Some("SelectCard") && seen.len() >= 2,
        "paying must answer the reveal SelectCard then the look prompts; saw {seen:?}"
    );

    // Printed cost outcome: the revealed live went to the BOTTOM of the deck
    // and left the hand. (Effect looks at the top 2 only; bottom is untouched.)
    assert_eq!(
        game.state.player1.main_deck.cards.last(),
        Some(&revealed_live),
        "revealed live must be at the deck bottom after paying the cost"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&revealed_live),
        "revealed live must have left the hand"
    );
    // Look effect fired: the two looked-at cards were resolved out of the
    // deck top (placed back on top in chosen order, or sent to waitroom) —
    // either way the sentinel is no longer at index 2 and cards conserved.
    assert_eq!(
        game.state.player1.main_deck.cards.len()
            + game.state.player1.waitroom.cards.len(),
        3 + 1 + waitroom_before,
        "deck+waitroom must conserve every card (3 deck + 1 paid live)"
    );
}

#[test]
fn live_start_decline_reveal_keeps_live_in_hand_and_deck_unchanged() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let hanamaru = game.id(HANAMARU);
    let revealed_live = game.id("PL!-sd1-019-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.add_to_stage(MemberArea::Center, hanamaru);
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(revealed_live);
    game.state.player1.hand.cards.push(filler);

    let top1 = game.new_id("PL!-sd1-014-SD");
    let top2 = game.new_id("PL!-sd1-015-SD");
    let bottom_sentinel = game.new_id("PL!-sd1-016-SD");
    game.state.player1.main_deck.cards = vec![top1, top2, bottom_sentinel].into();
    let deck_before = game.state.player1.main_deck.cards.clone();

    fire_live_start(&mut game, hanamaru);
    let seen = drive_hanamaru_optional_cost(&mut game, false);
    assert_eq!(
        seen,
        vec!["SelectCard".to_string()],
        "declining the reveal must end the ability after exactly one prompt"
    );

    assert!(
        game.state.player1.hand.cards.contains(&revealed_live),
        "declined reveal must leave the live in hand"
    );
    assert_eq!(
        game.state.player1.main_deck.cards, deck_before,
        "declined reveal must leave the deck exactly unchanged (no look either)"
    );
}
