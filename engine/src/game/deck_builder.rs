use crate::card::CardDatabase;
use crate::Arc;
use crate::HashMap;
use crate::VecDeque;
#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};

#[derive(Debug, Clone)]
pub struct Deck {
    pub main_deck: VecDeque<i16>,   // Card IDs
    pub energy_deck: VecDeque<i16>, // Card IDs
}

impl Deck {
    pub fn shuffle_main_deck(&mut self) {
        let mut cards: Vec<i16> = self.main_deck.drain(..).collect();
        crate::rng::shuffle_slice(&mut cards);
        self.main_deck = cards.into();
    }

    pub fn shuffle_energy_deck(&mut self) {
        let mut cards: Vec<i16> = self.energy_deck.drain(..).collect();
        crate::rng::shuffle_slice(&mut cards);
        self.energy_deck = cards.into();
    }
}

pub fn validate_deck_construction(
    card_db: &CardDatabase,
    card_numbers: &[String],
) -> Result<(), String> {
    validate_deck_construction_inner(card_db, card_numbers, true)
}

/// Same checks as [`validate_deck_construction`], but an ABSENT energy deck is
/// accepted: callers that auto-fill energy from the database (`set_deck` with
/// no `energy_deck` field, the legacy deck import) would otherwise be rejected
/// for a deck that is legal once the default energy is added. A partial energy
/// deck (1-11 cards) is still an error.
pub fn validate_deck_construction_allow_missing_energy(
    card_db: &CardDatabase,
    card_numbers: &[String],
) -> Result<(), String> {
    validate_deck_construction_inner(card_db, card_numbers, false)
}

fn validate_deck_construction_inner(
    card_db: &CardDatabase,
    card_numbers: &[String],
    require_energy: bool,
) -> Result<(), String> {
    let mut member_count = 0;
    let mut live_count = 0;
    let mut energy_count = 0;
    let mut copies_by_card_no: HashMap<String, usize> = HashMap::default();

    for requested_card_no in card_numbers {
        let template_id = card_db
            .get_card_id(requested_card_no)
            .ok_or_else(|| format!("Card not found: {}", requested_card_no))?;
        let card = card_db
            .get_card(template_id)
            .ok_or_else(|| format!("Card not found: {}", requested_card_no))?;
        // Base number, not printing: `-SD` + `-SRL` are the same card.
        let canonical_card_no = card.base_card_no();
        let copies = copies_by_card_no.entry(canonical_card_no.clone()).or_insert(0);
        *copies += 1;
        if *copies > 4 {
            return Err(format!(
                "Card {} has {} copies (maximum 4)",
                canonical_card_no, copies
            ));
        }

        match card.card_type {
            crate::card::CardType::Member => member_count += 1,
            crate::card::CardType::Live => live_count += 1,
            crate::card::CardType::Energy => energy_count += 1,
        }
    }

    if member_count != 48 {
        return Err(format!(
            "Member deck must contain exactly 48 cards (found {})",
            member_count
        ));
    }
    if live_count != 12 {
        return Err(format!(
            "Deck must contain exactly 12 live cards (found {})",
            live_count
        ));
    }
    if energy_count != 12 && !(energy_count == 0 && !require_energy) {
        return Err(format!(
            "Energy deck must contain exactly 12 cards (found {})",
            energy_count
        ));
    }

    Ok(())
}

pub struct DeckBuilder;

impl DeckBuilder {
    pub fn build_deck_from_database(
        card_db: &mut Arc<CardDatabase>,
        card_numbers: Vec<String>,
    ) -> Result<Deck, String> {
        let mut main_deck: VecDeque<i16> = VecDeque::new();
        let mut energy_deck: VecDeque<i16> = VecDeque::new();

        let mut member_count = 0;
        let mut live_count = 0;
        let mut energy_count = 0;
        let mut missing_cards: Vec<String> = Vec::new();

        for card_no in card_numbers {
            // Try to find card template ID
            let template_id = card_db.get_card_id(&card_no);

            if let Some(template_id) = template_id {
                // Create a unique instance ID for this card copy
                let card_id = Arc::make_mut(card_db).create_copy(template_id);
                if let Some(card) = card_db.get_card(card_id) {
                    match card.card_type {
                        crate::card::CardType::Member => {
                            main_deck.push_back(card_id);
                            member_count += 1;
                        }
                        crate::card::CardType::Live => {
                            main_deck.push_back(card_id);
                            live_count += 1;
                        }
                        crate::card::CardType::Energy => {
                            energy_deck.push_back(card_id);
                            energy_count += 1;
                        }
                    }
                }
            } else {
                missing_cards.push(card_no.clone());
            }
        }

        // Missing numbers are a HARD ERROR, not a debug log. Skipping them
        // silently builds a SHORTER deck with no error anywhere: a 60-card
        // decklist became 52 cards with ZERO live cards, and the resulting
        // game never ended (255 turns, no live ever in hand, hand hoarding to
        // 47). A deck that is silently not the deck you asked for invalidates
        // every number measured from it, so every entry point refuses it.
        if !missing_cards.is_empty() {
            let mut unique = missing_cards.clone();
            unique.sort_unstable();
            unique.dedup();
            return Err(format!(
                "{} card number(s) not in the database ({} distinct): {:?}",
                missing_cards.len(),
                unique.len(),
                &unique[..unique.len().min(6)]
            ));
        }

        let total_main = member_count + live_count;
        if total_main < 60 {
            log::debug!(
                "Warning: Main deck has {} cards (expected 60): {} member + {} live",
                total_main,
                member_count,
                live_count
            );
        }

        if live_count < 12 {
            log::debug!(
                "Warning: Main deck has {} live cards (expected 12)",
                live_count
            );
        }

        if member_count < 48 {
            log::debug!(
                "Warning: Main deck has {} member cards (expected 48)",
                member_count
            );
        }

        if energy_count != 12 {
            log::debug!(
                "Warning: Energy deck has {} energy cards (expected 12)",
                energy_count
            );
        }

        Ok(Deck {
            main_deck,
            energy_deck,
        })
    }

    pub fn add_default_energy_cards_from_database(
        deck: &mut Deck,
        card_db: &mut Arc<CardDatabase>,
    ) -> Result<(), String> {
        let current_count = deck.energy_deck.len();
        let needed = 12_usize.saturating_sub(current_count);

        if needed > 0 {
            // Find a template energy card.
            //
            // `HashMap::iter()` has no defined order, so `find` here was
            // first-match-wins over an arbitrary permutation of the whole card
            // database: the chosen template — and therefore the card id of all
            // 12 energy cards in every deck built by this path — changed from
            // process to process. Anything keyed on the energy card's id (an
            // ability, a cost, energy-deck order) then diverged between runs
            // from the same seed.
            //
            // `min_by_key` on the card number makes the choice a function of the
            // card data rather than of the map's iteration order.
            let template_energy_id = card_db
                .iter_cards()
                .filter(|(_, card)| card.is_energy())
                .min_by_key(|(_, card)| card.card_no.as_ref())
                .map(|(id, _)| id);

            if let Some(template_id) = template_energy_id {
                for _ in 0..needed {
                    let card_id = Arc::make_mut(card_db).create_copy(template_id);
                    deck.energy_deck.push_back(card_id);
                }
            } else {
                // Log HERE, not only at the call sites: most of them discard the
                // Result (.ok() / let _ =), so a missing energy template used to
                // start a game with zero energy and no line anywhere.
                log::error!(
                    "[DECK] no energy card template in the database - {} energy card(s) missing from this deck",
                    needed
                );
                return Err("No energy cards found in database".to_string());
            }
        }
        Ok(())
    }
}
