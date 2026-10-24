//! PL!S-cl1-002-CL 桜内梨子 — ライブ成功時, revealed 『Aqours』 cards to the deck
//! bottom, up to three, in any order.
//!
//! {{live_success.png|ライブ成功時}}エールにより公開された自分のカードの中から、『Aqours』の
//! カードを3枚まで、好きな順番でデッキの一番下に置く。
//!
//! Three clauses, each independently unproven before this file:
//!
//! 1. the **『Aqours』 group filter** — the closest tested relative (PL!S-bp2-021-L)
//!    filters on card_type only, so a group-less implementation passes it. The
//!    discriminator reveals a non-Aqours card alongside the Aqours ones and pins the
//!    candidate count to the Aqours subset.
//! 2. the **3枚まで cap** — with exactly two Aqours cards revealed the cap never
//!    binds, so the count is additionally pinned through the prompt's `max_select`
//!    (count: 3 with only 2 candidates offered).
//! 3. the **好きな順番で deck_bottom destination** — the selected cards must land at
//!    the bottom of the deck in the chosen order, not in the 控え室 and not on top.
//!
//! The yell/reveal setup is driven directly: the live is placed in the success zone
//! and `revealed_cards` is seeded from a constructed yell, then the LiveSuccess
//! trigger fires. That isolates the ability from the live-phase walk.
use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const RIKO: &str = "PL!S-cl1-002-CL";
/// Aqours members — the legal selections.
const AQOURS_A: &str = "PL!S-sd1-019-SD";
const AQOURS_B: &str = "PL!S-sd1-020-SD";
/// μ's — fails the group filter and nothing else.
const NON_AQOURS: &str = "PL!-sd1-010-SD";
const FILLER: &str = "PL!-sd1-010-SD";

fn card_no_of(game: &TestGame, id: i16) -> String {
    game.db.get_card(id).unwrap().card_no.to_string()
}

fn names(game: &TestGame, ids: &[i16]) -> Vec<String> {
    ids.iter().map(|&c| card_no_of(game, c)).collect()
}

/// Stage the live in the success zone with `revealed` as the yell's revealed cards.
fn setup(game: &mut TestGame, revealed: &[i16]) -> i16 {
    let riko = game.id(RIKO);
    let filler = game.new_id(FILLER);
    game.state.player1.main_deck.cards.clear();
    for _ in 0..8 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.player1.success_live_card_zone.cards.push(riko);
    game.state.revealed_cards.clear();
    game.state.revealed_cards.extend_from_slice(revealed);
    riko
}

fn fire_live_success(game: &mut TestGame, riko: i16) {
    let card = game.state.card_database.get_card(riko).unwrap();
    let ab = card
        .resolved_abilities()
        .find(|a| a.triggers.as_deref() == Some("ライブ成功時"))
        .expect("PL!S-cl1-002-CL should have a ライブ成功時 ability");
    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_ability(
        format!("{}_{}", card.card_no, ab.full_text),
        AbilityTrigger::LiveSuccess,
        pid.clone(),
        Some(card.card_no.to_string()),
        Some(riko),
        None,
        None,
    );
    game.state.process_pending_auto_abilities(&pid);
}

/// The 『Aqours』 filter: only Aqours cards among the revealed are candidates, and
/// the cap is 3 (offered as the prompt's max_select even with fewer candidates).
#[test]
fn cl1_002_only_aqours_revealed_cards_are_candidates() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let a = game.id(AQOURS_A);
    let b = game.id(AQOURS_B);
    let non = game.id(NON_AQOURS);
    // The non-Aqours card is revealed FIRST: a dropped filter would make it index 0.
    let riko = setup(&mut game, &[non, a, b]);

    fire_live_success(&mut game, riko);

    assert!(
        game.has_pending_choice(),
        "with Aqours cards revealed the LiveSuccess selection must be offered"
    );
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "the selection is a SelectCard over the revealed cards"
    );
    assert_eq!(
        game.pending_choice_option_count(),
        Some(2),
        "3 cards are revealed but only the 2 『Aqours』 ones are candidates — a dropped \
         group filter would offer 3"
    );
    // The printed cap is 「3枚まで」; the prompt carries 3 even though only 2 cards
    // qualify (the engine does not clamp max_select to the candidate count here).
    // Pinning 3 catches a parse that read the cap as 1 or 2.
    assert_eq!(
        game.pending_choice_count(),
        3,
        "「3枚まで」 is the prompt's max_select"
    );
}

/// Selecting both Aqours cards puts them at the deck bottom in the chosen order;
/// the non-Aqours card stays where it was.
#[test]
fn cl1_002_selected_aqours_cards_go_to_the_deck_bottom() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let a = game.id(AQOURS_A);
    let b = game.id(AQOURS_B);
    let non = game.id(NON_AQOURS);
    let riko = setup(&mut game, &[non, a, b]);

    fire_live_success(&mut game, riko);
    // Choose b first, then a — 「好きな順番で」 means the chosen order is the
    // placement order, so the bottom of the deck reads b, a.
    game.select_indices_sequential(&[1, 0]);
    game.drain_auto_ability_choices();

    let deck: Vec<i16> = game.state.player1.main_deck.cards.iter().copied().collect();
    let bottom_two: Vec<i16> = deck[deck.len() - 2..].to_vec();
    assert_eq!(
        names(&game, &bottom_two),
        names(&game, &[b, a]),
        "the two selected Aqours cards sit at the bottom of the deck in the chosen \
         order, deck_tail={:?}",
        names(&game, &deck[deck.len() - 3..])
    );
    // The non-Aqours card was never a candidate: it stays in the revealed set,
    // not in the deck and not in the 控え室.
    let revealed: Vec<i16> = game.state.revealed_cards.iter().copied().collect();
    assert!(
        revealed.contains(&non),
        "the non-Aqours card is not selectable and must remain revealed"
    );
    let waitroom: Vec<i16> = game.state.player1.waitroom.cards.iter().copied().collect();
    assert!(
        !waitroom.contains(&a) && !waitroom.contains(&b),
        "this ability moves to the deck BOTTOM, not the 控え室"
    );
}

/// Declining (skipping the selection) moves nothing.
#[test]
fn cl1_002_declining_moves_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let a = game.id(AQOURS_A);
    let non = game.id(NON_AQOURS);
    let riko = setup(&mut game, &[non, a]);
    let deck_before: Vec<i16> = game.state.player1.main_deck.cards.iter().copied().collect();

    fire_live_success(&mut game, riko);
    game.select_indices(&[]); // skip
    game.drain_auto_ability_choices();

    let deck_after: Vec<i16> = game.state.player1.main_deck.cards.iter().copied().collect();
    assert_eq!(
        deck_after, deck_before,
        "skipping the selection leaves the deck untouched"
    );
}
