//! PL!S-cl1-002-CL 桜内梨子 — ライブ成功時, revealed 『Aqours』 cards to the deck
//! bottom, up to three, in any order.
//!
//! {{live_success.png|ライブ成功時}}エールにより公開された自分のカードの中から、『Aqours』の
//! カードを3枚まで、好きな順番でデッキの下に置く。
//!
//! Three clauses, each independently unproven before this file:
//!
//! 1. the **『Aqours』 group filter** — the closest tested relative (PL!S-bp2-021-L)
//!    filters on card_type only, so a group-less implementation passes it. The
//!    discriminator reveals non-Aqours cards alongside the Aqours ones and pins
//!    the candidate count to the Aqours subset.
//! 2. the **3枚まで cap** — with exactly two Aqours cards revealed the cap never
//!    binds, so the count is additionally pinned through the prompt's `max_select`
//!    (count: 3 with only 2 candidates offered).
//! 3. the **好きな順番で deck_bottom destination** — the selected cards must land at
//!    the bottom of the deck in the chosen order, not in the 控え室 and not on top.
//!
//! Driven through the real live phase (`LiveCardSetFirstAttacker` →
//! `LiveVictoryDetermination`) with Riko staged as a member (base_heart:
//! heart02:1, heart04:1, heart05:1; blade=4) performing an ability-free
//! `HAPPY PARTY TRAIN` (need_heart: heart02:1, heart04:1, heart05:1).
use crate::helpers::*;
use rabuka_engine::game_state::Phase;

const RIKO: &str = "PL!S-cl1-002-CL";
/// Ability-free live card whose need_heart matches Riko's base_heart exactly.
const LIVE: &str = "PL!S-PR-022-PR";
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

/// Stage Riko on player1's stage, advance to `LiveCardSetFirstAttacker`, set
/// `LIVE`, seed the exact 4 yell cards on top of player1's deck (Riko has
/// blade=4), then advance into `LiveVictoryDetermination`.
fn run_live_with_yell(game: &mut TestGame, yell_cards: [i16; 4]) {
    let riko = game.id(RIKO);
    game.assert_card_identity(riko, RIKO);
    let live = game.id(LIVE);
    let filler = game.id(FILLER);
    fill_decks(game, filler);
    game.state.player1.stage.stage = [riko, -1, -1];
    game.state.player1.hand.cards.push(live);

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    // Pass LiveCardSetFirstAttacker so the Rule 8.2.2 draw happens BEFORE we
    // seed the exact 4 yell cards on top of deck.
    game.advance_to_phase(Phase::LiveCardSetSecondAttacker);
    game.state.player1.hand.cards.clear();

    for &cid in yell_cards.iter().rev() {
        put_on_deck_top(game, 0, cid);
    }

    game.advance_to_phase(Phase::LiveVictoryDetermination);
    // Execute LiveVictoryDetermination so LiveSuccess dispatches.
    game.pass();
    assert!(
        !game.state.performance_snapshots.is_empty(),
        "real performance must record a snapshot"
    );
    assert_eq!(
        game.state.performance_snapshots[0].yell_cards.len(),
        4,
        "Riko (blade=4) must yell exactly 4 cards"
    );
}

/// The 『Aqours』 filter: only Aqours cards among the revealed are candidates, and
/// the cap is 3 (offered as the prompt's max_select even with fewer candidates).
#[test]
fn cl1_002_only_aqours_revealed_cards_are_candidates() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let a = game.new_id(AQOURS_A);
    let b = game.new_id(AQOURS_B);
    let non1 = game.new_id(NON_AQOURS);
    let non2 = game.new_id(NON_AQOURS);
    // The non-Aqours card is revealed FIRST: a dropped filter would make it index 0.
    run_live_with_yell(&mut game, [non1, a, b, non2]);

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
        "4 cards are revealed but only the 2 『Aqours』 ones are candidates — a dropped \
         group filter would offer 4"
    );
    // The printed cap is 3枚まで; the prompt carries 3 even though only 2 cards
    // qualify (the engine does not clamp max_select to the candidate count here).
    // Pinning 3 catches a parse that read the cap as 1 or 2.
    assert_eq!(
        game.pending_choice_count(),
        3,
        "「3枚まで」 is the prompt's max_select"
    );
}

/// Selecting both Aqours cards puts them at the deck bottom in the chosen order;
/// the non-Aqours cards stay in the waitroom (their real physical location after yell).
#[test]
fn cl1_002_selected_aqours_cards_go_to_the_deck_bottom() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let a = game.new_id(AQOURS_A);
    let b = game.new_id(AQOURS_B);
    let non1 = game.new_id(NON_AQOURS);
    let non2 = game.new_id(NON_AQOURS);
    run_live_with_yell(&mut game, [non1, a, b, non2]);

    // Choose b first, then a — 「好きな順番で」 means the chosen order is the
    // placement order, so the bottom of the deck reads b, a.
    game.select_indices_sequential(&[1, 0]);
    game.drain_choices_strict(&[], &[]);

    let deck: Vec<i16> = game.state.player1.main_deck.cards.iter().copied().collect();
    let bottom_two: Vec<i16> = deck[deck.len() - 2..].to_vec();
    assert_eq!(
        names(&game, &bottom_two),
        names(&game, &[b, a]),
        "the two selected Aqours cards sit at the bottom of the deck in the chosen \
         order, deck_tail={:?}",
        names(&game, &deck[deck.len() - 3..])
    );
    let waitroom: Vec<i16> = game.state.player1.waitroom.cards.iter().copied().collect();
    assert!(
        waitroom.contains(&non1) && waitroom.contains(&non2),
        "unselected yell-revealed cards remain in waitroom"
    );
    assert!(
        !waitroom.contains(&a) && !waitroom.contains(&b),
        "selected cards moved to deck bottom, not left in waitroom"
    );
}

/// Declining (skipping the selection) moves nothing.
#[test]
fn cl1_002_declining_moves_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let a = game.new_id(AQOURS_A);
    let non1 = game.new_id(NON_AQOURS);
    let non2 = game.new_id(NON_AQOURS);
    let non3 = game.new_id(NON_AQOURS);
    run_live_with_yell(&mut game, [non1, a, non2, non3]);

    let deck_before: Vec<i16> = game.state.player1.main_deck.cards.iter().copied().collect();
    let wr_before: Vec<i16> = game.state.player1.waitroom.cards.iter().copied().collect();

    assert!(
        game.has_pending_choice(),
        "up-to-3 selection must offer a prompt even with 1 candidate"
    );
    game.select_indices(&[]); // skip
    game.drain_choices_strict(&[], &[]);

    let deck_after: Vec<i16> = game.state.player1.main_deck.cards.iter().copied().collect();
    let wr_after: Vec<i16> = game.state.player1.waitroom.cards.iter().copied().collect();
    assert_eq!(
        deck_after, deck_before,
        "skipping the selection leaves the deck untouched"
    );
    assert_eq!(
        wr_after, wr_before,
        "skipping the selection leaves the waitroom untouched"
    );
}
