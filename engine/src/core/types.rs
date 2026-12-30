use crate::card::{AbilityEffect, HeartColor, Operation};
use crate::core::game_modifiers::ModifierEntry;
use crate::Arc;
#[cfg(feature = "no_std")]
use alloc::{boxed::Box, string::String, vec::Vec};
#[cfg(feature = "serde_support")]
use serde::de::Deserializer;
#[cfg(feature = "serde_support")]
use serde::ser::Serializer;
#[cfg(feature = "serde_support")]
use serde::{Deserialize, Serialize};

/// Like `Box<str>` but `Arc`-backed for cheap clone (refcount bump, no str copy).
/// Used in `EffectFilter` fields where the same string value may be accessed
/// across multiple effect evaluations.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct ArcStr(pub Arc<str>);

impl core::ops::Deref for ArcStr {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

// Lets a `HashMap<ArcStr, _>` be queried by `&str` without allocating an
// `Arc` just to look something up. `Arc<str>` hashes by its string content, so
// this is consistent with the map's own `Hash`/`Eq`.
impl core::borrow::Borrow<str> for ArcStr {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl From<String> for ArcStr {
    fn from(s: String) -> Self {
        ArcStr(Arc::from(s))
    }
}

impl From<&str> for ArcStr {
    fn from(s: &str) -> Self {
        // `Arc::<str>::from(s)` directly, NOT `Arc::from(s.to_string())`:
        // the latter allocates a String, then allocates an Arc header and
        // memcpys the bytes into it, then frees the String — two allocations
        // and two copies where one of each suffices.
        ArcStr(Arc::from(s))
    }
}

impl From<Box<str>> for ArcStr {
    fn from(b: Box<str>) -> Self {
        ArcStr(Arc::from(b))
    }
}

impl core::fmt::Display for ArcStr {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.0.fmt(f)
    }
}

impl PartialEq<&str> for ArcStr {
    fn eq(&self, other: &&str) -> bool {
        self.0.as_ref() == *other
    }
}

impl PartialEq<str> for ArcStr {
    fn eq(&self, other: &str) -> bool {
        self.0.as_ref() == other
    }
}

impl AsRef<str> for ArcStr {
    fn as_ref(&self) -> &str {
        self.0.as_ref()
    }
}

#[cfg(feature = "serde_support")]
impl Serialize for ArcStr {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.as_ref().serialize(serializer)
    }
}

#[cfg(feature = "serde_support")]
impl<'de> Deserialize<'de> for ArcStr {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Ok(ArcStr(Arc::from(s)))
    }
}

impl ArcStr {
    pub fn as_deref(&self) -> &str {
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum AbilityTrigger {
    Activation,
    Debut,
    LiveStart,
    LiveSuccess,
    Constant,
    Auto,
}

impl AbilityTrigger {
    /// Canonical English key, in the same vocabulary as
    /// [`crate::triggers::canonical_trigger`]. The queue entry stores the
    /// trigger that actually fired, so this is the precise answer where the
    /// text scan can only return the first trigger printed in the field
    /// (`ライブ開始時, 登場` always came out as `debut`).
    pub const fn canonical_key(&self) -> &'static str {
        match self {
            AbilityTrigger::Activation => "activation",
            AbilityTrigger::Debut => "debut",
            AbilityTrigger::LiveStart => "live_start",
            AbilityTrigger::LiveSuccess => "live_success",
            AbilityTrigger::Constant => "constant",
            AbilityTrigger::Auto => "auto",
        }
    }
}

/// Why a card sits in `revealed_cards` / `revealed_cost_cards`. The wire format
/// is the plain lowercase string, so the `rename`s below keep serialized state
/// byte-identical to the old `String` field while the value itself is `Copy`
/// (no allocation per reveal).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum RevealType {
    /// Padded / untracked slot — serializes as the empty string.
    #[default]
    #[cfg_attr(feature = "serde_support", serde(rename = ""))]
    Untracked,
    #[cfg_attr(feature = "serde_support", serde(rename = "ability"))]
    Ability,
    #[cfg_attr(feature = "serde_support", serde(rename = "cost"))]
    Cost,
    #[cfg_attr(feature = "serde_support", serde(rename = "yell"))]
    Yell,
    #[cfg_attr(feature = "serde_support", serde(rename = "re_yell"))]
    ReYell,
}

impl RevealType {
    pub fn as_str(self) -> &'static str {
        match self {
            RevealType::Untracked => "",
            RevealType::Ability => "ability",
            RevealType::Cost => "cost",
            RevealType::Yell => "yell",
            RevealType::ReYell => "re_yell",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum TurnPhase {
    FirstAttackerNormal,
    SecondAttackerNormal,
    Live,
}

impl core::fmt::Display for TurnPhase {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            TurnPhase::FirstAttackerNormal => write!(f, "FirstAttackerNormal"),
            TurnPhase::SecondAttackerNormal => write!(f, "SecondAttackerNormal"),
            TurnPhase::Live => write!(f, "Live"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum Phase {
    RockPaperScissors,
    ChooseFirstAttacker,
    MulliganFirstAttacker,
    MulliganSecondAttacker,
    Active,
    Energy,
    Draw,
    Main,
    LiveCardSetFirstAttacker,
    LiveCardSetSecondAttacker,
    FirstAttackerPerformance,
    SecondAttackerPerformance,
    LiveVictoryDetermination,
}

impl core::fmt::Display for Phase {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Phase::RockPaperScissors => write!(f, "RPS"),
            Phase::ChooseFirstAttacker => write!(f, "Choose 1st"),
            Phase::MulliganFirstAttacker => write!(f, "Mulligan (1st)"),
            Phase::MulliganSecondAttacker => write!(f, "Mulligan (2nd)"),
            Phase::Active => write!(f, "Active"),
            Phase::Energy => write!(f, "Energy"),
            Phase::Draw => write!(f, "Draw"),
            Phase::Main => write!(f, "Main"),
            Phase::LiveCardSetFirstAttacker => write!(f, "LiveCardSet (1st)"),
            Phase::LiveCardSetSecondAttacker => write!(f, "LiveCardSet (2nd)"),
            Phase::FirstAttackerPerformance => write!(f, "Perform (1st)"),
            Phase::SecondAttackerPerformance => write!(f, "Perform (2nd)"),
            Phase::LiveVictoryDetermination => write!(f, "Live Result"),
        }
    }
}

impl Phase {
    /// The "live window": the two live-card-set phases plus the two
    /// performances and the victory determination that close them.
    ///
    /// This is the single definition of that set. It used to be written out in
    /// full in six places in the engine — and, worse, hand-NEGATED in a fifth
    /// shape at `ability/condition/state.rs` (`before_live`, as five separate
    /// `!matches!` clauses). Add a sixth live phase and the positive sites get
    /// updated while the negation silently keeps the old answer, so
    /// `before_live` starts returning the wrong thing with no compiler error.
    /// Nothing enforced agreement between them.
    ///
    /// Use this for both polarities — `p.is_live_phase()` and
    /// `!p.is_live_phase()` — never by re-listing the variants.
    pub fn is_live_phase(&self) -> bool {
        matches!(
            self,
            Phase::LiveCardSetFirstAttacker
                | Phase::LiveCardSetSecondAttacker
                | Phase::FirstAttackerPerformance
                | Phase::SecondAttackerPerformance
                | Phase::LiveVictoryDetermination
        )
    }

    pub fn label_jp(&self) -> &'static str {
        match self {
            Phase::RockPaperScissors => "ジャンケン",
            Phase::ChooseFirstAttacker => "先攻選択",
            Phase::MulliganFirstAttacker => "マリガン（先攻）",
            Phase::MulliganSecondAttacker => "マリガン（後攻）",
            Phase::Active => "アクティブ",
            Phase::Energy => "エネルギー",
            Phase::Draw => "ドロー",
            Phase::Main => "メイン",
            Phase::LiveCardSetFirstAttacker => "ライブセット（先攻）",
            Phase::LiveCardSetSecondAttacker => "ライブセット（後攻）",
            Phase::FirstAttackerPerformance => "パフォーマンス（先攻）",
            Phase::SecondAttackerPerformance => "パフォーマンス（後攻）",
            Phase::LiveVictoryDetermination => "ライブ勝敗判定",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum GameResult {
    FirstAttackerWins,
    SecondAttackerWins,
    Draw,
    Ongoing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum Duration {
    LiveEnd,
    ThisTurn,
    Permanent,
    AsLongAs,
    Unless,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct AbilityInvalidation {
    pub card_id: i16,
    pub trigger: AbilityTrigger,
    pub duration: Duration,
    pub created_turn: u8,
}

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct CardEffectItem {
    pub card_id: i16,
    pub amount: i16,
    #[cfg_attr(
        feature = "serde_support",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub color: Option<String>,
}

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
#[cfg_attr(
    feature = "serde_support",
    serde(tag = "type", rename_all = "snake_case")
)]
pub enum EffectData {
    HeartOverride {
        card_id: i16,
        color: String,
        count: u8,
    },
    SingleCard {
        card_id: i16,
        amount: i16,
        #[cfg_attr(
            feature = "serde_support",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        color: Option<String>,
    },
    MultiCard {
        items: Vec<CardEffectItem>,
    },
    AllCards {
        amount: i16,
    },
    SetBladeCount {
        card_id: i16,
    },
    SurplusHeart {
        is_p1: bool,
        old_value: u8,
    },
    /// A granted 「常時：…」 style ability registered on `card_id`.
    /// `amount`/`is_live_total` describe the immediate per-card score
    /// application (None target ⇒ no immediate modifier to revert).
    GainAbility {
        card_id: i16,
        amount: i16,
        is_live_total: bool,
    },
}

impl EffectData {
    pub fn card_id(&self) -> Option<i16> {
        match self {
            EffectData::HeartOverride { card_id, .. } => Some(*card_id),
            EffectData::SingleCard { card_id, .. } => Some(*card_id),
            EffectData::SetBladeCount { card_id } => Some(*card_id),
            EffectData::GainAbility { card_id, .. } => Some(*card_id),
            _ => None,
        }
    }

    pub fn items(&self) -> Vec<CardEffectItemRef<'_>> {
        match self {
            EffectData::SingleCard {
                card_id,
                amount,
                color,
            } => {
                vec![CardEffectItemRef {
                    card_id: *card_id,
                    amount: *amount,
                    color: color.as_deref(),
                }]
            }
            EffectData::MultiCard { items } => items
                .iter()
                .map(|i| CardEffectItemRef {
                    card_id: i.card_id,
                    amount: i.amount,
                    color: i.color.as_deref(),
                })
                .collect(),
            _ => vec![],
        }
    }

    pub fn is_p1(&self) -> Option<bool> {
        match self {
            EffectData::SurplusHeart { is_p1, .. } => Some(*is_p1),
            _ => None,
        }
    }

    pub fn old_value(&self) -> Option<u8> {
        match self {
            EffectData::SurplusHeart { old_value, .. } => Some(*old_value),
            _ => None,
        }
    }

    pub fn count(&self) -> Option<u8> {
        match self {
            EffectData::HeartOverride { count, .. } => Some(*count),
            _ => None,
        }
    }

    pub fn color(&self) -> Option<&str> {
        match self {
            EffectData::HeartOverride { color, .. } => Some(color.as_str()),
            EffectData::SingleCard { color, .. } => color.as_deref(),
            _ => None,
        }
    }

    pub fn amount(&self) -> Option<i16> {
        match self {
            EffectData::SingleCard { amount, .. } => Some(*amount),
            EffectData::AllCards { amount } => Some(*amount),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]

pub struct CardEffectItemRef<'a> {
    pub card_id: i16,
    pub amount: i16,
    pub color: Option<&'a str>,
}

/// The kind of a temporary (duration-scoped) effect. Every variant has a
/// revert arm in `GameState::revert_expired_effect`, so registration and expiry
/// are exhaustive by construction instead of two hand-maintained string lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum TemporaryEffectKind {
    ActivationCostIncrease,
    ActivationCostDecrease,
    SetBladeCount,
    GainSurplusHeart,
    HeartOverride,
    ModifyCost,
    SetHeartType,
    YellSource,
    GrantBladeHeart,
    GainBlade,
    GainHeart,
    GainAbility,
    SetBladeType,
    /// Score modifier; the operation is retained so the canonical TE ledger
    /// string stays `modify_score_<op>` (the C replayer keys its revert on it).
    ModifyScore(Operation),
}

impl TemporaryEffectKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ActivationCostIncrease => "activation_cost_increase",
            Self::ActivationCostDecrease => "activation_cost_decrease",
            Self::SetBladeCount => "set_blade_count",
            Self::GainSurplusHeart => "gain_surplus_heart",
            Self::HeartOverride => "heart_override",
            Self::ModifyCost => "modify_cost",
            Self::SetHeartType => "set_heart_type",
            Self::YellSource => "yell_source",
            Self::GrantBladeHeart => "grant_blade_heart",
            Self::GainBlade => "gain_blade",
            Self::GainHeart => "gain_heart",
            Self::GainAbility => "gain_ability",
            Self::SetBladeType => "set_blade_type",
            Self::ModifyScore(Operation::Add) => "modify_score_add",
            Self::ModifyScore(Operation::Decrease) => "modify_score_decrease",
            Self::ModifyScore(Operation::Increase) => "modify_score_increase",
            Self::ModifyScore(Operation::Remove) => "modify_score_remove",
            Self::ModifyScore(Operation::Set) => "modify_score_set",
            Self::ModifyScore(Operation::Subtract) => "modify_score_subtract",
            Self::ModifyScore(Operation::SetFromReference) => "modify_score_set_from_reference",
        }
    }
}

impl core::fmt::Display for TemporaryEffectKind {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A runtime rule recorded in `GameState::prohibition_effects`.
///
/// Replaces a `SmallVec<[String; 4]>` of hand-formatted rule strings. Each
/// variant carries the structured payload of one rule family; `Display`
/// renders the exact canonical string still used by the UI, trace ledger and
/// the legacy `is_action_prohibited` substring query, so no behaviour changes
/// while arbitrary strings can no longer be pushed into the list.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum Prohibition {
    /// A bare action token (tests / direct callers).
    Action(String),
    ChosenRequiredHearts(String),
    SelectedHeartColor(String),
    /// Suffix of `card_identity:...` (either a joined identity list or
    /// `<card_id>:<identity>`).
    CardIdentity(String),
    ActivationCost { operation: String, value: u8 },
    AllBladeTiming { card_id: i16, timing: String, treat_as: String },
    BatonTouchAllowed(u8),
    Restriction { kind: String, destination: String },
    ActivationRestriction(String),
    LimitDecrease(u8),
    LimitIncrease(u8),
    ConstRestriction { kind: String, card_id: i16, card_name: String },
}

impl Prohibition {
    pub fn card_identity(identities: &[String]) -> Self {
        Self::CardIdentity(identities.join(","))
    }

    pub fn card_identity_for_card(card_id: i16, identity: &str) -> Self {
        Self::CardIdentity(alloc::format!("{}:{}", card_id, identity))
    }

    /// Legacy `is_action_prohibited` semantics: an unanchored substring match
    /// over the canonical rule string. Kept intact while making the stored
    /// value typed; callers that need an exact rule should match on the enum.
    pub fn contains_action(&self, action: &str) -> bool {
        let mut canonical = String::new();
        let _ = core::fmt::write(&mut canonical, format_args!("{}", self));
        canonical.contains(action)
    }

    pub fn selected_heart_color(&self) -> Option<&str> {
        match self {
            Self::SelectedHeartColor(color) => Some(color.as_str()),
            _ => None,
        }
    }

    pub fn is_const_restriction(&self) -> bool {
        matches!(self, Self::ConstRestriction { .. })
    }

    pub fn is_activation_cost(&self, operation: &str) -> bool {
        matches!(self, Self::ActivationCost { operation: op, .. } if op == operation)
    }

    /// `restriction:cannot_place:<destination>` zone-wide placement ban.
    pub fn cannot_place_destination(&self) -> Option<&str> {
        match self {
            Self::Restriction { kind, destination } if kind == "cannot_place" => {
                Some(destination.as_str())
            }
            _ => None,
        }
    }
}

impl core::fmt::Display for Prohibition {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Action(s) => f.write_str(s),
            Self::ChosenRequiredHearts(s) => write!(f, "chosen_required_hearts:{}", s),
            Self::SelectedHeartColor(s) => write!(f, "selected_heart_color:{}", s),
            Self::CardIdentity(s) => write!(f, "card_identity:{}", s),
            Self::ActivationCost { operation, value } => {
                write!(f, "activation_cost_{}_{}", operation, value)
            }
            Self::AllBladeTiming { card_id, timing, treat_as } => {
                write!(f, "all_blade_timing:{}:{}:{}", card_id, timing, treat_as)
            }
            Self::BatonTouchAllowed(count) => write!(f, "baton_touch_allowed:{}", count),
            Self::Restriction { kind, destination } => {
                write!(f, "restriction:{}:{}", kind, destination)
            }
            Self::ActivationRestriction(target) => {
                write!(f, "activation_restriction:{}", target)
            }
            Self::LimitDecrease(count) => write!(f, "limit_decrease:{}", count),
            Self::LimitIncrease(count) => write!(f, "limit_increase:{}", count),
            Self::ConstRestriction { kind, card_id, card_name } => {
                write!(f, "const_restriction:{},card={},cardname={}:", kind, card_id, card_name)
            }
        }
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct TemporaryEffect {
    pub effect_type: TemporaryEffectKind,
    pub duration: Duration,
    pub created_turn: u8,
    pub created_phase: Phase,
    pub target_player_id: String,
    pub description: String,
    pub creation_order: u8,
    pub effect_data: Option<EffectData>,
}

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct ReplacementEffect {
    pub card_id: i16,
    pub player_id: String,
    pub original_event: String,
    pub replacement_effects: Vec<AbilityEffect>,
    pub is_choice_based: bool,
    pub applied_this_event: bool,
}

// ============== LIVE PERFORMANCE DATA (intermediate, from player_perform_live) ==============

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct LivePerformanceData {
    pub yell_count: u8,
    pub note_icons: u8,
    pub revealed_ids: Vec<i16>,
    /// Cards that moved waitroom → main deck because the deck ran out mid-yell
    /// (rule 10.2.2.1).  The caller turns these into movement events so
    /// 「自分の控え室にあるカードがデッキに置かれたとき」 fires — official QA
    /// Q339: 「このメンバーの【自動】能力はリフレッシュによって誘発しますか？」
    /// → はい。
    pub refreshed_ids: Vec<i16>,
    pub member_contributions: Vec<MemberContribution>,
    pub yell_cards: Vec<YellCardResult>,
    pub total_hearts: [u8; 8],
    pub allocations: Vec<Allocation>,
    pub heart_sources: Vec<HeartSource>,
    pub blade_sources: Vec<BladeSource>,
    pub draw_effects_occurred: bool,
    pub live_card_ids: Vec<i16>,
    /// Live cards that moved from live_card_zone to waitroom during this phase.
    /// Used by caller (execute_performance_phase) to set recently_moved_cards
    /// so auto abilities (e.g. Riko BP6) can trigger on the zone change.
    pub moved_live_card_ids: Vec<i16>,
}

// ============== PERFORMANCE SNAPSHOT ==============

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct PerformanceSnapshot {
    pub turn: u8,
    pub player_id: String,
    pub lives: Vec<LiveCardResult>,
    pub member_contributions: Vec<MemberContribution>,
    pub yell_cards: Vec<YellCardResult>,
    pub total_hearts: [u8; 8],
    pub total_score: u8,
    pub success: bool,
    pub note_icons: u8,
    pub yell_count: u8,
    pub breakdown: Breakdown,
    pub triggered_abilities: Vec<TriggeredAbility>,
    pub p0_wins: bool,
    pub p1_wins: bool,
    /// Snapshot of need_heart_modifiers at performance time (includes live_start
    /// and other non-constant changes that get cleared by
    /// evaluate_success_zone_heart_reductions during victory determination).
    /// Merged back during snapshot finalization for correct required/adjustments/passed.
    /// Flat (card_id, color, entry) — only iterated, never keyed.
    pub performance_need_heart_modifiers: Vec<(i16, HeartColor, ModifierEntry)>,
    /// Per-color surplus hearts remaining after filling all live card requirements.
    /// Computed as total_hearts[color] - sum(live.filled[color]) across all lives.
    pub surplus_hearts: [u8; 8],
    /// Card IDs revealed during yell/cheer (from resolution zone).
    pub revealed_ids: Vec<i16>,
    /// Sum of individual live card scores (l.score) for passed lives only.
    pub base_score_total: u8,
    /// Sum of triggered score bonuses (l.score - l.base_score) for passed lives.
    pub card_bonus_total: u8,
}

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct LiveCardResult {
    pub passed: bool,
    pub score: u8,
    pub base_score: u8,
    pub spare: [u8; 8],
    pub required: [u8; 8],
    pub filled: [u8; 8],
    pub adjustments: Vec<Adjustment>,
    pub card_id: i16,
    pub card_no: ArcStr,
}

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct MemberContribution {
    pub source_id: i16,
    pub slot: u8,
    pub base_hearts: [u8; 8],
    pub bonus_hearts: [u8; 8],
    pub base_blades: u8,
    pub bonus_blades: u8,
    pub base_notes: u8,
    pub bonus_notes: u8,
    pub draw_icons: u8,
    pub ability_heart_bonuses: Vec<AbilityBonus>,
    pub ability_blade_bonuses: Vec<AbilityBonus>,
    pub card_no: ArcStr,
    pub is_wait: bool,
    /// Per-color heart delta from color transforms (bonus_hearts minus ability bonuses).
    pub transform_delta: [u8; 8],
}

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct YellCardResult {
    pub card_id: i16,
    pub blade_hearts: [u8; 8],
    pub note_icons: u8,
    pub draw_icons: u8,
    pub card_no: ArcStr,
}

/// Rebuilt yell data produced by `execute_perform_yell` (rule 8.3.13.1).
///
/// Dia-style re-yells pause mid-choice, so `execute_performance_phase` may
/// reach its success check BEFORE the `[re_yell, perform_yell]` sequential has
/// run. perform_yell stashes the rebuilt icon tallies here; the phase applies
/// them to its `LivePerformanceData` right before `check_live_success`.
///
/// If the owning player's performance window already closed (their paused
/// ability resumed only after the phase moved on), the stash survives until
/// `execute_live_victory_determination`, which patches the owner's snapshot.
///
/// Draw icons are executed immediately by perform_yell (rule 8.3.12.1 —
/// "after all yells are done"), so only the tallies travel.
#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct PendingReyellRebuild {
    /// Player id of the re-yelling performer (stash consumer must match).
    pub owner: String,
    /// `true` for a full re-yell (`もう一度エールを行う` — replaces the initial
    /// yell's cards, blade hearts, and score icons); `false` for an additional
    /// N-card yell (`追加でN枚エールを行う` — appends to the existing yell).
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub replace: bool,
    pub yell_cards: Vec<YellCardResult>,
    pub total_hearts: [u8; 8],
    /// Score icons across the accumulated (or replacement) yell cards — rule 8.4.2.1.
    pub note_icons: u8,
    /// Cheer count that was already banked from the discarded first yell
    /// (0 in most flows); the owner's total must shift by the difference.
    pub prev_note_icons: u8,
}

/// In-flight performance phase state suspended at Rule 8.3.14 check timing
/// while yell-triggered auto abilities (`re_yell`, `perform_yell`, etc.)
/// wait for player choices. Resumed by `execute_performance_phase` before
/// `check_live_success` (Rule 8.3.15-8.3.17) so failed lives are never
/// discarded prematurely before a re-yell or additional yell resolves.
#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct PendingPerformance {
    pub is_first: bool,
    pub performer_id: String,
    /// Replay park stage 2: re-yell rebuild + reconcile already applied;
    /// resume must not re-park at the drain boundary.
    pub drained: bool,
    pub turn: u8,
    pub nhm_flat: Vec<(
        i16,
        crate::card::HeartColor,
        crate::core::game_modifiers::ModifierEntry,
    )>,
    pub yell_data: LivePerformanceData,
    pub resolution_zone: crate::zones::ResolutionZone,
}

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct Breakdown {
    pub hearts: Vec<HeartSource>,
    pub blades: Vec<BladeSource>,
    pub allocations: Vec<Allocation>,
    pub requirements: Vec<EffectEntry>,
    pub transforms: Vec<EffectEntry>,
    pub scores: Vec<ScoreLine>,
}

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct HeartSource {
    pub source_type: SourceType,
    pub source: ArcStr,
    pub value: [u8; 8],
}

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct BladeSource {
    pub source_type: SourceType,
    pub source: ArcStr,
    pub value: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum AllocPhase {
    #[cfg_attr(feature = "serde_support", serde(rename = "1a_colored"))]
    Colored,
    #[cfg_attr(feature = "serde_support", serde(rename = "1b_h00_wild"))]
    H00Wild,
    #[cfg_attr(feature = "serde_support", serde(rename = "1c_all_wild"))]
    AllWild,
    #[cfg_attr(feature = "serde_support", serde(rename = "2_wildcard"))]
    Wildcard,
    #[cfg_attr(feature = "serde_support", serde(rename = "3c_all"))]
    CAll,
    #[cfg_attr(feature = "serde_support", serde(rename = "3a_colored_surplus"))]
    ColoredSurplus,
    #[cfg_attr(feature = "serde_support", serde(rename = "3b_h00"))]
    H00,
    #[cfg_attr(feature = "serde_support", serde(rename = "4_all_cleanup"))]
    AllCleanup,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum SourceType {
    #[cfg_attr(feature = "serde_support", serde(rename = "stage"))]
    Stage,
    #[cfg_attr(feature = "serde_support", serde(rename = "yell"))]
    Yell,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum SourceName {
    #[cfg_attr(feature = "serde_support", serde(rename = "Stage hearts"))]
    StageHearts,
    #[cfg_attr(feature = "serde_support", serde(rename = "Wildcard (Heart00)"))]
    WildcardHeart00,
    #[cfg_attr(feature = "serde_support", serde(rename = "All heart (icon_all)"))]
    AllHeartIconAll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum AdjustmentType {
    #[cfg_attr(feature = "serde_support", serde(rename = "requirement"))]
    Requirement,
}

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct Allocation {
    pub target_idx: u8,
    pub target_name: ArcStr,
    pub source_type: SourceType,
    pub source_name: SourceName,
    pub source_slot: Option<u8>,
    pub wildcard: bool,
    pub color: u8,
    pub amount: u8,
    pub is_bonus: bool,
    pub phase: AllocPhase,
}

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct EffectEntry {
    pub source: String,
    pub value: String,
    pub desc: String,
}

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct ScoreLine {
    pub source: String,
    pub value: u8,
}

/// The ONE stage-area wire vocabulary (sorted by byte order for binary search).
/// (wire spelling, physical slot index: 0=left, 1=center, 2=right).
/// Rust's position decoders and `MemberArea::from_str` use this table, and
/// `engine_c_wip/tools/gen_wire_schema.py` generates the C `rb_stage_*_from_str`
/// decoders from it — no parallel string tables on either side.
pub const STAGE_AREA_WIRE: &[(&str, usize)] = &[
    ("center", 1),
    ("left", 0),
    ("left_side", 0),
    ("right", 2),
    ("right_side", 2),
    ("センターエリア", 1),
    ("右サイドエリア", 2),
    ("左サイドエリア", 0),
];

/// Decode a stage-area string into its physical slot index, or `None` when the
/// string does not name a stage area. Trims whitespace so comma-separated
/// activation positions and raw condition positions share one decoder.
pub fn stage_position_index(pos: &str) -> Option<usize> {
    let key = pos.trim();
    STAGE_AREA_WIRE
        .binary_search_by(|(wire, _)| (*wire).cmp(key))
        .ok()
        .map(|i| STAGE_AREA_WIRE[i].1)
}

/// The single zone vocabulary shared by abilities, movement events and
/// conditions. (C2 slice 2: the former `ability::enums::Zone` alias is
/// deleted; all code names this type `ZoneId`.)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ZoneId {
    Stage,
    Hand,
    Deck,
    DeckTop,
    DeckBottom,
    DeckTopOrBottom,
    Discard,
    Waitroom,
    Energy,
    EnergyZone,
    EnergyDeck,
    SuccessZone,
    LiveCardZone,
    SuccessLiveZone,
    EmptyArea,
    SameArea,
    UnderMember,
    LookedAt,
    LookedAtRemaining,
    RevealedCards,
    SelectedCards,
    ThoseCards,
    PrecedingMoved,
    RecentlyMoved,
    Front,
    LiveTotal,
    Resolution,
    ExclusionZone,
    Unknown,
}

impl ZoneId {
    /// Convert a wire string to the typed value.
    /// Returns None for unrecognized names (prevents silent typos from becoming silent no-ops).
    // Not `core::str::FromStr`: a wire decode table returning `Option`, not a
    // fallible parser.
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            // Stage-area spellings are positions, not distinct zones; they all
            // name the single physical stage (see STAGE_AREA_WIRE below).
            "stage" | "ステージ" | "center" | "left" | "left_side" | "right" | "right_side" => Some(ZoneId::Stage),
            "hand" => Some(ZoneId::Hand),
            "deck" => Some(ZoneId::Deck),
            "deck_top" => Some(ZoneId::DeckTop),
            "deck_bottom" => Some(ZoneId::DeckBottom),
            "deck_top_or_bottom" => Some(ZoneId::DeckTopOrBottom),
            "discard" => Some(ZoneId::Discard),
            "waitroom" => Some(ZoneId::Waitroom),
            // Two spellings, two variants: `to_str` distinguishes them and the
            // round trip must hold. They are the same PHYSICAL zone, which is
            // what `equivalent()` declares - call sites that accept either use
            // it (or match both arms) instead of relying on the parse collapse.
            "energy" => Some(ZoneId::Energy),
            "energy_zone" => Some(ZoneId::EnergyZone),
            "energy_deck" => Some(ZoneId::EnergyDeck),
            "success_zone" => Some(ZoneId::SuccessZone),
            "live_card_zone" => Some(ZoneId::LiveCardZone),
            "success_live_zone" | "success_live_card_zone" => Some(ZoneId::SuccessLiveZone),
            "empty_area" => Some(ZoneId::EmptyArea),
            "same_area" => Some(ZoneId::SameArea),
            "under_member" | "under" => Some(ZoneId::UnderMember),
            "looked_at" => Some(ZoneId::LookedAt),
            "looked_at_remaining" => Some(ZoneId::LookedAtRemaining),
            "revealed_cards" => Some(ZoneId::RevealedCards),
            "selected_cards" => Some(ZoneId::SelectedCards),
            "those_cards" => Some(ZoneId::ThoseCards),
            "preceding_moved" => Some(ZoneId::PrecedingMoved),
            "recently_moved" => Some(ZoneId::RecentlyMoved),
            "front" => Some(ZoneId::Front),
            "live_total" => Some(ZoneId::LiveTotal),
            "resolution" | "resolution_zone" => Some(ZoneId::Resolution),
            "exclusion_zone" => Some(ZoneId::ExclusionZone),
            _ => None,
        }
    }

    /// Convert the typed zone back to a string representation (for JSON/display).
    pub fn to_str(&self) -> &'static str {
        match self {
            ZoneId::Stage => "stage",
            ZoneId::Hand => "hand",
            ZoneId::Deck => "deck",
            ZoneId::DeckTop => "deck_top",
            ZoneId::DeckBottom => "deck_bottom",
            ZoneId::DeckTopOrBottom => "deck_top_or_bottom",
            ZoneId::Discard => "discard",
            ZoneId::Waitroom => "waitroom",
            ZoneId::Energy => "energy",
            ZoneId::EnergyZone => "energy_zone",
            ZoneId::EnergyDeck => "energy_deck",
            ZoneId::SuccessZone => "success_zone",
            ZoneId::LiveCardZone => "live_card_zone",
            ZoneId::SuccessLiveZone => "success_live_zone",
            ZoneId::EmptyArea => "empty_area",
            ZoneId::SameArea => "same_area",
            ZoneId::UnderMember => "under_member",
            ZoneId::LookedAt => "looked_at",
            ZoneId::LookedAtRemaining => "looked_at_remaining",
            ZoneId::RevealedCards => "revealed_cards",
            ZoneId::SelectedCards => "selected_cards",
            ZoneId::ThoseCards => "those_cards",
            ZoneId::PrecedingMoved => "preceding_moved",
            ZoneId::RecentlyMoved => "recently_moved",
            ZoneId::Front => "front",
            ZoneId::LiveTotal => "live_total",
            ZoneId::Resolution => "resolution",
            ZoneId::ExclusionZone => "exclusion_zone",
            ZoneId::Unknown => "unknown",
        }
    }

    /// Always-succeed conversion for the effect `source`/`destination` fields.
    /// Unlike `from_str` (which returns `None` for unrecognized strings so the
    /// ~100 condition/location call sites keep their `None` handling), this
    /// maps any known zone/marker to its typed variant and everything else to
    /// `ZoneId::Unknown`.
    pub fn from_source_str(s: &str) -> Self {
        ZoneId::from_str(s).unwrap_or(ZoneId::Unknown)
    }

    /// String form, matching `to_str`. Exists so `Option<ZoneId>` fields can be
    /// read via `.map(ZoneId::as_str)`.
    pub fn as_str(&self) -> &'static str {
        self.to_str()
    }

    /// Check zone equivalence: "discard" and "waitroom" are treated as the same zone
    /// in many game rules (card movement between them is considered same-area).
    pub fn equivalent(&self, other: &ZoneId) -> bool {
        self == other
            || (*self == ZoneId::Discard && *other == ZoneId::Waitroom)
            || (*self == ZoneId::Waitroom && *other == ZoneId::Discard)
            || (*self == ZoneId::Energy && *other == ZoneId::EnergyZone)
            || (*self == ZoneId::EnergyZone && *other == ZoneId::Energy)
    }

    /// Whether this zone satisfies a zone-change condition whose requested
    /// destination is `dest`. The destination twin of [`Self::matches_source`],
    /// and deliberately NOT the same rule: `deck` is NOT widened to its
    /// subzones here, because a condition asking to place *into* the deck must
    /// not fire for a move into one specific subzone. That asymmetry is the
    /// point of the pair being two functions.
    ///
    /// Four call sites used to hand-roll a weaker copy of this that knew only
    /// the discard/waitroom pair and so missed the energy aliases. They share
    /// this one now, so there is a single answer to "is this the zone the
    /// condition asked for".
    pub fn matches_dest(&self, dest: &str) -> bool {
        self.equivalent(&ZoneId::from_source_str(dest))
    }

    /// Whether this zone should satisfy a zone-change condition whose requested
    /// source is `source`. Semantic aliasing, one-directional:
    ///
    /// - A condition asking for the generic `deck` matches any deck subzone
    ///   (`Deck`, `DeckTop`, `DeckBottom`), because a card milled off the top
    ///   of the deck is still "placed from the deck" (the ミア ab#0 case:
    ///   "このカードがデッキから控え室に置かれたとき").
    /// - A condition asking for a *specific* `deck_top` / `deck_bottom` matches
    ///   only that exact subzone — a top-of-deck trigger must NOT fire for a
    ///   bottom-of-deck move.
    /// - `discard`/`waitroom` are the same zone.
    pub fn matches_source(&self, source: &str) -> bool {
        match ZoneId::from_source_str(source) {
            ZoneId::Deck => matches!(*self, ZoneId::Deck | ZoneId::DeckTop | ZoneId::DeckBottom),
            ZoneId::DeckTop => *self == ZoneId::DeckTop,
            ZoneId::DeckBottom => *self == ZoneId::DeckBottom,
            ZoneId::Discard => matches!(*self, ZoneId::Discard | ZoneId::Waitroom),
            ZoneId::Waitroom => matches!(*self, ZoneId::Discard | ZoneId::Waitroom),
            other => *self == other,
        }
    }
}

impl core::fmt::Display for ZoneId {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}", self.to_str())
    }
}

impl From<&str> for ZoneId {
    fn from(s: &str) -> Self {
        ZoneId::from_source_str(s)
    }
}

impl From<String> for ZoneId {
    fn from(s: String) -> Self {
        ZoneId::from_source_str(&s)
    }
}

impl From<ArcStr> for ZoneId {
    fn from(s: ArcStr) -> Self {
        ZoneId::from_source_str(s.as_ref())
    }
}

#[cfg(feature = "serde_support")]
impl serde::Serialize for ZoneId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.to_str())
    }
}

#[cfg(feature = "serde_support")]
impl<'de> serde::Deserialize<'de> for ZoneId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = <ArcStr as serde::Deserialize>::deserialize(deserializer)?;
        Ok(ZoneId::from_source_str(&s))
    }
}

impl PartialEq<&str> for ZoneId {
    fn eq(&self, other: &&str) -> bool {
        *self == ZoneId::from_source_str(other)
    }
}

impl PartialEq<ZoneId> for &str {
    fn eq(&self, other: &ZoneId) -> bool {
        ZoneId::from_source_str(self) == *other
    }
}

impl PartialEq<String> for ZoneId {
    fn eq(&self, other: &String) -> bool {
        *self == ZoneId::from_source_str(other)
    }
}

impl PartialEq<ZoneId> for String {
    fn eq(&self, other: &ZoneId) -> bool {
        ZoneId::from_source_str(self) == *other
    }
}

/// A structured record of a card movement event, capturing not just what moved
/// but WHAT CAUSED the move (which card's effect/ability). Replaces the old
/// pattern of separate tracking fields (recently_moved_cards, last_area_move_card_id,
/// last_area_move_by_player, etc.) with a unified event log.
#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct MovementEvent {
    /// The card that physically moved.
    pub moved_card_id: i16,
    /// The zone the card moved FROM.
    pub source_zone: ZoneId,
    /// The zone the card moved TO.
    pub dest_zone: ZoneId,
    /// Which player OWNED the card when it moved (0 = p1, 1 = p2).
    ///
    /// This is deliberately separate from `cause_player_id`: a card can be
    /// moved by the opponent's effect, and 「自分のカードが…」 clauses are about
    /// ownership, not about who caused the move. `None` means the card was in
    /// no zone when the event was recorded (a transient buffer), which callers
    /// must not read as "somebody else's".
    pub owner_seat: Option<u8>,
    /// The card whose ability/action caused the move (None = rule/cost with no source card).
    pub cause_card_id: Option<i16>,
    /// The player whose effect/action caused the move.
    pub cause_player_id: ArcStr,
    /// Whether the move was caused by a card effect (true) vs cost/rules (false).
    pub effect_only: bool,
    /// Monotonically increasing counter for ordering events.
    pub timestamp: u16,
}

/// One entry of the `recently_moved` batch, typed.
///
/// The batch used to be a bare `Vec<i16>`, so every watcher had to reconstruct
/// owner and destination by scanning where the card currently sits — which is
/// how P1's 葉月恋 (「自分のカードが…控え室に置かれるたび」) came to fire on a P2
/// card being evicted, and on a card that was placed into the SUCCESS LIVE
/// ZONE rather than the waitroom. A watcher should read the facts, not infer
/// them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct MovedCard {
    /// The card that moved.
    pub card_id: i16,
    /// Which player owned it (0 = p1, 1 = p2); `None` when it was in no zone.
    pub owner_seat: Option<u8>,
    /// Where it came from.
    pub from: ZoneId,
    /// Where it went. This is the field 「〜に置かれる」 conditions need.
    pub to: ZoneId,
}

impl MovedCard {
    /// Whether this entry is a placement of `seat`'s card into the waitroom —
    /// the shape 「自分のカードが…控え室に置かれるたび」 describes.
    pub fn is_waitroom_placement_by(&self, seat: u8) -> bool {
        self.owner_seat == Some(seat) && matches!(self.to, ZoneId::Waitroom | ZoneId::Discard)
    }
}

/// A structured record of a stage-area-to-stage-area position change.
/// Captures the old/new positions and what caused the move.
/// Replaces the fragile snapshot-based detection with direct event tracking.
#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct PositionChangeEvent {
    /// The card that changed position.
    pub moved_card_id: i16,
    /// The position index before the change (0=left, 1=center, 2=right).
    pub old_position: u8,
    /// The position index after the change (0=left, 1=center, 2=right).
    pub new_position: u8,
    /// The card whose ability/action caused the move (None = rule/cost with no source card).
    pub cause_card_id: Option<i16>,
    /// The player whose effect/action caused the move.
    pub cause_player_id: ArcStr,
    /// Whether the move was caused by a card effect (true) vs cost/rules (false).
    pub effect_only: bool,
}

/// Records that a specific ability applied a modifier during execution,
/// so the source can be traced back to the originating card + ability text.
/// Populated in effect handlers (execute_gain_resource etc.) and consumed
/// by build_snapshot to fill ability_heart_bonuses, ability_blade_bonuses,
/// Breakdown.scores, Breakdown.transforms, and TriggeredAbility.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum EffectType {
    HeartBonus,
    BladeBonus,
    ScoreBonus,
    ScoreSet,
    Transform,
    NeedHeartMod,
    HeartOverride,
    CostBonus,
    CostSet,
    BladeSet,
    BladeTypeSet,
}

impl EffectType {
    pub fn as_str(self) -> &'static str {
        match self {
            EffectType::HeartBonus => "heart_bonus",
            EffectType::BladeBonus => "blade_bonus",
            EffectType::ScoreBonus => "score_bonus",
            EffectType::ScoreSet => "score_set",
            EffectType::Transform => "transform",
            EffectType::NeedHeartMod => "need_heart_mod",
            EffectType::HeartOverride => "heart_override",
            EffectType::CostBonus => "cost_bonus",
            EffectType::CostSet => "cost_set",
            EffectType::BladeSet => "blade_set",
            EffectType::BladeTypeSet => "blade_type_set",
        }
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct AbilityApplication {
    pub source_card_id: i16,
    pub ability_text: ArcStr,
    pub effect_type: EffectType,
    pub target_card_id: i16,
    pub heart_color: Option<u8>,
    pub amount: i16,
}

/// An ability that reached its condition gate during a
/// performance window. The performance review surfaces these
/// so a viewer can see abilities that were considered but
/// did not contribute — either because the condition failed
/// or because the effect produced no hearts/blades.
/// Recorded by `AbilityResolver::can_activate_effect` while
/// the phase is a performance phase; split by performer and
/// merged into the snapshot's `triggered_abilities` by
/// `enrich_from_applications`.
#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct ConsideredAbility {
    pub source_card_id: i16,
    pub effect_text: ArcStr,
    pub condition_passed: bool,
}

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct TriggeredAbility {
    pub source_card_id: i16,
    pub name: String,
    pub card_name: ArcStr,
    pub effect_text: ArcStr,
    pub condition_text: Option<String>,
    /// Whether the ability's condition was met when it was
    /// considered during the performance. `Some(true)` for every
    /// ability that actually applied (an application is only
    /// recorded once its condition gate passed); `Some(false)`
    /// for abilities the review surfaces as considered-but-skipped;
    /// `None` when the ability carries no condition at all.
    #[cfg_attr(feature = "serde_support", serde(default, skip_serializing_if = "Option::is_none"))]
    pub condition_passed: Option<bool>,
    /// Whether the ability actually applied (recorded an
    /// `AbilityApplication`). False for the considered-but-
    /// not-applied entries: the condition failed, or the
    /// effect grants no hearts/blades.
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub applied: bool,
    pub is_public: bool,
}

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct Adjustment {
    #[cfg_attr(feature = "serde_support", serde(rename = "type"))]
    pub adjustment_type: AdjustmentType,
    pub desc: String,
    pub value: i16,
    pub color: u8,
    pub source: String,
}

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct AbilityBonus {
    pub source: ArcStr,
    pub amount: u8,
    pub color: Option<u8>,
    pub ability_text: ArcStr,
}

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
#[cfg_attr(
    feature = "serde_support",
    serde(tag = "type", rename_all = "snake_case")
)]
pub enum LogMetadata {
    TriggerEvaluation {
        trigger: String,
        zone: String,
        result: String,
        ability_index: usize,
        ability_text: String,
    },
    TurnStart {
        turn: u8,
    },
    RpsResult {
        p1_choice: String,
        p2_choice: String,
        p1_value: u8,
        p2_value: u8,
        winner: String,
    },
    AbilityResolution {
        result: String,
        /// Canonical trigger key (debut/live_start/live_success/activation/
        /// constant/auto) so the web renderer can still identify the trigger even
        /// after the trigger_evaluation entry is committed in place as a
        /// resolution.
        trigger: String,
        #[cfg(feature = "serde_support")]
        #[cfg_attr(
            feature = "serde_support",
            serde(default, skip_serializing_if = "Vec::is_empty")
        )]
        items: Vec<serde_json::Value>,
        ability_text: String,
        zone: String,
        #[cfg_attr(
            feature = "serde_support",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        error: Option<String>,
        #[cfg_attr(
            feature = "serde_support",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        resolved: Option<bool>,
    },
    /// A player-facing choice was offered. `offered` holds the legal options
    /// (card names, option labels, heart colors, etc.). Consumed by a later
    /// `ChoiceResolved` entry or directly closed when skipped.
    /// `prompt` is the English/display description from the Choice and
    /// `prompt_ja` the Japanese prompt when the engine provided one, so the
    /// web rule log can render the prompt in the player's language instead
    /// of leaking the raw English description.
    ChoiceOffered {
        offered: Vec<String>,
        skip_allowed: bool,
        #[cfg_attr(
            feature = "serde_support",
            serde(default)
        )]
        prompt: String,
        #[cfg_attr(
            feature = "serde_support",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        prompt_ja: Option<String>,
    },
    /// The resolved outcome of a previously-offered choice: what the player
    /// actually picked (`chosen`) and whether they skipped. Only the number of
    /// offered options is stored — the full offered array lives in the
    /// preceding `ChoiceOffered` entry, so a `ChoiceResolved` entry stays compact.
    /// `offered_count` is the number of real options (not formatting lines).
    /// `prompt`/`prompt_ja` repeat the offered prompt so the resolved entry
    /// renders standalone without chasing the preceding offered entry.
    ChoiceResolved {
        offered_count: usize,
        chosen: Vec<String>,
        skipped: bool,
        #[cfg_attr(
            feature = "serde_support",
            serde(default)
        )]
        prompt: String,
        #[cfg_attr(
            feature = "serde_support",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        prompt_ja: Option<String>,
    },
}

impl Default for LogMetadata {
    fn default() -> Self {
        LogMetadata::AbilityResolution {
            result: String::new(),
            trigger: String::new(),
            #[cfg(feature = "serde_support")]
            items: Vec::new(),
            ability_text: String::new(),
            zone: String::new(),
            error: None,
            resolved: None,
        }
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct LogEntry {
    pub text: String,
    pub turn: u8,
    pub player_label: String,
    pub source_card_id: Option<i16>,
    pub source_card_name: Option<String>,
    pub category: String,
    #[cfg_attr(
        feature = "serde_support",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub metadata: Option<LogMetadata>,
}

/// Condition evaluation result for a single condition on a jyouji ability.
#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct ConditionResult {
    pub text: String,
    pub passed: bool,
}

/// Status of a single constant (常時) ability on the board.
/// Exposed to the frontend for the jyouji summary bar.
#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct ConstantAbilityStatus {
    pub card_id: i16,
    pub card_name: String,
    pub owner: String,
    pub zone: String,
    pub ability_text: String,
    pub all_conditions_met: bool,
    pub conditions: Vec<ConditionResult>,
}
