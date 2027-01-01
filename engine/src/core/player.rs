use crate::core::constants::CountCast;
use crate::zones::{
    EnergyDeck, EnergyZone, ExclusionZone, Hand, LiveCardZone, MainDeck, Stage,
    SuccessLiveCardZone, Waitroom,
};

use crate::card::CardDatabase;
use crate::core::game_modifiers::ModifierEntry;

use crate::{Arc, HashMap, VecDeque};
use core::ops::Deref;
#[cfg(feature = "no_std")]
use alloc::string::{String, ToString};
#[cfg(feature = "no_std")]
use alloc::vec::Vec;
use smallvec::SmallVec;

/// Which seat a canonical player id denotes. `PlayerId`'s representation:
/// the two seat ids are unit variants, so cloning them is a memcpy,
/// not an `Arc` refcount bump on a shared cache line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Seat {
    P1,
    P2,
}

impl Seat {
    /// 0 for P1, 1 for P2 — the engine's seat index space.
    #[inline]
    pub const fn index(self) -> u8 {
        match self {
            Seat::P1 => 0,
            Seat::P2 => 1,
        }
    }

    #[inline]
    pub const fn opponent(self) -> Seat {
        match self {
            Seat::P1 => Seat::P2,
            Seat::P2 => Seat::P1,
        }
    }

    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Seat::P1 => "p1",
            Seat::P2 => "p2",
        }
    }

    /// The ONE seat-label decoder for wire and ability strings: exact `"p1"`/`"p2"`
    /// or ASCII-case-insensitive `"player1"`/`"player2"`. Everything else —
    /// relative target words, custom `PlayerId`s, empty sentinels — yields `None`
    /// so callers fail closed instead of defaulting to a seat.
    ///
    /// C mirrors this rule through the generated `rb_seat_from_label` in
    /// `engine_c_wip/include/rb_wire_schema_gen.h`.
    pub fn from_label(s: &str) -> Option<Seat> {
        if s == "p1" || s.eq_ignore_ascii_case("player1") {
            Some(Seat::P1)
        } else if s == "p2" || s.eq_ignore_ascii_case("player2") {
            Some(Seat::P2)
        } else {
            None
        }
    }

    /// Exact wire-id normalisation of `"player1"`/`"player2"` -> `"p1"`/`"p2"`,
    /// passing every other string (including `""`) through untouched. Deliberately
    /// narrower than [`Seat::from_label`]: queue/choice JSON normalisation keeps
    /// unknown ids byte-for-byte, while seat resolution accepts ASCII case folds.
    ///
    /// C mirrors this through the generated `rb_seat_normalize_wire_id`.
    pub fn normalize_wire_id(s: &str) -> &str {
        match s {
            "player1" => Seat::P1.as_str(),
            "player2" => Seat::P2.as_str(),
            _ => s,
        }
    }
}

/// A player id — in practice always "p1" or "p2", i.e. two bytes.
///
/// Representation: a seat enum for the canonical ids plus a `Custom`
/// escape hatch preserving every legacy value byte-for-byte — the
/// "player1"/"player2" spellings some callers construct, the empty
/// `Default` sentinel (fail-closed seat resolvers key on it), and any
/// other string a caller or the wire supplies. `From`/`Deserialize`
/// normalize exact "p1"/"p2" to the seat variants, so `Custom` never
/// holds them. Serialization writes a plain string.
#[derive(Clone, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct PlayerId(PlayerIdRepr);

#[derive(Clone, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
enum PlayerIdRepr {
    Seat(Seat),
    Custom(Arc<str>),
}

impl Default for PlayerId {
    fn default() -> Self {
        PlayerId(PlayerIdRepr::Custom(Arc::from("")))
    }
}

impl PlayerId {
    #[inline]
    pub fn as_str(&self) -> &str {
        match &self.0 {
            PlayerIdRepr::Seat(seat) => seat.as_str(),
            PlayerIdRepr::Custom(s) => s,
        }
    }

    /// The seat this id denotes, when it is one of the canonical two.
    #[inline]
    pub fn seat(&self) -> Option<Seat> {
        match &self.0 {
            PlayerIdRepr::Seat(seat) => Some(*seat),
            PlayerIdRepr::Custom(_) => None,
        }
    }
    // No inherent `to_string`: `Display` already gives every caller the same
    // owned `String` through the `ToString` blanket impl, and an inherent
    // method of that name would silently shadow `Display` for `format_args`.
}

impl Deref for PlayerId {
    type Target = str;
    #[inline]
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl AsRef<str> for PlayerId {
    #[inline]
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl core::fmt::Display for PlayerId {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl PlayerId {
    /// Returns the static PlayerId for "p1" — no allocation on normalization.
    #[inline]
    pub fn p1() -> &'static Self {
        static P1: PlayerId = PlayerId(PlayerIdRepr::Seat(Seat::P1));
        &P1
    }
    /// Returns the static PlayerId for "p2" — no allocation on normalization.
    #[inline]
    pub fn p2() -> &'static Self {
        static P2: PlayerId = PlayerId(PlayerIdRepr::Seat(Seat::P2));
        &P2
    }
}

impl From<&str> for PlayerId {
    fn from(s: &str) -> Self {
        match s {
            "p1" => PlayerId(PlayerIdRepr::Seat(Seat::P1)),
            "p2" => PlayerId(PlayerIdRepr::Seat(Seat::P2)),
            _ => PlayerId(PlayerIdRepr::Custom(Arc::from(s))),
        }
    }
}
impl From<String> for PlayerId {
    fn from(s: String) -> Self {
        match s.as_str() {
            "p1" => PlayerId(PlayerIdRepr::Seat(Seat::P1)),
            "p2" => PlayerId(PlayerIdRepr::Seat(Seat::P2)),
            _ => PlayerId(PlayerIdRepr::Custom(Arc::from(s))),
        }
    }
}
impl From<&String> for PlayerId {
    fn from(s: &String) -> Self {
        PlayerId::from(s.as_str())
    }
}
impl From<Arc<str>> for PlayerId {
    fn from(s: Arc<str>) -> Self {
        match s.as_ref() {
            "p1" => PlayerId(PlayerIdRepr::Seat(Seat::P1)),
            "p2" => PlayerId(PlayerIdRepr::Seat(Seat::P2)),
            _ => PlayerId(PlayerIdRepr::Custom(s)),
        }
    }
}
impl From<&PlayerId> for PlayerId {
    fn from(id: &PlayerId) -> Self {
        id.clone()
    }
}
impl From<&PlayerId> for Arc<str> {
    fn from(id: &PlayerId) -> Self {
        match &id.0 {
            PlayerIdRepr::Seat(seat) => Arc::from(seat.as_str()),
            PlayerIdRepr::Custom(s) => s.clone(),
        }
    }
}

impl PartialEq<str> for PlayerId {
    #[inline]
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}
impl PartialEq<&str> for PlayerId {
    #[inline]
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}
impl PartialEq<String> for PlayerId {
    #[inline]
    fn eq(&self, other: &String) -> bool {
        self.as_str() == other.as_str()
    }
}
impl PartialEq<PlayerId> for str {
    #[inline]
    fn eq(&self, other: &PlayerId) -> bool {
        self == other.as_str()
    }
}
impl PartialEq<PlayerId> for &str {
    #[inline]
    fn eq(&self, other: &PlayerId) -> bool {
        *self == other.as_str()
    }
}
impl PartialEq<PlayerId> for String {
    #[inline]
    fn eq(&self, other: &PlayerId) -> bool {
        self.as_str() == other.as_str()
    }
}

#[cfg(feature = "serde_support")]
impl serde::Serialize for PlayerId {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}
#[cfg(feature = "serde_support")]
impl<'de> serde::Deserialize<'de> for PlayerId {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl serde::de::Visitor<'_> for V {
            type Value = PlayerId;
            fn expecting(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                f.write_str("a player id string")
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<PlayerId, E> {
                Ok(PlayerId::from(v))
            }
        }
        d.deserialize_str(V)
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct Player {
    /// Player id — see [`PlayerId`]. Cloning this is a memcpy rather than a
    /// heap allocation.
    pub id: PlayerId,

    pub name: String,

    pub is_first_attacker: bool,

    pub stage: Stage,

    pub live_card_zone: LiveCardZone,

    pub energy_zone: EnergyZone,

    pub main_deck: MainDeck,

    pub energy_deck: EnergyDeck,

    pub hand: Hand,

    pub waitroom: Waitroom,

    pub success_live_card_zone: SuccessLiveCardZone,

    pub exclusion_zone: ExclusionZone,

    /// G8: while a 恋になりたいAQUARIUM-style live card (custom
    /// yell_source_modifier) is in this player's live/success zone, their yell
    /// reveals from the deck BOTTOM instead of the top. Refreshed each
    /// recalculate_constants by GameState::refresh_yell_sources.
    pub yell_from_bottom: bool,

    /// The TIMED half of the same state: a `modify_yell_source` effect executed
    /// by a non-constant ability (PL!S-cl1-007-CL's ライブ開始時 「ライブ終了時まで、
    /// 自分のエールは…デッキの下から行う」). `refresh_yell_sources` ORs this into
    /// `yell_from_bottom` instead of overwriting it, so a constant recalculation
    /// cannot clobber a live-scoped modifier; the temporary-effect expiry clears
    /// it (effect type `yell_source`).
    pub timed_yell_from_bottom: bool,

    // Rule 9.6.2.1.2.1: Track card IDs that moved from non-stage to stage this turn.
    // When checking if an area can be specified for playing a new member, resolve the
    // card currently in that area 窶・if its ID is in this set, the area is locked.
    // This is member-based (not area-based) because:
    //   - R4 (11.10) may position-change the card to a different area
    //   - R3 (4.1.4 exclusion) confirms member-area movement preserves card identity
    //   - R1 checks "繝｡繝ｳ繝舌・繧ｫ繝ｼ繝峨・縺ゅｋ繧ｨ繝ｪ繧｢" = current location of the card
    pub deployed_this_turn: SmallVec<[i16; 4]>,

    pub stage_hearts: Option<crate::card::BaseHeart>,

    pub debut_count_this_turn: u8,

    pub deck_refreshed_this_turn: bool,

    /// Transient event flag set by `Player::refresh()` and harvested into
    /// `EventKind::DeckRefreshed` by `GameState::collect_pending_player_events`.
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub deck_refresh_pending_event: bool,

    pub live_card_set_limit_reduction: u8,

    pub last_resolution_cards: SmallVec<[i16; 4]>,
}

impl Player {
    /// Takes an owned `String` and interns it once. Runs once per game, so the
    /// allocation here is irrelevant to throughput.
    pub fn new(id: String, name: String, is_first_attacker: bool) -> Self {
        Player {
            id: PlayerId::from(id),

            name,

            is_first_attacker,

            stage: Stage::new(),

            live_card_zone: LiveCardZone::new(),

            energy_zone: EnergyZone::new(),

            main_deck: MainDeck::new(),

            energy_deck: EnergyDeck::new(),

            hand: Hand::new(),

            waitroom: Waitroom::new(),

            success_live_card_zone: SuccessLiveCardZone::new(),

            exclusion_zone: ExclusionZone::new(),

            yell_from_bottom: false,

            timed_yell_from_bottom: false,

            deployed_this_turn: SmallVec::new(),

            stage_hearts: None,

            debut_count_this_turn: 0,

            deck_refreshed_this_turn: false,

            deck_refresh_pending_event: false,

            live_card_set_limit_reduction: 0,

            last_resolution_cards: SmallVec::new(),
        }
    }

    pub fn set_main_deck(&mut self, cards: VecDeque<i16>) {
        self.main_deck.replace_cards(cards.into_iter().collect());
    }

    pub fn set_energy_deck(&mut self, cards: VecDeque<i16>) {
        self.energy_deck.replace_cards(cards.into_iter().collect());
    }

    // Linear search; hands are small (5-10 cards).
    pub fn get_card_index_by_id(&self, card_id: i16) -> Option<usize> {
        self.hand.cards.iter().position(|&c| c == card_id)
    }

    pub fn add_card_to_hand(&mut self, card_id: i16) {
        self.hand.add_card(card_id);
    }

    /// Rule 9.6.2.1.2.1: Check if the area currently contains a member deployed this turn.
    /// The restriction follows the member, not the area: if the member position-changes,
    /// the destination area becomes locked, not the vacated one.
    pub fn is_area_locked(&self, area: crate::zones::MemberArea) -> bool {
        let idx = match area {
            crate::zones::MemberArea::LeftSide => 0,
            crate::zones::MemberArea::Center => 1,
            crate::zones::MemberArea::RightSide => 2,
        };
        let card_id = self.stage.stage[idx];
        card_id != -1 && self.deployed_this_turn.contains(&card_id)
    }

    /// Rule 10.5.3-10.5.4: Remove a member from stage and recycle its under-cards.
    /// Member cards under 竊・waitroom. Energy cards under 竊・energy deck.
    /// Returns (removed member card ID, member-under cards sent to the
    /// waitroom, energy-under cards sent to the energy deck). The under-card
    /// lists are returned rather than recorded here because this is a `Player`
    /// method with no `GameState` handle; the movement events for the
    /// rule-mandated placements (10.5.3/10.5.4) are pushed by the
    /// `GameState`-level caller via `record_under_card_recycling`, so the
    /// 「…控え室に置かれたとき」 watchers (e.g. 恋の自動) fire.
    pub fn remove_member_from_stage_with_recycling(
        &mut self,
        index: usize,
        card_db: &CardDatabase,
    ) -> (Option<i16>, SmallVec<[i16; 4]>, SmallVec<[i16; 4]>) {
        if index >= 3 || self.stage.stage[index] == -1 {
            return (None, SmallVec::new(), SmallVec::new());
        }
        let card_id = self.stage.stage[index];
        self.stage.set_slot(index, crate::constants::EMPTY_SLOT);
        // Recycle under-cards
        let area = crate::zones::MemberArea::from_index(index)
            .unwrap_or(crate::zones::MemberArea::RightSide);
        let (member_under, energy_under) = self.stage.recycle_under_cards(area, card_db);
        // Rule 9.6.2.1.2.1: Card is no longer on stage, clean up tracking.
        self.deployed_this_turn.retain(|id| *id != card_id);
        for cid in &member_under {
            self.waitroom.add_card(*cid);
        }
        for cid in &energy_under {
            self.energy_deck.add_card(*cid);
        }
        (Some(card_id), member_under, energy_under)
    }

    // Rule 9.6.2 / Q206 / Q219 / Q225 / Q235: Play member card to stage
    //
    // Rule 9.6.2.1: Specify card and target area
    // Rule 9.6.2.3: Determine and pay cost
    //   Cost = card.cost - cost_reduction + cost_increase
    //   Cost reduction: 蟶ｸ譎・abilities (modify_cost/subtract/hand)
    //   Cost increase: 蟶ｸ譎・abilities (success_live_zone 竊・+cost)
    // Rule 9.6.2.3.2: Baton touch 窶・replace member in target area,
    //   subtract replaced member's cost from payment
    //
    // Q206: "Baton touch target is wait 竊・can I still play?"
    //   竊・Yes. Wait-state members still occupy the area for baton touch.
    //
    // Q219: "Does 蟶ｸ譎・cost reduction apply during baton touch?"
    //   竊・Yes. Cost modifiers are evaluated before baton touch reduction.
    //
    // Q225 / Q235: "How does &-name (multi-member) cards count?"
    //   竊・One card = one member. For group checks, they count as one
    //   member under ANY of their names (player's choice).
    #[allow(clippy::too_many_arguments)]
pub fn move_card_from_hand_to_stage(
        &mut self,
        hand_index: usize,
        stage_area: crate::zones::MemberArea,
        use_baton_touch: Option<bool>,
        card_db: &CardDatabase,
        replaced_member_cost_mod: i16,
        computed_play_cost: u8,
    ) -> Result<(u8, bool, Option<u8>, Option<i16>, Vec<i16>, Vec<i16>), String> {
        // Rule 8.2: Main Phase - Play member card from hand to stage

        if hand_index >= self.hand.cards.len() {
            return Err("Invalid hand index".to_string());
        }

        let card_id = self.hand.remove_at(hand_index);

        if let Some(card) = card_db.get_card(card_id) {
            // log::debug!("Retrieved card: {} (card_no: {})", card.name, card.card_no);

            if !card.is_member() {
                self.hand.insert_at(hand_index, card_id);

                return Err("Only member cards can be placed on stage".to_string());
            }

            // Rule 9.6.2.3: Cost is equal to the card's cost value in energy

            // Rule 9.6.2.3: Determine cost and pay all costs.
            // The caller precomputes the full play cost (reductions +
            // set-override, single source of truth in util::compute_play_cost)
            // BEFORE this call, while the card is still in hand — so the
            // per-unit hand counts see the true hand, not the post-removal one.
            let mut cost_to_pay = computed_play_cost;

            // Rule 9.6.2.3.2: Baton touch - if 1+ energy to pay, can send member from target area to waitroom instead

            // Note: Baton touch sends member from the TARGET area (where you're playing the new member)

            // Track baton touch state and replaced member cost
            let mut baton_touch_replaced_cost: Option<u8> = None;

            // Determine if baton touch should be used:
            // - Some(true)  => explicit baton touch (requires occupied area)
            // - Some(false) => explicit NON-baton play (Q336: full cost even into an
            //                  occupied area; old occupant leaves by rule action 10.5.1
            //                  after the new member arrives, with no transient empty slot)
            // - None        => legacy auto-detect (occupied area => baton touch)
            let occupied = self.stage.get_area(stage_area).is_some();
            let should_use_baton_touch = match use_baton_touch {
                Some(explicit) => explicit,
                None => occupied,
            };

            // Rule 9.6.2.1.2.1: Cannot specify an area where a member deployed
            // this turn currently exists (applies to both baton and non-baton plays
            // into an occupied area).
            if occupied && self.is_area_locked(stage_area) {
                self.hand.insert_at(hand_index, card_id);
                return Err("Cannot play into occupied area: area is locked this turn".to_string());
            }

            // Rule 9.6.2.3.3: a baton touch substitutes for waiting the energy
            // still to be paid, so it is available only while 1 or more [E]
            // remains. With a 0 play cost there is nothing to substitute: the
            // old member leaves by the ordinary placement rule (10.5.1) and no
            // baton-touch event (9.6.2.3.3.1) occurs.
            let baton_touch_used = if should_use_baton_touch && cost_to_pay > 0 {
                if let Some(existing_member) = self.stage.get_area(stage_area) {
                    // Get the member card ID and cost first
                    let member_card_id = existing_member;
                    let base_cost = card_db
                        .get_card(member_card_id)
                        .map(|c| c.cost.unwrap_or(1))
                        .unwrap_or(1);
                    // Include cost modifiers from constant abilities (e.g. +3 cost).
                    // Resolved by the caller (from &game_state.mods) and passed in
                    // to avoid cloning the entire GameModifiers per action.
                    let cost_mod = replaced_member_cost_mod;
                    let replaced_member_cost =
                        crate::constants::floored_cost(base_cost, cost_mod);

                    // Rule 9.6.2.3.2: baton touch reduces the cost by the replaced
                    // member's cost — but ONLY if the baton is actually taken.
                    // Decide affordability before committing the discounted price
                    // and the replacement flag, so the two always agree.
                    let discounted = cost_to_pay.saturating_sub(replaced_member_cost);
                    let active_energy_count = self.energy_zone.active_count();
                    // Equal-or-lower cost baton touches are free, so 0 is affordable
                    // with an empty energy zone.
                    let affordable =
                        discounted == 0 || active_energy_count >= discounted;
                    if affordable {
                        baton_touch_replaced_cost = Some(replaced_member_cost);
                        cost_to_pay = discounted;
                    }
                    affordable
                } else {
                    // No member in target area, can't baton touch

                    self.hand.insert_at(hand_index, card_id);

                    return Err("Cannot baton touch - no member in target area".to_string());
                }
            } else {
                false
            };

            // Check cannot_baton_touch protection BEFORE paying energy
            if baton_touch_used {
                if let Some(member_id) = self.stage.get_area(stage_area) {
                    let has_protection = card_db
                        .get_card(member_id)
                        .is_some_and(|existing_card| {
                            crate::ability::util::has_cannot_baton_touch_protection(
                                card_db,
                                card_id,
                                existing_card,
                            )
                        });
                    if has_protection {
                        self.hand.insert_at(hand_index, card_id);
                        return Err(
                            "Cannot baton touch: member has baton touch discard protection"
                                .to_string(),
                        );
                    }
                }
            }

            // Rule 9.6.2.3.1: Pay energy equal to cost

            if cost_to_pay > 0 {
                // Use EnergyZone::pay_energy to actually tap energy cards

                if let Err(e) = self.energy_zone.pay_energy(cost_to_pay) {
                    self.hand.insert_at(hand_index, card_id);

                    return Err(e);
                }
            }

            let index = match stage_area {
                crate::zones::MemberArea::LeftSide => 0,
                crate::zones::MemberArea::Center => 1,
                crate::zones::MemberArea::RightSide => 2,
            };

            // Rule 10.5.3-10.5.4: the replaced member's under-cards are
            // recycled to the waitroom / energy deck. They are returned
            // (not recorded here — this is a `Player` method) so the
            // `GameState`-level caller can push their movement events.
            let (replaced_member, baton_member_under, baton_energy_under) =
                if self.stage.stage[index] != -1 {
                    let (old_card_opt, mu, eu) =
                        self.remove_member_from_stage_with_recycling(index, card_db);
                    if let Some(old_card) = old_card_opt {
                        self.waitroom.add_card(old_card);
                    }
                    (old_card_opt, mu, eu)
                } else {
                    (None, SmallVec::new(), SmallVec::new())
                };

            self.stage.set_slot(index, card_id);
            // Rule 9.6.2.1.2.1: Card moved from hand (non-stage) to stage, track it.
            self.track_deployment(card_id);

            // Rule 9.6.2.3.2.1: If baton touch performed, trigger 'baton touch' event

            // This is handled in turn.rs after the card is played to stage

            let replaced_id = replaced_member;
            Ok((
                cost_to_pay,
                baton_touch_used,
                baton_touch_replaced_cost,
                replaced_id,
                baton_member_under.into_iter().collect(),
                baton_energy_under.into_iter().collect(),
            ))
        } else {
            self.hand.insert_at(hand_index, card_id);

            Err("Card not found in database".to_string())
        }
    }

    /// Calculate the total hearts provided by all members on stage
    /// Used for heart satisfaction bonus calculation during live
    pub fn calculate_stage_hearts(
        &self,
        card_db: &CardDatabase,
        heart_color_multiplier: &HashMap<i16, crate::card::HeartColor>,
        heart_override: &HashMap<i16, (crate::card::HeartColor, u8)>,
        heart_modifiers: &HashMap<i16, HashMap<crate::card::HeartColor, ModifierEntry>>,
        heart_copy: &HashMap<i16, i16>,
    ) -> crate::card::BaseHeart {
        // A1: single source of truth via stats_pipeline::stage_hearts
        crate::core::stats_pipeline::stage_hearts(
            &self.stage.stage,
            card_db,
            heart_override,
            heart_copy,
            heart_color_multiplier,
            heart_modifiers,
        )
    }

    pub fn activate_all_energy(&mut self) {
        // Rule 7.4.1: Activate all energy zone and member area wait cards

        self.energy_zone.activate_all();

        // Also activate member area wait cards (orientation tracking in GameState modifiers)

        // Orientation tracking lives in GameState modifiers; nothing to do here.
    }

    /// Q280: activate all energy IN WAIT except `excluded` cards that carry a
    /// "縺薙・繧ｨ繝阪Ν繧ｮ繝ｼ縺ｯ谺｡縺ｮ繧ｿ繝ｼ繝ｳ縺ｮ繧｢繧ｯ繝・ぅ繝悶ヵ繧ｧ繧､繧ｺ縺ｫ繧｢繧ｯ繝・ぅ繝悶＠縺ｪ縺・ flag.
    /// Energy activation is tracked as an aggregate `active_energy_count`, so the
    /// flagged cards are subtracted from the count instead of being keyed per card.
    pub fn activate_all_energy_exclude(&mut self, excluded: usize) {
        let total = self.energy_zone.cards.len().u8_count();
        self.energy_zone
            .set_active_count(total.saturating_sub(excluded.u8_count()));
    }

    /// IDs of every card this player currently owns across all zones. Used to scope
    /// owner-specific delayed effects (e.g. "next turn" energy do-not-activate flags)
    /// so an opponent's intervening active phase cannot clear them early.
    pub fn all_card_ids(&self) -> SmallVec<[i16; 64]> {
        let mut out: SmallVec<[i16; 64]> = SmallVec::new();
        out.extend(self.main_deck.cards.iter().copied());
        out.extend(self.hand.cards.iter().copied());
        out.extend(self.energy_zone.cards.iter().copied());
        out.extend(self.energy_deck.cards.iter().copied());
        out.extend(self.waitroom.cards.iter().copied());
        out.extend(self.live_card_zone.cards.iter().copied());
        out.extend(self.success_live_card_zone.cards.iter().copied());
        out.extend(self.exclusion_zone.cards.iter().copied());
        for &cid in self.stage.stage.iter() {
            if cid != -1 {
                out.push(cid);
            }
        }
        for stack in self.stage.under_cards.iter() {
            out.extend(stack.iter().copied());
        }
        out
    }

    pub fn draw_card(&mut self) -> Option<i16> {
        // Rule 8.1: Draw Phase - Active player draws 1 card from main deck to hand
        self.main_deck.draw().inspect(|&card_id| {
            self.add_card_to_hand(card_id);
        })
    }

    pub fn draw_energy(&mut self) -> Option<i16> {
        self.energy_deck.draw().inspect(|&card_id| {
            // Insert at the active boundary (not append): the drawn card is
            // active, and appending past waited cards would corrupt the
            // active-prefix convention.
            self.energy_zone.push_active(card_id);
        })
    }

    // Rule 10.2 / Q53 / Q85 / Q86 / Q100 / Q101 / Q104: Refresh procedure
    //
    // Rule 10.2.1: Refresh is NOT limited to check timing 窶・it can interrupt
    //   mid-effect processing (e.g. during look_at, draw, mill). The interrupted
    //   processing resumes after the refresh completes.
    //
    // Rule 10.2.2: Two independent triggers:
    //   10.2.2.1: Main deck is empty AND waitroom has 竕･1 card
    //   10.2.2.2: "Look at N from top of deck" instruction, but deck has < N cards
    //
    // Rule 10.2.3: Procedure:
    //   1. Take ALL waitroom cards (face-down, shuffled)
    //   2. Place them UNDER any existing deck cards
    //   This matters when refresh is triggered mid-effect (Q85): the cards
    //   already drawn/looked-at from the deck stay above the refreshed cards.
    //
    // Q85: "Look at 5 from deck, deck has 4"
    //   竭 Look 4 from deck 竊・竭｡ deck < 5 triggers 10.2.2.2 refresh 竊・    //      shuffle discard UNDER those 4 竊・竭｢ look 1 more (total 5) 竊・竭｣ resolve
    //
    // Q86: "Look at 5 from deck, deck has exactly 5"
    //   No refresh during look. If resolution empties the deck, refresh happens
    //   after (including just-discarded looked cards if they went to waitroom).
    //
    // Q104: "Mill 5 from deck, deck has 4"
    //   竭 Mill 4 竊・deck = 0, waitroom 竕･1 竊・refresh (10.2.2.1) 竊・竭｡ mill 1 more
    //   The 4 just-milled cards ARE included in the refresh.
    //
    // Q100: Yell 窶・revealed cards in resolution area are NOT in waitroom yet,
    //   so they are NOT included in the refresh when deck hits 0 during yell.
    //
    // Q101: Yell 窶・if BOTH deck AND waitroom become 0 during processing,
    //   the effect stops. A new refresh triggers later when waitroom gets cards.
    //
    // Q122: "Look at 3 from deck, deck has exactly 3" (rearrange type):
    //   No refresh during look because cards haven't left the deck.
    //   If all 3 are then discarded, refresh happens after.
    //
    // Energy deck: does NOT refresh. Energy cards are recycled via:
    //   Rule 10.5.3 窶・member underneath without a member above 竊・waitroom
    //   Rule 10.5.4 窶・energy card in waitroom 竊・energy deck instead
    pub fn refresh(&mut self, card_db: &CardDatabase) {
        // Rule 10.2.2.1: Deck empty AND waitroom has cards
        if self.main_deck.is_empty() && !self.waitroom.cards.is_empty() {
            let waitroom_cards_len = self.waitroom.cards.len();
            let waitroom_cards = self.waitroom.take_all();
            // Rule 10.5.4: an ENERGY card in the waitroom returns to the
            // energy deck, not the main deck.
            let mut to_deck = Vec::with_capacity(waitroom_cards.len());
            let mut to_energy = Vec::new();
            for card in waitroom_cards {
                if card_db
                    .get_card(card)
                    .is_some_and(|c| c.card_type == crate::card::CardType::Energy)
                {
                    to_energy.push(card);
                } else {
                    to_deck.push(card);
                }
            }
            crate::rng::shuffle_slice(&mut to_deck);
            // Rule 10.2.3: Refreshed cards go to the bottom
            // (existing deck cards stay on top)
            let n_energy = to_energy.len();
            for card in to_deck {
                self.main_deck.add_to_bottom(card);
            }
            for card in to_energy {
                self.energy_deck.add_card(card);
            }
            self.deck_refreshed_this_turn = true;
            self.deck_refresh_pending_event = true;
            log::debug!(
                "[DECK_REFRESH] waitroom_moved={} energy_to_energy_deck={} deck_after={} energy_deck={} hand={}",
                waitroom_cards_len,
                n_energy,
                self.main_deck.cards.len(),
                self.energy_deck.cards.len(),
                self.hand.cards.len()
            );
        }
        // Rule 10.2.2.2: Handled by the caller before look_at operations
        // (see execute_look_at in look.rs which implements the Q85 multi-step)
    }

    /// Returns true if the given card ID exists in any of this player's zones.
    ///
    /// Every zone `all_card_ids` lists: a physical card exists once, and
    /// ownership attribution (event bus, movement recorder) must see it
    /// wherever it is.
    pub fn contains_card(&self, cid: i16) -> bool {
        self.main_deck.cards.contains(&cid)
            || self.hand.cards.contains(&cid)
            || self.energy_zone.cards.contains(&cid)
            || self.energy_deck.cards.contains(&cid)
            || self.waitroom.cards.contains(&cid)
            || self.live_card_zone.cards.contains(&cid)
            || self.success_live_card_zone.cards.contains(&cid)
            || self.exclusion_zone.cards.contains(&cid)
            || self.stage.stage.iter().any(|&c| c != -1 && c == cid)
            || self.stage.under_cards.iter().any(|s| s.contains(&cid))
    }

    /// Track a card as deployed this turn (idempotent).
    pub fn track_deployment(&mut self, card_id: i16) {
        if !self.deployed_this_turn.contains(&card_id) {
            self.deployed_this_turn.push(card_id);
        }
    }
}
