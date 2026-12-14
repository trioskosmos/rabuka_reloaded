//! The baked per-deck index table is the compact path's only source of deck
//! cards: `load_two_decks` uses it on every no-serde target (GBA/DS/PS1/...).
//!
//! It replaced `DECK_CARD_BLOBS`, which embedded a private CARD-format copy of
//! every deck — 598 MB for 1,267 decks — and overflowed the GBA ROM by 620 MB.
//! The table is now 74 KiB on top of the one shared 711 KiB `CARD_BLOB`.
//!
//! `tools/test_bake_deck_cards.py` checks the generated table against
//! `cards/build/cards.bin` and every deck file. These tests check the *Rust*
//! reader, which is the half that actually runs in the game.

use rabuka_engine::core::card_binary::{
    blob_card_count, decode_card_from_blob, decode_deck_cards, deck_count,
};
use rabuka_engine::decks_cards_gen::DECK_COUNT;

#[test]
fn a_deck_table_header_matches_the_generated_deck_count() {
    assert_eq!(deck_count(), DECK_COUNT);
    assert!(deck_count() >= 1267, "all deck files must be present");
}

#[test]
fn every_baked_deck_decodes_to_real_distinct_cards() {
    // One decode pass over the full blob gives the set of legal card numbers.
    // Comparing against it catches an index baked against a stale cards.bin —
    // the exact failure mode the old per-deck blobs could hide.
    let mut legal = std::collections::HashSet::new();
    for i in 0..blob_card_count() {
        if let Some(card) = decode_card_from_blob(i) {
            legal.insert(card.card_no.to_string());
        }
    }
    assert!(!legal.is_empty(), "CARD_BLOB did not decode");

    for deck in 0..deck_count() {
        let cards = decode_deck_cards(deck);
        assert!(!cards.is_empty(), "deck {deck} decoded to no cards");

        let mut seen = std::collections::HashSet::new();
        for card in cards {
            let no = card.card_no.to_string();
            assert!(legal.contains(&no), "deck {deck} has unknown card {no}");
            assert!(seen.insert(no.clone()), "deck {deck} repeats {no}");
        }
    }
}

#[test]
fn an_out_of_range_deck_is_empty_not_a_panic() {
    assert!(decode_deck_cards(deck_count()).is_empty());
    assert!(decode_deck_cards(usize::MAX).is_empty());
}
