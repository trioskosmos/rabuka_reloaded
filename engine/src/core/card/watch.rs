//! Parser-owned `自動` (jidou) subscriptions.
//!
//! `cards/ability_extraction/parser_watch.py` compiles each auto ability's
//! condition into an explicit [`Subscription`] list plus a [`Multiplicity`]
//! tag in `abilities.json`; the wire decoder (`ability/vm.rs::decode_ability`)
//! builds them directly. Neither Rust nor C re-derives event families from
//! condition field shape at runtime.
//!
//! [`WatchMask`] remains the event-family bitmask used by [`EventKind`] and
//! the `SubscriberIndex` fast mask filter; it is no longer stored on
//! [`crate::card::Ability`].

use crate::ability::enums::ZoneId;
use crate::core::game_state::{EventKindTag, Role};

/// Bitmask of discrete event families (one bit per [`EventKindTag`], plus
/// `STATE_INVARIANT` for always-armed board-state conditions).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WatchMask(pub u16);

impl WatchMask {
    pub const EMPTY: Self = Self(0);
    /// Card placed in `success_live_card_zone` (pure push: `EventKind::PlacedInSuccess`).
    pub const PLACED_IN_SUCCESS_ZONE: Self = Self(1 << 0);
    /// Owner's main deck refreshed (pure push: `EventKind::DeckRefreshed`).
    pub const DECK_REFRESHED: Self = Self(1 << 1);
    /// Card moved between zones (`stage→discard`, `discard→deck`, …).
    pub const ZONE_CHANGE: Self = Self(1 << 2);
    /// Member changed stage area (`position_change` / `area_move`).
    pub const AREA_MOVED: Self = Self(1 << 3);
    /// Yell revealed cards (`revealed_cards` / `yell_trigger`).
    pub const YELL_REVEALED: Self = Self(1 << 4);
    /// Baton touch occurred (`baton_touch`).
    pub const BATON_TOUCH: Self = Self(1 << 5);
    /// Member appeared / debuted on stage (`appearance`, `debut_count`).
    pub const APPEARANCE: Self = Self(1 << 6);
    /// Energy card placed in energy zone or under member (`energy_placed`).
    pub const ENERGY_PLACED: Self = Self(1 << 7);
    /// Member orientation changed (`active ↔ wait`, `state_change`).
    pub const STATE_CHANGED: Self = Self(1 << 8);
    /// Another ability resolved (`能力が解決したとき`).
    pub const ABILITY_RESOLVED: Self = Self(1 << 9);
    /// Live succeeded (`live_success` branch of `or_condition`).
    pub const LIVE_SUCCESS: Self = Self(1 << 10);
    /// True board-state invariant (e.g. `PL!HS-bp8-005-P` 徒町小鈴).
    pub const STATE_INVARIANT: Self = Self(1 << 11);

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    #[inline]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    #[inline]
    pub const fn intersects(self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }

    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl core::ops::BitOr for WatchMask {
    type Output = Self;
    #[inline]
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl core::ops::BitOrAssign for WatchMask {
    #[inline]
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

/// One parser-owned subscription family. Wire names are the `kind` strings in
/// `abilities.json` (`subscriptions[].kind`).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde_support", derive(serde::Serialize, serde::Deserialize))]
pub enum SubscriptionKind {
    PlacedInSuccess = 0,
    DeckRefreshed = 1,
    CardMoved = 2,
    AreaMoved = 3,
    Yelled = 4,
    BatonTouch = 5,
    Appeared = 6,
    EnergyPlaced = 7,
    Oriented = 8,
    AbilityResolved = 9,
    LiveSuccess = 10,
    #[default]
    StateInvariant = 11,
}

impl SubscriptionKind {
    /// The discrete event bucket this subscription arms on, or `None` for the
    /// always-armed `state_invariant` family.
    #[inline]
    pub const fn tag(self) -> Option<EventKindTag> {
        match self {
            Self::PlacedInSuccess => Some(EventKindTag::PlacedInSuccess),
            Self::DeckRefreshed => Some(EventKindTag::DeckRefreshed),
            Self::CardMoved => Some(EventKindTag::CardMoved),
            Self::AreaMoved => Some(EventKindTag::AreaMoved),
            Self::Yelled => Some(EventKindTag::Yelled),
            Self::BatonTouch => Some(EventKindTag::BatonTouch),
            Self::Appeared => Some(EventKindTag::Appeared),
            Self::EnergyPlaced => Some(EventKindTag::EnergyPlaced),
            Self::Oriented => Some(EventKindTag::Oriented),
            Self::AbilityResolved => Some(EventKindTag::AbilityResolved),
            Self::LiveSuccess => Some(EventKindTag::LiveSuccess),
            Self::StateInvariant => None,
        }
    }

    #[inline]
    pub const fn mask(self) -> WatchMask {
        match self {
            Self::PlacedInSuccess => WatchMask::PLACED_IN_SUCCESS_ZONE,
            Self::DeckRefreshed => WatchMask::DECK_REFRESHED,
            Self::CardMoved => WatchMask::ZONE_CHANGE,
            Self::AreaMoved => WatchMask::AREA_MOVED,
            Self::Yelled => WatchMask::YELL_REVEALED,
            Self::BatonTouch => WatchMask::BATON_TOUCH,
            Self::Appeared => WatchMask::APPEARANCE,
            Self::EnergyPlaced => WatchMask::ENERGY_PLACED,
            Self::Oriented => WatchMask::STATE_CHANGED,
            Self::AbilityResolved => WatchMask::ABILITY_RESOLVED,
            Self::LiveSuccess => WatchMask::LIVE_SUCCESS,
            Self::StateInvariant => WatchMask::STATE_INVARIANT,
        }
    }

    pub fn from_wire(name: &str) -> Option<Self> {
        Some(match name {
            "placed_in_success_zone" => Self::PlacedInSuccess,
            "deck_refreshed" => Self::DeckRefreshed,
            "card_moved" => Self::CardMoved,
            "area_moved" => Self::AreaMoved,
            "yell_revealed" => Self::Yelled,
            "baton_touch" => Self::BatonTouch,
            "appeared" => Self::Appeared,
            "energy_placed" => Self::EnergyPlaced,
            "oriented" => Self::Oriented,
            "ability_resolved" => Self::AbilityResolved,
            "live_success" => Self::LiveSuccess,
            "state_invariant" => Self::StateInvariant,
            _ => return None,
        })
    }
}

/// One entry of an ability's parser-owned `subscriptions` list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde_support", derive(serde::Serialize, serde::Deserialize))]
pub struct Subscription {
    pub kind: SubscriptionKind,
    pub from: Option<ZoneId>,
    pub to: Option<ZoneId>,
    pub self_only: bool,
    pub role: Option<Role>,
}

impl Subscription {
    #[inline]
    pub const fn mask(self) -> WatchMask {
        self.kind.mask()
    }
}

/// How many queue instances one firing of a subscribed ability creates.
/// Stamped by the parser; `PerMatch` asks the runtime to count matching
/// subjects/transition instances for the event batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde_support", derive(serde::Serialize, serde::Deserialize))]
pub enum Multiplicity {
    #[default]
    Once,
    PerMatch,
}

impl Multiplicity {
    pub fn from_wire(name: &str) -> Option<Self> {
        Some(match name {
            "once" => Self::Once,
            "per_match" => Self::PerMatch,
            _ => return None,
        })
    }
}
