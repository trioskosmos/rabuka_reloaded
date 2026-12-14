//! Loading deck cards out of the engine's compact binary blob.
//!
//! Both ports used to carry their own copy of this walk (the DS bin had it
//! inline; 3DS went through msgpack `cards.bin` instead). The blob path is
//! the one both machines can share: `card_binary` embeds `CARD_BLOB` in
//! rodata on every non-external build (DS and 3DS included), deck lists are
//! just card numbers, and the union of two decks decodes into unique
//! `Card`s with bytecode abilities attached — no runtime JSON parsing on
//! either machine.
//!
//! Matching folds both sides through [`crate::card_no::normalize_card_no`]:
//! the blob keeps the raw (sometimes fullwidth) numbers from `cards.json`,
//! deck lists are ASCII.

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

use rabuka_engine::card::Card;
use rabuka_engine::card_loader::CardLoader;
use rabuka_engine::core::card_binary;

use crate::card_no::normalize_card_no;

/// Build the union of the given decks' cards directly from the engine's
/// compact blob. `decks` is a list of card-number lists (one per deck);
/// duplicate numbers across (or within) decks decode once. Abilities are
/// attached from bytecode, matching the engine's embedded-data path.
pub fn load_deck_cards_from_blob(decks: &[&[&str]]) -> Vec<Card> {
    let mut wanted: BTreeSet<String> = BTreeSet::new();
    for deck in decks {
        for cn in *deck {
            wanted.insert(normalize_card_no(cn));
        }
    }
    // One scan of the blob, collecting matching record indices, then decode
    // only the hits (decoding every card to test membership would allocate
    // the whole database on a 4 MiB machine).
    let mut indices: Vec<usize> = Vec::with_capacity(wanted.len());
    for i in 0..card_binary::blob_card_count() {
        if wanted.is_empty() {
            break;
        }
        let Some(card) = card_binary::decode_card_from_blob(i) else {
            continue;
        };
        if wanted.remove(&normalize_card_no(card.card_no.as_ref())) {
            indices.push(i);
        }
    }
    let mut cards: Vec<Card> = Vec::with_capacity(indices.len());
    for idx in indices {
        if let Some(card) = card_binary::decode_card_from_blob(idx) {
            cards.push(card);
        }
    }
    CardLoader::attach_abilities(&mut cards);
    cards
}
