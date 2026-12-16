use crate::ability::enums::{ConditionType, ZoneId};
use crate::card::{Ability, Condition};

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

/// Primary trigger-event classification for `自動` (auto) abilities.
///
/// Derived from the same pass as [`WatchMask`] for ergonomic pattern matching
/// and introspection.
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

/// Recursively collect all [`WatchMask`] bits from a [`Condition`] tree.
fn collect_condition_watch_mask(cond: &Condition) -> WatchMask {
    let mut mask = WatchMask::EMPTY;

    // Recurse into compound / or children first.
    if let Condition::Compound {
        conditions: Some(children),
        ..
    } = cond
    {
        for child in children {
            mask |= collect_condition_watch_mask(child);
        }
    }

    if let Some(text) = cond.get_text() {
        if text.contains("能力が解決") {
            mask |= WatchMask::ABILITY_RESOLVED;
            return mask;
        }
    }

    let ctype = cond.condition_type();
    let te_type = cond
        .get_trigger_event()
        .and_then(|te| te.event_type.as_deref());
    let loc = cond.get_location();
    let mov = cond.get_movement();

    // 1. Placed in success live card zone.
    if loc.is_some_and(|l| ZoneId::from_str(l) == Some(ZoneId::SuccessLiveZone)) {
        mask |= WatchMask::PLACED_IN_SUCCESS_ZONE;
        return mask;
    }

    // 2. Owner's deck refreshed.
    if ctype == Some(ConditionType::LocationCondition)
        && loc == Some("deck")
        && cond.get_text().is_some_and(|t| t.contains("リフレッシュ"))
    {
        mask |= WatchMask::DECK_REFRESHED;
        return mask;
    }

    // 3. True state-based invariant (e.g. 徒町小鈴).
    if ctype == Some(ConditionType::GroupCondition)
        && cond.get_negation().unwrap_or(false)
        && cond.get_exclude_self().unwrap_or(false)
        && loc == Some("stage")
    {
        mask |= WatchMask::STATE_INVARIANT;
        return mask;
    }

    // 4. Yell revealed (`revealed_cards` or `yell_trigger`), except `Holiday∞Holiday`
    //    which watches revealed cards *moving* by effect (`movement == "moves"`).
    if mov == Some("moves") && loc == Some("revealed_cards") {
        mask |= WatchMask::ZONE_CHANGE;
    } else if loc == Some("revealed_cards") || cond.get_yell_trigger().unwrap_or(false) {
        mask |= WatchMask::YELL_REVEALED;
    }

    // 5. Baton touch.
    if te_type == Some("baton_touch") || mov == Some("baton_touch") {
        mask |= WatchMask::BATON_TOUCH;
    }

    // 6. Energy placed.
    if te_type == Some("energy_placed") {
        mask |= WatchMask::ENERGY_PLACED;
    }

    // 7. Area move (`position_change` or `area_move` not on `revealed_cards`).
    if (te_type == Some("area_move") && loc != Some("revealed_cards"))
        || mov == Some("position_change")
    {
        mask |= WatchMask::AREA_MOVED;
    }

    // 8. State change (active <-> wait).
    if ctype == Some(ConditionType::StateChangeCondition)
        || te_type == Some("state_change")
        || matches!(cond, Condition::State { .. })
    {
        mask |= WatchMask::STATE_CHANGED;
    }

    // 9. Appearance / debut count (`このターン、ステージにメンバーが3回登場したとき`).
    if ctype == Some(ConditionType::AppearanceCondition)
        || te_type == Some("appearance")
        || te_type == Some("temporal_count")
        || matches!(cond, Condition::Appearance { .. })
    {
        mask |= WatchMask::APPEARANCE;
    }

    // 10. Live success (e.g. `or_condition` branch `自分のライブが成功するか…`).
    if mov == Some("live_success")
        || te_type == Some("live_success")
        || cond
            .get_text()
            .is_some_and(|t| t.contains("ライブが成功") || t.contains("ライブに成功"))
    {
        mask |= WatchMask::LIVE_SUCCESS;
    }

    // 11. Zone change (`trigger_event.type == "zone_change"`, 2-zone `locations`,
    //     `source: "preceding_moved"`, or `live_card_zone` + `moved`).
    if te_type == Some("zone_change")
        || cond.get_locations().is_some_and(|l| l.len() >= 2)
        || cond.get_source() == Some("preceding_moved")
        || (loc == Some("live_card_zone") && mov == Some("moved"))
        || (loc == Some("energy_zone") && mov == Some("moves") && te_type != Some("energy_placed"))
    {
        mask |= WatchMask::ZONE_CHANGE;
    }

    mask
}

/// Compute both the bitmask [`WatchMask`] and primary [`WatchEvent`] for an [`Ability`].
pub fn classify_watch(ability: &Ability) -> (WatchMask, WatchEvent) {
    if !ability
        .triggers
        .as_deref()
        .is_some_and(|t| t == crate::triggers::AUTO)
    {
        return (WatchMask::EMPTY, WatchEvent::NotAuto);
    }

    let Some(cond) = ability.effect.as_ref().and_then(|e| e.condition.as_ref()) else {
        return (WatchMask::STATE_INVARIANT, WatchEvent::StateInvariant);
    };

    let mask = collect_condition_watch_mask(cond);
    let bits = mask.0.count_ones();
    let event = if bits > 1 {
        WatchEvent::Multi(mask)
    } else if mask.contains(WatchMask::PLACED_IN_SUCCESS_ZONE) {
        WatchEvent::PlacedInSuccessZone
    } else if mask.contains(WatchMask::DECK_REFRESHED) {
        WatchEvent::DeckRefreshed
    } else if mask.contains(WatchMask::ABILITY_RESOLVED) {
        WatchEvent::AbilityResolved
    } else if mask.contains(WatchMask::STATE_INVARIANT) {
        WatchEvent::StateInvariant
    } else if mask.contains(WatchMask::ZONE_CHANGE) {
        let from = cond
            .get_source()
            .and_then(ZoneId::from_str)
            .or_else(|| {
                cond.get_locations()
                    .and_then(|l| l.first())
                    .and_then(|s| ZoneId::from_str(s))
            });
        let to = cond
            .get_destination()
            .and_then(ZoneId::from_str)
            .or_else(|| {
                cond.get_locations()
                    .and_then(|l| l.get(1))
                    .and_then(|s| ZoneId::from_str(s))
            });
        let self_only = cond.get_self_target().unwrap_or(false);
        WatchEvent::ZoneChange {
            from,
            to,
            self_only,
        }
    } else if mask.contains(WatchMask::AREA_MOVED) {
        WatchEvent::AreaMoved
    } else if mask.contains(WatchMask::YELL_REVEALED) {
        WatchEvent::YellRevealed
    } else if mask.contains(WatchMask::BATON_TOUCH) {
        WatchEvent::BatonTouch
    } else if mask.contains(WatchMask::APPEARANCE) {
        WatchEvent::Appearance
    } else if mask.contains(WatchMask::ENERGY_PLACED) {
        WatchEvent::EnergyPlaced
    } else if mask.contains(WatchMask::STATE_CHANGED) {
        WatchEvent::StateChanged
    } else {
        WatchEvent::StateInvariant
    };

    (mask, event)
}

pub fn classify_watch_event(ability: &Ability) -> WatchEvent {
    classify_watch(ability).1
}

pub fn classify_watch_mask(ability: &Ability) -> WatchMask {
    classify_watch(ability).0
}
