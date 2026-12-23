//! GBA Deck Builder — custom deck creation saved to SRAM.
//!
//! Since GBA lacks the 3DS's QR reader, players build decks here. The
//! builder uses a 5-field input system (Name, Series, Rarity, Card, Qty)
//! with Left/Right to switch fields and Up/Down to change values. Decks
//! are written to SRAM via the `sav` codec and appear in DeckSelect.
//!
//! NOTE: Energy cards are NOT in the builder's card list. They are auto-generated
//! by the engine at match start (12 energy cards per player per Rule 6.1.1.3).
//! The builder only shows Member and Live cards (non-energy).

extern crate alloc;

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use alloc::format;
use alloc::vec;

use rabuka_engine::card::CardType;
use rabuka_engine::core::card_binary::{decode_card_from_blob, blob_card_count};
use rabuka_engine::game::sav::{encode_sav, SavDeck};
// The navigation tables live in the engine (single source of truth); the
// reorder tool parses them from there too, so the menu and the tool agree.
use rabuka_engine::game::deck_ordering::{
    GBA_RARITY_LIST as RARITY_LIST, GBA_SERIES_LIST as SERIES_LIST,
};

use crate::display::Display;
use crate::gba_ui::InputSource;
use crate::input::Button;

/// Maximum cards in a deck (matches SAV format).
const MAX_DECK_CARDS: usize = 72;
/// Official deck construction rules (Rule 6.1.1):
/// - Exactly 48 member cards
/// - Exactly 12 live cards
/// - Energy deck = 12 energy cards (handled by engine)
const REQUIRED_MEMBER_CARDS: usize = 48;
const REQUIRED_LIVE_CARDS: usize = 12;
const REQUIRED_MAIN_DECK: usize = REQUIRED_MEMBER_CARDS + REQUIRED_LIVE_CARDS; // 60
/// Maximum deck name length (matches SAV_NAME_LEN = 32, 31 chars + NUL).
const MAX_NAME_LEN: usize = 31;
/// Recent picks to show.
const RECENT_PICKS: usize = 8;
/// Maximum copies of a single card (Rule 6.1.1.2).
const MAX_COPIES: u8 = 4;

/// Legality check result.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Legality {
    Legal,
    WrongMemberCount { current: usize },
    WrongLiveCount { current: usize },
    TooManyCopies { card_no: String, count: u8 },
}

impl Legality {
    fn message(&self) -> &'static str {
        // Bilingual via the UI language (crate::lang::tr).
        use crate::lang::tr;
        match self {
            Legality::Legal => tr("Legal", "OK"),
            Legality::WrongMemberCount { current: _ } => {
                tr("Member cards: need exactly 48", "メンバーは48枚必要")
            }
            Legality::WrongLiveCount { current: _ } => {
                tr("Live cards: need exactly 12", "ライブは12枚必要")
            }
            Legality::TooManyCopies { card_no: _, count: _ } => {
                tr("Max 4 copies per card base", "同名は最大4枚まで")
            }
        }
    }

    fn detail(&self) -> Option<String> {
        // format! needs literal templates, so branch per language.
        let ja = crate::lang::current_lang() == rabuka_engine::game::language::Lang::Japanese;
        match self {
            Legality::WrongMemberCount { current } => Some(if ja {
                format!("(現在{}枚)", current)
            } else {
                format!("(have {})", current)
            }),
            Legality::WrongLiveCount { current } => Some(if ja {
                format!("(現在{}枚)", current)
            } else {
                format!("(have {})", current)
            }),
            Legality::TooManyCopies { card_no, count } => Some(if ja {
                format!("{}: {}枚", card_no, count)
            } else {
                format!("{}: {} copies", card_no, count)
            }),
            Legality::Legal => None,
        }
    }

    fn is_legal(&self) -> bool {
        matches!(self, Legality::Legal)
    }
}

/// Check deck legality per official rules (Rule 6.1.1).
/// Main deck: exactly 48 member + exactly 12 live = 60 total.
/// Energy deck: exactly 12 energy (handled by engine).
/// Max 4 copies per card_no (Rule 6.1.1.2).
fn check_legality(cards: &[(String, u8)], all_cards: &[CardEntry]) -> Legality {
    // Count member and live cards
    let mut member_count: usize = 0;
    let mut live_count: usize = 0;
    
    for (no, qty) in cards {
        if let Some(entry) = all_cards.iter().find(|c| c.card_no == *no) {
            match entry.card_type {
                CardType::Member => member_count += *qty as usize,
                CardType::Live => live_count += *qty as usize,
                CardType::Energy => {} // not in main deck
            }
        }
    }
    
    // Rule 6.1.1.2: Max 4 copies per card base (across all rarities)
    // Aggregate copies by base card number
    let mut base_counts: alloc::collections::BTreeMap<String, u8> = alloc::collections::BTreeMap::new();
    for (no, qty) in cards {
        let base = extract_base_card_no(no);
        *base_counts.entry(base).or_insert(0) += *qty;
    }
    for (base, total) in base_counts {
        if total > MAX_COPIES {
            return Legality::TooManyCopies { card_no: base, count: total };
        }
    }
    
    // Rule 6.1.1.1: Exactly 48 member cards
    if member_count != REQUIRED_MEMBER_CARDS {
        return Legality::WrongMemberCount { current: member_count };
    }
    
    // Rule 6.1.1.1: Exactly 12 live cards
    if live_count != REQUIRED_LIVE_CARDS {
        return Legality::WrongLiveCount { current: live_count };
    }
    
    Legality::Legal
}

/// Auto-fix suggestions for illegal decks.
/// Returns up to 3 suggested card numbers to add/replace. Cards already
/// in the deck are never suggested (suggesting an owned card, possibly
/// already at max copies, helps nobody).
fn suggest_fixes(legality: &Legality, cards: &[(String, u8)], all_cards: &[CardEntry], filtered_cards: &[String]) -> Vec<String> {
    let owned = |no: &str| cards.iter().any(|(c, _)| c == no);
    match legality {
        Legality::WrongMemberCount { current } => {
            // Need more/fewer member cards - suggest member cards from filtered list
            let diff = (REQUIRED_MEMBER_CARDS as isize - *current as isize).abs() as usize;
            filtered_cards.iter()
                .filter(|no| !owned(no))
                .filter_map(|no| all_cards.iter().find(|c| c.card_no == *no))
                .filter(|c| c.card_type == CardType::Member)
                .take(diff.min(3))
                .map(|c| c.card_no.clone())
                .collect()
        }
        Legality::WrongLiveCount { current } => {
            // Need more/fewer live cards - suggest live cards from filtered list
            let diff = (REQUIRED_LIVE_CARDS as isize - *current as isize).abs() as usize;
            filtered_cards.iter()
                .filter(|no| !owned(no))
                .filter_map(|no| all_cards.iter().find(|c| c.card_no == *no))
                .filter(|c| c.card_type == CardType::Live)
                .take(diff.min(3))
                .map(|c| c.card_no.clone())
                .collect()
        }
        Legality::TooManyCopies { card_no, count } => {
            if crate::lang::current_lang() == rabuka_engine::game::language::Lang::Japanese {
                vec![format!("{}を{}枚から4枚に減らす", card_no, count)]
            } else {
                vec![format!("Reduce {} from {} to 4", card_no, count)]
            }
        }
        Legality::Legal => vec![],
    }
}

/// Character set for deck name input (GBA has no keyboard).
const NAME_CHARSET: &[char] = &[
    'A','B','C','D','E','F','G','H','I','J','K','L','M','N','O','P','Q','R','S','T','U','V','W','X','Y','Z',
    'a','b','c','d','e','f','g','h','i','j','k','l','m','n','o','p','q','r','s','t','u','v','w','x','y','z',
    '0','1','2','3','4','5','6','7','8','9',
    '-','+','!','_',' ',
    'あ','い','う','え','お','か','き','く','け','こ','さ','し','す','せ','そ','た','ち','つ','て','と','な','に','ぬ','ね','の',
    'は','ひ','ふ','へ','ほ','ま','み','む','め','も','や','ゆ','よ','ら','り','る','れ','ろ','わ','を','ん',
    'ア','イ','ウ','エ','オ','カ','キ','ク','ケ','コ','サ','シ','ス','セ','ソ','タ','チ','ツ','テ','ト','ナ','ニ','ヌ','ネ','ノ',
    'ハ','ヒ','フ','ヘ','ホ','マ','ミ','ム','メ','モ','ヤ','ユ','ヨ','ラ','リ','ル','レ','ロ','ワ','ヲ','ン',
];

/// Current field being edited.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    DeckName,
    Series,
    Rarity,
    Card,
    Quantity,
}

/// Series groups (maps to Card.group) - imported above from the engine.
///
/// Rarity suffixes from card_no - imported above from the engine.

/// Pre-decoded card entry for the deck builder.
struct CardEntry {
    card_no: String,
    name: String,
    series: String,
    group: String,
    card_type: CardType,
}

/// Deck builder state machine.
pub struct DeckBuilder<'a, 'd, I: InputSource> {
    display: &'a mut Display<'d>,
    input: &'a mut I,

    // All non-energy cards decoded from ROM blob
    all_cards: Vec<CardEntry>,

    // Deck being built
    deck_name: String,
    cards: Vec<(String, u8)>, // (card_no, quantity)
    legality: Legality,        // Current legality status
    suggestions: Vec<String>,  // Auto-fix suggestions

    // UI state
    field: Field,
    series_idx: usize,
    rarity_idx: usize,
    card_idx: usize,
    quantity: u8,

    // Name input
    name_cursor: usize,
    name_char_idx: usize,

    // Recent picks (last 8)
    recent_picks: Vec<(String, u8)>,

    // Filtered card list (card numbers matching series+rarity)
    filtered_cards: Vec<String>,
}

impl<'a, 'd, I: InputSource> DeckBuilder<'a, 'd, I> {
    pub fn new(display: &'a mut Display<'d>, input: &'a mut I) -> Self {
        // Decode all cards from ROM blob once at startup
        let all_cards = Self::load_all_cards();

        let mut builder = Self {
            display,
            input,
            all_cards,
            deck_name: String::new(),
            cards: Vec::new(),
            legality: Legality::WrongMemberCount { current: 0 },
            suggestions: Vec::new(),
            field: Field::DeckName,
            series_idx: 0,
            rarity_idx: 0,
            card_idx: 0,
            quantity: 1,
            name_cursor: 0,
            name_char_idx: 0,
            recent_picks: Vec::new(),
            filtered_cards: Vec::new(),
        };
        builder.update_suggestions();
        builder.rebuild_filtered();
        builder
    }

    /// Load all non-energy cards from the ROM blob.
    fn load_all_cards() -> Vec<CardEntry> {
        let count = blob_card_count();
        let mut entries = Vec::new();
        for idx in 0..count {
            if let Some(card) = decode_card_from_blob(idx) {
                if card.card_type != CardType::Energy {
                    entries.push(CardEntry {
                        card_no: card.card_no.to_string(),
                        name: card.name.to_string(),
                        series: card.series.to_string(),
                        group: card.group.to_string(),
                        card_type: card.card_type,
                    });
                }
            }
        }
        entries
    }

    /// Run the deck builder loop. Returns true if a deck was saved, false
    /// if aborted with Start (no exit path used to exist — an illegal deck
    /// trapped the player, since A:save refuses and nothing else leaves).
    pub fn run(&mut self) -> bool {
        loop {
            self.render();
            self.input.poll();

            // Start aborts from any field without saving (checked before the
            // per-field handlers; the detail popup consumes Start itself to
            // close, so this only fires at top level).
            if self.input.just_pressed(Button::Start) {
                return false;
            }

            // Handle input based on current field
            match self.field {
                Field::DeckName => {
                    if self.handle_name_input() {
                        return true; // Saved
                    }
                }
                Field::Series => {
                    if self.handle_series_input() {
                        return true;
                    }
                }
                Field::Rarity => {
                    if self.handle_rarity_input() {
                        return true;
                    }
                }
                Field::Card => {
                    if self.handle_card_input() {
                        return true;
                    }
                }
                Field::Quantity => {
                    if self.handle_quantity_input() {
                        return true;
                    }
                }
            }

            self.display.wait();
        }
    }

    /// Rebuild filtered card list based on current series/rarity.
    fn rebuild_filtered(&mut self) {
        self.filtered_cards.clear();
        let series = SERIES_LIST[self.series_idx];
        let rarity = RARITY_LIST[self.rarity_idx];

        for entry in &self.all_cards {
            // Check series match
            let series_match = match series {
                "PR" => entry.series.contains("PR") || entry.group.contains("PR"),
                "Other" => {
                    !matches!(entry.group.as_str(), "μ's" | "Aqours" | "虹ヶ咲" | "Liella!" | "蓮ノ空")
                }
                _ => entry.group == series,
            };
            if !series_match {
                continue;
            }

            // Check rarity match (from card_no suffix)
            let rarity_match = entry.card_no.ends_with(&format!("-{}", rarity))
                || entry.card_no.ends_with(&format!("-{}", rarity.replace('＋', "+")));
            if !rarity_match {
                continue;
            }

            self.filtered_cards.push(entry.card_no.clone());
        }

        // Clamp card_idx
        if self.card_idx >= self.filtered_cards.len() {
            self.card_idx = self.filtered_cards.len().saturating_sub(1);
        }
    }

    /// Get total cards in deck (sum of quantities).
    fn total_cards(&self) -> usize {
        self.cards.iter().map(|(_, q)| *q as usize).sum()
    }

    /// Find card entry by card_no.
    fn find_card(&self, card_no: &str) -> Option<&CardEntry> {
        self.all_cards.iter().find(|e| e.card_no == card_no)
    }

    /// Show card detail screen using CardEntry data.
    fn show_card_detail(&mut self, card_no: &str) {
        if let Some(entry) = self.find_card(card_no) {
            // Build detail lines manually from CardEntry
            let mut lines: Vec<String> = Vec::new();
            lines.push(format!("[{}] {}", entry.card_no, entry.name));
            lines.push(format!("Series: {}  Group: {}", entry.series, entry.group));
            
            // Card type specific info
            match entry.card_type {
                rabuka_engine::card::CardType::Member => {
                    lines.push("Type: Member".to_string());
                    // Note: CardEntry doesn't have cost/hearts/blade - would need to add them
                }
                rabuka_engine::card::CardType::Live => {
                    lines.push("Type: Live".to_string());
                }
                rabuka_engine::card::CardType::Energy => {
                    lines.push("Type: Energy".to_string());
                }
            }
            lines.push("".to_string());
            lines.push("A/B/L/R/Start: Close".to_string());

            // Use the generic detail screen
            self.display.reset_vram();
            let mut scroll = 0usize;
            const VISIBLE: usize = 8;
            
            // Convert lines to wrapped format
            let wrapped_lines: Vec<String> = lines.iter()
                .flat_map(|l| Display::wrap_pane(l, 17))
                .collect();
            
            self.display.render_card_detail(None, &wrapped_lines, scroll);
            
            loop {
                self.input.poll();
                if self.input.just_pressed(Button::Up) && scroll > 0 {
                    scroll -= 1;
                    self.display.render_card_detail(None, &wrapped_lines, scroll);
                } else if self.input.just_pressed(Button::Down) && scroll + VISIBLE < wrapped_lines.len() {
                    scroll += 1;
                    self.display.render_card_detail(None, &wrapped_lines, scroll);
                } else if self.input.just_pressed(Button::A)
                    || self.input.just_pressed(Button::B)
                    || self.input.just_pressed(Button::L)
                    || self.input.just_pressed(Button::R)
                    || self.input.just_pressed(Button::Start)
                {
                    self.display.reset_vram();
                    return;
                }
                self.display.wait();
            }
        }
    }

    /// Add a card to the deck.
    fn add_card(&mut self, card_no: String, qty: u8) {
        // Check total copies across all rarities of same base card (Rule 6.1.1.2)
        let base_no = extract_base_card_no(&card_no);
        let mut total_copies = 0;
        for (existing_no, existing_qty) in &self.cards {
            if extract_base_card_no(existing_no) == base_no {
                total_copies += *existing_qty;
            }
        }
        
        // Auto-trim to max 4 copies across all rarities
        let available_slots = 4u8.saturating_sub(total_copies);
        if available_slots == 0 {
            return; // Already at max for this card base
        }
        let actual_qty = qty.min(available_slots);
        
        // Check if already in deck (same exact card_no)
        for (existing_no, existing_qty) in &mut self.cards {
            if existing_no == &card_no {
                let new_qty = (*existing_qty + actual_qty).min(4);
                *existing_qty = new_qty;
                self.update_recent(card_no, new_qty);
                self.legality = check_legality(&self.cards, &self.all_cards);
                self.update_suggestions();
                return;
            }
        }
        
        // New card
        if self.cards.len() < MAX_DECK_CARDS && self.total_cards() + actual_qty as usize <= MAX_DECK_CARDS {
            self.cards.push((card_no.clone(), actual_qty));
            self.update_recent(card_no, actual_qty);
            self.legality = check_legality(&self.cards, &self.all_cards);
            self.update_suggestions();
        }
}

    fn update_recent(&mut self, card_no: String, qty: u8) {
        // Remove if already in recent
        self.recent_picks.retain(|(n, _)| n != &card_no);
        // Add to front
        self.recent_picks.insert(0, (card_no, qty));
        if self.recent_picks.len() > RECENT_PICKS {
            self.recent_picks.truncate(RECENT_PICKS);
        }
    }

    fn update_suggestions(&mut self) {
        self.suggestions = suggest_fixes(
            &self.legality,
            &self.cards,
            &self.all_cards,
            &self.filtered_cards,
        );
    }

    /// Remove the last-added deck entry (B undo). Shared by the Card and
    /// Quantity fields.
    fn pop_last(&mut self) {
        if let Some((last_no, _)) = self.cards.pop() {
            self.recent_picks.retain(|(n, _)| n != &last_no);
            // Update legality
            self.legality = check_legality(&self.cards, &self.all_cards);
            self.update_suggestions();
        }
    }

    /// Sort key: type order (Member=0, Live=1, Energy=2) then card_no.
    fn sort_key(&self, card_no: &str) -> (u8, String) {
        let type_order = self.find_card(card_no).map(|e| match e.card_type {
            CardType::Member => 0,
            CardType::Live => 1,
            CardType::Energy => 2,
        }).unwrap_or(3);
        (type_order, card_no.to_string())
    }

    /// Get sorted deck cards for display.
    fn sorted_deck(&self) -> Vec<(String, u8)> {
        let mut entries = self.cards.clone();
        entries.sort_by(|a, b| {
            let ka = self.sort_key(&a.0);
            let kb = self.sort_key(&b.0);
            ka.cmp(&kb)
        });
        entries
    }

    /// Try to save deck to SRAM. Merges with existing slots by name
    /// (same name replaces, new names append up to the 8-deck image cap)
    /// so saving never wipes the other custom decks or converter decks.
    fn try_save(&mut self) -> bool {
        if self.cards.is_empty() {
            return false;
        }

        // Block saving illegal decks
        if !self.legality.is_legal() {
            return false;
        }

        let mut cards: Vec<String> = Vec::new();
        for (no, qty) in &self.cards {
            for _ in 0..*qty {
                cards.push(no.clone());
            }
        }
        let deck = SavDeck {
            name: self.deck_name.clone(),
            cards,
        };
        // Validate the single deck first (fail loud, write nothing).
        if encode_sav(core::slice::from_ref(&deck)).is_err() {
            return false;
        }

        use crate::sram::{read_sav_decks, write_sav};
        use rabuka_engine::game::sav::{encode_sav as encode_all, MAX_SAV_DECKS};
        let mut decks = read_sav_decks();
        match decks.iter_mut().find(|d| d.name == deck.name) {
            Some(slot) => *slot = deck,
            None => {
                if decks.len() >= MAX_SAV_DECKS {
                    return false;
                }
                decks.push(deck);
            }
        }
        match encode_all(&decks) {
            Ok(sav_bytes) => {
                write_sav(&sav_bytes);
                true
            }
            Err(_) => false,
        }
    }

    // Input handlers return true if builder should exit (deck saved)
    fn handle_name_input(&mut self) -> bool {
        if self.input.just_pressed(Button::Left) {
            if self.name_cursor > 0 {
                self.name_cursor -= 1;
                self.name_char_idx = NAME_CHARSET.iter().position(|&c| {
                    self.deck_name.chars().nth(self.name_cursor) == Some(c)
                }).unwrap_or(0);
            } else {
                self.field = Field::Quantity; // Wrap to last field
            }
        } else if self.input.just_pressed(Button::Right) {
            // Character count, not byte length: one Japanese char is 3 bytes.
            if self.name_cursor < self.deck_name.chars().count() {
                self.name_cursor += 1;
                self.name_char_idx = NAME_CHARSET.iter().position(|&c| {
                    self.deck_name.chars().nth(self.name_cursor) == Some(c)
                }).unwrap_or(0);
            } else if self.name_cursor < MAX_NAME_LEN {
                // Add new character at end
                self.deck_name.push(NAME_CHARSET[0]);
                self.name_cursor += 1;
                self.name_char_idx = 0;
            } else {
                self.field = Field::Series; // Wrap to next field
            }
        } else if self.input.just_pressed(Button::Up) {
            // Up = previous (matches every engine list: cursor up the screen).
            if self.name_char_idx == 0 {
                self.name_char_idx = NAME_CHARSET.len() - 1;
            } else {
                self.name_char_idx -= 1;
            }
            if self.name_cursor < self.deck_name.chars().count() {
                let mut chars: Vec<char> = self.deck_name.chars().collect();
                chars[self.name_cursor] = NAME_CHARSET[self.name_char_idx];
                self.deck_name = chars.into_iter().collect();
            }
        } else if self.input.just_pressed(Button::Down) {
            self.name_char_idx = (self.name_char_idx + 1) % NAME_CHARSET.len();
            if self.name_cursor < self.deck_name.chars().count() {
                let mut chars: Vec<char> = self.deck_name.chars().collect();
                chars[self.name_cursor] = NAME_CHARSET[self.name_char_idx];
                self.deck_name = chars.into_iter().collect();
            }
        } else if self.input.just_pressed(Button::B) {
            // Backspace
            if self.name_cursor > 0 {
                self.name_cursor -= 1;
                // String::remove takes a BYTE index and panics mid-character.
                let mut chars: Vec<char> = self.deck_name.chars().collect();
                if self.name_cursor < chars.len() {
                    chars.remove(self.name_cursor);
                }
                self.deck_name = chars.into_iter().collect();
                self.name_char_idx = NAME_CHARSET.iter().position(|&c| {
                    self.deck_name.chars().nth(self.name_cursor) == Some(c)
                }).unwrap_or(0);
            }
        } else if self.input.just_pressed(Button::A) {
            // Confirm name, move to next field
            self.field = Field::Series;
        } else if self.input.just_pressed(Button::L) || self.input.just_pressed(Button::R) {
            // Show detail for current card (if any selected)
            if !self.filtered_cards.is_empty() {
                let card_no = self.filtered_cards[self.card_idx].clone();
                self.show_card_detail(&card_no);
            }
        } else if self.input.just_pressed(Button::Select) {
            // Unused (Start aborts from run(); no zone grid without GameState)
        }
        false
    }

    fn handle_series_input(&mut self) -> bool {
        if self.input.just_pressed(Button::Left) {
            self.field = Field::DeckName;
        } else if self.input.just_pressed(Button::Right) {
            self.field = Field::Rarity;
        } else if self.input.just_pressed(Button::Up) {
            // Up = previous (engine-list convention).
            self.series_idx = (self.series_idx + SERIES_LIST.len() - 1) % SERIES_LIST.len();
            self.card_idx = 0;
            self.rebuild_filtered();
        } else if self.input.just_pressed(Button::Down) {
            self.series_idx = (self.series_idx + 1) % SERIES_LIST.len();
            self.card_idx = 0;
            self.rebuild_filtered();
        } else if self.input.just_pressed(Button::A) {
            self.field = Field::Rarity;
        } else if self.input.just_pressed(Button::L) || self.input.just_pressed(Button::R) {
            if !self.filtered_cards.is_empty() {
                let card_no = self.filtered_cards[self.card_idx].clone();
                self.show_card_detail(&card_no);
            }
        } else if self.input.just_pressed(Button::Select) {
            // Unused (Start aborts from run())
        }
        false
    }

    fn handle_rarity_input(&mut self) -> bool {
        if self.input.just_pressed(Button::Left) {
            self.field = Field::Series;
        } else if self.input.just_pressed(Button::Right) {
            self.field = Field::Card;
        } else if self.input.just_pressed(Button::Up) {
            // Up = previous (engine-list convention).
            self.rarity_idx = (self.rarity_idx + RARITY_LIST.len() - 1) % RARITY_LIST.len();
            self.card_idx = 0;
            self.rebuild_filtered();
        } else if self.input.just_pressed(Button::Down) {
            self.rarity_idx = (self.rarity_idx + 1) % RARITY_LIST.len();
            self.card_idx = 0;
            self.rebuild_filtered();
        } else if self.input.just_pressed(Button::A) {
            self.field = Field::Card;
        } else if self.input.just_pressed(Button::L) || self.input.just_pressed(Button::R) {
            if !self.filtered_cards.is_empty() {
                let card_no = self.filtered_cards[self.card_idx].clone();
                self.show_card_detail(&card_no);
            }
        } else if self.input.just_pressed(Button::Select) {
            // Unused (Start aborts from run())
        }
        false
    }

    fn handle_card_input(&mut self) -> bool {
        if self.input.just_pressed(Button::Left) {
            self.field = Field::Rarity;
        } else if self.input.just_pressed(Button::Right) {
            self.field = Field::Quantity;
        } else if self.input.just_pressed(Button::Up) {
            // Up = previous (engine-list convention).
            if !self.filtered_cards.is_empty() {
                self.card_idx = (self.card_idx + self.filtered_cards.len() - 1) % self.filtered_cards.len();
            }
        } else if self.input.just_pressed(Button::Down) {
            if !self.filtered_cards.is_empty() {
                self.card_idx = (self.card_idx + 1) % self.filtered_cards.len();
            }
        } else if self.input.just_pressed(Button::A) {
            // A adds outright (use L/R to preview first): the old
            // detail-then-auto-add surprised adds with no undo.
            if !self.filtered_cards.is_empty() {
                let card_no = self.filtered_cards[self.card_idx].clone();
                self.add_card(card_no, self.quantity);
            }
        } else if self.input.just_pressed(Button::B) {
            // B undoes the last add (Left already goes back to Rarity,
            // so B is free here unlike every other field).
            self.pop_last();
        } else if self.input.just_pressed(Button::L) || self.input.just_pressed(Button::R) {
            if !self.filtered_cards.is_empty() {
                let card_no = self.filtered_cards[self.card_idx].clone();
                self.show_card_detail(&card_no);
            }
        } else if self.input.just_pressed(Button::Select) {
            // Unused (Start aborts from run())
        }
        false
    }

    fn handle_quantity_input(&mut self) -> bool {
        if self.input.just_pressed(Button::Left) {
            self.field = Field::Card;
        } else if self.input.just_pressed(Button::Right) {
            self.field = Field::DeckName;
        } else if self.input.just_pressed(Button::Up) {
            // Up = previous (engine-list convention).
            self.quantity = if self.quantity == 1 { 4 } else { self.quantity - 1 };
        } else if self.input.just_pressed(Button::Down) {
            self.quantity = (self.quantity % 4) + 1;
        } else if self.input.just_pressed(Button::A) {
            // Try to save if deck has cards
            if !self.cards.is_empty() && self.try_save() {
                return true; // Exit builder
            }
        } else if self.input.just_pressed(Button::B) {
            // B on quantity = remove last added card
            self.pop_last();
        } else if self.input.just_pressed(Button::L) || self.input.just_pressed(Button::R) {
            if !self.filtered_cards.is_empty() {
                let card_no = self.filtered_cards[self.card_idx].clone();
                self.show_card_detail(&card_no);
            }
        } else if self.input.just_pressed(Button::Select) {
            // Unused (Start aborts from run())
        }
        false
    }

    fn render(&mut self) {
        self.display.clear();

        // Header with legality indicator (format! needs literals: branch).
        let legality_str = if self.legality.is_legal() { "OK" } else { "NG" };
        if crate::lang::current_lang() == rabuka_engine::game::language::Lang::Japanese {
            self.display.println(&format!(
                "デッキ [{}/{}] {} A:完了",
                self.total_cards(),
                REQUIRED_MAIN_DECK,
                legality_str
            ));
        } else {
            self.display.println(&format!(
                "DECK [{}/{}] {} A:Done",
                self.total_cards(),
                REQUIRED_MAIN_DECK,
                legality_str
            ));
        }

        // Field 1: Deck Name (labels via tr(); values stay data as-is)
        use crate::lang::tr;
        let name_prefix = if self.field == Field::DeckName { "> " } else { "  " };
        let mut name_display = format!("{}{} {}", name_prefix, tr("Name:", "名前:"), self.deck_name);
        if self.field == Field::DeckName && self.name_cursor <= self.deck_name.chars().count() {
            // Cursor in CHARACTER space: `name_display` is prefix + label +
            // deck_name, so the cursor's char position is (its char length
            // minus the name's) plus the cursor offset. Mixing byte lengths
            // here put the '_' inside a character and panicked the insert.
            let name_chars = self.deck_name.chars().count();
            let cursor_pos = name_display.chars().count() - name_chars + self.name_cursor;
            let byte_pos = name_display
                .char_indices()
                .nth(cursor_pos)
                .map(|(b, _)| b)
                .unwrap_or(name_display.len());
            name_display.insert(byte_pos, '_');
        }
        self.display.println(&name_display);

        // Field 2: Series (group codes stay data; only the label translates)
        let series_prefix = if self.field == Field::Series { "> " } else { "  " };
        let series_val = match SERIES_LIST[self.series_idx] {
            "Other" => tr("Other", "その他"),
            s => s,
        };
        self.display.println(&format!("{}{} {}", series_prefix, tr("Ser:", "シリーズ:"), series_val));

        // Field 3: Rarity (codes are universal)
        let rarity_prefix = if self.field == Field::Rarity { "> " } else { "  " };
        self.display.println(&format!("{}{} {}", rarity_prefix, tr("Rar:", "レア度:"), RARITY_LIST[self.rarity_idx]));

        // Field 4: Card
        let card_prefix = if self.field == Field::Card { "> " } else { "  " };
        if !self.filtered_cards.is_empty() {
            let card_no = &self.filtered_cards[self.card_idx];
            if let Some(entry) = self.find_card(card_no) {
                self.display.println(&format!("{}{} {}", card_prefix, tr("Crd:", "カード:"), entry.name));
            } else {
                self.display.println(&format!("{}{} {}", card_prefix, tr("Crd:", "カード:"), card_no));
            }
        } else {
            self.display.println(&format!("{}{} {}", card_prefix, tr("Crd:", "カード:"), tr("(none)", "(なし)")));
        }

        // Field 5: Quantity
        let qty_prefix = if self.field == Field::Quantity { "> " } else { "  " };
        self.display.println(&format!("{}{} [{}]", qty_prefix, tr("Qty:", "枚数:"), self.quantity));

        // Deck list (sorted: Member -> Live -> Energy, then card_no)
        self.display.println(tr("Deck:", "デッキ:"));
        for (i, (no, qty)) in self.sorted_deck().iter().take(4).enumerate() {
            if let Some(entry) = self.find_card(no) {
                self.display.println(&format!(" {}. {}x{}", i + 1, entry.name.chars().take(12).collect::<String>(), qty));
            } else {
                self.display.println(&format!(" {}. {}x{}", i + 1, no, qty));
            }
        }

        // Legality at bottom
        if self.legality.is_legal() {
            self.display.println(" OK");
        } else {
            self.display.println(&format!(" NG: {}", self.legality.message()));
            if let Some(detail) = self.legality.detail() {
                self.display.println(&format!("   {}", detail));
            }
            if !self.suggestions.is_empty() {
                self.display.println(&format!(" > {}", self.suggestions[0]));
            }
        }

        // Hint bar (last line). Every field advertises the Start abort:
        // nothing else in the builder can leave without a legal deck.
        match self.field {
            Field::DeckName => self.display.println(tr("A:Next B:Del Sta:Exit", "A:次 B:削除 Sta:終了")),
            Field::Series | Field::Rarity => self.display.println(tr("A:Next L/R:Det Sta:Exit", "A:次 L/R:詳細 Sta:終了")),
            Field::Card => self.display.println(tr("A:Add B:Undo L/R:Det Sta:Exit", "A:追加 B:取消 L/R:詳細 Sta:終了")),
            Field::Quantity => {
                if self.legality.is_legal() {
                    self.display.println(tr("A:Save B:Del Sta:Exit", "A:保存 B:削除 Sta:終了"));
                } else {
                    self.display.println(tr("B:Del Sta:Exit Fix>Save", "B:削除 Sta:終了 修正>保存"));
                }
            }
        }

        self.display.swap_buffers();
    }
}

/// Extract base card number (without rarity suffix) for cross-rarity copy checking.
/// e.g., "PL!-BP1-001-R" -> "PL!-BP1-001"
fn extract_base_card_no(card_no: &str) -> String {
    // Find the last dash that separates base from rarity
    if let Some(last_dash) = card_no.rfind('-') {
        // Check if suffix is a known rarity
        let suffix = &card_no[last_dash + 1..];
        let known_rarities = ["N", "N＋", "R", "R＋", "SR", "SR＋", "SEC", "P", "P＋", "PR", "PR＋", "L", "PE＋", "SECL", "SRE", "SD", "SD2"];
        if known_rarities.contains(&suffix) {
            return card_no[..last_dash].to_string();
        }
    }
    card_no.to_string()
}

/// Entry point called from main.
pub fn run_deck_builder<'a, 'd, I: InputSource>(
    display: &'a mut Display<'d>,
    input: &'a mut I,
) -> bool {
    let mut builder = DeckBuilder::new(display, input);
    builder.run()
}