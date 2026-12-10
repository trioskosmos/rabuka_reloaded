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
fn materialize_limbo_revealed_drains_only_unlocated_limbo_kinds() {
    // Chained re-yell conservation loss (1FX70/2V22R): replaced yell cards
    // sit snapshot-only (in NO physical zone) when a boundary clear fires.
    // Materialize must send exactly those to the owner's waitroom, and
    // must NOT touch located cards or in-place (Ability/Cost) reveals.
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let limbo = game.new_id("PL!-sd1-010-SD");
    let located = game.new_id("PL!-sd1-010-SD");
    let in_place = game.new_id("PL!-sd1-010-SD");
    game.state.player1.waitroom.cards.push(located);
    game.state.player1.hand.cards.push(in_place);
    for (cid, rt) in [
        (limbo, RevealType::Yell),
        (located, RevealType::Yell),
        (in_place, RevealType::Ability),
    ] {
        game.state.revealed_cards.push(cid);
        game.state.revealed_card_meta.push(RevealedCardMeta {
            source: None,
            is_private: false,
            owner: Some(0),
            reveal_type: rt,
        });
    }

    game.state.materialize_limbo_revealed();

    assert!(
        game.state.player1.waitroom.cards.contains(&limbo),
        "true-limbo card materialized to owner waitroom"
    );
    assert_eq!(
        game.state
            .player1
            .waitroom
            .cards
            .iter()
            .filter(|&&c| c == located)
            .count(),
        1,
        "located card not drained a second time"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&in_place),
        "in-place reveal stays where it lives (hand)"
    );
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

#[test]
fn revealed_entry_rehomed_flags_limbo_card_refreshed_into_deck() {
    // arena_failure_g24: a yell-revealed card drained to the waitroom is
    // shuffled back into the deck by a refresh while its snapshot entry
    // persists. The entry must read as re-homed so neither the executor
    // prompt (source.rs) nor bot action generation (game_setup.rs)
    // offers it — executing the pick copied the card.
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let in_deck = game.new_id("PL!-sd1-010-SD");
    let in_waitroom = game.new_id("PL!-sd1-010-SD");
    let ability_kind = game.new_id("PL!-sd1-010-SD");
    game.state.player1.main_deck.cards.push(in_deck);
    game.state.player1.waitroom.cards.push(in_waitroom);
    game.state.player1.main_deck.cards.push(ability_kind);
    for (cid, owner, rt) in [
        (in_deck, 0u8, RevealType::Yell),
        (in_waitroom, 0u8, RevealType::Yell),
        (ability_kind, 0u8, RevealType::Ability),
    ] {
        game.state.revealed_cards.push(cid);
        game.state.revealed_card_meta.push(RevealedCardMeta {
            source: None,
            is_private: false,
            owner: Some(owner),
            reveal_type: rt,
        });
    }
    // Aliased fixture shape (kaguya pin): same id also sitting on stage.
    // Locate-by-id finds the stage copy first; only Deck counts as
    // re-homed, so this entry must stay eligible.
    let on_stage = game.new_id("PL!-sd1-010-SD");
    game.state.player1.stage.stage[0] = on_stage;
    game.state.revealed_cards.push(on_stage);
    game.state.revealed_card_meta.push(meta(0));
    // Hand re-home (arena_failure_g195): a look-and-select pick already
    // took this copy into hand; the snapshot entry must not offer it again.
    let in_hand = game.new_id("PL!-sd1-010-SD");
    game.state.player1.hand.cards.push(in_hand);
    game.state.revealed_cards.push(in_hand);
    game.state.revealed_card_meta.push(meta(0));
    // Untouched legacy entry: raw push, no meta at all. Must stay the
    // tail entry — meta slots are prefix-aligned by index.
    let untracked = game.new_id("PL!-sd1-010-SD");
    game.state.player1.main_deck.cards.push(untracked);
    game.state.revealed_cards.push(untracked);

    // Staleness is an LVD-window hazard (post-drain autos); during
    // Performance the limbo pool stays legitimately offerable.
    game.state.current_phase = rabuka_engine::game_state::Phase::LiveVictoryDetermination;
    assert!(game.state.revealed_entry_rehomed(0), "yell kind + in deck = re-homed");
    assert!(!game.state.revealed_entry_rehomed(1), "yell kind + in waitroom = still live snapshot");
    assert!(!game.state.revealed_entry_rehomed(2), "Ability in-place reveal in deck is legitimate");
    assert!(!game.state.revealed_entry_rehomed(3), "stage-aliased limbo entry stays eligible");
    assert!(game.state.revealed_entry_rehomed(4), "yell kind + in hand = re-homed");
    assert!(!game.state.revealed_entry_rehomed(5), "missing meta stays eligible (legacy fixtures)");
    assert!(!game.state.revealed_entry_rehomed(99), "out of bounds is not re-homed");
}
