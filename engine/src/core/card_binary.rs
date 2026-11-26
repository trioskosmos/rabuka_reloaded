use super::card::{BaseHeart, BladeHeart, Card, CardType, HeartColor, HeartMap, SpecialHeart};
#[cfg(not(feature = "external_card_data"))]
use super::cards_gen::CARD_STRINGS;
#[cfg(all(not(feature = "external_card_data"), not(feature = "snes")))]
use super::cards_gen::CARD_BLOB;

// PS1: the card blob is loaded from the CD at runtime (2MB RAM can't hold it
// baked). The platform fills these before decoding; the embedded const is not
// referenced on external-card-data builds so it is dead-stripped.
#[cfg(feature = "external_card_data")]
pub static mut EXTERN_CARD_BLOB: *const u8 = core::ptr::null();
#[cfg(feature = "external_card_data")]
pub static mut EXTERN_CARD_BLOB_LEN: usize = 0;

/// The active card blob: the embedded const, or the runtime-loaded buffer.
#[inline]
#[cfg(not(feature = "snes"))]
fn blob() -> &'static [u8] {
    #[cfg(feature = "external_card_data")]
    unsafe {
        if !EXTERN_CARD_BLOB.is_null() {
            return core::slice::from_raw_parts(EXTERN_CARD_BLOB, EXTERN_CARD_BLOB_LEN);
        }
        return &[];
    }
    #[cfg(not(feature = "external_card_data"))]
    {
        CARD_BLOB
    }
}
use crate::core::types::ArcStr;
use crate::HashMap;
#[cfg(feature = "no_std")]
use alloc::{boxed::Box, string::String, string::ToString, vec::Vec};

const MAGIC: &[u8; 4] = b"CARD";

/// Parse the CARD_BLOB header and return (num_cards, strtab_len, strtab_start, length_start, data_start).
/// Header: magic(4) + num_cards(u16) + strtab_len(u32). Then strtab, then a u8
/// per-card length table, then card data. Card starts are prefix sums of lengths.
#[cfg(not(feature = "snes"))]
pub fn parse_header() -> Option<(u32, u32, usize, usize, usize)> {
    if blob().len() < 10 || &blob()[0..4] != MAGIC {
        return None;
    }
    let num_cards = u16::from_le_bytes(blob()[4..6].try_into().ok()?) as u32;
    let strtab_len = u32::from_le_bytes(blob()[6..10].try_into().ok()?);
    let strtab_start = 10;
    let length_start = strtab_start + strtab_len as usize;
    let data_start = length_start + num_cards as usize;
    Some((
        num_cards,
        strtab_len,
        strtab_start,
        length_start,
        data_start,
    ))
}

/// Get the byte offset of card `idx`'s data within CARD_BLOB.
/// O(n) prefix-sum over the u8 length table — cheap (cards are 25-41 bytes).
#[cfg(not(feature = "snes"))]
fn card_data_offset(idx: usize) -> Option<usize> {
    let (num_cards, _strtab_len, _strtab_start, length_start, data_start) = parse_header()?;
    if idx >= num_cards as usize {
        return None;
    }
    let lengths = &blob()[length_start..length_start + num_cards as usize];
    let mut start = 0usize;
    for &len in &lengths[..idx] {
        start += len as usize;
    }
    Some(data_start + start)
}

/// Find a string's index in the blob strtab (external mode).
#[cfg(feature = "external_card_data")]
fn find_string_index_by_no(card_no: &str) -> Option<usize> {
    let b = blob();
    let (_num, strtab_len, strtab_start, _, _) = parse_header()?;
    let strtab_end = strtab_start + strtab_len as usize;
    let mut pos = strtab_start;
    let mut idx = 0usize;
    while pos + 2 <= strtab_end {
        let len = u16::from_le_bytes([b[pos], b[pos + 1]]) as usize;
        pos += 2;
        let end = (pos + len).min(strtab_end);
        if core::str::from_utf8(&b[pos..end]).ok() == Some(card_no) {
            return Some(idx);
        }
        pos = end;
        idx += 1;
    }
    None
}

/// Decode a single card from a raw record using a string resolver.
/// The record is a CARD-format card record; `get_str` resolves strtab indices.
fn decode_card_from_record(rec: &[u8], strtab: &[u8]) -> Option<Card> {
    let data = rec;
    let get_str = |idx: u16| get_str_from_strtab(strtab, idx);

    if data.len() < 20 {
        return None;
    }

    let card_no_idx = u16::from_le_bytes(data[0..2].try_into().ok()?);
    let name_idx = u16::from_le_bytes(data[2..4].try_into().ok()?);
    let series_idx = u16::from_le_bytes(data[4..6].try_into().ok()?);
    let group_idx = u16::from_le_bytes(data[6..8].try_into().ok()?);
    let unit_idx = u16::from_le_bytes(data[8..10].try_into().ok()?);
    #[cfg(not(feature = "compact_cards"))]
    let img_idx = u16::from_le_bytes(data[10..12].try_into().ok()?);
    #[cfg(feature = "compact_cards")]
    let _img_idx = u16::from_le_bytes(data[10..12].try_into().ok()?);
    #[cfg(not(feature = "compact_cards"))]
    let product_idx = u16::from_le_bytes(data[12..14].try_into().ok()?);
    #[cfg(feature = "compact_cards")]
    let _product_idx = u16::from_le_bytes(data[12..14].try_into().ok()?);
    #[cfg(not(feature = "compact_cards"))]
    let rare_idx = u16::from_le_bytes(data[14..16].try_into().ok()?);
    #[cfg(feature = "compact_cards")]
    let _rare_idx = u16::from_le_bytes(data[14..16].try_into().ok()?);
    #[cfg(not(feature = "compact_cards"))]
    let ability_idx = u16::from_le_bytes(data[16..18].try_into().ok()?);
    #[cfg(feature = "compact_cards")]
    let _ability_idx = u16::from_le_bytes(data[16..18].try_into().ok()?);
    let type_flags = data[18];
    let cost_val = data[19];
    let blade_val = data[20];
    let score_val = data[21];
    let num_base = data[22] as usize;
    let num_blade = data[23] as usize;
    let num_need = data[24] as usize;
    let ctype = type_flags & 0x03;
    let has_special = (type_flags >> 2) & 0x01;
    // Presence bits: cost and score may legitimately be 0, so a separate flag
    // distinguishes Some(0) from None.
    let has_cost = (type_flags >> 3) & 0x01;
    let has_score = (type_flags >> 4) & 0x01;

    let card_type = match ctype {
        0 => CardType::Member,
        1 => CardType::Live,
        2 => CardType::Energy,
        _ => CardType::Member,
    };

    let card_no: ArcStr = get_str(card_no_idx).into();
    let name: ArcStr = get_str(name_idx).into();
    // The blob has no name_key field yet, so derive it exactly as the JSON path
    // does. Computed before `name` is moved into the Card below.
    let name_key: ArcStr = super::card::CardDatabase::normalize_name(name.as_ref()).into();

    let series: Box<str> = get_str(series_idx).into();
    let group: Box<str> = {
        let g = get_str(group_idx);
        if g.is_empty() {
            // Mirrors Card::deserialize's map_series_to_group: a multi-line series
            // does not map to a single group, so group stays empty.
            match series.as_ref() {
                "ラブライブ！" => "μ's".into(),
                "ラブライブ！サンシャイン!!" => "Aqours".into(),
                "ラブライブ！虹ヶ咲学園スクールアイドル同好会" => {
                    "虹ヶ咲".into()
                }
                "ラブライブ！スーパースター!!" => "Liella!".into(),
                "蓮ノ空女学院スクールアイドルクラブ"
                | "ラブライブ！蓮ノ空女学院スクールアイドルクラブ" => {
                    "蓮ノ空".into()
                }
                _ => Box::from(""),
            }
        } else {
            g.into()
        }
    };
    let unit: Option<ArcStr> = {
        let u = get_str(unit_idx);
        if u.is_empty() {
            None
        } else {
            Some(u.into())
        }
    };

    // Parse hearts
    let mut pos = 25;
    let base_heart = parse_hearts(&data[pos..], num_base);
    pos += num_base * 2;
    let blade_heart = parse_hearts(&data[pos..], num_blade);
    pos += num_blade * 2;
    let need_heart = parse_hearts(&data[pos..], num_need);
    pos += num_need * 2;

    let special_heart = if has_special != 0 && pos + 2 <= data.len() {
        let sc = data[pos];
        let scount = data[pos + 1];
        if scount > 0 {
            let mut hearts = HeartMap::new();
            hearts.insert(color_from_u8(sc), scount);
            Some(SpecialHeart { hearts })
        } else {
            None
        }
    } else {
        None
    };

    Some(Card {
        card_no,
        name,
        name_key,
        #[cfg(not(feature = "compact_cards"))]
        img: if img_idx != 0 {
            Some(get_str(img_idx).into())
        } else {
            None
        },
        series,
        group,
        card_type,
        unit,
        cost: if has_cost != 0 {
            Some(cost_val)
        } else {
            None
        },
        blade: blade_val,
        score: if has_score != 0 {
            Some(score_val)
        } else {
            None
        },
        base_heart: if base_heart.is_empty() {
            None
        } else {
            Some(BaseHeart { hearts: base_heart })
        },
        blade_heart: if blade_heart.is_empty() {
            None
        } else {
            Some(BladeHeart {
                hearts: blade_heart,
            })
        },
        need_heart: if need_heart.is_empty() {
            None
        } else {
            Some(BaseHeart { hearts: need_heart })
        },
        special_heart,
        #[cfg(not(feature = "compact_cards"))]
        product: get_str(product_idx).into(),
        #[cfg(not(feature = "compact_cards"))]
        rare: get_str(rare_idx).into(),
        #[cfg(not(feature = "compact_cards"))]
        ability: if ability_idx != 0xFFFF {
            get_str(ability_idx).into()
        } else {
            Box::from("")
        },
        #[cfg(not(feature = "compact_cards"))]
        faq: Vec::new(),
        abilities: Vec::new(),
    })
}

/// Decode a single card from the active blob (embedded const or runtime buffer).
#[cfg(not(feature = "snes"))]
pub fn decode_card_from_blob(idx: usize) -> Option<Card> {
    let offset = card_data_offset(idx)?;
    let data = &blob()[offset..];
    let (_num, strtab_len, strtab_start, _, _) = parse_header()?;
    let strtab_end = strtab_start + strtab_len as usize;
    decode_card_from_record(data, &blob()[strtab_start..strtab_end])
}

/// Walk a length-prefixed (u16) strtab slice and return string `idx` (0 = "").
fn get_str_from_strtab(strtab: &[u8], idx: u16) -> &str {
    let mut pos = 0usize;
    for _ in 0..idx {
        if pos + 2 > strtab.len() {
            return "";
        }
        let len = u16::from_le_bytes([strtab[pos], strtab[pos + 1]]) as usize;
        pos += 2 + len;
    }
    if pos + 2 > strtab.len() {
        return "";
    }
    let len = u16::from_le_bytes([strtab[pos], strtab[pos + 1]]) as usize;
    pos += 2;
    if pos + len > strtab.len() {
        return "";
    }
    core::str::from_utf8(&strtab[pos..pos + len]).unwrap_or("")
}

/// Decode every card from a self-contained CARD-format blob slice. Does not use
/// the active blob/global, so `load_two_decks` can decode just the two selected
/// decks' cards from the engine-baked per-deck blobs.
pub fn decode_all_cards_from_slice(blob_slice: &[u8]) -> Vec<Card> {
    if blob_slice.len() < 10 || &blob_slice[0..4] != MAGIC {
        return Vec::new();
    }
    let num_cards = u16::from_le_bytes([blob_slice[4], blob_slice[5]]) as usize;
    let strtab_len =
        u32::from_le_bytes(blob_slice[6..10].try_into().unwrap_or([0, 0, 0, 0])) as usize;
    let length_start = 10 + strtab_len;
    let data_start = length_start + num_cards;
    if blob_slice.len() < data_start {
        return Vec::new();
    }
    let strtab = &blob_slice[10..length_start];

    let mut out = Vec::with_capacity(num_cards);
    let mut start = data_start;
    for idx in 0..num_cards {
        let len = blob_slice[length_start + idx] as usize;
        let end = (start + len).min(blob_slice.len());
        if let Some(card) = decode_card_from_record(&blob_slice[start..end], strtab) {
            out.push(card);
        }
        start = end;
    }
    out
}

fn parse_hearts(data: &[u8], count: usize) -> HeartMap {
    let mut map = HeartMap::new();
    for i in 0..count {
        let base = i * 2;
        if base + 1 >= data.len() {
            break;
        }
        let color = color_from_u8(data[base]);
        let count_val = data[base + 1];
        if count_val > 0 {
            map.insert(color, count_val);
        }
    }
    map
}

fn color_from_u8(v: u8) -> HeartColor {
    match v {
        0 => HeartColor::Heart00,
        1 => HeartColor::Heart01,
        2 => HeartColor::Heart02,
        3 => HeartColor::Heart03,
        4 => HeartColor::Heart04,
        5 => HeartColor::Heart05,
        6 => HeartColor::Heart06,
        7 => HeartColor::BAll,
        8 => HeartColor::Draw,
        9 => HeartColor::Score,
        10 => HeartColor::All,
        11 => HeartColor::Orange,
        _ => HeartColor::Heart00,
    }
}

/// Build a CardDatabase containing only the specified subset of cards.
/// Reads each card from the CARD_BLOB by index, decodes it, and assigns a sequential ID.
#[cfg(not(feature = "snes"))]
pub fn load_cards_from_blob(indices: &[usize]) -> super::card::CardDatabase {
    let mut cards: Vec<Option<super::card::Card>> = Vec::new();
    let mut card_no_to_id: HashMap<String, i16> = HashMap::default();
    let mut next_id: i16 = 0;

    for &idx in indices {
        if let Some(card) = decode_card_from_blob(idx) {
            let card_no = card.card_no.to_string();
            if !card_no_to_id.contains_key(&card_no) {
                card_no_to_id.insert(card_no.clone(), next_id);
                cards.push(Some(card));
                next_id += 1;
            }
        }
    }

    // One pass over each card's abilities builds all five
    // indexes (自動, 常時, board trigger kinds, suppress,
    // discard activation) — see `card::build_ability_indexes`.
    // The old code made two passes, each calling `resolve()`
    // per ability; on `no_std` that is two decodes per ability
    // at load.
    let mut auto_abilities: HashMap<i16, Vec<u16>> = HashMap::default();
    let mut constant_cards: crate::HashSet<i16> = crate::HashSet::default();
    let mut trigger_indices: HashMap<i16, super::card::TriggerAbilityIndex> =
        HashMap::default();
    let mut suppress_cards: crate::HashSet<i16> = crate::HashSet::default();
    let mut discard_abilities: HashMap<i16, Vec<u16>> = HashMap::default();
    let mut cannot_play_ids: Vec<bool> = Vec::new();
    let mut block_start_ids: Vec<bool> = Vec::new();
    for (id, card) in cards.iter().enumerate().filter_map(|(id, slot)| {
        slot.as_ref().map(|card| (id as i16, card))
    }) {
        let indexes = super::card::build_ability_indexes(card);
        if !indexes.auto.is_empty() {
            auto_abilities.insert(id, indexes.auto);
        }
        if indexes.constant {
            constant_cards.insert(id);
        }
        if !indexes.board.is_empty() {
            trigger_indices.insert(id, indexes.board);
        }
        if indexes.suppress {
            suppress_cards.insert(id);
        }
        if !indexes.discard.is_empty() {
            discard_abilities.insert(id, indexes.discard);
        }
        let i = id.max(0) as usize;
        if i >= cannot_play_ids.len() {
            cannot_play_ids.resize(i + 1, false);
            block_start_ids.resize(i + 1, false);
        }
        cannot_play_ids[i] = indexes.cannot_play;
        block_start_ids[i] = indexes.block_start;
    }

    // Same type bits as the JSON loader — see `CardDatabase::index_card_types`. Built
    // BEFORE the struct literal because it reads `card_no_to_id`, which is moved in
    // below; `Card` carries no id field, so the id comes from that map.
    let mut live_ids: Vec<bool> = Vec::new();
    let mut energy_ids: Vec<bool> = Vec::new();
    for (id, card) in cards.iter().enumerate().filter_map(|(id, slot)| {
        slot.as_ref().map(|card| (id as i16, card))
    }) {
        let i = (id.max(0)) as usize;
        if i >= live_ids.len() {
            live_ids.resize(i + 1, false);
            energy_ids.resize(i + 1, false);
        }
        live_ids[i] = card.is_live();
        energy_ids[i] = card.is_energy();
    }

    let mut database = super::card::CardDatabase {
        normalized_no_to_id: card_no_to_id
            .keys()
            .map(|k| (super::card::CardDatabase::normalize_card_no(k), card_no_to_id[k]))
            .collect(),
        cards,
        card_no_to_id,
        auto_abilities,
        constant_cards,
        trigger_indices,
        suppress_cards,
        discard_abilities,
        next_id,
        live_ids,
        energy_ids,
        cannot_play_ids,
        block_start_ids,
        card_group_bits: Vec::new(),
    };
    // Dense per-card canonical-group bitset — the same second pass
    // `CardDatabase::load_or_create` runs (see
    // `ability::util::card_group_bits`). `distinct_stage_groups`
    // reads a byte per stage member instead of re-running the
    // `card_matches_group_str_card` match per (member, group) pair.
    let mut card_group_bits = Vec::with_capacity(database.next_id as usize);
    for id in 0..database.next_id {
        let bits = database.get_card(id).map_or(0, |card| {
            crate::ability::util::card_group_bits(&database, card, id)
        });
        card_group_bits.push(bits);
    }
    database.card_group_bits = card_group_bits;
    database
}

/// Number of cards stored in the embedded CARD_BLOB.
#[cfg(not(feature = "snes"))]
pub fn blob_card_count() -> usize {
    parse_header().map(|(n, ..)| n as usize).unwrap_or(0)
}

/// Find the blob index of a card by its `card_no`.
/// Linear scan — use sparingly. For GBA, pre-resolve deck card indices at boot.
#[cfg(not(feature = "snes"))]
pub fn find_card_index_by_no(card_no: &str) -> Option<usize> {
    let (_num_cards, _strtab_len, _strtab_start, _length_start, _data_start) = parse_header()?;
    #[cfg(feature = "external_card_data")]
    let idx = find_string_index_by_no(card_no)?;
    #[cfg(not(feature = "external_card_data"))]
    let idx = CARD_STRINGS.iter().position(|s| *s == card_no)?;
    // idx 0 is the empty string, skip it
    if idx == 0 {
        return None;
    }
    // String found, now find which card references it
    let (num_cards, _strtab_len, _strtab_start, length_start, data_start) = parse_header()?;
    let lengths = &blob()[length_start..length_start + num_cards as usize];
    let mut start = 0usize;
    for (i, &len) in lengths.iter().enumerate() {
        let card_data = &blob()[data_start + start..];
        if card_data.len() >= 2 {
            let card_no_idx = u16::from_le_bytes(card_data[0..2].try_into().ok()?);
            if card_no_idx as usize == idx {
                return Some(i);
            }
        }
        start += len as usize;
    }
    None
}

/// Fold a card number to canonical match form: uppercase ASCII plus
/// halfwidth punctuation (`＋`→`+`, `！`→`!`, `－`→`-`, fullwidth alnum→
/// ASCII). Mirrors the bake's deck output: cards.json and the blob keep
/// raw fullwidth spellings while deck lists (baked or SRAM) use the
/// folded form, so the two sides only meet after folding both.
#[cfg(not(feature = "snes"))]
pub fn normalize_card_no(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            'a'..='z' => out.push((ch as u8 - b'a' + b'A') as char),
            'ａ'..='ｚ' => out.push(
                char::from_u32(ch as u32 - 'ａ' as u32 + 'A' as u32).unwrap_or(ch),
            ),
            '０'..='９' => out.push(
                char::from_u32(ch as u32 - '０' as u32 + '0' as u32).unwrap_or(ch),
            ),
            '＋' => out.push('+'),
            '！' => out.push('!'),
            '－' => out.push('-'),
            _ => out.push(ch),
        }
    }
    out
}

/// One-pass index of the full blob for deck resolution: sorted
/// (folded card_no, blob idx) pairs. Build once at boot, then
/// binary-search per card — rescanning the blob per card would cost a
/// full decode pass per lookup. Powers SRAM-deck resolution (GBA).
#[cfg(not(feature = "snes"))]
pub fn blob_index_by_folded_no() -> Vec<(String, usize)> {
    let mut index: Vec<(String, usize)> = Vec::new();
    for i in 0..blob_card_count() {
        if let Some(card) = decode_card_from_blob(i) {
            index.push((normalize_card_no(card.card_no.as_ref()), i));
        }
    }
    index.sort_by(|a, b| a.0.cmp(&b.0));
    log::debug!(
        "[BLOB_INDEX] {} entries for {} blob cards",
        index.len(),
        blob_card_count()
    );
    index
}

/// Resolve a deck-list card number to a blob index: exact match first
/// (free when spellings agree), folded-index lookup second (covers
/// case/width skew between the list and the blob).
#[cfg(not(feature = "snes"))]
pub fn resolve_card_no(index: &[(String, usize)], card_no: &str) -> Option<usize> {
    if let Some(i) = find_card_index_by_no(card_no) {
        return Some(i);
    }
    let want = normalize_card_no(card_no);
    index
        .binary_search_by(|(key, _)| key.as_str().cmp(want.as_str()))
        .ok()
        .map(|pos| index[pos].1)
}
