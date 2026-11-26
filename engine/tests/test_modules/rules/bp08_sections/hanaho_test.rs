//! PL!HS-bp8-009-N — 登場: optional cost≤9 member from discard to deck top.
//! Split out of `ver109_bp08_test.rs` (section 27); assertions unchanged.
//!
//! The bound case puts the EXCLUDED card first in the discard, so an unfiltered
//! candidate list hands back index 0 and moves the wrong card.
use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    game
}

const HANAHO: &str = "PL!HS-bp8-009-N"; // cost 4, ab#0: optional discard → deck top
const COST_9_MEMBER: &str = "PL!N-bp1-018-N"; // qualifies (cost 9 <= 9)
const COST_10_MEMBER: &str = "PL!N-bp1-003-P"; // excluded by 「コスト9以下」
const A_LIVE_CARD: &str = "PL!-bp8-019-L"; // excluded by 「メンバーカード」

/// Stage 日野下花帆 with `discard` seeded, so her 登場 ability fires. Returns the
/// game plus the ids in discard order, so a test can name the card it expects.
fn hanaho_play(discard: &[&str]) -> (TestGame, Vec<i16>) {
    let mut game = setup();
    let hanaho = game.id(HANAHO);
    game.add_to_hand(hanaho);
    game.give_energy(20);
    let mut ids = Vec::new();
    for no in discard {
        let id = game.id(no);
        game.state.player1.waitroom.cards.push(id);
        ids.push(id);
    }
    game.play_to_stage(hanaho, MemberArea::Center);
    (game, ids)
}

#[test]
fn hanaho_puts_a_cost_nine_member_from_the_discard_on_top_of_the_deck() {
    let (mut game, ids) = hanaho_play(&[COST_9_MEMBER]);
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "「…してもよい」 must be offered as a card selection"
    );
    game.select_indices(&[0]);
    game.drain_auto_ability_choices();
    assert_eq!(
        game.state.player1.main_deck.cards.first().copied(),
        Some(ids[0]),
        "「デッキの一番上に置く」 — the chosen card becomes the top card"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&ids[0]),
        "and it leaves the discard"
    );
}

#[test]
fn hanaho_may_decline_and_nothing_moves() {
    let (mut game, ids) = hanaho_play(&[COST_9_MEMBER]);
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "the offer is unconditional even when the discard has a legal card"
    );
    game.select_indices(&[]);
    game.drain_auto_ability_choices();
    assert!(
        game.state.player1.waitroom.cards.contains(&ids[0]),
        "declining leaves the discard untouched"
    );
}

#[test]
fn hanaho_offers_only_members_of_cost_nine_or_less() {
    // The cost-10 member sits FIRST, so index 0 is the wrong card unless the
    // bound is applied.
    let (mut game, ids) = hanaho_play(&[COST_10_MEMBER, COST_9_MEMBER]);
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "a cost-9 member is available, so the offer must appear"
    );
    game.select_indices(&[0]);
    game.drain_auto_ability_choices();
    assert_eq!(
        game.state.player1.main_deck.cards.first().copied(),
        Some(ids[1]),
        "「コスト9以下」 — the cost-10 member is never a candidate"
    );
}

#[test]
fn hanaho_cannot_take_a_live_card_from_the_discard() {
    let (mut game, ids) = hanaho_play(&[A_LIVE_CARD]);
    game.drain_auto_ability_choices();
    assert!(
        game.state.player1.waitroom.cards.contains(&ids[0]),
        "「メンバーカード1枚」 — a live card stays in the discard"
    );
}
