//! Regression pin: `GameState::purge_revealed_snapshot` drops every
//! snapshot entry for a card that an effect has physically transferred,
//! keeping `revealed_cards`/`revealed_card_meta` prefix-aligned and
//! clearing the per-seat cheer buffers.
//!
//! Origin: `arena_failure_g7` (105F20, seed 101) — Mia Taylor's
//! LiveSuccess effect moved PL!N-bp7-025-L waitroom → deck_top, but the
//! yell snapshot still listed it, so Poppin' Up!'s revealed→hand move in
//! the same auto stack copied it a second time (card in both `main_deck`
//! and `hand`; conservation gate). The transfer primitives now purge the
//! snapshot on take; this pins the primitive itself.

use rabuka_engine::game_state::{RevealType, RevealedCardMeta};

use crate::helpers::{load_real_database, TestGame};

fn meta(owner: u8) -> RevealedCardMeta {
    RevealedCardMeta {
        source: None,
        is_private: false,
        owner: Some(owner),
        reveal_type: RevealType::Yell,
    }
}

#[test]
fn purge_revealed_snapshot_removes_all_occurrences_and_keeps_meta_aligned() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let a = game.new_id("PL!-sd1-010-SD");
    let b = game.new_id("PL!-sd1-010-SD");
    // Snapshot: [a (p1), b (p2), a again (p1)] — duplicate occurrence
    // included deliberately: purge must remove EVERY occurrence, as the
    // aliased-id fixtures that produced the original bug could produce.
    game.state.revealed_cards.push(a);
    game.state.revealed_cards.push(b);
    game.state.revealed_cards.push(a);
    game.state.revealed_card_meta.push(meta(0));
    game.state.revealed_card_meta.push(meta(1));
    game.state.revealed_card_meta.push(meta(0));
    game.state.player1_cheer_revealed_cards.push(a);
    game.state.player1_cheer_revealed_cards.push(b);
    game.state.player2_cheer_revealed_cards.push(a);

    game.state.purge_revealed_snapshot(a);

    assert_eq!(game.state.revealed_cards.len(), 1);
    assert_eq!(game.state.revealed_cards[0], b);
    assert_eq!(game.state.revealed_card_meta.len(), 1);
    assert_eq!(game.state.revealed_card_meta[0].owner, Some(1));
    assert!(!game.state.player1_cheer_revealed_cards.contains(&a));
    assert!(game.state.player1_cheer_revealed_cards.contains(&b));
    assert!(!game.state.player2_cheer_revealed_cards.contains(&a));
}

#[test]
fn purge_revealed_snapshot_absent_card_is_noop() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let a = game.new_id("PL!-sd1-010-SD");
    let absent = game.new_id("PL!-sd1-010-SD");
    game.state.revealed_cards.push(a);
    game.state.revealed_card_meta.push(meta(0));
    game.state.player1_cheer_revealed_cards.push(a);

    game.state.purge_revealed_snapshot(absent);

    assert_eq!(game.state.revealed_cards.len(), 1);
    assert_eq!(game.state.revealed_cards[0], a);
    assert_eq!(game.state.revealed_card_meta.len(), 1);
    assert!(game.state.player1_cheer_revealed_cards.contains(&a));
}
