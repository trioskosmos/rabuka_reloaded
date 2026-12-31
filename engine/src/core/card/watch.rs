//! Parser-owned `自動` watch-event subscriptions.
//!
//! `cards/ability_extraction/parser_watch.py` stamps `watch_mask` /
//! `watch_event` onto each ability in `abilities.json`, and the wire decoder
//! (`ability/vm.rs::decode_ability`) builds [`WatchEvent`] directly. The
//! runtime never re-derives event families from condition field shape.

use crate::ability::enums::ZoneId;

/// Bitmask of discrete event families an `自動` (auto) ability subscribes to.
///
/// Every unique `自動` ability in the card pool classifies into one or more bits
/// of `WatchMask` — there is no "legacy/unclassified" fallback. Multi-trigger
/// `or_condition` cards (e.g. "when this member debuts OR changes area") simply
/// set multiple bits (`WatchMask::APPEARANCE | WatchMask::AREA_MOVED`).
///
/// See `docs/JIDOU_EVENT_BUS.md` for the complete classification table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WatchMask(pub u16);

impl WatchMask {
    pub const EMPTY: Self = Self(0);
    /// Card placed in `success_live_card_zone` (pure push: `GameEvent::PlacedInSuccessZone`).
    pub const PLACED_IN_SUCCESS_ZONE: Self = Self(1 << 0);
    /// Owner's main deck refreshed (pure push: `GameEvent::DeckRefreshed`).
    pub const DECK_REFRESHED: Self = Self(1 << 1);
    /// Card moved between zones (`stage→discard`, `discard→deck`, `deck→discard`,
    /// `discard→live`, `discard→hand`, `any→discard`, `revealed_cards→any`, etc.).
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
    /// Another ability resolved (`能力が解決したとき` — pushed by `trigger_each_time_for_member`).
    pub const ABILITY_RESOLVED: Self = Self(1 << 9);
    /// Live succeeded (`live_success` branch of `or_condition`).
    pub const LIVE_SUCCESS: Self = Self(1 << 10);
    /// True board-state invariant (e.g. `PL!HS-bp8-005-P` 徒町小鈴).
    pub const STATE_INVARIANT: Self = Self(1 << 11);

    /// Pure-push bits that are ONLY triggered by explicit `GameEvent`s on
    /// `GameState::pending_events` and never inferred from board state.
    pub const PURE_PUSH: Self = Self(Self::PLACED_IN_SUCCESS_ZONE.0 | Self::DECK_REFRESHED.0);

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

    #[inline]
    pub const fn is_pure_push_only(self) -> bool {
        self.0 != 0 && (self.0 & !Self::PURE_PUSH.0) == 0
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

/// Primary trigger-event classification for `自動` abilities, stamped by the
/// parser alongside [`WatchMask`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchEvent {
    NotAuto,
    PlacedInSuccessZone,
    DeckRefreshed,
    ZoneChange {
        from: Option<ZoneId>,
        to: Option<ZoneId>,
        self_only: bool,
    },
    AreaMoved,
    YellRevealed,
    BatonTouch,
    Appearance,
    EnergyPlaced,
    StateChanged,
    AbilityResolved,
    StateInvariant,
    /// Multi-trigger `自動` ability subscribing to 2+ event families (see `Ability::watch_mask`).
    Multi(WatchMask),
}

impl WatchEvent {
    /// True when this ability is driven exclusively by explicit `GameEvent`s
    /// on `GameState::pending_events` (never inferred from board state).
    #[inline]
    pub const fn is_event_driven(self) -> bool {
        matches!(
            self,
            WatchEvent::PlacedInSuccessZone | WatchEvent::DeckRefreshed
        )
    }
}
