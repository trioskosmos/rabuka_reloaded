use core::fmt;

#[cfg(feature = "serde_support")]
use serde_json::Value;

use crate::card::AbilityEffect;

// REMOVED (2026-09-30): `TriggerEvent` — the "contextual event data passed into
// `trigger_auto_abilities_for_player`", which its docstring claimed "replaces
// the fragmented per-scan tracking flags with a single explicit value".
//
// It was a six-field struct that all six call sites populated and the callee
// read exactly ONE field of (`moved_cards`). The other five — including
// `moved_from_zone: Option<String>`, a guaranteed heap allocation on every scan
// — were never read by anything. The type was deleted and the batch is now
// passed as `&[i16]`, which the post-loop batch scan needs anyway because it
// builds its list from `batch_movements` rather than the shadow field.
//
// Note this is NOT the same type as `crate::card::TriggerEvent`, which is a
// `debug_conditions`-gated wire field on `Condition` and is unrelated.
//
// Lesson: on any "this data is copied every call" finding, first check whether
// the callee reads all of it. See
// `docs/PERF_ENGINE_OPTIMIZATION_CATALOG.md` §19.6.

/// The shared 「〜してもよい／支払う？」 gate target. ONE definition: emitted by
/// `AbilityResolver::emit_pay_skip_gate`, parsed by
/// `SelectTargetKind::PayOptionalCostSkipOptionalCost`, answered by
/// `handle_optional_cost_payment`, and matched by frontend action generation.
pub const PAY_SKIP_TARGET: &str = "pay_optional_cost:skip_optional_cost";

/// The shared 「効果を繰り返しますか？」 Stop/Continue prompt. ONE construction
/// point for both ask sites: the end-of-loop ask in
/// `execute_sequential_effect` (compound.rs) and the one-at-a-time repeat
/// feeder in `resume_pending_actions` (choice.rs).
pub fn repeat_prompt_choice() -> Choice {
    Choice::SelectTarget {
        target: PAY_SKIP_TARGET.to_string(),
        description: "Repeat effect?".to_string(),
        description_en: Some("Repeat effect?".to_string()),
        description_ja: Some("効果を繰り返しますか？".to_string()),
        allow_skip: true,
        options: Some(vec!["Stop".to_string(), "Continue".to_string()]),
    }
}

/// What a [`ChoiceRoute::PositionChange`] prompt is pinned to.
///
/// Previously encoded as an `Option<String>` that the answer path re-parsed
/// (`== "select"`, `== "front"`, `.parse::<i16>()`). Typing the payload makes
/// the answer-time branches exhaustive and removes the stringly round-trip;
/// `Display` preserves the canonical spelling used by logs and trace export.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum PositionChangeSource {
    /// A fixed position / area name or printed member card number.
    Fixed(String),
    /// The player first picks WHICH member moves.
    Select,
    /// The opponent's front member.
    Front,
    /// The `i16` id of a formation-change slot.
    CardId(i16),
}

impl fmt::Display for PositionChangeSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fixed(s) => write!(f, "{s}"),
            Self::Select => write!(f, "select"),
            Self::Front => write!(f, "front"),
            Self::CardId(id) => write!(f, "{id}"),
        }
    }
}

/// Discriminator for routing choice results to the correct handler.
///
/// `ChoiceRoute` used to carry a `Raw(String)` variant that executors built
/// with `format!` and the answer path re-parsed with `starts_with`/`contains`.
/// Every route is now a typed variant carrying its payload; `Display` renders
/// the canonical string for the legacy logs and trace export.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum ChoiceRoute {
    Choice,
    ChoiceString,
    ChoiceCost,
    OptionalCost,
    ChangeState,
    PayOptionalCost,
    /// A position-change prompt. `target` is the seat qualifier ("self" /
    /// "opponent" / "both"), `source` is the typed source constraint.
    PositionChange {
        target: String,
        source: Option<PositionChangeSource>,
    },
}

impl ChoiceRoute {
    pub fn position_change(
        target: impl Into<String>,
        source: Option<PositionChangeSource>,
    ) -> Self {
        Self::PositionChange {
            target: target.into(),
            source,
        }
    }

    pub fn is_position_change(&self) -> bool {
        matches!(self, Self::PositionChange { .. })
    }

    pub fn is_position_change_self(&self) -> bool {
        matches!(self, Self::PositionChange { target, .. } if target == "self")
    }

    pub fn is_position_change_opponent(&self) -> bool {
        matches!(self, Self::PositionChange { target, .. } if target == "opponent")
    }

    pub fn is_position_change_select(&self) -> bool {
        matches!(self, Self::PositionChange { source: Some(PositionChangeSource::Select), .. })
    }

    pub fn is_position_change_front(&self) -> bool {
        matches!(self, Self::PositionChange { target, source: Some(PositionChangeSource::Front), .. } if target == "opponent")
    }

    /// The card id embedded by formation-change prompts (`position_change:self:<id>`).
    pub fn position_change_card_id(&self) -> Option<i16> {
        match self {
            Self::PositionChange { source: Some(PositionChangeSource::CardId(id)), .. } => Some(*id),
            _ => None,
        }
    }
}

impl fmt::Display for ChoiceRoute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ChoiceRoute::Choice => write!(f, "choice"),
            ChoiceRoute::ChoiceString => write!(f, "choice_string"),
            ChoiceRoute::ChoiceCost => write!(f, "choice_cost"),
            ChoiceRoute::OptionalCost => write!(f, "optional_cost"),
            ChoiceRoute::ChangeState => write!(f, "change_state"),
            ChoiceRoute::PayOptionalCost => write!(f, "pay_optional_cost"),
            ChoiceRoute::PositionChange { target, source } => match source {
                Some(s) => write!(f, "position_change:{}:{}", target, s),
                None => write!(f, "position_change:{}", target),
            },
        }
    }
}

/// A paused question to a player. Executors build one into
/// `AbilityResolver::pending_choice` instead of deciding themselves; the
/// answer comes back as a `ChoiceResult` via `provide_choice_result`
/// (choice.rs) or `resume_pending_actions`, and execution continues.
/// Rendered to UI menus by `choice_renderer` / `game/menu.rs`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
// SelectCard carries ~10 prompt fields where the other variants carry 0-2, so
// the enum is lopsided by construction. Boxing it would change the serde shape
// that crosses the JSON boundary to the frontend, which the arena/UI protocols
// depend on, so the size is accepted rather than paid for.
#[allow(clippy::large_enum_variant)]
pub enum Choice {
    SelectCard {
        zone: String,
        card_type: Option<String>,
        count: usize,
        description: String,
        #[cfg_attr(
            feature = "serde_support",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        description_en: Option<String>,
        #[cfg_attr(
            feature = "serde_support",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        description_ja: Option<String>,
        allow_skip: bool,
        cost_limit: Option<u8>,
        cost_limit_operator: Option<String>,
        cost_total: Option<u8>,
        cost_total_operator: Option<String>,
        #[cfg_attr(feature = "serde_support", serde(default))]
        cost_values: Option<Vec<u8>>,
        group: Option<String>,
        characters: Option<Vec<String>>,
        #[cfg_attr(feature = "serde_support", serde(default))]
        filtered_indices: Option<Vec<usize>>,
        #[cfg_attr(feature = "serde_support", serde(default))]
        is_select_action: bool,
        #[cfg_attr(
            feature = "serde_support",
            serde(default, skip_serializing_if = "Vec::is_empty")
        )]
        heart_colors: Vec<String>,
        #[cfg_attr(
            feature = "serde_support",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        require_all_heart_colors: Option<bool>,
        #[cfg_attr(feature = "serde_support", serde(default))]
        name_fragments: Option<Vec<String>>,
        #[cfg_attr(feature = "serde_support", serde(default))]
        target_player_id: Option<String>,
        #[cfg_attr(feature = "serde_support", serde(default))]
        blind: bool,
        #[cfg_attr(feature = "serde_support", serde(default))]
        is_reveal: bool,
        #[cfg_attr(feature = "serde_support", serde(default))]
        picker: Option<String>,
        #[cfg_attr(feature = "serde_support", serde(default))]
        destination: Option<String>,
        #[cfg_attr(feature = "serde_support", serde(default))]
        discard_remaining: Option<bool>,
    },
    SelectTarget {
        target: String,
        description: String,
        #[cfg_attr(
            feature = "serde_support",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        description_en: Option<String>,
        #[cfg_attr(
            feature = "serde_support",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        description_ja: Option<String>,
        allow_skip: bool,
        #[cfg_attr(
            feature = "serde_support",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        options: Option<Vec<String>>,
    },
    SelectPosition {
        position: String,
        description: String,
        #[cfg_attr(
            feature = "serde_support",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        description_en: Option<String>,
        #[cfg_attr(
            feature = "serde_support",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        description_ja: Option<String>,
        allow_skip: bool,
    },
    SelectHeartColor {
        count: usize,
        options: Vec<String>,
        description: String,
        #[cfg_attr(
            feature = "serde_support",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        description_en: Option<String>,
        #[cfg_attr(
            feature = "serde_support",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        description_ja: Option<String>,
    },
    SelectHeartType {
        count: usize,
        options: Vec<String>,
        description: String,
        #[cfg_attr(
            feature = "serde_support",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        description_en: Option<String>,
        #[cfg_attr(
            feature = "serde_support",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        description_ja: Option<String>,
    },
    /// Player chooses which of their standby auto abilities resolves first (Rule 9.5.3).
    SelectAutoAbility {
        player_id: String,
        options: Vec<AutoAbilityOption>,
        description: String,
        #[cfg_attr(
            feature = "serde_support",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        description_en: Option<String>,
        #[cfg_attr(
            feature = "serde_support",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        description_ja: Option<String>,
    },
    /// Player chooses which live card goes to success zone (Rule 8.4.7).
    SelectLiveSuccess {
        player_id: String,
        count: usize,
        options: Vec<LiveSuccessOption>,
        description: String,
        #[cfg_attr(
            feature = "serde_support",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        description_en: Option<String>,
        #[cfg_attr(
            feature = "serde_support",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        description_ja: Option<String>,
    },
}

impl Choice {
    pub fn description_ja(&self) -> Option<&str> {
        match self {
            Choice::SelectCard { description_ja, .. }
            | Choice::SelectTarget { description_ja, .. }
            | Choice::SelectPosition { description_ja, .. }
            | Choice::SelectHeartColor { description_ja, .. }
            | Choice::SelectHeartType { description_ja, .. }
            | Choice::SelectAutoAbility { description_ja, .. }
            | Choice::SelectLiveSuccess { description_ja, .. } => description_ja.as_deref(),
        }
    }

    pub fn description_en(&self) -> Option<&str> {
        match self {
            Choice::SelectCard { description_en, .. }
            | Choice::SelectTarget { description_en, .. }
            | Choice::SelectPosition { description_en, .. }
            | Choice::SelectHeartColor { description_en, .. }
            | Choice::SelectHeartType { description_en, .. }
            | Choice::SelectAutoAbility { description_en, .. }
            | Choice::SelectLiveSuccess { description_en, .. } => description_en.as_deref(),
        }
    }

    pub fn description(&self) -> &str {
        match self {
            Choice::SelectCard { description, .. }
            | Choice::SelectTarget { description, .. }
            | Choice::SelectPosition { description, .. }
            | Choice::SelectHeartColor { description, .. }
            | Choice::SelectHeartType { description, .. }
            | Choice::SelectAutoAbility { description, .. }
            | Choice::SelectLiveSuccess { description, .. } => description,
        }
    }

    /// Whether this choice may be skipped by the player. Exhaustive so a new
    /// `Choice` variant must declare its mandatory/skippable status.
    pub fn allow_skip(&self) -> bool {
        match self {
            Choice::SelectCard { allow_skip, .. }
            | Choice::SelectTarget { allow_skip, .. }
            | Choice::SelectPosition { allow_skip, .. } => *allow_skip,
            Choice::SelectHeartColor { .. }
            | Choice::SelectHeartType { .. }
            | Choice::SelectAutoAbility { .. }
            | Choice::SelectLiveSuccess { .. } => false,
        }
    }

    /// Legacy fail-open skip verdict (§4.6), kept separate from the type-level
    /// [`Self::allow_skip`] verdict so the compatibility boundary is explicit
    /// and exhaustive rather than a `_ => true` fallback at the call site.
    ///
    /// The four mandatory variants have no `allow_skip` field; 121 legacy tests
    /// and the C trace replayer send empty/default-0 answers to them as a
    /// decline. Failing closed here requires a coordinated test + replayer
    /// migration; until then this method is the ONE place that names the
    /// compatibility exception, so adding a new `Choice` variant forces a
    /// deliberate decision about its legacy behaviour.
    /// Canonical name of this choice variant for diagnostics and error text.
    /// Exhaustive so a new prompt kind must name itself here.
    pub fn kind_name(&self) -> &'static str {
        match self {
            Choice::SelectCard { .. } => "SelectCard",
            Choice::SelectTarget { .. } => "SelectTarget",
            Choice::SelectPosition { .. } => "SelectPosition",
            Choice::SelectHeartColor { .. } => "SelectHeartColor",
            Choice::SelectHeartType { .. } => "SelectHeartType",
            Choice::SelectAutoAbility { .. } => "SelectAutoAbility",
            Choice::SelectLiveSuccess { .. } => "SelectLiveSuccess",
        }
    }

    pub fn legacy_fail_open_skip(&self) -> bool {
        match self {
            Choice::SelectCard { allow_skip, .. }
            | Choice::SelectTarget { allow_skip, .. }
            | Choice::SelectPosition { allow_skip, .. } => *allow_skip,
            Choice::SelectHeartColor { .. }
            | Choice::SelectHeartType { .. }
            | Choice::SelectAutoAbility { .. }
            | Choice::SelectLiveSuccess { .. } => true,
        }
    }
}

/// The stage-area indices a `SelectPosition` list names, in printed order.
///
/// The same comma list the action generator expands (`game_setup`). An
/// empty/unknown list means "all three" (the historical behaviour).
pub fn position_area_indices(position: &str) -> Vec<usize> {
    let parsed: Vec<usize> = position.split(',').filter_map(position_area_index).collect();
    if parsed.is_empty() {
        vec![0, 1, 2]
    } else {
        parsed
    }
}

/// Map one area spelling from a `SelectPosition` list to its stage index.
///
/// The same spellings the action generator accepts (`game_setup`).
pub fn position_area_index(area: &str) -> Option<usize> {
    match area.trim() {
        "left" | "left_side" | "左サイドエリア" => Some(0),
        "center" | "センターエリア" => Some(1),
        "right" | "right_side" | "右サイドエリア" => Some(2),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct LiveSuccessOption {
    pub card_name: String,
    pub card_index: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct AutoAbilityOption {
    pub card_name: String,
    pub ability_text: String,
    pub queue_index: usize,
    pub card_id: Option<i16>,
}

/// A player's answer to a `Choice`. Must pair with the pending variant
/// (`SelectCard` ↔ `CardSelected`, `SelectTarget` ↔ `TargetSelected`, …);
/// mismatches are rejected by `provide_choice_result`.
#[derive(Debug, Clone)]

pub enum ChoiceResult {
    CardSelected { indices: smallvec::SmallVec<[usize; 2]> },
    TargetSelected { target: String },
    PositionSelected { position: String },
    HeartColorSelected { colors: Vec<String> },
    HeartTypeSelected { types: Vec<String> },
    AutoAbilitySelected { queue_index: usize },
    LiveSuccessSelected { card_index: usize },
    Skip,
}

/// What an in-flight multi-step execution is waiting on. Saved on
/// `AbilityResolver::execution_context` when a choice pauses execution so
/// the answer handler knows which step to resume (under-member placement,
/// look-and-select finalization, …). `None` = no pending continuation.
#[derive(Debug, Clone, PartialEq)]

pub enum ExecutionContext {
    None,
    SingleEffect {
        effect_index: usize,
    },
    LookAndSelect {
        step: LookAndSelectStep,
    },
    MoveCardsPosition {
        card_id: i16,
        state_change: Option<String>,
        /// `ArcStr`: the position-choice context is cloned per resume, and
        /// the value is one of two target literals — a refcount bump instead
        /// of a `String` allocation per clone.
        target: crate::core::types::ArcStr,
        source_zone: String,
    },
}

/// Explicit statement of what a pending Stage `SelectCard` choice is FOR.
/// Set by the effect that creates the prompt; consumed by
/// handle_stage_selection so it dispatches on declared intent instead of
/// sniffing queue/effect context (which mis-routed selections into
/// under-member energy moves and stage exits).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageSelectIntent {
    /// change_state wait-COST/WAIT-TARGET: apply "wait" to the chosen members
    /// when the choice resolves during cost phase; in effect phase the stored
    /// ChangeState pending-action re-applies with immunity filtering.
    ChangeStateWait,
    /// Move the chosen members' under-cards into the energy zone (Burn!!).
    UnderMemberMove,
    /// Only collect the chosen members into selected_cards; a stored pending
    /// action re-applies using them.
    CollectTargets,
    PlaceEnergyDeckUnder,
}

/// Ability-index offset addressing RUNTIME-GAINED abilities (「…を得る」 grants)
/// instead of printed card abilities. Encoded as `GAINED_ABILITY_INDEX_BASE +
/// gained_idx` in every (card_id, ability_index) pair that outlives the
/// resolution that produced it — constant scans, trigger scans, and queue
/// entries all share this single encoding.
pub const GAINED_ABILITY_INDEX_BASE: usize = 10_000;

/// Extract the gained index from an encoded ability index, if it addresses a
/// gained ability.
pub fn gained_ability_index(ability_idx: usize) -> Option<usize> {
    ability_idx
        .checked_sub(GAINED_ABILITY_INDEX_BASE)
        .filter(|&g| g < GAINED_ABILITY_INDEX_BASE)
}

#[derive(Debug, Clone, PartialEq)]

pub enum LookAndSelectStep {
    LookAt {
        count: usize,
        source: String,
    },
    Select {
        count: usize,
        max_per_group: Option<u8>,
    },
    Finalize {
        destination: String,
        source_zone: String,
    },
    /// In-progress 「好きな順番で」 answer: the cards named so far, plus where the
    /// group is headed. `to_bottom` has to survive the continuation prompt —
    /// re-deriving it from the context is impossible once the step has been
    /// replaced, and losing it silently put 「デッキの下」 cards on top.
    Order {
        ordered: Vec<i16>,
        to_bottom: bool,
    },
}

pub struct ChoiceBuilder {
    zone: String,
    card_type: Option<String>,
    count: usize,
    description: String,
    description_en: Option<String>,
    description_ja: Option<String>,
    allow_skip: bool,
    cost_limit: Option<u8>,
    cost_limit_operator: Option<String>,
    cost_total: Option<u8>,
    cost_total_operator: Option<String>,
    cost_values: Option<Vec<u8>>,
    group: Option<String>,
    characters: Option<Vec<String>>,
    filtered_indices: Option<Vec<usize>>,
    is_select_action: bool,
    heart_colors: Vec<String>,
    require_all_heart_colors: Option<bool>,
    name_fragments: Option<Vec<String>>,
    target_player_id: Option<String>,
    blind: bool,
    is_reveal: bool,
    picker: Option<String>,
    destination: Option<String>,
    discard_remaining: Option<bool>,
}

impl ChoiceBuilder {
    /// INVARIANT: `description` is the ENGLISH source text; the Japanese
    /// side goes in `description_ja`. When `description_en` is unset it
    /// defaults to `description` here, so every SelectCard prompt carries
    /// `prompt_en` to the frontend without each call site repeating it.
    /// (Per-site audit 2026-09-11: all SelectCard descriptions are EN.)
    pub fn build(self) -> Choice {
        let description_en = self
            .description_en
            .or_else(|| Some(self.description.clone()));
        Choice::SelectCard {
            zone: self.zone,
            card_type: self.card_type,
            count: self.count,
            description: self.description,
            description_en,
            description_ja: self.description_ja,
            allow_skip: self.allow_skip,
            cost_limit: self.cost_limit,
            cost_limit_operator: self.cost_limit_operator,
            cost_total: self.cost_total,
            cost_total_operator: self.cost_total_operator,
            cost_values: self.cost_values,
            group: self.group,
            characters: self.characters,
            filtered_indices: self.filtered_indices,
            is_select_action: self.is_select_action,
            heart_colors: self.heart_colors,
            require_all_heart_colors: self.require_all_heart_colors,
            name_fragments: self.name_fragments,
            target_player_id: self.target_player_id,
            blind: self.blind,
            is_reveal: self.is_reveal,
            picker: self.picker,
            destination: self.destination,
            discard_remaining: self.discard_remaining,
        }
    }

    pub fn card_type(mut self, v: Option<String>) -> Self {
        self.card_type = v;
        self
    }
    pub fn cost_limit(mut self, v: Option<u8>, op: Option<String>) -> Self {
        self.cost_limit = v;
        self.cost_limit_operator = op;
        self
    }
    pub fn cost_total(mut self, v: Option<u8>, op: Option<String>) -> Self {
        self.cost_total = v;
        self.cost_total_operator = op;
        self
    }
    pub fn cost_values(mut self, v: Option<Vec<u8>>) -> Self {
        self.cost_values = v;
        self
    }
    pub fn group(mut self, v: Option<String>) -> Self {
        self.group = v;
        self
    }
    pub fn characters(mut self, v: Option<Vec<String>>) -> Self {
        self.characters = v;
        self
    }
    pub fn heart_colors(mut self, v: Vec<String>) -> Self {
        self.heart_colors = v;
        self
    }
    pub fn require_all_heart_colors(mut self, v: Option<bool>) -> Self {
        self.require_all_heart_colors = v;
        self
    }
    pub fn name_fragments(mut self, v: Option<Vec<String>>) -> Self {
        self.name_fragments = v;
        self
    }
    pub fn filtered_indices(mut self, v: Option<Vec<usize>>) -> Self {
        self.filtered_indices = v;
        self
    }
    pub fn picker(mut self, v: Option<String>) -> Self {
        self.picker = v;
        self
    }
    pub fn destination(mut self, v: Option<String>) -> Self {
        self.destination = v;
        self
    }
    pub fn discard_remaining(mut self, v: Option<bool>) -> Self {
        self.discard_remaining = v;
        self
    }
    pub fn is_select_action(mut self, v: bool) -> Self {
        self.is_select_action = v;
        self
    }
    pub fn target_player_id(mut self, v: Option<String>) -> Self {
        self.target_player_id = v;
        self
    }
    pub fn blind(mut self, v: bool) -> Self {
        self.blind = v;
        self
    }
    pub fn is_reveal(mut self, v: bool) -> Self {
        self.is_reveal = v;
        self
    }
    pub fn description_en(mut self, v: Option<String>) -> Self {
        self.description_en = v;
        self
    }
    pub fn description_ja(mut self, v: Option<String>) -> Self {
        self.description_ja = v;
        self
    }
}

/// Rename a serde-tagged choice to its bare name and lift the fields out of the
/// inner object, so the frontend sees `{"title": .., "options": ..}` rather
/// than `{"SelectHeartColor": {"title": ..}}`.
///
/// `extras` are the variant's own fields, added alongside `title`. The tag is
/// dropped but the inner fields are kept, so anything a variant already
/// serialised (ids, indices) survives the rename.
#[cfg(feature = "serde_support")]
fn flatten_choice(json: &mut Value, tag: &str, description: &str, extras: &[(&str, Value)]) {
    let Some(obj) = json.as_object_mut() else {
        return;
    };
    let Some(inner) = obj.remove(tag) else {
        return;
    };
    let Some(mut fields) = inner.as_object().cloned() else {
        return;
    };
    fields.insert("title".into(), Value::String(description.to_string()));
    for (key, value) in extras {
        fields.insert((*key).into(), value.clone());
    }
    *obj = fields;
}

impl Choice {
    pub fn select_cards(
        zone: impl Into<String>,
        count: usize,
        description: impl Into<String>,
        allow_skip: bool,
    ) -> ChoiceBuilder {
        ChoiceBuilder {
            zone: zone.into(),
            card_type: None,
            count,
            description: description.into(),
            description_en: None,
            description_ja: None,
            allow_skip,
            cost_limit: None,
            cost_limit_operator: None,
            cost_total: None,
            cost_total_operator: None,
            cost_values: None,
            group: None,
            characters: None,
            filtered_indices: None,
            is_select_action: false,
            heart_colors: vec![],
            require_all_heart_colors: None,
            name_fragments: None,
            target_player_id: None,
            blind: false,
            is_reveal: false,
            picker: None,
            destination: None,
            discard_remaining: None,
        }
    }

    /// Build a CardFilter from the basic filter fields this choice carries.
    /// Used by `handle_select_card` to validate the user's picks against
    /// the choice's advertised constraints. Falls back to a default filter
    /// for non-`SelectCard` variants.
    pub fn as_filter<'a>(&'a self) -> crate::ability::util::CardFilter<'a> {
        match self {
            Choice::SelectCard {
                card_type,
                cost_limit,
                cost_limit_operator,
                group,
                characters,
                ..
            } => crate::ability::util::CardFilter {
                card_type: card_type.as_deref(),
                group: group.as_deref(),
                groups: None,
                cost_limit: *cost_limit,
                cost_operator: cost_limit_operator.as_deref(),
                cost_values: None,
                cost_limit_min: None,
                cost_limit_max: None,
                cost_total: None,
                cost_total_operator: None,
                need_heart_total: None,
                need_heart_operator: None,
                need_heart_color: None,
                characters: characters.as_ref(),
                exclude_characters: None,
                exclude_names: None,
                heart_colors: &[],
                require_all_heart_colors: false,
                heart_color_count: None,
                name_fragments: None,
                distinct: None,
                exclude_self: None,
                original_blade_limit: None,
                original_blade_operator: None,
                original_heart_total: None,
                original_heart_total_operator: None,
                current_blade_limit: None,
                current_blade_operator: None,
                exclude_cards: None,
                ability_filter: None,
                ability_filter_triggers: None,
                or_ability_filters: None,
                card_property: None,
                negation: false,
                exclude_group_names: None,
            },
            _ => crate::ability::util::CardFilter::default(),
        }
    }

    /// Replace the description field (used by sequential_cost to set combined cost text).
    pub fn set_description(&mut self, desc: String) {
        match self {
            Choice::SelectCard { description, .. } => *description = desc,
            Choice::SelectTarget { description, .. } => *description = desc,
            Choice::SelectPosition { description, .. } => *description = desc,
            Choice::SelectHeartColor { description, .. } => *description = desc,
            Choice::SelectHeartType { description, .. } => *description = desc,
            Choice::SelectAutoAbility { description, .. } => *description = desc,
            Choice::SelectLiveSuccess { description, .. } => *description = desc,
        }
    }

    /// Replace both bilingual prompt fields.
    pub fn set_bilingual_descriptions(&mut self, en: Option<String>, ja: Option<String>) {
        match self {
            Choice::SelectCard {
                ref mut description_en,
                ref mut description_ja,
                ..
            }
            | Choice::SelectTarget {
                ref mut description_en,
                ref mut description_ja,
                ..
            }
            | Choice::SelectPosition {
                ref mut description_en,
                ref mut description_ja,
                ..
            }
            | Choice::SelectHeartColor {
                ref mut description_en,
                ref mut description_ja,
                ..
            }
            | Choice::SelectHeartType {
                ref mut description_en,
                ref mut description_ja,
                ..
            }
            | Choice::SelectAutoAbility {
                ref mut description_en,
                ref mut description_ja,
                ..
            }
            | Choice::SelectLiveSuccess {
                ref mut description_en,
                ref mut description_ja,
                ..
            } => {
                *description_en = en;
                *description_ja = ja;
            }
        }
    }

    /// Convert to the JSON format expected by the frontend.
    /// Flattens enum variants and adds frontend-specific fields (choose_count, v_remaining, title).
    #[cfg(feature = "serde_support")]
    pub fn to_frontend_json(&self) -> Option<Value> {
        let mut json = serde_json::to_value(self).ok()?;
        match self {
            Choice::SelectCard {
                count, description, ..
            } => {
                let obj = json.as_object_mut()?;
                if let Some(inner) = obj.remove("SelectCard") {
                    if let Some(mut fields) = inner.as_object().cloned() {
                        fields.insert("choose_count".into(), Value::Number((*count).into()));
                        fields.insert("v_remaining".into(), Value::Number((-1i64).into()));
                        fields.insert("title".into(), Value::String(description.clone()));
                        *obj = fields;
                    }
                }
            }
            Choice::SelectTarget {
                target: _,
                description,
                allow_skip,
                options,
                ..
            } => {
                let mut extras = vec![("allow_skip", Value::Bool(*allow_skip))];
                if let Some(opts) = options {
                    extras.push((
                        "options",
                        Value::Array(
                            opts.iter().map(|o| Value::String(o.clone())).collect(),
                        ),
                    ));
                }
                flatten_choice(&mut json, "SelectTarget", description, &extras);
            }
            Choice::SelectPosition {
                position: _,
                description,
                allow_skip,
                ..
            } => {
                flatten_choice(
                    &mut json,
                    "SelectPosition",
                    description,
                    &[("allow_skip", Value::Bool(*allow_skip))],
                );
            }
            Choice::SelectHeartColor {
                options,
                description,
                ..
            } => {
                flatten_choice(
                    &mut json,
                    "SelectHeartColor",
                    description,
                    &[("options", serde_json::to_value(options).unwrap_or_default())],
                );
            }
            Choice::SelectHeartType {
                options,
                description,
                ..
            } => {
                flatten_choice(
                    &mut json,
                    "SelectHeartType",
                    description,
                    &[("options", serde_json::to_value(options).unwrap_or_default())],
                );
            }
            Choice::SelectAutoAbility {
                options,
                description,
                ..
            } => {
                flatten_choice(
                    &mut json,
                    "SelectAutoAbility",
                    description,
                    &[("options", serde_json::to_value(options).unwrap_or_default())],
                );
            }
            Choice::SelectLiveSuccess {
                options,
                description,
                ..
            } => {
                flatten_choice(
                    &mut json,
                    "SelectLiveSuccess",
                    description,
                    &[("options", serde_json::to_value(options).unwrap_or_default())],
                );
            }
        }
        // Inject bilingual prompts from Choice-level description_en/description_ja
        if let Some(obj) = json.as_object_mut() {
            match self {
                Choice::SelectCard {
                    ref description_en,
                    ref description_ja,
                    ..
                }
                | Choice::SelectTarget {
                    ref description_en,
                    ref description_ja,
                    ..
                }
                | Choice::SelectPosition {
                    ref description_en,
                    ref description_ja,
                    ..
                }
                | Choice::SelectHeartColor {
                    ref description_en,
                    ref description_ja,
                    ..
                }
                | Choice::SelectHeartType {
                    ref description_en,
                    ref description_ja,
                    ..
                }
                | Choice::SelectAutoAbility {
                    ref description_en,
                    ref description_ja,
                    ..
                }
                | Choice::SelectLiveSuccess {
                    ref description_en,
                    ref description_ja,
                    ..
                } => {
                    if let Some(en) = description_en {
                        obj.insert("prompt_en".into(), Value::String(en.clone()));
                    }
                    if let Some(ja) = description_ja {
                        obj.insert("prompt_ja".into(), Value::String(ja.clone()));
                    }
                }
            }
        }
        Some(json)
    }
}

// ====================================================================
// EffectSpawnContext — carry spawn-time effect parameters explicitly
// ====================================================================

#[derive(Clone, Debug, Default)]

pub struct EffectSpawnContext {
    /// `ArcStr`, not `String`: the writer is `effect.target.clone()` (a
    /// refcount bump), and the readers only ever compare or borrow it.
    pub target: Option<crate::core::types::ArcStr>,
    /// Both zone names come from `ZoneId::as_str()` — a closed `'static`
    /// vocabulary — so the move-effect writer no longer heap-allocates them.
    pub destination: Option<&'static str>,
    pub source: Option<&'static str>,
    pub position: Option<u8>,
}

/// Per-process `Arc<str>` handles for the two target literals the effect
/// machinery defaults to ("self" when nothing is set, "opponent" for
/// opponent-scoped selections). Same shape — and same `no_std` fallback — as
/// `INTERNED_AREA_NAMES` in `game/game_setup.rs`: without them every
/// no-target move paid a fresh `String`/`Arc<str>` allocation for a literal
/// that never changes.
#[cfg(not(feature = "no_std"))]
static INTERNED_TARGETS: std::sync::LazyLock<[crate::core::types::ArcStr; 2]> =
    std::sync::LazyLock::new(|| {
        core::array::from_fn(|slot| {
            crate::core::types::ArcStr(std::sync::Arc::from(["self", "opponent"][slot]))
        })
    });

/// Interned `"self"` target handle. Allocates once per process on std; on
/// `no_std` it is a fresh handle per call (no `LazyLock` in core).
#[inline]
pub fn self_target() -> crate::core::types::ArcStr {
    #[cfg(not(feature = "no_std"))]
    {
        INTERNED_TARGETS[0].clone()
    }
    #[cfg(feature = "no_std")]
    {
        crate::core::types::ArcStr::from("self")
    }
}

/// Interned `"opponent"` target handle. See [`self_target`].
#[inline]
pub fn opponent_target() -> crate::core::types::ArcStr {
    #[cfg(not(feature = "no_std"))]
    {
        INTERNED_TARGETS[1].clone()
    }
    #[cfg(feature = "no_std")]
    {
        crate::core::types::ArcStr::from("opponent")
    }
}

// ====================================================================
// StepOutput — the output of one step in a sequential compound effect,
// stored in AbilityResolver::step_results under the step's `id`.
// ====================================================================

/// The set of values a step can produce for downstream `ref` resolution.
/// Empty variants represent "this step produced no value" (e.g. a no-op
/// `draw` with optional:false) and are simply not stored.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StepOutput {
    /// Card ids the step "produced" — selected by `select_cards`, revealed by
    /// `reveal`/`look_at`, moved by `move_cards` (for `self` targets), or
    /// otherwise identified as the result of the step. Most steps populate
    /// this; downstream steps that need a card reference read it.
    pub cards: Vec<i16>,
    /// Numeric value the step produced — for steps like "draw N cards" the
    /// count drawn, for `gain_resource` the count gained, for `modify_score`
    /// the score delta, etc. Downstream `ValueRef::StepValue` reads this.
    pub value: Option<i32>,
    /// True iff the step was a yes/no choice and the player chose "yes" /
    /// "perform". Used for `ValueRef::StepAccepted` patterns.
    pub accepted: Option<bool>,
}

impl StepOutput {
    pub fn from_value(value: i32) -> Self {
        StepOutput {
            cards: Vec::new(),
            value: Some(value),
            accepted: None,
        }
    }
    pub fn merge(&mut self, other: &StepOutput) {
        self.cards.extend_from_slice(&other.cards);
        if other.value.is_some() {
            self.value = other.value;
        }
        if other.accepted.is_some() {
            self.accepted = other.accepted;
        }
    }
}

// ====================================================================
// ValueRef / TargetRef — refer to either a literal or a step output.
// ====================================================================

/// Discriminated union for a field that is either a literal value in JSON
/// or a reference to a step's output. Engine code resolves this against
/// the resolver's `step_results` map before using the underlying value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValueRef {
    /// Plain literal value (parsed from JSON number, or from a step output
    /// during a transition where the type hasn't been upgraded yet).
    Literal(i32),
    /// Reference to step_results[step_id].value.
    StepValue(String),
    /// Reference to step_results[step_id].accepted (used for yes/no
    /// "perform the effect?" choices — true means 1, false means 0).
    StepAccepted(String),
    /// Reference to step_results[step_id].value with an offset added.
    /// Used for patterns like "selected card's score - 1".
    StepValueOffset { step: String, offset: i32 },
}

impl ValueRef {
    /// Resolve to a concrete i32 against the step_results map.
    /// If `step_id` is not present, returns `fallback`.
    pub fn resolve(&self, step_results: &HashMap<String, StepOutput>, fallback: i32) -> i32 {
        match self {
            ValueRef::Literal(v) => *v,
            ValueRef::StepValue(id) => step_results
                .get(id)
                .and_then(|o| o.value)
                .unwrap_or(fallback),
            ValueRef::StepAccepted(id) => step_results
                .get(id)
                .and_then(|o| o.accepted)
                .map(|b| if b { 1 } else { 0 })
                .unwrap_or(fallback),
            ValueRef::StepValueOffset { step, offset } => step_results
                .get(step)
                .and_then(|o| o.value)
                .map(|v| v + offset)
                .unwrap_or(fallback),
        }
    }
}

// ====================================================================
// Execution trace nodes
// ====================================================================

/// Snapshot of key zone counts for debugging ability execution.
#[derive(Clone, Debug)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct ZoneSnapshot {
    pub hand_count: usize,
    pub stage_count: usize,
    pub waitroom_count: usize,
    pub energy_count: usize,
    pub active_energy_count: usize,
    pub deck_count: usize,
}

impl ZoneSnapshot {
    pub fn from_game_state(gs: &crate::game_state::GameState) -> Self {
        let p1 = &gs.player1;
        let p2 = &gs.player2;
        ZoneSnapshot {
            hand_count: p1.hand.len() + p2.hand.len(),
            stage_count: p1.stage.stage.iter().filter(|&&id| id != -1).count()
                + p2.stage.stage.iter().filter(|&&id| id != -1).count(),
            waitroom_count: p1.waitroom.len() + p2.waitroom.len(),
            energy_count: p1.energy_zone.cards.len() + p2.energy_zone.cards.len(),
            active_energy_count: p1.energy_zone.active_count() as usize
                + p2.energy_zone.active_count() as usize,
            deck_count: p1.main_deck.cards.len() + p2.main_deck.cards.len(),
        }
    }
}

/// A node in the ability execution trace tree.
#[derive(Clone, Debug)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct AbilityTraceNode {
    pub label: String,
    pub card: Option<String>,
    pub before: Option<ZoneSnapshot>,
    pub after: Option<ZoneSnapshot>,
    pub children: Vec<AbilityTraceNode>,
}

impl AbilityTraceNode {
    pub fn new(label: impl Into<String>) -> Self {
        AbilityTraceNode {
            label: label.into(),
            card: None,
            before: None,
            after: None,
            children: Vec::new(),
        }
    }

    pub fn with_card(mut self, card: Option<String>) -> Self {
        self.card = card;
        self
    }

    pub fn with_before(mut self, before: ZoneSnapshot) -> Self {
        self.before = Some(before);
        self
    }

}

// ====================================================================
// EffectPipeline — the data that flows between sequential effects.
// ====================================================================

/// Carries execution trace state explicitly.
#[derive(Clone, Debug)]
pub struct EffectPipeline {
    pub trace: AbilityTraceNode,
}

impl Default for EffectPipeline {
    fn default() -> Self {
        Self::new()
    }
}

impl EffectPipeline {
    pub fn new() -> Self {
        EffectPipeline {
            trace: AbilityTraceNode::new("root"),
        }
    }
}

// ====================================================================
// StepState — cross-step data flow machinery, extracted from
// AbilityResolver so the resolver struct stays focused on dispatch.
// ====================================================================

use crate::HashMap;
#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};

/// Owns the state required for one effect's steps to communicate with later
/// steps. Created fresh for every `AbilityResolver` and reset at the start
/// of every sequential (so data never leaks between abilities).
#[derive(Clone, Debug, Default)]
pub struct StepState {
    /// Per-step output, keyed by the step's `id` field. Populated by
    /// `record_step_output` and read by `step_output` / `resolve_ref_*`.
    pub step_results: HashMap<String, StepOutput>,
    /// Number of cards drawn by the most recent draw step. Read by the
    /// sequential handler to populate `StepOutput::value` for the step.
    pub last_draw_count: u8,
}

impl StepState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record a step's output under its id. No-op if the effect has no id.
    /// If the id already has an output, the new output is merged in.
    pub fn record(&mut self, effect: &AbilityEffect, output: StepOutput) {
        if let Some(ref id) = effect.filter().id.as_deref() {
            self.step_results
                .entry(id.to_string())
                .or_default()
                .merge(&output);
        }
    }

    /// Look up a step's stored output by id. Returns an empty output if
    /// not present (callers can chain `.cards` / `.value` without unwrap).
    pub fn get(&self, id: &str) -> StepOutput {
        self.step_results.get(id).cloned().unwrap_or_default()
    }

    /// Drop all stored step outputs. Called by the sequential handler at
    /// the start of every sequential so steps from one sequential never
    /// leak to another.
    pub fn clear(&mut self) {
        self.step_results.clear();
        self.last_draw_count = 0;
    }
}

/// B4: typed ability errors — callers previously matched on English prose ("Cannot baton touch - no member…").
/// Structured enum lets them match discriminants; `Display` preserves the old string for UI/logging.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AbilityError {
    NoMemberInTargetArea,
    AreaLocked,
    BatonTouchProtection,
    InsufficientEnergy { needed: u8, have: u8, total: usize },
    InvalidHandIndex,
    NotMemberCard,
    CardNotFound,
    CannotPlace(String),
    Generic(String),
    ZoneFull,
    Other(String),
}

impl fmt::Display for AbilityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AbilityError::NoMemberInTargetArea => write!(f, "Cannot baton touch - no member in target area"),
            AbilityError::AreaLocked => write!(f, "Cannot baton touch: area is locked this turn"),
            AbilityError::BatonTouchProtection => write!(f, "Cannot baton touch: member has baton touch discard protection"),
            AbilityError::InsufficientEnergy { needed, have, total } => write!(f, "Could not pay {needed} energy (only {have} active energy available, {total} total energy cards)"),
            AbilityError::InvalidHandIndex => write!(f, "Invalid hand index"),
            AbilityError::NotMemberCard => write!(f, "Only member cards can be placed on stage"),
            AbilityError::CardNotFound => write!(f, "Card not found in database"),
            AbilityError::CannotPlace(s) => write!(f, "{s}"),
            AbilityError::Generic(s) | AbilityError::Other(s) => write!(f, "{s}"),
            AbilityError::ZoneFull => write!(f, "Live card zone is full"),
        }
    }
}
impl From<AbilityError> for String {
    fn from(e: AbilityError) -> Self { e.to_string() }
}
impl core::error::Error for AbilityError {}
