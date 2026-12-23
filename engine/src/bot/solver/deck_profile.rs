//! 100% Card-ID-Free Structural Deck Play-Pattern Profiler.
//!
//! Computes a compact, zero-hardcoded-card-ID profile of `me`'s own decklist
//! from all zones owned by `me` (100% fair information — a player always knows
//! their own 60-card decklist). Cached in a thread-local map keyed by the
//! deck's sorted multiset hash so per-decision overhead is O(1) (~20 ns).
//!
//! Archetype axes are grounded directly in Japanese Loveca strategy doctrine
//! (`docs/BOT_STRATEGY.md` + Aggro / Midrange / Ramp-Big / Combo-Recovery):
//! - Cost curve & pace (`avg_member_cost`, `high_member_frac`, `avg_live_hearts`)
//! - Resource engine (`energy_ramp_count`, `recovery_count`, `hand_cost_scale_count`)
//! - Phase hooks (`live_start_energy_count`, `multi_live_count`, `refresh_synergy_count`)

use std::cell::RefCell;
use std::collections::HashMap;

use crate::card::{CardDatabase, CardType};
use crate::game_state::GameState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeckArchetype {
    /// Low-curve fast live-check decks (`avg_member_cost <= 5.5` and `avg_live_hearts <= 7.0`).
    Aggro,
    /// Heavy top-end / Baton-ladder / energy-acceleration decks (`high_member_frac >= 0.25`
    /// or `energy_ramp_count >= 4`).
    RampBig,
    /// Balanced curve decks.
    Midrange,
}

#[derive(Clone, Copy, Debug)]
pub struct DeckProfile {
    pub archetype: DeckArchetype,
    pub avg_member_cost: f64,
    pub high_member_frac: f64,
    pub avg_live_hearts: f64,
    pub energy_ramp_count: u8,
    pub recovery_count: u8,
    pub live_start_energy_count: u8,
    pub hand_cost_scale_count: u8,
    pub multi_live_count: u8,
    pub refresh_synergy_count: u8,
}

impl DeckProfile {
    /// True when this deck relies heavily on non-stat structural engines
    /// (waitroom recovery, paid `ライブ開始時`, or hand-size cost scaling)
    /// where `v15`'s 1-turn leaf can under-rank `UseAbility` or energy-holding `Pass`.
    #[inline]
    pub fn has_combo_engine(&self) -> bool {
        self.recovery_count >= 4
            || self.live_start_energy_count >= 4
            || self.hand_cost_scale_count >= 2
    }
}

thread_local! {
    static PROFILE_CACHE: RefCell<HashMap<u64, DeckProfile>> = RefCell::new(HashMap::with_capacity(16));
}

/// Compute (or retrieve from thread-local cache) `me`'s structural `DeckProfile`.
/// Uses ONLY `me`'s own cards across all zones (100% fair information).
pub fn profile_for_player(gs: &GameState, me: u8, db: &CardDatabase) -> DeckProfile {
    let p = gs.seat_player(me);
    let key = deck_identity_hash(gs, me);

    PROFILE_CACHE.with(|cell| {
        if let Some(&prof) = cell.borrow().get(&key) {
            return prof;
        }

        let mut member_cnt = 0u32;
        let mut member_cost_sum = 0u32;
        let mut high_member_cnt = 0u32;
        let mut live_cnt = 0u32;
        let mut live_heart_sum = 0u32;
        let mut energy_ramp_count = 0u8;
        let mut recovery_count = 0u8;
        let mut live_start_energy_count = 0u8;
        let mut hand_cost_scale_count = 0u8;
        let mut multi_live_count = 0u8;
        let mut refresh_synergy_count = 0u8;

        let mut scan = |cid: i16| {
            if cid < 0 {
                return;
            }
            let Some(card) = db.get_card(cid) else {
                return;
            };
            let ab: &str = &card.ability;
            if ab.contains("エネルギーデッキから")
                || (ab.contains("エネルギー") && ab.contains("アクティブ"))
            {
                energy_ramp_count = energy_ramp_count.saturating_add(1);
            }
            if ab.contains("控え室から") && ab.contains("手札に加える") {
                recovery_count = recovery_count.saturating_add(1);
            }
            if ab.contains("ライブ開始時") && ab.contains("icon_energy") {
                live_start_energy_count = live_start_energy_count.saturating_add(1);
            }
            if ab.contains("手札1枚につき") || ab.contains("手札１枚につき") {
                hand_cost_scale_count = hand_cost_scale_count.saturating_add(1);
            }
            if ab.contains("ライブ中のカードが") {
                multi_live_count = multi_live_count.saturating_add(1);
            }
            if ab.contains("リフレッシュ") {
                refresh_synergy_count = refresh_synergy_count.saturating_add(1);
            }

            match card.card_type {
                CardType::Member => {
                    let c = u32::from(card.cost.unwrap_or(0));
                    member_cnt += 1;
                    member_cost_sum += c;
                    if c >= 11 {
                        high_member_cnt += 1;
                    }
                }
                CardType::Live => {
                    live_cnt += 1;
                    if let Some(ref nh) = card.need_heart {
                        let sum: u32 = nh.hearts.iter().map(|&(_, n)| u32::from(n)).sum();
                        live_heart_sum += sum;
                    }
                }
                CardType::Energy => {}
            }
        };

        for &cid in &p.main_deck.cards {
            scan(cid);
        }
        for &cid in &p.hand.cards {
            scan(cid);
        }
        for &cid in &p.waitroom.cards {
            scan(cid);
        }
        for &cid in &p.stage.stage {
            scan(cid);
        }
        // Same set as the key feed above: under-member cards must be scanned
        // too, or the profile would shrink exactly when the key was fixed.
        for under in &p.stage.under_cards {
            for &cid in under {
                scan(cid);
            }
        }
        for &cid in &p.live_card_zone.cards {
            scan(cid);
        }
        for &cid in &p.success_live_card_zone.cards {
            scan(cid);
        }
        for &cid in &p.exclusion_zone.cards {
            scan(cid);
        }

        let avg_member_cost = if member_cnt > 0 {
            f64::from(member_cost_sum) / f64::from(member_cnt)
        } else {
            6.0
        };
        let high_member_frac = if member_cnt > 0 {
            f64::from(high_member_cnt) / f64::from(member_cnt)
        } else {
            0.0
        };
        let avg_live_hearts = if live_cnt > 0 {
            f64::from(live_heart_sum) / f64::from(live_cnt)
        } else {
            8.0
        };

        let archetype = if avg_member_cost <= 5.5 && avg_live_hearts <= 7.0 {
            DeckArchetype::Aggro
        } else if high_member_frac >= 0.25 || energy_ramp_count >= 4 {
            DeckArchetype::RampBig
        } else {
            DeckArchetype::Midrange
        };

        let prof = DeckProfile {
            archetype,
            avg_member_cost,
            high_member_frac,
            avg_live_hearts,
            energy_ramp_count,
            recovery_count,
            live_start_energy_count,
            hand_cost_scale_count,
            multi_live_count,
            refresh_synergy_count,
        };

        let mut map = cell.borrow_mut();
        if map.len() > 256 {
            map.clear();
        }
        map.insert(key, prof);
        prof
    })
}

/// Order-independent identity hash of `me`'s own card multiset across every
/// zone that holds it. Solver thread-local caches key on it, so two games in
/// one worker thread cannot share an entry just because the hand and deck
/// LENGTH match (consecutive fuzz games use different decks).
pub fn deck_identity_hash(gs: &GameState, me: u8) -> u64 {
    let p = gs.seat_player(me);
    // Cards move between zones during a game, so the MULTISET - not the zone -
    // is the identity: summing per-card hashes gives the same key on every turn.
    let mut sum_h = 0u64;
    let mut xor_h = 0u64;
    let mut total_cards = 0u64;

    let mut feed = |cid: i16| {
        if cid < 0 {
            return;
        }
        let mut x = (cid as u64).wrapping_add(0x9E37_79B9_7F4A_7C15);
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^= x >> 31;
        sum_h = sum_h.wrapping_add(x);
        xor_h ^= x;
        total_cards += 1;
    };

    for &cid in &p.main_deck.cards {
        feed(cid);
    }
    for &cid in &p.hand.cards {
        feed(cid);
    }
    for &cid in &p.waitroom.cards {
        feed(cid);
    }
    for &cid in &p.stage.stage {
        feed(cid);
    }
    for under in &p.stage.under_cards {
        for &cid in under {
            feed(cid);
        }
    }
    for &cid in &p.live_card_zone.cards {
        feed(cid);
    }
    for &cid in &p.success_live_card_zone.cards {
        feed(cid);
    }
    for &cid in &p.exclusion_zone.cards {
        feed(cid);
    }

    sum_h ^ xor_h.rotate_left(17) ^ total_cards.wrapping_mul(0xD1B5_4A32_D192_ED03)
}
