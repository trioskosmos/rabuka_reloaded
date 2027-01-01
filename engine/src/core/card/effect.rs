use super::*;

// `AbilityEffect.kind` holds the decoded effect payload: the shared
// `EffectFilter`, behind an `Arc` so that cloning an ability is a refcount
// bump rather than a deep copy of a ~1.2 KB filter. It used to be a
// hand-rolled pool box (`core::pool::EkBox`) on desktop and a plain `Box` on
// `no_std`. The pool was worse on both counts: `Clone` took two `Mutex`
// lock/unlock pairs and then deep-copied the payload into a *fresh* pool slot,
// and `Deref`/`DerefMut` were `unsafe` dereferences of pool memory rather
// than a pointer chase.
//
// `Arc` is what the `no_std` side was already missing: reads are an ordinary
// deref, and the mutation sites use `Arc::make_mut`, which is a no-op
// clone-free write whenever the effect is uniquely owned (which is the case
// for every build-time site) and a copy only when it is genuinely shared.
//
// The payload itself is exactly the filter. An intermediate
// `Option<Arc<EffectKind>>` wrapper — `EffectKind` being a struct holding
// `Option<Box<EffectFilter>>` — used to sit between the `Option` and the
// `Arc`, carrying no information beyond the filter (every accessor funnels
// through `kind → filter → field`), so it was deleted and the filter is stored
// directly. `None` means "no filter conditions": every accessor maps it to
// `None` per field, exactly what the wrapper's empty-filter case produced.

#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct Ability {
    #[cfg_attr(feature = "serde_support", serde(default = "default_empty_string"))]
    pub full_text: String,
    /// Trigger prefix stripped from `full_text` (e.g. "【自】"). Usually derived
    /// on demand from `full_text`; only populated directly when the source JSON
    /// carries an explicit, non-derivable value. `None` means "derive from
    /// `full_text`" — see `Ability::triggerless_text`.
    #[cfg_attr(
        feature = "serde_support",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub triggerless_text: Option<String>,
    pub triggers: Option<ArcStr>,
    pub use_limit: Option<u8>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub is_null: bool,
    pub cost: Option<Box<AbilityCost>>,
    pub effect: Option<Box<AbilityEffect>>,
    pub keywords: Option<Vec<Keyword>>,
    /// Precomputed [`TriggerMask`] for `triggers`, parsed once on
    /// first use and cached here. Decoded abilities live behind
    /// process-global `OnceLock` slots (`ability_store`), so the
    /// parse runs at most once per ability index for the whole
    /// process — every trigger scan after the first tests a bit
    /// instead of re-splitting the `triggers` text
    /// (docs/PERF_ENGINE_OPTIMIZATION_CATALOG.md §4.11). A pure
    /// function of `triggers`, so it is serde-skipped: never a
    /// wire field.
    #[cfg(not(feature = "no_std"))]
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub(crate) trigger_mask: std::sync::OnceLock<crate::triggers::TriggerMask>,
    /// Parser-stamped [`WatchEvent`] for `自動` abilities — separates the
    /// trigger event subscription from the intervening-if condition (see
    /// `docs/JIDOU_EVENT_BUS.md`). `None` for non-auto abilities.
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub watch_event: Option<WatchEvent>,
}

// PartialEq/Eq are manual: the two mask fields are caches of pure
// functions of `triggers`, and a derived impl would compare the
// OnceLock contents — making two otherwise-identical abilities
// unequal when only one has had its mask computed.
impl PartialEq for Ability {
    fn eq(&self, other: &Self) -> bool {
        self.full_text == other.full_text
            && self.triggerless_text == other.triggerless_text
            && self.triggers == other.triggers
            && self.use_limit == other.use_limit
            && self.is_null == other.is_null
            && self.cost == other.cost
            && self.effect == other.effect
            && self.keywords == other.keywords
            && self.watch_event == other.watch_event
    }
}
impl Eq for Ability {}

#[cfg(feature = "serde_support")]
fn default_empty_string() -> String {
    String::new()
}

impl Ability {
    /// The precomputed trigger mask for this ability's `triggers`
    /// text, parsed on first call and cached in the struct. On
    /// `no_std` builds there is no cache; `has_trigger` parses
    /// directly.
    #[cfg(not(feature = "no_std"))]
    pub fn trigger_mask(&self) -> crate::triggers::TriggerMask {
        *self.trigger_mask.get_or_init(|| {
            crate::triggers::TriggerMask::parse(self.triggers.as_deref().unwrap_or(""))
        })
    }

    /// Parser-stamped [`WatchEvent`] classification for this ability.
    #[inline]
    pub fn watch_event(&self) -> WatchEvent {
        self.watch_event.unwrap_or(WatchEvent::NotAuto)
    }

    /// Precomputed [`WatchMask`] bitmask of event families this `自動` ability
    /// subscribes to (empty for non-`自動` abilities).
    #[inline]
    pub fn watch_mask(&self) -> WatchMask {
        match self.watch_event() {
            WatchEvent::NotAuto => WatchMask::EMPTY,
            WatchEvent::PlacedInSuccessZone => WatchMask::PLACED_IN_SUCCESS_ZONE,
            WatchEvent::DeckRefreshed => WatchMask::DECK_REFRESHED,
            WatchEvent::ZoneChange { .. } => WatchMask::ZONE_CHANGE,
            WatchEvent::AreaMoved => WatchMask::AREA_MOVED,
            WatchEvent::YellRevealed => WatchMask::YELL_REVEALED,
            WatchEvent::BatonTouch => WatchMask::BATON_TOUCH,
            WatchEvent::Appearance => WatchMask::APPEARANCE,
            WatchEvent::EnergyPlaced => WatchMask::ENERGY_PLACED,
            WatchEvent::StateChanged => WatchMask::STATE_CHANGED,
            WatchEvent::AbilityResolved => WatchMask::ABILITY_RESOLVED,
            WatchEvent::StateInvariant => WatchMask::STATE_INVARIANT,
            WatchEvent::Multi(mask) => mask,
        }
    }

    /// Does this ability carry the given trigger kind? The single
    /// source of truth for trigger matching across resolver,
    /// trigger scans, and UI. Replaces scattered substring
    /// `contains()` checks.
    ///
    /// Tests the precomputed [`TriggerMask`] (one bitwise AND)
    /// instead of re-parsing the `triggers` text on every call;
    /// the mask is parsed once per ability and cached, and
    /// decoded abilities are cached process-globally, so the
    /// parse happens at most once per ability index per process.
    pub fn has_trigger(&self, kind: crate::triggers::TriggerKind) -> bool {
        #[cfg(not(feature = "no_std"))]
        {
            self.trigger_mask().contains(kind)
        }
        #[cfg(feature = "no_std")]
        {
            self.triggers
                .as_deref()
                .is_some_and(|t| crate::triggers::parse_triggers(t).any(|k| k == kind))
        }
    }

    /// Return the text with any leading trigger clause (e.g. `【自】`) stripped.
    /// When `triggerless_text` was explicitly set it is returned directly;
    /// otherwise it is derived from `full_text` on demand.
    pub fn triggerless_text(&self) -> &str {
        match &self.triggerless_text {
            Some(t) => t.as_str(),
            None => {
                let ft = self.full_text.trim_start();
                if let Some(rest) = ft.strip_prefix("【") {
                    if let Some(idx) = rest.find('】') {
                        // `idx` is an offset into `rest`, which starts AFTER
                        // the 【 - slicing `ft` with it started 3 bytes early
                        // and left the closing 】 in the text.
                        return &rest[idx + '】'.len_utf8()..];
                    }
                }
                ft
            }
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde_support", serde(transparent))]
pub struct AbilityCost(pub AbilityEffect);

impl From<AbilityCost> for AbilityEffect {
    fn from(cost: AbilityCost) -> Self {
        cost.0
    }
}

impl From<AbilityEffect> for AbilityCost {
    fn from(effect: AbilityEffect) -> Self {
        AbilityCost(effect)
    }
}

impl core::ops::Deref for AbilityCost {
    type Target = AbilityEffect;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl core::ops::DerefMut for AbilityCost {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/// True when an exclusion list is exactly the one group an inclusion names.
///
/// Both spellings can occur in the corpus, so the comparison is by the same
/// whitespace-and-micro-sign normalisation `card_matches_group_str` uses rather than by
/// string equality.
fn excluded_matches(excluded: &[String], included: &str) -> bool {
    excluded.len() == 1
        && crate::ability::util::group_names_equal(&excluded[0], included)
}

impl AbilityCost {
    /// Borrow the compound branch of the wrapped effect, if any.
    ///
    /// `AbilityCost` is a newtype over `AbilityEffect`; this forwards
    /// [`AbilityEffect::compound_branch`] so cost handlers can read the branch
    /// without reaching through `.0`.
    pub fn compound_branch(&self) -> Option<&CompoundBranch> {
        self.0.compound_branch()
    }

    /// Mutably borrow the compound branch, creating it if absent.
    pub fn compound_branch_mut(&mut self) -> &mut CompoundBranch {
        self.0.compound_branch_mut()
    }

    /// Forward of [`AbilityEffect::actions`] for cost handlers.
    pub fn actions(&self) -> Option<&Vec<Arc<AbilityEffect>>> {
        self.0.actions()
    }
    /// Build a `CardFilter` containing the same 7 base filter fields that
    /// `AbilityEffect::filter_subset` exposes. Mirrors that method so cost
    /// handlers can use the same consolidation pattern as effect handlers.
    pub fn filter_subset(&self) -> crate::ability::util::CardFilter<'_> {
        // Single filter builder: delegate to CardFilter::from_effect so the
        // full field set (characters, need_heart_*, cost_total, distinct, ...)
        // is always honored. Previously this was a hand-maintained minimal
        // subset that silently dropped fields (e.g. `characters`), causing
        // condition/effect mismatches (CLEAN-G15/D20).
        crate::ability::util::CardFilter::from_effect(self)
    }
}

/// Grouped sub-effect fields used by compound action handlers
/// (Sequential, ConditionalAlternative, ConditionalOnResult, ConditionalOnOptional, LookAndSelect).
/// Flattened into AbilityEffect via `#[serde(flatten)]` for JSON backward compat.
///
/// The 4 specialized compound shapes (look_and_select, conditional_alternative,
/// conditional_on_result, conditional_on_optional) are all normalized into the
/// unified `effect_steps` form by the engine on dispatch. The legacy fields
/// (look_action/select_action/primary_effect/...) are kept here for backward
/// compatibility with previously-generated `abilities.json` files; new
/// parsers should emit only `effect_steps`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct CompoundBranch {
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub look_action: Option<Arc<AbilityEffect>>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub select_action: Option<Arc<AbilityEffect>>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub actions: Option<Vec<Arc<AbilityEffect>>>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub primary_effect: Option<Arc<AbilityEffect>>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub alternative_condition: Option<Arc<Condition>>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub result_condition: Option<Arc<Condition>>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub followup_action: Option<Arc<AbilityEffect>>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub optional_action: Option<Arc<AbilityEffect>>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub conditional_action: Option<Arc<AbilityEffect>>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub conditional_negation: Option<bool>,
}

/// One branch of an OR'd ability filter. At least one branch must match
/// for the card to pass.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct AbilityFilterBranch {
    pub ability_filter: Option<AbilityFilter>,
    pub ability_filter_triggers: Option<Vec<String>>,
}

/// Parser-emitted per-unit counting mode (§5.2).
///
/// The three per-unit chains (gain / constant / draw in
/// `ability/util/per_unit.rs`) used to re-derive which counting branch
/// applies by sniffing sibling fields (`per_unit_aggregate`,
/// `per_unit_source`, raw `per_unit_type` strings, `activated_this_turn`)
/// in a different precedence order per chain. The parser knows the clause
/// when it builds the IR, so it classifies each per-unit effect ONCE
/// (`cards/ability_extraction/parser_per_unit.py`) and stamps the mode;
/// the chains dispatch on this typed discriminant. Runtime-gated
/// sub-branches (waitroom discard, draw changed-state members) stay in
/// the engine under their mode — the stamp selects the branch family,
/// the evaluators still read live state.
///
/// Wire strings are the variant names below; decode is
/// [`PerUnitMode::from_wire`] (in the generated effect decoder).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub enum PerUnitMode {
    /// Filtered zone tally (host-drop on the `-1` sentinel, distinct honoured).
    #[cfg_attr(feature = "serde_support", serde(rename = "tally"))]
    Tally,
    /// Sum of printed scores of matching cards.
    #[cfg_attr(feature = "serde_support", serde(rename = "score_sum"))]
    ScoreSum,
    /// Distinct printed costs among matching cards (constant chain only).
    #[cfg_attr(feature = "serde_support", serde(rename = "distinct_cost"))]
    DistinctCost,
    /// The host member's own printed cost (constant chain, `per_unit_type: cost`).
    #[cfg_attr(feature = "serde_support", serde(rename = "host_cost"))]
    HostCost,
    /// Raw multiplier arm for member-with-energy-under clauses (unfiltered).
    #[cfg_attr(feature = "serde_support", serde(rename = "member_with_energy_under"))]
    MemberWithEnergyUnder,
    /// Members activated this turn (gain chain `activated_this_turn`).
    #[cfg_attr(feature = "serde_support", serde(rename = "activated_this_turn"))]
    ActivatedThisTurn,
    /// Filtered count over the revealed-cards pool (gain chain).
    #[cfg_attr(feature = "serde_support", serde(rename = "revealed_filtered"))]
    RevealedFiltered,
    /// Energy paid for the current activation (gain chain `paid_energy`).
    #[cfg_attr(feature = "serde_support", serde(rename = "paid_energy"))]
    PaidEnergy,
    /// Discard-batch count over cards THIS ability moved (gain
    /// `per_unit_source: previous_moved_cards` override).
    #[cfg_attr(feature = "serde_support", serde(rename = "discard_batch_this"))]
    DiscardBatchThis,
    /// Discard-batch count over the tracked moved batch
    /// (`recently_moved.or(entry_snapshot)`), scalar fallback unfiltered.
    #[cfg_attr(feature = "serde_support", serde(rename = "discard_batch_tracked"))]
    DiscardBatchTracked,
    /// Waitroom discard-batch, applied only when the runtime gate
    /// (`last_discard_count > 0 || recently_moved.is_some()`) holds;
    /// otherwise the tally result stands (gain chain).
    #[cfg_attr(feature = "serde_support", serde(rename = "waitroom_discard_batch"))]
    WaitroomDiscardBatch,
    /// Length of the tracked moved batch (`per_unit_type: energy_deck`).
    #[cfg_attr(feature = "serde_support", serde(rename = "energy_deck_moved"))]
    EnergyDeckMoved,
    /// Members waited by this cost (`per_unit_source: this_cost_waited`, draw chain).
    #[cfg_attr(feature = "serde_support", serde(rename = "this_cost_waited"))]
    ThisCostWaited,
    /// Draw-chain member count: changed-state members, else the
    /// group-filtered stage count (both runtime sub-branches).
    #[cfg_attr(feature = "serde_support", serde(rename = "draw_member"))]
    DrawMember,
    /// Raw zone lengths, no filter (draw chain fallback).
    #[cfg_attr(feature = "serde_support", serde(rename = "raw_multiplier"))]
    RawMultiplier,
}

impl PerUnitMode {
    pub fn as_str(self) -> &'static str {
        match self {
            PerUnitMode::Tally => "tally",
            PerUnitMode::ScoreSum => "score_sum",
            PerUnitMode::DistinctCost => "distinct_cost",
            PerUnitMode::HostCost => "host_cost",
            PerUnitMode::MemberWithEnergyUnder => "member_with_energy_under",
            PerUnitMode::ActivatedThisTurn => "activated_this_turn",
            PerUnitMode::RevealedFiltered => "revealed_filtered",
            PerUnitMode::PaidEnergy => "paid_energy",
            PerUnitMode::DiscardBatchThis => "discard_batch_this",
            PerUnitMode::DiscardBatchTracked => "discard_batch_tracked",
            PerUnitMode::WaitroomDiscardBatch => "waitroom_discard_batch",
            PerUnitMode::EnergyDeckMoved => "energy_deck_moved",
            PerUnitMode::ThisCostWaited => "this_cost_waited",
            PerUnitMode::DrawMember => "draw_member",
            PerUnitMode::RawMultiplier => "raw_multiplier",
        }
    }

    /// Wire decode table. Unknown spellings return `None` (the chains then
    /// log and fall back to the tally policy) rather than guessing a branch.
    // Not `core::str::FromStr`: a wire decode table returning `Option`, not a
    // fallible parser.
    #[allow(clippy::should_implement_trait)]
    pub fn from_wire(s: &str) -> Option<PerUnitMode> {
        match s {
            "tally" => Some(PerUnitMode::Tally),
            "score_sum" => Some(PerUnitMode::ScoreSum),
            "distinct_cost" => Some(PerUnitMode::DistinctCost),
            "host_cost" => Some(PerUnitMode::HostCost),
            "member_with_energy_under" => Some(PerUnitMode::MemberWithEnergyUnder),
            "activated_this_turn" => Some(PerUnitMode::ActivatedThisTurn),
            "revealed_filtered" => Some(PerUnitMode::RevealedFiltered),
            "paid_energy" => Some(PerUnitMode::PaidEnergy),
            "discard_batch_this" => Some(PerUnitMode::DiscardBatchThis),
            "discard_batch_tracked" => Some(PerUnitMode::DiscardBatchTracked),
            "waitroom_discard_batch" => Some(PerUnitMode::WaitroomDiscardBatch),
            "energy_deck_moved" => Some(PerUnitMode::EnergyDeckMoved),
            "this_cost_waited" => Some(PerUnitMode::ThisCostWaited),
            "draw_member" => Some(PerUnitMode::DrawMember),
            "raw_multiplier" => Some(PerUnitMode::RawMultiplier),
            _ => None,
        }
    }
}

/// Parser-stamped canonical runtime shape for `place_energy_under_member`
/// (R9). One printed action covers five distinct execution branches; the
/// parser classifies the clause once instead of `energy.rs` re-deriving the
/// branch from `source` / `destination` / `state_change` strings on every
/// execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde_support", derive(Serialize))]
pub enum EnergyPlaceShape {
    /// Energy deck -> energy zone in WAIT state.
    #[cfg_attr(feature = "serde_support", serde(rename = "energy_deck_to_wait"))]
    EnergyDeckToWait,
    /// Deploy a member from under this member into an empty stage slot.
    #[cfg_attr(feature = "serde_support", serde(rename = "under_member_to_empty_area"))]
    UnderMemberToEmptyArea,
    /// Place energy cards from the energy deck under a stage member.
    #[cfg_attr(feature = "serde_support", serde(rename = "energy_deck_to_under_member"))]
    EnergyDeckToUnderMember,
    /// Select card(s) from under a member to move.
    #[cfg_attr(feature = "serde_support", serde(rename = "under_member_select"))]
    UnderMemberSelect,
    /// Select energy card(s) from the energy zone to place under a member.
    #[cfg_attr(feature = "serde_support", serde(rename = "energy_zone_to_under_member"))]
    EnergyZoneToUnderMember,
}

impl EnergyPlaceShape {
    pub fn as_str(self) -> &'static str {
        match self {
            EnergyPlaceShape::EnergyDeckToWait => "energy_deck_to_wait",
            EnergyPlaceShape::UnderMemberToEmptyArea => "under_member_to_empty_area",
            EnergyPlaceShape::EnergyDeckToUnderMember => "energy_deck_to_under_member",
            EnergyPlaceShape::UnderMemberSelect => "under_member_select",
            EnergyPlaceShape::EnergyZoneToUnderMember => "energy_zone_to_under_member",
        }
    }

    /// Wire decode table. Unknown spellings return `None`; the executor fails
    /// closed (logs and returns) rather than guessing a branch from strings.
    #[allow(clippy::should_implement_trait)]
    pub fn from_wire(s: &str) -> Option<EnergyPlaceShape> {
        match s {
            "energy_deck_to_wait" => Some(EnergyPlaceShape::EnergyDeckToWait),
            "under_member_to_empty_area" => Some(EnergyPlaceShape::UnderMemberToEmptyArea),
            "energy_deck_to_under_member" => Some(EnergyPlaceShape::EnergyDeckToUnderMember),
            "under_member_select" => Some(EnergyPlaceShape::UnderMemberSelect),
            "energy_zone_to_under_member" => Some(EnergyPlaceShape::EnergyZoneToUnderMember),
            _ => None,
        }
    }
}

/// Shared filter/targeting fields extracted from the former EffectKind variants.
/// One canonical copy per concept: fields that already live on `AbilityEffect`
/// or `CompoundBranch` are not duplicated here.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde_support", derive(Serialize))]
pub struct EffectFilter {
    pub card_type: Option<CardType>,
    pub exclude_self: Option<bool>,
    pub same_name: Option<bool>,
    pub same_unit_name: Option<bool>,
    pub group_names: Option<Box<Vec<String>>>,
    pub self_target: Option<bool>,
    /// "Under THIS member" for under_member placement (e.g. "…をこのメンバーの
    /// 下に置く"). Distinct from `self_target` (which has source-filtering
    /// semantics). When set, the player does NOT choose which stage member
    /// receives the card — it auto-places under the activating member.
    pub under_self: Option<bool>,
    pub location: Option<ArcStr>,
    pub heart_colors: Box<Vec<String>>,
    pub characters: Option<Box<Vec<String>>>,
    pub exclude_characters: Option<Box<Vec<String>>>,
    pub exclude_group_names: Option<Box<Vec<String>>>,
    pub activation_position: Option<ArcStr>,
    pub original_value: Option<bool>,
    /// 「元々持つハートの数がNつ以下」 — bound on the SUM of a card's printed hearts.
    /// Static card data, so unlike a current-blade bound it is evaluated inside
    /// `CardFilter::matches`. Defaults to `<=` when the operator is absent, since
    /// 「Nつ以下」 is the phrasing this exists for.
    pub heart_total_limit: Option<u8>,
    pub heart_total_operator: Option<ArcStr>,
    pub target_count: Option<u8>,
    pub group_reference: Option<ArcStr>,
    pub state: Option<Box<EffectState>>,
    pub distinct: Option<Box<DistinctType>>,
    pub position: Option<Box<PositionInfo>>,
    pub negation: Option<bool>,
    pub per_unit_heart_colors: Box<Vec<String>>,
    pub cost_limit: Option<u8>,
    pub cost_limit_operator: Option<Operator>,
    /// Discrete set of allowed cost values (OR) — e.g. "コストが10か20" → [10, 20].
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub cost_values: Option<Vec<u8>>,
    /// Blade-count target filter (e.g. "ブレードを4つ以上持つ"). Whether it
    /// means the printed/original value or the CURRENT total is decided by the
    /// effect's `original_value` flag when building a CardFilter.
    pub blade_limit: Option<u8>,
    pub blade_limit_operator: Option<Operator>,
    /// Dynamic blade limit: when set, the effective blade_limit is
    /// (energy cards under the activating member) + blade_limit_offset (C5).
    pub blade_limit_from_energy_under: Option<bool>,
    /// Dynamic blade limit referenced to the member paid as a wait cost:
    /// effective blade_limit = (original blade of the member waited as the cost) + offset.
    pub blade_limit_from_cost_member: Option<bool>,
    /// Dynamic blade limit referenced to the ACTIVATING member:
    /// effective blade_limit = (original blade of this member) - offset
    /// (PL!S-pb2-011-P＋: 「このメンバーより少ない数のブレードを持つ」,
    /// offset 1, strict fewer).
    pub blade_limit_from_activating_member: Option<bool>,
    /// The addend used when `blade_limit_from_energy_under` is set (the
    /// "1を足した数" +N in the text), so the JSON makes the +N explicit.
    pub blade_limit_offset: Option<u8>,
    /// C6 keep-N-shuffle-rest: both players each select up to `count` hand
    /// cards to keep; the OTHER hand cards shuffle under their own deck.
    pub keep_shuffle_under: Option<bool>,
    pub need_heart_color: Option<ArcStr>,
    pub need_heart_operator: Option<Operator>,
    pub need_heart_total: Option<u8>,
    pub cost_reference: Option<ArcStr>,
    pub cost_offset: Option<i8>,
    pub target_member: Option<ArcStr>,
    pub target_from_selection: Option<bool>,
    pub source_position: Option<ArcStr>,
    /// Cross-position comparison reference (e.g. "right_side"). The parser
    /// echoes the condition-level `position_compare` on effect objects; the
    /// condition side carries the evaluated value. Decoded here so bytecode
    /// stops warning; no executor reads the effect copy yet.
    pub position_compare: Option<ArcStr>,
    /// Origin of a gained ability (corpus: only "under_member"). The
    /// gain_ability_from_source executor hardcodes the under-member lookup,
    /// which matches every corpus value — stored for visibility so a future
    /// new value warns loudly instead of dropping silently.
    pub source_location: Option<ArcStr>,
    pub exclude_selected: Option<bool>,
    pub discard_remaining: Option<bool>,
    pub self_cost: Option<bool>,
    pub filter_targets_by_heart_colors: Option<bool>,
    pub exclude_position: Option<ArcStr>,
    pub card_property: Option<ArcStr>,
    /// Seat scope of a per-unit COUNT when it differs from the action's own
    /// `target` (「自分と相手のステージにいるメンバー1人につき、…」 on a reveal
    /// that must read the ACTIVATING player's deck). `count_target: both`
    /// sums both seats; absent keeps the historical `target` reading.
    pub count_target: Option<ArcStr>,
    pub card_names: Box<Vec<String>>,
    pub all: Option<bool>,
    pub requires_under_card: Option<bool>,
    pub cost_total: Option<u8>,
    pub cost_total_operator: Option<Operator>,
    pub require_all_heart_colors: Option<bool>,
    pub heart_color_count: Option<u8>,
    pub placement_order: Option<PlacementOrder>,
    pub remainder_destination: Option<ArcStr>,
    pub remainder_placement_order: Option<PlacementOrder>,
    pub multiple_targets: Option<bool>,
    pub name_constraint: Option<ArcStr>,
    pub name_constraint_source: Option<ArcStr>,
    pub ability_filter: Option<AbilityFilter>,
    pub ability_filter_triggers: Option<Box<Vec<String>>>,
    pub or_ability_filters: Option<Box<Vec<AbilityFilterBranch>>>,
    pub or_card_types: Option<Box<Vec<String>>>,
    pub exclude_heart_colors: Option<Box<Vec<String>>>,
    pub identities: Option<Box<Vec<String>>>,
    pub trigger_filter: Option<Box<Vec<String>>>,
    pub cost_limit_min: Option<u8>,
    pub cost_limit_max: Option<u8>,
    pub exclude_by_name_source: Option<ArcStr>,
    pub target_trigger: Option<ArcStr>,
    pub source_card: Option<ArcStr>,
    pub suppressed_trigger: Option<ArcStr>,
    pub ref_value: Option<ArcStr>,
    pub id: Option<ArcStr>,
    pub parenthetical: Option<Box<Vec<String>>>,
    /// 「このターン中に…アクティブにしていた」 — a per-turn HISTORY clause, not a
    /// state filter. The counted set is GameState::cards_activated_this_turn (members
    /// that were in wait and have been activated this turn), filtered to location
    /// and group_names — NOT the set of members currently in wait.
    /// PL!-pb2-010-P＋ 綎滄絵針.
    pub activated_this_turn: Option<bool>,
    /// 「このメンバーが、自分のカードの能力のコストを支払うため」 — also a per-turn HISTORY
    /// clause. The set is GameState::cards_paid_cost_this_turn: the members that have PAID
    /// the cost of one of their own abilities this turn. It is not a comparison on cost, and
    /// not a state — which is why the parser emitting a bare `comparison_condition` here made
    /// it a tautology. PL!-pb2-021-N 南ことり.
    pub paid_cost_this_turn: Option<bool>,
    pub timing_condition: Option<ArcStr>,
    pub all_regions: Option<bool>,
    /// The groups whose effects see a `count_as_multiple` weight
    /// (PL!-pb2-041-L: 「自分の『lily white』のカードの効果によって…」). This is the
    /// OPPOSITE direction to `group_names` and must never be used as a card filter.
    pub counted_by: Option<Box<Vec<String>>>,
    /// The weight itself for `count_as_multiple` — 「このカードは2枚として扱う」.
    pub count_as: Option<u8>,
    pub per_unit: Option<bool>,
    pub per_unit_count: Option<u8>,
    pub per_unit_type: Option<ArcStr>,
    /// When set, the per-unit count is an aggregate over the matching cards rather
    /// than a tally of them. `"score"` = the sum of the cards' printed scores, for
    /// 「…のスコアの合計Nにつき」. `per_unit_type` still names the zone; only the
    /// measured quantity changes, so the two are kept apart.
    pub per_unit_aggregate: Option<ArcStr>,
    /// What the per-unit count is measured against (e.g. "previous_moved_cards"
    /// = cards moved by the preceding action step). Without this the generic
    /// per-unit branch wrongly counts the default location instead.
    pub per_unit_source: Option<ArcStr>,
    pub per_unit_location: Option<ArcStr>,
    pub original_count: Option<u8>,
    pub original_operator: Option<Operator>,
    pub value: Option<u8>,
    pub per_group: Option<bool>,
    pub per_group_count: Option<u8>,
    /// Cost requires one card PER named character (e.g. LL-bp7-001's three
    /// names) rather than `count` cards matching any of them. The play-time
    /// alt-cost hook (phases.rs `play_time_alt_cost_chars`) enforces this via
    /// the `characters` list with distinct assignment.
    pub per_character: Option<bool>,
    pub energy_count: Option<u8>,
    pub repeat_limit: Option<u8>,
    pub operation: Option<Operation>,
    pub cost_from_revealed: Option<bool>,
    pub resource: Option<ArcStr>,
    pub resource_on_select: Option<Box<AbilityEffect>>,
    pub resource_icon_count: Option<u8>,
    pub sign: Option<ArcStr>,
    pub heart_type: Option<ArcStr>,
    pub heart_color: Option<ArcStr>,
    pub heart_colors_from_selected_card: Option<bool>,
    pub heart_selection: Option<bool>,
    pub blade_type: Option<ArcStr>,
    pub lose_blade_hearts: Option<bool>,
    pub score_floor: Option<u8>,
    pub blind: Option<bool>,
    pub picker: Option<ArcStr>,
    pub reveal: Option<bool>,
    pub choice_type: Option<ArcStr>,
    pub choice_options: Option<Box<Vec<String>>>,
    pub choice_based: Option<bool>,
    pub choice: Option<bool>,
    pub any_number: Option<bool>,
    pub question: Option<ArcStr>,
    pub answers: Option<Box<Vec<String>>>,
    pub choice_maker: Option<ArcStr>,
    pub choice_condition: Option<Arc<Condition>>,
    pub quoted_text: Option<Box<QuotedText>>,
    pub options: Option<Box<Vec<Box<AbilityEffect>>>>,
    pub ability_gain: Option<ArcStr>,
    pub ability_gain_trigger: Option<ArcStr>,
    pub ability_text: Option<ArcStr>,
    /// Anaphora reference: "cost_waited" for 「これによってウェイト状態になった
    /// メンバーは…」 (points at members put to wait by this ability's cost).
    pub anaphora: Option<ArcStr>,
    pub action_by: Option<ArcStr>,
    pub trigger_type: Option<ArcStr>,
    pub triggers: Option<ArcStr>,
    pub use_limit: Option<u8>,
    pub allow_occupied_stage: Option<bool>,
    /// 「これにより登場したメンバーの登場能力は発動しない」 (PL!HS-bp8-021-L).
    /// A property of the whole ability, not of one leg: the deploy happens in a
    /// nested `conditional_action`, so `fire_debut_side_effects` reads it off the
    /// queue entry's top-level effect before enqueuing the placed card's 登場
    /// abilities. A per-leg flag would be invisible at that point.
    pub suppress_debut_ability: Option<bool>,
    /// `activate_ability` only: fire the named ability WITHOUT paying its cost
    /// (「…能力をコストを支払わずに発動させる」). A waived cost is not a paid
    /// cost: the ability's own effect resolves as printed, but a consequence
    /// gated on 「そうした場合」 does not happen, because the cost it refers to
    /// was never paid (QA Q343 for 大沢瑠璃乃, Q345 for 桂城泉).
    pub skip_cost: Option<bool>,
    pub effect_constraint: Option<ArcStr>,
    pub effect_type: Option<ArcStr>,
    pub treat_as: Option<ArcStr>,
    pub replaces_event: Option<ArcStr>,
    pub restriction_type: Option<ArcStr>,
    pub restricted_destination: Option<ArcStr>,
    pub alternative_effect: Option<Box<AbilityEffect>>,
    pub alternative_count_type: Option<ArcStr>,
    pub yell_source: Option<ArcStr>,
    pub baton_touch_trigger: Option<bool>,
    /// Q326 baton-discount bonus (X15): typed replacement for the
    /// gained-effect text sniff (「コストにN足した値」) in the
    /// constant-cost pass. Emitted by the parser on `play_baton_touch`
    /// gained effects; the bonus added to a waited source's discount.
    pub baton_discount_bonus: Option<u8>,
    pub shuffle: Option<bool>,
    pub opponent_action: Option<Box<AbilityEffect>>,
    pub gained_effect: Option<Box<AbilityEffect>>,
    pub duration: Option<ArcStr>,
    pub delayed: Option<bool>,
    pub phase: Option<ArcStr>,
    pub timing: Option<ArcStr>,
    pub state_change: Option<Box<EffectState>>,
    pub dynamic_count: Option<Box<DynamicCount>>,
    pub activation_condition_parsed: Option<Box<Condition>>,
    /// Parser-resolved play-time cost intent: "reduction" (コストがN減る) or
    /// "alternate_cost" (コストがNになる). Never asked of printed text at runtime.
    pub play_time_cost: Option<ArcStr>,
    /// Payment kind for a play-time reduction: "shuffle_waitroom" | "wait_stage".
    pub play_time_payment: Option<ArcStr>,
    /// 「控え室に置いた…カードが持つハートの色1つにつき」 grant.
    pub heart_colors_from_discarded_cards: Option<bool>,
    /// gain_ability: the outer clause names stage members as recipients.
    pub select_stage_members: Option<bool>,
    /// gain_ability: copy the cost card's printed ability rather than the text.
    pub copy_ability_from_cost_card: Option<bool>,
    /// This move places a card that was revealed from hand as an ability cost
    /// into the success zone (Q301: success-replacement returns it to hand).
    pub revealed_from_hand: Option<bool>,
    /// For each_time ability-resolution watchers: the trigger label watched
    /// (e.g. "ライブ開始時" / "ライブ成功時").
    pub watched_trigger: Option<ArcStr>,
    /// Parser-emitted per-unit counting mode (§5.2). Stamped once at
    /// extraction (`cards/ability_extraction/parser_per_unit.py`); the
    /// gain/constant/draw per-unit chains dispatch on it instead of
    /// re-deriving precedence from sibling fields. Appended LAST for
    /// wire-order safety.
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub per_unit_mode: Option<PerUnitMode>,
    /// Parser-emitted canonical branch for `place_energy_under_member` (R9).
    /// Stamped once at extraction (`cards/ability_extraction/parser_energy.py`)
    /// so `energy.rs` dispatches on a typed discriminant rather than sniffing
    /// `source` / `destination` / `state_change` at runtime. Appended LAST for
    /// wire-order safety.
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub energy_place_shape: Option<EnergyPlaceShape>,
}

/// Recursively re-populate the effect filter for a serialization-deserialized
/// AbilityEffect that lost its `kind` (because kind is #[serde(skip)]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct AbilityEffect {
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub text: ArcStr,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub action: ActionType,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub source: Option<ZoneId>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub destination: Option<ZoneId>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub count: Option<u8>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub target: Option<ArcStr>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub condition: Option<Arc<Condition>>,
    #[cfg_attr(feature = "serde_support", serde(default, flatten))]
    pub compound: Option<Box<CompoundBranch>>,
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub kind: Option<Arc<EffectFilter>>,
    pub non_stackable: Option<bool>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub conditional: Option<bool>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub is_further: Option<bool>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub optional: Option<bool>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub max: Option<bool>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub effect_steps: Option<Vec<Arc<AbilityEffect>>>,
    /// Parsed cost-reduction clause on a pay_energy cost (e.g. 海未 bp5-004:
    /// "グループ名1種類につき、E減る"). Presence means the printed energy is
    /// an upper bound — affordability must not hard-block offers.
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub cost_reduction_per_group: Option<u8>,
    /// Trigger clause watches an ability resolution
    /// (「…能力が解決したとき/解決するたび」), stamped by the parser.
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub watches_ability_resolution: Option<bool>,
    /// 「(対戦相手のカードの効果でも発動する。)」 — stamped by the parser
    /// when the effect carries that parenthetical; the engine reads the
    /// bool instead of re-matching JP text.
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub fires_on_opponent_effects: Option<bool>,
    /// 「成功ライブカード置き場にある…の各ライブカードにつき、…そのカードと同じカード名を
    /// 持つ…」 — the retrieval is restricted to cards whose name matches a unit in the
    /// success zone, and each unit is one selection. PL!S-cl1-012-CL is the only
    /// printing; the unit names are DYNAMIC, so they cannot live in `name_fragments`.
    /// APPENDED LAST on purpose: the wire decoder reads fields in declaration order,
    /// so a mid-struct insert would shift every later field's tag and corrupt the
    /// whole corpus.
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub same_name_from_success_zone: Option<bool>,
}

impl AbilityEffect {
    /// Total view of the decoded effect filter.
    ///
    /// `kind` stays `Option<Arc<EffectFilter>>` so effects with no filter
    /// payload pay no heap allocation; this accessor supplies one shared empty
    /// filter for that case, so every getter reads a field directly instead of
    /// unwrapping an `Option` at ~190 call sites.
    pub fn filter(&self) -> &EffectFilter {
        static EMPTY: crate::OnceLock<EffectFilter> = crate::OnceLock::new();
        self.kind
            .as_deref()
            .unwrap_or_else(|| EMPTY.get_or_init(EffectFilter::default))
    }

    /// 「(対戦相手のカードの効果でも発動する。)」 — this watcher also arms on
    /// trigger events caused by the OPPOSING player's card effects. Without
    /// the marker, a movement-watching 自動 fires on own-side causes only.
    ///
    /// Value is stamped by the parser into `fires_on_opponent_effects`
    /// (see `GameState::fire_opponent_cause_watchers_for_move`).
    pub fn fires_on_opponent_effects(&self) -> bool {
        self.fires_on_opponent_effects.unwrap_or(false)
    }

    /// Total ACTIVE-ENERGY cost of this cost block.
    ///
    /// Single source of truth for affordability (generation filter and the
    /// execution pre-check must never diverge). Rules:
    ///   - Only PayEnergy steps carry energy. `count` on other step kinds is
    ///     a TARGET quantity ("mill 5", "look at 3") — reading it as energy
    ///     blocks free abilities like 桜坂しずく's mill-5 (bp7-003).
    ///   - Sequential/compound costs: sum the pay_energy sub-steps
    ///     (e.g. 村野さやか bp1-002: [PayEnergy 2, MoveCards self→waitroom]).
    pub fn energy_cost_total(&self) -> u8 {
        if self.action == crate::ability::enums::ActionType::PayEnergy {
            return self.filter().energy_count.or(self.count).unwrap_or(0);
        }
        self.compound_branch()
            .and_then(|c| c.actions.as_deref())
            .unwrap_or(&[])
            .iter()
            .fold(0u8, |acc, s| acc.saturating_add(s.energy_cost_total()))
    }

    /// True when ANY pay_energy component is optional/skippable — those must
    /// stay offered even when energy is short (resolution skips just the
    /// effect, e.g. wakana bp2-008).
    pub fn has_optional_payment(&self) -> bool {
        if self.action == crate::ability::enums::ActionType::PayEnergy
            && self.optional == Some(true)
        {
            return true;
        }
        self.compound_branch()
            .and_then(|c| c.actions.as_deref())
            .unwrap_or(&[])
            .iter()
            .any(|s| s.has_optional_payment())
    }

    /// Borrow the compound branch, if any.
    ///
    /// `compound` is now `Option<Box<CompoundBranch>>` (the unconditional `Box`
    /// was a guaranteed heap allocation on every `AbilityEffect` clone, and
    /// ~95% of effects have no compound branch at all). Callers that used to
    /// read `self.compound.<field>` go through this so the `Option` is unwound
    /// in exactly one place rather than at 14 call sites.
    pub fn compound_branch(&self) -> Option<&CompoundBranch> {
        self.compound.as_deref()
    }

    /// Mutably borrow the compound branch, creating it if absent.
    ///
    /// The mirror of [`Self::compound_branch`] for callers that need to write
    /// into the branch (e.g. clearing `primary_effect` mid-resolution). The `Box`
    /// allocation is unavoidable here — a compound branch that didn't exist
    /// before is being created — but it only happens on the rare write paths,
    /// never on the read-heavy hot loop.
    pub fn compound_branch_mut(&mut self) -> &mut CompoundBranch {
        self.compound.get_or_insert_with(|| Box::new(CompoundBranch::default()))
    }

    /// Read-only accessors for each compound branch field, unwinding the
    /// `Option<Box<CompoundBranch>>` once. Mirrors [`Self::compound_branch`] but
    /// returns the field directly so call sites stay one-liners instead of
    /// `compound_branch().and_then(|c| c.X)`. The `Box` allocation is skipped on the
    /// common case where the effect has no compound branch at all.
    #[inline]
    pub fn look_action(&self) -> Option<&Arc<AbilityEffect>> {
        self.compound.as_deref().and_then(|c| c.look_action.as_ref())
    }
    #[inline]
    pub fn select_action(&self) -> Option<&Arc<AbilityEffect>> {
        self.compound.as_deref().and_then(|c| c.select_action.as_ref())
    }
    #[inline]
    pub fn actions(&self) -> Option<&Vec<Arc<AbilityEffect>>> {
        self.compound.as_deref().and_then(|c| c.actions.as_ref())
    }
    #[inline]
    pub fn primary_effect(&self) -> Option<&Arc<AbilityEffect>> {
        self.compound.as_deref().and_then(|c| c.primary_effect.as_ref())
    }
    #[inline]
    pub fn alternative_condition(&self) -> Option<&Arc<Condition>> {
        self.compound.as_deref().and_then(|c| c.alternative_condition.as_ref())
    }
    #[inline]
    pub fn result_condition(&self) -> Option<&Arc<Condition>> {
        self.compound.as_deref().and_then(|c| c.result_condition.as_ref())
    }
    #[inline]
    pub fn followup_action(&self) -> Option<&Arc<AbilityEffect>> {
        self.compound.as_deref().and_then(|c| c.followup_action.as_ref())
    }
    #[inline]
    pub fn optional_action(&self) -> Option<&Arc<AbilityEffect>> {
        self.compound.as_deref().and_then(|c| c.optional_action.as_ref())
    }
    #[inline]
    pub fn conditional_action(&self) -> Option<&Arc<AbilityEffect>> {
        self.compound.as_deref().and_then(|c| c.conditional_action.as_ref())
    }
    #[inline]
    pub fn conditional_negation(&self) -> Option<bool> {
        self.compound.as_deref().and_then(|c| c.conditional_negation)
    }

    /// Build the effect filter from the matching effect JSON. Constructs the
    /// filter directly without serde Deserialize.
    #[cfg(feature = "json_path_test")]
    pub(crate) fn kind_from_action(effect_json: &serde_json::Value) -> Option<Arc<EffectFilter>> {
        let obj = effect_json.as_object()?;
        macro_rules! str_field {
            ($key:expr) => {
                obj.get($key)
                    .and_then(|v| v.as_str())
                    .map(|s| ArcStr::from(s))
            };
        }
        macro_rules! zone_field {
            ($key:expr) => {
                obj.get($key)
                    .and_then(|v| v.as_str())
                    .map(ZoneId::from_source_str)
            };
        }
        macro_rules! bool_field {
            ($key:expr) => {
                obj.get($key).and_then(|v| v.as_bool())
            };
        }
        macro_rules! u8_field {
            ($key:expr) => {
                obj.get($key)
                    .and_then(|v| v.as_u64().and_then(|n| u8::try_from(n).ok()))
            };
        }
        macro_rules! i8_field {
            ($key:expr) => {
                obj.get($key)
                    .and_then(|v| v.as_i64().and_then(|n| i8::try_from(n).ok()))
            };
        }
        macro_rules! str_vec_field {
            ($key:expr) => {
                obj.get($key).and_then(|v| v.as_array()).map(|arr| {
                    Box::new(
                        arr.iter()
                            .filter_map(|v| v.as_str().map(String::from))
                            .collect::<Vec<_>>(),
                    )
                })
            };
        }
        macro_rules! opt_str_vec_field {
            ($key:expr) => {
                str_vec_field!($key)
            };
        }
        macro_rules! effect_field {
            ($key:expr) => {
                obj.get($key).map(|v| {
                    Box::new(AbilityEffect {
                        text: v
                            .get("text")
                            .and_then(|t| t.as_str())
                            .map(|s| ArcStr::from(s))
                            .unwrap_or_default(),
                        ..Default::default()
                    })
                })
            };
        }

        let filter = || {
            let f = EffectFilter {
                card_type: None,
                counted_by: None,
                count_as: None,
                activated_this_turn: None,
            paid_cost_this_turn: None,
                exclude_self: bool_field!("exclude_self"),
                same_name: bool_field!("same_name"),
                same_unit_name: bool_field!("same_unit_name"),
                group_names: opt_str_vec_field!("group_names"),
                self_target: bool_field!("self_target"),
                under_self: bool_field!("under_self"),
                skip_cost: bool_field!("skip_cost"),
                location: str_field!("location"),
                heart_colors: str_vec_field!("heart_colors").unwrap_or_default(),
                characters: opt_str_vec_field!("characters"),
                exclude_characters: opt_str_vec_field!("exclude_characters"),
                exclude_group_names: opt_str_vec_field!("exclude_group_names"),
                activation_position: str_field!("activation_position"),
                original_value: bool_field!("original_value"),
                heart_total_limit: u8_field!("heart_total_limit"),
                heart_total_operator: str_field!("heart_total_operator"),
                target_count: u8_field!("target_count"),
                per_unit: bool_field!("per_unit"),
                per_unit_count: u8_field!("per_unit_count"),
                per_unit_type: str_field!("per_unit_type"),
                per_unit_aggregate: str_field!("per_unit_aggregate"),
                per_unit_source: str_field!("per_unit_source"),
                // `same_name_from_success_zone` is an AbilityEffect field, not an
                // EffectFilter field (see the struct definition). The JSON-path
                // filter shim must not try to populate it here.
                group_reference: str_field!("group_reference"),
                state: obj
                    .get("state")
                    .and_then(|v| v.as_str())
                    .map(|s| Box::new(EffectState::from_str(s))),
                distinct: None,
                position: obj.get("position").and_then(|v| match v {
                    serde_json::Value::String(s) if !s.is_empty() => {
                        Some(Box::new(PositionInfo::String(s.clone())))
                    }
                    serde_json::Value::Object(m) => {
                        let pos = m.get("position").and_then(|p| p.as_str()).map(String::from);
                        let tgt = m.get("target").and_then(|t| t.as_str()).map(ArcStr::from);
                        Some(Box::new(PositionInfo::Struct {
                            position: pos.map(ArcStr::from),
                            target: tgt,
                        }))
                    }
                    _ => None,
                }),
                negation: bool_field!("negation"),
                per_unit_heart_colors: str_vec_field!("per_unit_heart_colors").unwrap_or_default(),
                cost_limit: u8_field!("cost_limit"),
                cost_limit_operator: obj
                    .get("cost_limit_operator")
                    .and_then(|v| v.as_str())
                    .and_then(parse_operator),
                cost_values: obj
                    .get("cost_values")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|x| x.as_u64())
                            .map(|n| n.u8_count())
                            .collect()
                    }),
                blade_limit: u8_field!("blade_limit"),
                blade_limit_operator: obj
                    .get("blade_limit_operator")
                    .and_then(|v| v.as_str())
                    .and_then(parse_operator),
                blade_limit_from_energy_under: bool_field!("blade_limit_from_energy_under"),
                blade_limit_from_cost_member: bool_field!("blade_limit_from_cost_member"),
                blade_limit_from_activating_member: bool_field!(
                    "blade_limit_from_activating_member"
                ),
                blade_limit_offset: u8_field!("blade_limit_offset"),
                keep_shuffle_under: bool_field!("keep_shuffle_under"),
                need_heart_color: str_field!("need_heart_color"),
                need_heart_operator: obj
                    .get("need_heart_operator")
                    .and_then(|v| v.as_str())
                    .and_then(parse_operator),
                need_heart_total: u8_field!("need_heart_total"),
                cost_reference: str_field!("cost_reference"),
                cost_offset: i8_field!("cost_offset"),
                target_member: str_field!("target_member"),
                target_from_selection: bool_field!("target_from_selection"),
                source_position: str_field!("source_position"),
                position_compare: str_field!("position_compare"),
                source_location: str_field!("source_location"),
                exclude_selected: bool_field!("exclude_selected"),
                discard_remaining: bool_field!("discard_remaining"),
                self_cost: bool_field!("self_cost"),
                shuffle: bool_field!("shuffle"),
                effect_constraint: str_field!("effect_constraint"),
                score_floor: u8_field!("score_floor"),
                sign: str_field!("sign"),
                heart_type: str_field!("heart_type"),
                picker: str_field!("picker"),
                reveal: bool_field!("reveal"),
                replaces_event: str_field!("replaces_event"),
                use_limit: u8_field!("use_limit"),
                triggers: str_field!("triggers"),
                original_count: u8_field!("original_count"),
                alternative_count_type: str_field!("alternative_count_type"),
                blind: bool_field!("blind"),
                allow_occupied_stage: bool_field!("allow_occupied_stage"),
                suppress_debut_ability: bool_field!("suppress_debut_ability"),
                state_change: obj
                    .get("state_change")
                    .and_then(|v| v.as_str())
                    .map(|s| Box::new(EffectState::from_str(s))),
                exclude_position: str_field!("exclude_position"),
                original_operator: obj
                    .get("original_operator")
                    .and_then(|v| v.as_str())
                    .and_then(parse_operator),
                quoted_text: None,
                duration: str_field!("duration"),
                dynamic_count: obj
                    .get("dynamic_count")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .map(Box::new),
                filter_targets_by_heart_colors: bool_field!("filter_targets_by_heart_colors"),
                card_property: str_field!("card_property"),
                per_unit_location: str_field!("per_unit_location"),
                count_target: str_field!("count_target"),
                card_names: str_vec_field!("card_names").unwrap_or_default(),
                all: bool_field!("all"),
                requires_under_card: bool_field!("requires_under_card"),
                cost_total: u8_field!("cost_total"),
                cost_total_operator: None,
                activation_condition_parsed: None,
                action_by: str_field!("action_by"),
                trigger_type: str_field!("trigger_type"),
                repeat_limit: u8_field!("repeat_limit"),
                ability_filter: None,
                multiple_targets: bool_field!("multiple_targets"),
                operation: obj
                    .get("operation")
                    .and_then(|v| v.as_str())
                    .and_then(parse_operation),
                options: None,
                name_constraint: str_field!("name_constraint"),
                name_constraint_source: str_field!("name_constraint_source"),
                ability_filter_triggers: opt_str_vec_field!("ability_filter_triggers"),
                or_ability_filters: None,
                energy_count: u8_field!("energy_count").or_else(|| u8_field!("energy")),
                any_number: bool_field!("any_number"),
                yell_source: str_field!("yell_source"),
                require_all_heart_colors: bool_field!("require_all_heart_colors"),
                heart_color_count: u8_field!("heart_color_count"),
                value: u8_field!("value"),
                per_group: bool_field!("per_group"),
                per_group_count: u8_field!("per_group_count"),
                per_character: bool_field!("per_character"),
                placement_order: None,
                remainder_destination: None,
                remainder_placement_order: None,
                or_card_types: opt_str_vec_field!("or_card_types"),
                exclude_heart_colors: opt_str_vec_field!("exclude_heart_colors"),
                cost_from_revealed: bool_field!("cost_from_revealed"),
                timing_condition: str_field!("timing_condition"),
                identities: opt_str_vec_field!("identities"),
                all_regions: bool_field!("all_regions"),
                trigger_filter: opt_str_vec_field!("trigger_filter"),
                effect_type: str_field!("effect_type"),
                timing: str_field!("timing"),
                treat_as: str_field!("treat_as"),
                question: str_field!("question"),
                answers: opt_str_vec_field!("answers"),
                choice_maker: str_field!("choice_maker"),
                choice_based: bool_field!("choice_based"),
                choice_options: opt_str_vec_field!("choice_options"),
                choice_type: str_field!("choice_type"),
                cost_limit_min: u8_field!("cost_limit_min"),
                cost_limit_max: u8_field!("cost_limit_max"),
                exclude_by_name_source: str_field!("exclude_by_name_source"),
                baton_touch_trigger: bool_field!("baton_touch_trigger"),
                baton_discount_bonus: u8_field!("baton_discount_bonus"),
                resource_on_select: effect_field!("resource_on_select"),
                resource: str_field!("resource"),
                heart_colors_from_selected_card: bool_field!("heart_colors_from_selected_card"),
                heart_color: str_field!("heart_color"),
                ability_gain: str_field!("ability_gain"),
                ability_gain_trigger: str_field!("ability_gain_trigger"),
                anaphora: str_field!("anaphora"),
                gained_effect: effect_field!("gained_effect"),
                ability_text: str_field!("ability_text"),
                target_trigger: str_field!("target_trigger"),
                source_card: str_field!("source_card"),
                suppressed_trigger: str_field!("suppressed_trigger"),
                alternative_effect: effect_field!("alternative_effect"),
                choice_condition: obj
                    .get("choice_condition")
                    .and_then(|v| serde_json::from_value(v.clone()).ok()),
                restriction_type: str_field!("restriction_type"),
                restricted_destination: str_field!("restricted_destination"),
                delayed: bool_field!("delayed"),
                phase: str_field!("phase"),
                heart_selection: bool_field!("heart_selection"),
                blade_type: str_field!("blade_type"),
                choice: bool_field!("choice"),
                lose_blade_hearts: bool_field!("lose_blade_hearts"),
                parenthetical: opt_str_vec_field!("parenthetical"),
                resource_icon_count: u8_field!("resource_icon_count"),
                ref_value: str_field!("ref_value"),
                id: str_field!("id"),
                opponent_action: effect_field!("opponent_action"),
                play_time_cost: str_field!("play_time_cost"),
                play_time_payment: str_field!("play_time_payment"),
                heart_colors_from_discarded_cards: bool_field!(
                    "heart_colors_from_discarded_cards"
                ),
                select_stage_members: bool_field!("select_stage_members"),
                copy_ability_from_cost_card: bool_field!("copy_ability_from_cost_card"),
                revealed_from_hand: bool_field!("revealed_from_hand"),
                watched_trigger: str_field!("watched_trigger"),
            };
            if f == EffectFilter::default() {
                None
            } else {
                Some(Box::new(f))
            }
        };

        filter().map(|f| Arc::new(*f))
    }
}

macro_rules! filter_setter {
    ($fn:ident, $field:ident: $ty:ty) => {
        pub fn $fn(&mut self, val: Option<$ty>) {
            if let Some(f) = self.kind.as_mut().map(Arc::make_mut) {
                f.$field = val;
            }
        }
    };
}

impl AbilityEffect {
    /// Typed operation (X14): the decoded enum itself, for consumers
    /// that match/compare instead of interpolating log text. Both
    /// decode paths (bytecode `read_operation_value`, JSON
    /// `parse_operation`) already produce this type — unknown
    /// spellings decode to `None`, never to a catch-all variant.
    pub fn operation_typed(&self) -> Option<Operation> {
        self.filter().operation
    }

    /// [`Self::operation_typed`] with an explicit caller-supplied
    /// default for effects that omit the field.
    pub fn operation_typed_or(&self, default: Operation) -> Operation {
        self.operation_typed().unwrap_or(default)
    }

    /// `operation` with an explicit caller-supplied default, string form.
    ///
    /// The field is decoded once into [`Operation`] at load time; this helper only
    /// chooses the fallback for an effect that omits it. Prefer
    /// [`Self::operation_typed_or`] for matching/comparison; this string
    /// form remains for sites that interpolate the operation into effect
    /// types/descriptions (activation-cost type strings, describe output).
    pub fn operation_or(&self, default: &'static str) -> &'static str {
        self.filter().operation .map(|op| op.as_str()).unwrap_or(default)
    }

    /// Typed player-target subset of `target`. Returns `None` when the merged
    /// target string is not a player ("deck", ability-reference strings, etc.),
    /// matching `TargetPlayer::from_str`.
    pub fn target_player(&self) -> Option<TargetPlayer> {
        self.target.as_deref().and_then(TargetPlayer::from_str)
    }

    /// Derived `PlacementTarget` from the filter-level `self_target`/`under_self`
    /// booleans. `self_target` takes precedence (source-filtering semantics);
    /// `under_self` indicates auto-placing under the activating member.
    pub fn placement_target(&self) -> Option<PlacementTarget> {
        let filter = self.filter();
        if filter.under_self == Some(true) {
            Some(PlacementTarget::UnderThisMember)
        } else if filter.self_target == Some(true) {
            Some(PlacementTarget::FilterSelfAsSource)
        } else {
            None
        }
    }

    /// Boolean convenience: whether the effect targets the activating card as a
    /// source-filter (the legacy `self_target` boolean). Derived from
    /// `placement_target()`; equivalent to `filter().self_target == Some(true)`.
    pub fn is_self_target(&self) -> bool {
        self.placement_target() == Some(PlacementTarget::FilterSelfAsSource)
    }

    /// Boolean convenience: whether the placed card auto-places under the
    /// activating member (the legacy `under_self` boolean).
    pub fn is_under_self(&self) -> bool {
        self.placement_target() == Some(PlacementTarget::UnderThisMember)
    }

    /// Typed player-target subset of the *top-level* `self.target` only,
    /// mirroring `target_name()`'s read source (does not consult the filter).
    /// Use this where the original code compared against `target_name()`.
    pub fn target_name_player(&self) -> Option<TargetPlayer> {
        self.target.as_deref().and_then(TargetPlayer::from_str)
    }

    pub fn set_card_names(&mut self, val: Vec<String>) {
        if let Some(f) = self.kind.as_mut().map(Arc::make_mut) {
            *f.card_names = val;
        }
    }
    pub fn set_group_names(&mut self, val: Option<Box<Vec<String>>>) {
        if let Some(f) = self.kind.as_mut().map(Arc::make_mut) {
            f.group_names = val;
        }
    }
    pub fn set_action_by(&mut self, val: Option<ArcStr>) {
        if let Some(f) = self.kind.as_mut().map(Arc::make_mut) {
            f.action_by = val;
        }
    }
    pub fn set_optional(&mut self, val: Option<bool>) {
        self.optional = val;
    }
    filter_setter!(set_energy_count, energy_count: u8);
    filter_setter!(set_per_unit, per_unit: bool);
    filter_setter!(set_per_unit_count, per_unit_count: u8);
    filter_setter!(set_per_unit_type, per_unit_type: ArcStr);
    filter_setter!(set_per_unit_aggregate, per_unit_aggregate: ArcStr);
    filter_setter!(set_per_unit_mode, per_unit_mode: PerUnitMode);
    filter_setter!(set_energy_place_shape, energy_place_shape: EnergyPlaceShape);
    filter_setter!(set_self_target, self_target: bool);
    filter_setter!(set_target_count, target_count: u8);
    filter_setter!(set_target_member, target_member: ArcStr);

    pub fn target_name(&self) -> &str {
        self.target.as_deref().unwrap_or("self")
    }

    /// Returns the source zone string with a static default.
    pub fn source_or(&self, default: &'static str) -> &str {
        self.source.map(|z| z.as_str()).unwrap_or(default)
    }

    /// Typed source zone. `self.source` is `Option<ZoneId>`; this exposes it directly.
    pub fn source_zone(&self) -> Option<ZoneId> {
        self.source
    }

    /// String form of the source zone (mirrors the pre-refactor `Option<ArcStr>.as_deref()`).
    pub fn source_str(&self) -> Option<&str> {
        self.source.map(|z| z.as_str())
    }

    /// Build a `CardFilter` containing the 7 base filter fields (card_type,
    /// group, cost_limit, cost_operator, characters, exclude_characters,
    /// exclude_self) that effect handlers most commonly need. Also carries the
    /// current-blade filter ("ブレードをNつ以上持つ", no 元々) which the caller
    /// applies post-`matches()` via util::filter_current_blade (matches() has no
    /// modifier access). heart_colors are only treated as a target filter when
    /// `filter_targets_by_heart_colors` is set (a gained resource color must not
    /// become a target filter).
    pub fn filter_subset(&self) -> crate::ability::util::CardFilter<'_> {
        let original = self.filter().original_value.unwrap_or(false);
        // Same redundancy `CardFilter::from_effect` drops: an inclusion and an exclusion
        // of the same group cannot both hold, and the extractor produces exactly that when
        // it hoists a clause's group onto the effect carrying that clause's exclusion.
        // 百生 吟子 (PL!HS-bp5-004) parses with both set to スリーズブーケ, so this
        // builder demanded a card be スリーズブケット AND not, the candidate set was
        // always empty, and 「『スリーズブーケ』以外のメンバー1人につきブレードを2得る」
        // could never pay out. The exclusion is the reading the text asks for.
        let excluded = self.filter().exclude_group_names.as_deref();
        let group = match (self.group_name(), excluded) {
            (Some(included), Some(ex)) if excluded_matches(ex, included) => None,
            (group, _) => group,
        };
        crate::ability::util::CardFilter {
            card_type: self.filter().card_type.as_ref().map(|ct| ct.as_card_str()),
            group,
            cost_limit: self.filter().cost_limit,
            cost_operator: self.filter().cost_limit_operator.map(Operator::as_str),
            cost_values: self.filter().cost_values.as_ref(),
            characters: self.filter().characters.as_deref(),
            exclude_characters: self.filter().exclude_characters.as_deref(),
            // The boolean alone cannot name a card, and this constructor has
            // no game state to resolve the activating card from: a -1
            // sentinel here could never match (ids are never negative) and
            // silently disabled the exclusion. Callers that can resolve the
            // activating id set this field themselves.
            exclude_self: None,
            exclude_group_names: excluded.map(Vec::as_slice),
            name_fragments: match Some(&*self.filter().card_names) {
                Some(names) if !names.is_empty() => Some(names),
                _ => None,
            },
            card_property: self.filter().card_property.as_deref(),
            negation: self.filter().negation.unwrap_or(false),
            heart_colors: if self.filter().filter_targets_by_heart_colors.unwrap_or(false)
                && !self.filter().heart_colors.as_slice().is_empty()
            {
                self.filter().heart_colors.as_slice()
            } else {
                &[]
            },
            distinct: self.filter().distinct.as_deref().copied(),
            original_blade_limit: if original {
                self.filter().blade_limit
            } else {
                None
            },
            original_blade_operator: if original {
                self.filter().blade_limit_operator.map(Operator::as_str)
            } else {
                None
            },
            // 「元々持つハート」 can only ever mean the printed total, so this one is
            // not gated on `original` — there is no current-heart variant of the
            // phrase to disambiguate from.
            original_heart_total: self.filter().heart_total_limit,
            original_heart_total_operator: self.filter().heart_total_operator.as_deref().or(Some("<=")),
            current_blade_limit: if original {
                None
            } else {
                self.filter().blade_limit
            },
            current_blade_operator: if original {
                None
            } else {
                self.filter().blade_limit_operator.map(Operator::as_str)
            },
            ..Default::default()
        }
    }

    /// Returns the count with a caller-provided default.
    ///
    /// Reads through [`Self::count_any`], so it sees the filter's count too -
    /// the same question `count_any` answers. Reading only the top-level field
    /// here made the two disagree on an effect whose count lives in the filter.
    pub fn count_or(&self, n: u8) -> u8 {
        self.count.unwrap_or(n)
    }

    pub fn value_or_count(&self, default: u8) -> u8 {
        self.filter().value.or(self.count).unwrap_or(default)
    }

    /// Returns the first group name, if any.
    pub fn group_name(&self) -> Option<&str> {
        self.filter().group_names.as_deref()
            .and_then(|gn| gn.first().map(|s| s.as_str()))
    }

    /// Borrowing form of [`Self::normalized_steps`].
    ///
    /// `normalized_steps()` returns an owned `Vec<Box<AbilityEffect>>`, and each
    /// `Box<AbilityEffect>` clone is a DEEP clone — `AbilityEffect` carries an
    /// `Option<Arc<EffectFilter>>` wrapping a ~1.2 KB `EffectFilter` with 26
    /// `Box`es, so one element costs ~4 allocations plus ~1.7 KB of memcpy. For
    /// a 3-step sequential ability that is ~128 allocations, spent before a
    /// single step runs.
    ///
    /// The two arms that actually dominate — a card carrying explicit
    /// `effect_steps`, and a plain `Sequential` whose steps are already in
    /// `compound.actions` — need no construction at all, so they borrow. The
    /// remaining arms genuinely build a new list (they patch a condition onto a
    /// step, or synthesise a wrapper) and keep allocating exactly as before.
    ///
    /// Both paths are semantically identical to `normalized_steps()`; the
    /// existing test suite covers every routing arm.
    pub fn normalized_steps_cow(&self) -> Cow<'_, [Arc<AbilityEffect>]> {
        if let Some(ref steps) = self.effect_steps {
            return Cow::Borrowed(&steps[..]);
        }
        match self.action {
            ActionType::Sequential => match self.compound_branch().and_then(|c| c.actions.as_ref()) {
                Some(ref actions) => Cow::Borrowed(&actions[..]),
                None => Cow::Owned(Vec::new()),
            },
            _ => Cow::Owned(self.normalized_steps()),
        }
    }

    /// Normalized sub-effect steps
    pub fn normalized_steps(&self) -> Vec<Arc<AbilityEffect>> {
        if let Some(ref steps) = self.effect_steps {
            return steps.clone();
        }
        match self.action {
            ActionType::Sequential => self
                .compound_branch()
                .and_then(|c| c.actions.clone())
                .unwrap_or_default(),
            ActionType::LookAndSelect => {
                let mut out: Vec<Arc<AbilityEffect>> = Vec::new();
                if let Some(c) = self.compound_branch() {
                    if let Some(ref la) = c.look_action {
                        out.push(la.clone());
                    }
                    if let Some(ref sa) = c.select_action {
                        out.push(sa.clone());
                    }
                    if let Some(ref fu) = c.followup_action {
                        out.push(fu.clone());
                    }
                }
                out
            }
            ActionType::ConditionalAlternative => {
                let mut out: Vec<Arc<AbilityEffect>> = Vec::new();
                let c = self.compound_branch();
                let mut primary = c.and_then(|c| c.primary_effect.clone());
                let mut alternative = self.filter().alternative_effect.as_deref().cloned();
                let condition = c.and_then(|c| c.alternative_condition.clone());
                if let Some(mut alt) = alternative.take() {
                    if let Some(cond) = condition {
                        alt.condition = Some(cond);
                    }
                    out.push(Arc::new(alt));
                }
                if let Some(pri) = primary.take() {
                    out.push(pri);
                }
                out
            }
            ActionType::ConditionalOnResult => {
                let mut out: Vec<Arc<AbilityEffect>> = Vec::new();
                if let Some(c) = self.compound_branch() {
                    if let Some(ref pri) = c.primary_effect {
                        out.push(pri.clone());
                    }
                    if let Some(ref follow) = c.followup_action {
                        let mut f = follow.clone();
                        if let Some(rc) = c.result_condition.clone() {
                            Arc::make_mut(&mut f).condition = Some(rc);
                        }
                        out.push(f);
                    }
                }
                out
            }
            ActionType::ConditionalOnOptional => {
                let mut step = AbilityEffect {
                    action: ActionType::ConditionalOptional,
                    ..Default::default()
                };
                if let Some(c) = self.compound_branch() {
                    if let Some(ref oa) = c.optional_action {
                        step.text = oa.text.clone();
                    }
                    let step_c = step.compound_branch_mut();
                    step_c.optional_action = c.optional_action.clone();
                    step_c.conditional_action = c.conditional_action.clone();
                    step_c.conditional_negation = c.conditional_negation;
                }
                vec![Arc::new(step)]
            }
            _ => Vec::new(),
        }
    }

    pub fn action_by(&self) -> Option<&str> {
        self.filter()
            .action_by
            .as_ref()
            .map(|s| -> &str { s })
    }

    pub fn opponent_action(&self) -> Option<&AbilityEffect> {
        self.filter().opponent_action.as_deref()
    }

    pub fn effect_type(&self) -> Option<&str> {
        self.filter()
            .effect_type
            .as_ref()
            .map(|s| -> &str { s })
    }
}

