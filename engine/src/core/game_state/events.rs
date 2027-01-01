//! Typed 自動 (auto) event stream — the single record of what happened.
//!
//! Every state mutation a `自動` ability can subscribe to pushes one
//! [`Event`] onto [`EventLog`]. Mutation sites name the fact they produced
//! (`CardMoved`, `Oriented`, `PlacedInSuccess`, …) instead of setting an
//! ambient flag that later scans have to interpret.
//!
//! During the migration the events are **shadow-compared** against the legacy
//! `WatchMask`/flag scan: emission is additive and cannot change dispatch.
//! [`EventKind::watch_mask`] exposes the family bit for the mask-gated scan
//! while the per-family dispatch moves onto the typed payload step by step.
//!
//! See `docs/JIDOU_EVENT_BUS.md` and `docs/JIDOU_EVENT_REDESIGN.md`.

use crate::ability::enums::ZoneId;
use crate::card::WatchMask;
use crate::compat::VecDeque;
use crate::core::game_state::RecordedState;
use smallvec::SmallVec;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[cfg_attr(feature = "serde_support", derive(serde::Serialize, serde::Deserialize))]
pub struct EventId(pub u32);

/// Discriminant tag for subscriber indexing. One variant per event family.
/// Discriminants equal the bit position in [`WatchMask`], so an event's tag
/// and mask bit are one-to-one by construction.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde_support", derive(serde::Serialize, serde::Deserialize))]
pub enum EventKindTag {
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
}

pub const EVENT_KIND_COUNT: usize = 11;

/// The role a card played in one event. `Event::subjects` preserves the
/// resolution-order list of cards involved so multiplicity is derived from the
/// event rather than re-guessed from ambient board state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde_support", derive(serde::Serialize, serde::Deserialize))]
pub enum Role {
    Moved,
    Appeared,
    Revealed,
    Oriented,
    Replaced,
    Under,
}

/// One card in an event's ordered subject list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde_support", derive(serde::Serialize, serde::Deserialize))]
pub struct Subject {
    pub card: i16,
    pub role: Role,
}

/// What happened. Each variant carries the facts the watchers need; nothing is
/// re-read from ambient board state.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde_support", derive(serde::Serialize, serde::Deserialize))]
pub enum EventKind {
    /// A card moved between zones (`stage → discard`, `discard → deck`, …),
    /// excluding stage-area moves.
    CardMoved { card: i16, from: ZoneId, to: ZoneId },
    /// A member changed stage area (`stage → stage`).
    AreaMoved { card: i16 },
    /// A card's orientation changed (`active ↔ wait` / `rest`).
    Oriented { card: i16, from: RecordedState, to: RecordedState },
    /// A member appeared / debuted on stage.
    Appeared { card: i16 },
    /// Energy was placed in `seat`'s energy zone or under a member by an effect.
    EnergyPlaced { card: i16, seat: u8, under_member: bool },
    /// A baton-touch arrival on `seat`'s board.
    BatonTouch { seat: u8, arriving: i16, replaced: Option<i16> },
    /// A yell / re-yell revealed cards on `seat`'s board.
    Yelled { seat: u8, cards: SmallVec<[i16; 4]>, re_yell: bool },
    /// A live succeeded for `seat` with the given live card ids.
    LiveSuccess { seat: u8, lives: SmallVec<[i16; 4]> },
    /// A card was placed in `seat`'s `success_live_card_zone`.
    PlacedInSuccess { card: i16, seat: u8 },
    /// `seat`'s main deck refreshed (waitroom shuffled onto an empty deck).
    DeckRefreshed { seat: u8 },
    /// An ability finished resolving on `seat`'s board.
    AbilityResolved { card: i16, ability_index: u32, seat: u8 },
}

impl EventKind {
    /// The event-family bit the mask-gated scan consults.
    pub const fn watch_mask(&self) -> WatchMask {
        match self {
            EventKind::CardMoved { .. } => WatchMask::ZONE_CHANGE,
            EventKind::AreaMoved { .. } => WatchMask::AREA_MOVED,
            EventKind::Oriented { .. } => WatchMask::STATE_CHANGED,
            EventKind::Appeared { .. } => WatchMask::APPEARANCE,
            EventKind::EnergyPlaced { .. } => WatchMask::ENERGY_PLACED,
            EventKind::BatonTouch { .. } => WatchMask::BATON_TOUCH,
            EventKind::Yelled { .. } => WatchMask::YELL_REVEALED,
            EventKind::LiveSuccess { .. } => WatchMask::LIVE_SUCCESS,
            EventKind::PlacedInSuccess { .. } => WatchMask::PLACED_IN_SUCCESS_ZONE,
            EventKind::DeckRefreshed { .. } => WatchMask::DECK_REFRESHED,
            EventKind::AbilityResolved { .. } => WatchMask::ABILITY_RESOLVED,
        }
    }

    pub const fn tag(&self) -> EventKindTag {
        match self {
            EventKind::CardMoved { .. } => EventKindTag::CardMoved,
            EventKind::AreaMoved { .. } => EventKindTag::AreaMoved,
            EventKind::Oriented { .. } => EventKindTag::Oriented,
            EventKind::Appeared { .. } => EventKindTag::Appeared,
            EventKind::EnergyPlaced { .. } => EventKindTag::EnergyPlaced,
            EventKind::BatonTouch { .. } => EventKindTag::BatonTouch,
            EventKind::Yelled { .. } => EventKindTag::Yelled,
            EventKind::LiveSuccess { .. } => EventKindTag::LiveSuccess,
            EventKind::PlacedInSuccess { .. } => EventKindTag::PlacedInSuccess,
            EventKind::DeckRefreshed { .. } => EventKindTag::DeckRefreshed,
            EventKind::AbilityResolved { .. } => EventKindTag::AbilityResolved,
        }
    }
}

/// One recorded fact. `seat` names the board it happened on, `cause_seat`
/// names the board whose effect caused it (own effect vs opponent effect).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde_support", derive(serde::Serialize, serde::Deserialize))]
pub struct Event {
    pub id: EventId,
    pub seat: u8,
    pub cause_seat: u8,
    pub kind: EventKind,
    pub subjects: SmallVec<[Subject; 4]>,
}

impl Event {
    pub fn new(id: EventId, seat: u8, cause_seat: u8, kind: EventKind) -> Self {
        let subjects = match &kind {
            EventKind::CardMoved { card, .. }
            | EventKind::AreaMoved { card }
            | EventKind::Oriented { card, .. }
            | EventKind::Appeared { card }
            | EventKind::EnergyPlaced { card, .. }
            | EventKind::PlacedInSuccess { card, .. }
            | EventKind::AbilityResolved { card, .. } => smallvec::smallvec![Subject {
                card: *card,
                role: match kind {
                    EventKind::Appeared { .. } => Role::Appeared,
                    EventKind::Oriented { .. } => Role::Oriented,
                    EventKind::EnergyPlaced { .. } => Role::Under,
                    _ => Role::Moved,
                },
            }],
            EventKind::BatonTouch { arriving, replaced, .. } => {
                let mut s = SmallVec::new();
                s.push(Subject { card: *arriving, role: Role::Appeared });
                if let Some(c) = replaced {
                    s.push(Subject { card: *c, role: Role::Replaced });
                }
                s
            }
            EventKind::Yelled { cards, .. } => {
                cards.iter().map(|&card| Subject { card, role: Role::Revealed }).collect()
            }
            EventKind::LiveSuccess { lives, .. } => {
                lives.iter().map(|&card| Subject { card, role: Role::Moved }).collect()
            }
            EventKind::DeckRefreshed { .. } => SmallVec::new(),
        };
        Self { id, seat, cause_seat, kind, subjects }
    }
}

/// FIFO of events emitted since the last scan drained it.
#[derive(Debug, Clone, Default)]
pub struct EventLog {
    events: VecDeque<Event>,
    next_id: u32,
}

impl EventLog {
    pub fn push(&mut self, seat: u8, cause_seat: u8, kind: EventKind) -> EventId {
        let id = EventId(self.next_id);
        self.next_id = self.next_id.wrapping_add(1);
        self.events.push_back(Event::new(id, seat, cause_seat, kind));
        id
    }

    /// The EventId the next `push` will assign; used as the unique key for
    /// the current mutation batch's `FireLog` claims.
    pub fn next_id(&self) -> EventId {
        EventId(self.next_id)
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Event> {
        self.events.iter()
    }

    /// Remove and return every pending event in emission order.
    pub fn take_all(&mut self) -> VecDeque<Event> {
        core::mem::take(&mut self.events)
    }

    pub fn clear(&mut self) {
        self.events.clear();
    }
}
