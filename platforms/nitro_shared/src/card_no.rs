//! Canonical card-number folding.
//!
//! `cards.json` stores some card numbers with fullwidth characters
//! (＋ ！ － ａ-ｚ ０-９ ー), the baked blob keeps those raw, and deck lists
//! (web_ui/decks/*.txt) use ASCII upper-case. Matching a deck entry against
//! the blob therefore has to fold width and case — on both machines, the
//! same way. This is the union of the two pre-existing folds:
//!
//! - DS (`normalize_blob_card_no` in the old `rabuka_ds.rs`): a-z→A-Z,
//!   ａ-ｚ→A-Z, ０-９→0-9, ＋→+, ！→!, －→-.
//! - 3DS QR sort (`CardAtlas::build_qr_sorted`): ＋→+, －→-, ー→-, then
//!   Unicode upper-case.
//!
//! The union is a superset of both: folding additionally maps ー (U+30FC,
//! prolonged sound mark, which appears in some printed numbers in place of
//! a hyphen) to '-'. Everything else passes through unchanged, so already
//! canonical numbers normalize to themselves.

use alloc::string::String;

/// Fold `s` to the canonical card-number form (ASCII upper-case + halfwidth
/// punctuation). Allocates; the result is what both sides of a lookup fold
/// to before comparison.
pub fn normalize_card_no(s: &str) -> String {
    // Fast path: already canonical ASCII upper-case needs no allocation
    // churn beyond the return value itself — but the fold below is cheap
    // and deck loads are one-shot, so clarity wins over micro-opt here.
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            'a'..='z' => out.push((ch as u8 - b'a' + b'A') as char),
            'ａ'..='ｚ' => {
                out.push((ch as u32 - 'ａ' as u32 + 'A' as u32) as u8 as char)
            }
            '０'..='９' => {
                out.push((ch as u32 - '０' as u32 + '0' as u32) as u8 as char)
            }
            '＋' => out.push('+'),
            '！' => out.push('!'),
            '－' | 'ー' => out.push('-'),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::normalize_card_no;

    #[test]
    fn canonical_numbers_are_fixed_points() {
        // Canonical form is ASCII upper-case (both sides of a lookup fold
        // to it, so mixed-case blob numbers and upper-case deck numbers meet).
        assert_eq!(normalize_card_no("PL!SP-BP2-011-R"), "PL!SP-BP2-011-R");
        assert_eq!(normalize_card_no("LL!-BP8-E11-LLE"), "LL!-BP8-E11-LLE");
    }

    #[test]
    fn lowercase_and_fullwidth_fold_to_ascii() {
        assert_eq!(normalize_card_no("pl!sp-bp2-011-r"), "PL!SP-BP2-011-R");
        assert_eq!(normalize_card_no("PL！SP－bp2－011－R"), "PL!SP-BP2-011-R");
        assert_eq!(normalize_card_no("PL!SP-bp2-005-R＋"), "PL!SP-BP2-005-R+");
        assert_eq!(normalize_card_no("ｐｌ０１"), "PL01");
    }

    #[test]
    fn prolonged_sound_mark_folds_to_hyphen() {
        // The 3DS QR sort folded U+30FC to '-'; the shared fold keeps that.
        assert_eq!(normalize_card_no("XXー01"), "XX-01");
    }
}
