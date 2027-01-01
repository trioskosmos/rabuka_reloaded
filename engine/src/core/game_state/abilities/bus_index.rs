//! `FireLog` and `SubscriberIndex` — the state owned by the `自動` event bus.
//!
//! `SubscriberIndex` inverts `GameState::dispatch_event_scan`'s board walk:
//! subscriptions are collected once from the card database's parser-owned
//! `subscriptions` list and bucketed by [`EventKindTag`].
//!
//! `FireLog` is the **single** dedupe point: `(ability_key, event_id, copy)`.
//! One ability, one event, one copy = one firing. Different events never
//! collide, and a watcher needing two copies for two subjects fires twice
//! before the claim is made.

use crate::card::{CardDatabase, Subscription, WatchMask};
use crate::core::game_state::{EventId, EventKindTag, EVENT_KIND_COUNT};
use smallvec::SmallVec;

/// `(card_id << 16) | ability_index`, the identity of an ability instance.
pub type AbilityKey = u32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Subscriber {
    pub key: AbilityKey,
    pub card_id: i16,
    pub ability_idx: u16,
    pub mask: WatchMask,
    pub tag: EventKindTag,
    /// Parser-owned subscription that registered this bucket entry.
    pub subscription: Subscription,
}

/// `card_id -> [tag; N]` inverted index. Built once at card-database load.
#[derive(Debug, Clone, Default)]
pub struct SubscriberIndex {
    by_tag: [SmallVec<[Subscriber; 16]>; EVENT_KIND_COUNT],
    /// `WatchMask::STATE_INVARIANT` subscribers have no discrete event — they
    /// are armed on every scan and filtered by their condition predicate.
    invariant: SmallVec<[Subscriber; 8]>,
    by_card: SmallVec<[WatchMask; 4]>,
}

impl SubscriberIndex {
    /// Build from the parser-owned `subscriptions` stamped in `abilities.json`.
    pub fn from_card_database(db: &CardDatabase) -> Self {
        let mut idx = Self::default();
        for (cid, card) in db.iter_cards() {
            if idx.by_card.is_empty() {
                idx.by_card.resize(16, WatchMask::EMPTY);
            }
            let mut card_mask = WatchMask::EMPTY;
            for (ability_idx, ar) in card.abilities.iter().enumerate() {
                let owned;
                let ability = crate::resolve_ability!(ar, owned);
                let mask = ability.subscription_mask();
                if mask.is_empty() {
                    continue;
                }
                let key = ((cid as u32) << 16) | (ability_idx as u32 & 0xFFFF);
                for &subscription in &ability.subscriptions {
                    if let Some(tag) = subscription.kind.tag() {
                        idx.by_tag[tag as usize].push(Subscriber {
                            key,
                            card_id: cid,
                            ability_idx: ability_idx as u16,
                            mask,
                            tag,
                            subscription,
                        });
                    } else {
                        idx.invariant.push(Subscriber {
                            key,
                            card_id: cid,
                            ability_idx: ability_idx as u16,
                            mask,
                            tag: EventKindTag::CardMoved, // unused for invariant entries
                            subscription,
                        });
                    }
                }
                card_mask |= mask;
            }
            let slot = (cid.max(0) as usize) % idx.by_card.len();
            idx.by_card[slot] |= card_mask;
        }
        idx
    }

    /// Register a runtime `CardDatabase::create_copy` id by cloning the
    /// template's subscriptions under the new card id. The copy carries the
    /// same printed abilities, so its watcher set is identical.
    pub fn register_copy(&mut self, template_id: i16, copy_id: i16) {
        for bucket in &mut self.by_tag {
            let inherited: SmallVec<[Subscriber; 4]> = bucket
                .iter()
                .filter(|s| s.card_id == template_id)
                .map(|s| Subscriber {
                    key: ((copy_id as u32) << 16) | (s.ability_idx as u32),
                    card_id: copy_id,
                    ..*s
                })
                .collect();
            bucket.extend(inherited);
        }
        let inv_inherited: SmallVec<[Subscriber; 4]> = self
            .invariant
            .iter()
            .filter(|s| s.card_id == template_id)
            .map(|s| Subscriber {
                key: ((copy_id as u32) << 16) | (s.ability_idx as u32),
                card_id: copy_id,
                ..*s
            })
            .collect();
        self.invariant.extend(inv_inherited);
        if !self.by_card.is_empty() {
            let tslot = (template_id.max(0) as usize) % self.by_card.len();
            let cslot = (copy_id.max(0) as usize) % self.by_card.len();
            let mask = self.by_card[tslot];
            self.by_card[cslot] |= mask;
        }
    }

    #[inline]
    pub fn for_tag(&self, tag: EventKindTag) -> &[Subscriber] {
        &self.by_tag[tag as usize]
    }

    #[inline]
    pub fn for_invariants(&self) -> &[Subscriber] {
        &self.invariant
    }

    #[inline]
    pub fn count(&self) -> usize {
        self.by_tag.iter().map(|b| b.len()).sum::<usize>() + self.invariant.len()
    }

    /// True when some card in the database may subscribe to `mask`.
    #[inline]
    pub fn any_matches(&self, mask: WatchMask) -> bool {
        if self.by_card.is_empty() {
            return false;
        }
        self.by_card.iter().any(|m| m.intersects(mask))
    }
}

/// The ONLY dedupe for `自動` firing. Claims are keyed by
/// `(ability_key, event_id, copy)`; no per-family fired-key vectors are needed.
#[derive(Debug, Clone, Default)]
pub struct FireLog {
    claims: SmallVec<[(AbilityKey, EventId, u8); 16]>,
}

impl FireLog {
    #[inline]
    pub fn claim(&mut self, key: AbilityKey, event: EventId, copy: u8) -> bool {
        if self.claims.iter().any(|&(k, e, c)| k == key && e == event && c == copy) {
            return false;
        }
        self.claims.push((key, event, copy));
        true
    }

    #[inline]
    pub fn contains(&self, key: AbilityKey, event: EventId, copy: u8) -> bool {
        self.claims.iter().any(|&(k, e, c)| k == key && e == event && c == copy)
    }

    #[inline]
    pub fn clear_for(&mut self, event: EventId) {
        self.claims.retain(|(_, e, _)| *e != event);
    }

    #[inline]
    pub fn clear(&mut self) {
        self.claims.clear();
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.claims.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.claims.is_empty()
    }
}
