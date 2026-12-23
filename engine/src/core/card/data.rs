use super::*;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]

pub enum CardType {
    // Rule 4.1: Member cards are placed on the stage and used for performance
    Member,
    // Rule 4.2: Live cards are placed in Live Card Zone and used for live performance
    Live,
    // Rule 4.3: Energy cards are placed in Energy Zone and used to pay costs
    Energy,
}

impl CardType {
    pub fn from_card_str(s: &str) -> Option<Self> {
        match s {
            "member_card" => Some(CardType::Member),
            "live_card" => Some(CardType::Live),
            "energy_card" => Some(CardType::Energy),
            _ => None,
        }
    }
    pub fn as_card_str(&self) -> &'static str {
        match self {
            CardType::Member => "member_card",
            CardType::Live => "live_card",
            CardType::Energy => "energy_card",
        }
    }
}

#[cfg(feature = "serde_support")]
impl serde::Serialize for CardType {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_card_str())
    }
}

#[cfg(feature = "serde_support")]
impl<'de> serde::Deserialize<'de> for CardType {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = <String as serde::Deserialize>::deserialize(deserializer)?;
        match s.as_str() {
            "member_card" | "メンバー" => Ok(CardType::Member),
            "live_card" | "ライブ" => Ok(CardType::Live),
            "energy_card" | "エネルギー" => Ok(CardType::Energy),
            other => Err(serde::de::Error::custom(format!(
                "unknown card_type: {}",
                other
            ))),
        }
    }
}

impl core::fmt::Display for CardType {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.as_card_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub enum HeartColor {
    #[cfg_attr(feature = "serde_support", serde(rename = "heart00", alias = "heart0"))]
    // Index 0 - COLORLESS heart (heart_00.png, rule 2.1.1.2: "a heart icon that
    // does not specify a color"). A colorless heart can ONLY satisfy the heart0
    // requirement bucket of a live card (the total-count bucket of rule 2.11.3);
    // it can NEVER be used as a specific color (heart01-heart06). This is the
    // opposite of the icon_all heart (HeartColor::All, index 7, rule 2.1.1.3)
    // which CAN be treated as any one color during the performance check.
    Heart00,
    #[cfg_attr(feature = "serde_support", serde(rename = "heart01"))]
    Heart01,
    #[cfg_attr(feature = "serde_support", serde(rename = "heart02"))]
    Heart02,
    #[cfg_attr(feature = "serde_support", serde(rename = "heart03"))]
    Heart03,
    #[cfg_attr(feature = "serde_support", serde(rename = "heart04"))]
    Heart04,
    #[cfg_attr(feature = "serde_support", serde(rename = "heart05"))]
    Heart05,
    #[cfg_attr(feature = "serde_support", serde(rename = "heart06"))]
    Heart06,
    #[cfg_attr(feature = "serde_support", serde(rename = "b_all"))]
    BAll, // Blade heart wildcard
    #[cfg_attr(feature = "serde_support", serde(rename = "draw"))]
    Draw, // Special heart type for drawing cards
    #[cfg_attr(feature = "serde_support", serde(rename = "score"))]
    Score, // Special heart type for score bonus
    #[cfg_attr(feature = "serde_support", serde(rename = "all"))]
    All, // All-heart (icon_all.png) — can be treated as any one color during performance check
    #[cfg_attr(feature = "serde_support", serde(rename = "orange"))]
    // ver.1.09 rule 2.1.1.1: 橙 is a SEVENTH heart colour. Rules 2.1.1.4 and
    // 8.3.16.1.1 say a player can never CHOOSE it and an ALL/wildcard icon can
    // never become it, so it is a printed marker colour only. index() is 8,
    // deliberately OUTSIDE the [u8; 8] heart pool: cheer.rs guards `idx < 8`,
    // so an orange blade heart contributes no colourless/all heart and cannot
    // silently satisfy a heart0 requirement. Card-property checks read it from
    // Card::blade_heart directly.
    Orange,
}

/// Single macro table for HeartColor variants. Generates Display, as_str,
/// short_label, index, from_index, and the core FromStr match arms.
macro_rules! heart_color_table {
    ($macro:ident) => {
        $macro! {
            Heart00 => "heart00", "h00", 0,
            Heart01 => "heart01", "h01", 1,
            Heart02 => "heart02", "h02", 2,
            Heart03 => "heart03", "h03", 3,
            Heart04 => "heart04", "h04", 4,
            Heart05 => "heart05", "h05", 5,
            Heart06 => "heart06", "h06", 6,
            BAll   => "b_all",   "b_all", 0,
            Draw   => "draw",    "draw",  0,
            Score  => "score",   "score", 0,
            All    => "all",     "all",   7,
            Orange => "orange",  "orange", 8,
        }
    };
}

impl core::fmt::Display for HeartColor {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        macro_rules! disp {
            ($($variant:ident => $s:expr, $sl:expr, $idx:expr),+ $(,)?) => {
                match self {
                    $(HeartColor::$variant => f.write_str($s),)+
                }
            };
        }
        heart_color_table!(disp)
    }
}

impl HeartColor {
    /// Index into the engine's EIGHT-BUCKET heart space (`[u8; 8]` stage/need
    /// arrays). Non-injective by design: BAll/Draw/Score fold to the
    /// colourless bucket and All shares the wildcard bucket (see the table in
    /// `game_modifiers.rs`).
    ///
    /// NOT the same space as the bot's `acc_slot`
    /// (`bot/strategy_common.rs`), an 11-slot `Acc` that keeps BAll/Draw/Score
    /// and All apart and folds Orange to the grey bucket instead. The two meet
    /// in `v8_model::feasible`; `acc_slot` is a REFINEMENT of this index
    /// (`heart_project(acc_slot(c)) == index(c)` for every c with an Acc slot,
    /// pinned by `unit_tests::heart_index_spaces_tests`).
    pub fn index(&self) -> usize {
        macro_rules! idx {
            ($($variant:ident => $s:expr, $sl:expr, $idx:expr),+ $(,)?) => {
                match self {
                    $(HeartColor::$variant => $idx,)+
                }
            };
        }
        heart_color_table!(idx)
    }

    pub fn from_index(i: usize) -> Self {
        match i {
            0 => HeartColor::Heart00,
            1 => HeartColor::Heart01,
            2 => HeartColor::Heart02,
            3 => HeartColor::Heart03,
            4 => HeartColor::Heart04,
            5 => HeartColor::Heart05,
            6 => HeartColor::Heart06,
            7 => HeartColor::All,
            8 => HeartColor::Orange,
            _ => HeartColor::Heart00,
        }
    }

    pub fn short_label(&self) -> &'static str {
        macro_rules! sl {
            ($($variant:ident => $s:expr, $sl:expr, $idx:expr),+ $(,)?) => {
                match self {
                    $(HeartColor::$variant => $sl,)+
                }
            };
        }
        heart_color_table!(sl)
    }

    pub fn as_str(&self) -> &'static str {
        macro_rules! as_s {
            ($($variant:ident => $s:expr, $sl:expr, $idx:expr),+ $(,)?) => {
                match self {
                    $(HeartColor::$variant => $s,)+
                }
            };
        }
        heart_color_table!(as_s)
    }
}

impl core::str::FromStr for HeartColor {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        macro_rules! from_s {
            ($($variant:ident => $str:expr, $sl:expr, $idx:expr),+ $(,)?) => {
                Ok(match s {
                    $($str => HeartColor::$variant,)+
                    // `b_heart07` is a blade heart that produces COLORLESS
                    // (heart0 / heart00) hearts. Mechanic: `b_heart07: N` grants
                    // 2×N colorless hearts (the ×2 is applied at conversion in
                    // live.rs / phases.rs). Colorless hearts can ONLY satisfy
                    // heart0 requirements — never a specific color.
                    "heart07" | "b_heart07" => HeartColor::Heart00,
                    // ver.1.09: 橙 blade heart. Must be matched BEFORE the
                    // generic `b_` strip, otherwise it falls through to
                    // Heart00 (colourless) and silently satisfies heart0.
                    "heart08" | "b_heart08" | "橙" => HeartColor::Orange,
                    _ if s.starts_with("b_") => {
                        HeartColor::from_str(&s[2..]).unwrap_or(HeartColor::Heart00)
                    }
                    _ => HeartColor::Heart00,
                })
            };
        }
        heart_color_table!(from_s)
    }
}

/// Canonical string→HeartColor conversion. Use `s.parse::<HeartColor>()` instead.
pub fn parse_heart_color(s: &str) -> HeartColor {
    // Warn on unknown spellings (D41): Heart00 is colourless and
    // satisfies heart0 requirements, so a typo silently becomes a
    // wildcard everywhere this is used. Corpus spellings are all in
    // the known set (audited); the Heart00 fallback stays for
    // compatibility.
    let known = matches!(
        s,
        // `heart0` is the corpus's spelling for the colourless heart (380
        // need_heart maps) - the most common legitimate form, not a typo.
        "heart0" | "heart00" | "heart01" | "heart02" | "heart03" | "heart04" | "heart05"
            | "heart06" | "heart07" | "b_heart07" | "heart08" | "b_heart08" | "橙" | "b_all"
            | "draw" | "score" | "all" | "orange"
    ) || s.strip_prefix("b_").is_some_and(|rest| {
        matches!(
            rest,
            "heart0" | "heart00" | "heart01" | "heart02" | "heart03" | "heart04" | "heart05"
                | "heart06" | "all" | "orange" | "draw" | "score"
        )
    });
    if !known {
        log::warn!("[HEART_COLOR] unknown heart color '{s}' — treating as heart00");
    }
    s.parse().unwrap_or(HeartColor::Heart00)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub enum BladeColor {
    #[cfg_attr(feature = "serde_support", serde(rename = "桃"))]
    Peach,
    #[cfg_attr(feature = "serde_support", serde(rename = "赤"))]
    Red,
    #[cfg_attr(feature = "serde_support", serde(rename = "黄"))]
    Yellow,
    #[cfg_attr(feature = "serde_support", serde(rename = "緑"))]
    Green,
    #[cfg_attr(feature = "serde_support", serde(rename = "青"))]
    Blue,
    #[cfg_attr(feature = "serde_support", serde(rename = "紫"))]
    Purple,
    #[cfg_attr(feature = "serde_support", serde(rename = "all"))]
    All, // All blade types
}

// Rule 11: Keywords
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub enum Keyword {
    Turn1,           // ver.1.09 rule 11.2 (ターン1回): once per turn
    Turn2,           // ver.1.09 rule 11.3 (ターン2回): twice per turn
    Debut,           // Rule 11.5 (登場)
    LiveStart,       // Rule 11.6 (ライブ開始時)
    LiveSuccess,     // Rule 11.7 (ライブ成功時)
    Center,          // Rule 11.8 (センター)
    LeftSide,        // Rule 11.9 (左サイド)
    RightSide,       // Rule 11.10 (右サイド)
    PositionChange,  // Rule 11.11 (ポジションチェンジ)
    FormationChange, // Rule 11.12 (フォーメーションチェンジ)
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct HeartIcon {
    pub color: HeartColor,
    pub count: u8,
}

/// Efficient map of HeartColor→u32, backed by SmallVec (1-4 entries typical).
/// Serializes/deserializes as a flat JSON object (e.g. `{"heart01": 1, "heart03": 1}`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeartMap(SmallVec<[(HeartColor, u8); 4]>);

impl HeartMap {
    pub fn new() -> Self {
        HeartMap(SmallVec::new())
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    /// Total heart icons across colours.
    ///
    /// SATURATING: a stage's provided hearts are the SUM of several colours
    /// plus modifiers, and a real game (deck 10003 seed 1) exceeded 255. The
    /// old plain `u8` `sum()` panicked in debug and WRAPPED in release - a
    /// silent wrong live result - at `check_heart_requirement`. Saturation is
    /// exact for every consumer: they compare against `u8` thresholds (max
    /// 255), and a true total above 255 still satisfies any threshold it
    /// saturated past; per-colour storage is `u8` anyway.
    pub fn values_sum(&self) -> u8 {
        self.0
            .iter()
            .fold(0u8, |acc, (_, v)| acc.saturating_add(*v))
    }
    pub fn get(&self, color: &HeartColor) -> Option<&u8> {
        self.0.iter().find(|(c, _)| c == color).map(|(_, v)| v)
    }
    pub fn get_mut(&mut self, color: &HeartColor) -> Option<&mut u8> {
        self.0.iter_mut().find(|(c, _)| c == color).map(|(_, v)| v)
    }
    pub fn contains_key(&self, color: &HeartColor) -> bool {
        self.0.iter().any(|(c, _)| c == color)
    }
    pub fn insert(&mut self, color: HeartColor, val: u8) {
        if let Some((_, v)) = self.0.iter_mut().find(|(c, _)| *c == color) {
            *v = val;
        } else {
            self.0.push((color, val));
        }
    }
    pub fn remove(&mut self, color: &HeartColor) {
        self.0.retain(|(c, _)| c != color);
    }
    pub fn clear(&mut self) {
        self.0.clear();
    }
    pub fn entry_or_default(&mut self, color: HeartColor) -> &mut u8 {
        let idx = self.0.iter().position(|(c, _)| c == &color);
        if let Some(i) = idx {
            &mut self.0[i].1
        } else {
            self.0.push((color, 0));
            &mut self.0.last_mut().unwrap().1
        }
    }
    pub fn iter(&self) -> impl Iterator<Item = &(HeartColor, u8)> {
        self.0.iter()
    }
    pub fn keys(&self) -> impl Iterator<Item = &HeartColor> {
        self.0.iter().map(|(c, _)| c)
    }
    pub fn values(&self) -> impl Iterator<Item = &u8> {
        self.0.iter().map(|(_, v)| v)
    }
}

impl core::ops::Index<&HeartColor> for HeartMap {
    type Output = u8;
    fn index(&self, color: &HeartColor) -> &u8 {
        self.get(color).unwrap_or(&0)
    }
}

impl core::ops::IndexMut<&HeartColor> for HeartMap {
    fn index_mut(&mut self, color: &HeartColor) -> &mut u8 {
        self.entry_or_default(*color)
    }
}

impl<'a> IntoIterator for &'a HeartMap {
    type Item = &'a (HeartColor, u8);
    type IntoIter = core::slice::Iter<'a, (HeartColor, u8)>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl From<HashMap<HeartColor, u8>> for HeartMap {
    fn from(map: HashMap<HeartColor, u8>) -> Self {
        HeartMap(map.into_iter().collect())
    }
}

impl Default for HeartMap {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "serde_support")]
impl Serialize for HeartMap {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (color, count) in &self.0 {
            map.serialize_entry(color, count)?;
        }
        map.end()
    }
}

#[cfg(feature = "serde_support")]
impl<'de> Deserialize<'de> for HeartMap {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[cfg_attr(feature = "serde_support", derive(Deserialize))]
        struct Raw {
            // BTreeMap: deterministic iteration order (std HashMap uses a
            // random per-process seed, making baked output nondeterministic).
            #[cfg_attr(feature = "serde_support", serde(flatten))]
            hearts: BTreeMap<String, u32>,
        }
        let raw = Raw::deserialize(deserializer)?;
        let hearts = raw
            .hearts
            .into_iter()
            .map(|(k, v)| (parse_heart_color(&k), u8::try_from(v).unwrap_or(0)))
            .collect();
        Ok(HeartMap(hearts))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct BladeHeart {
    #[cfg_attr(feature = "serde_support", serde(flatten))]
    pub hearts: HeartMap,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct BaseHeart {
    #[cfg_attr(feature = "serde_support", serde(flatten))]
    pub hearts: HeartMap,
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde_support", derive(Serialize))]
pub struct Card {
    pub card_no: ArcStr,
    #[cfg(not(feature = "compact_cards"))]
    pub img: Option<ArcStr>,
    pub name: ArcStr,
    /// Canonical, equality-only form of `name`: whitespace stripped and a
    /// full-width '＆' folded to '&'. Written by `cards/scrape_expansion.py`,
    /// backfilled by `cards/normalise_names.py`, and proven output-neutral for
    /// the ability corpus (regenerate + `git diff --numstat cards/abilities.json`
    /// shows only `generated_at` and `engine_commit`).
    ///
    /// `name` is the DISPLAY string and keeps its spacing — 'trial vol.1' must
    /// not become 'trialvol.1' — which is why the comparison form is a separate
    /// field rather than a normalised `name`. 792 of the 2639 names differ from
    /// their key (779 contain whitespace, 29 contain '＆'), so comparing against
    /// this instead of rebuilding the form is real work removed: name matching
    /// used to allocate four times per call and measured 2.99us/call on
    /// multi-name cards in a debug build.
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub name_key: ArcStr,
    #[cfg(not(feature = "compact_cards"))]
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub product: Box<str>,
    #[cfg_attr(feature = "serde_support", serde(rename = "type"))]
    pub card_type: CardType,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub series: Box<str>,
    // `group` is derived from `series` by the manual
    // `Deserialize` impl below (`map_series_to_group`).
    // The struct itself derives only `Serialize`, which
    // ignores field defaults, so no serde attribute
    // belongs here (the old one referenced a function
    // that does not exist).
    pub group: Box<str>,
    pub unit: Option<ArcStr>,
    pub cost: Option<u8>,
    pub base_heart: Option<BaseHeart>,
    pub blade_heart: Option<BladeHeart>,
    #[cfg_attr(feature = "serde_support", serde(default = "default_blade"))]
    pub blade: u8,
    #[cfg(not(feature = "compact_cards"))]
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub rare: Box<str>,
    #[cfg(not(feature = "compact_cards"))]
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub ability: Box<str>,
    #[cfg(not(feature = "compact_cards"))]
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub faq: Vec<FAQEntry>,
    // Live card fields
    pub score: Option<u8>,
    pub need_heart: Option<BaseHeart>,
    pub special_heart: Option<SpecialHeart>,
    // Parsed abilities from abilities.json
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub abilities: Vec<AbilityRef>,
}

/// Typed card identity. Replaces bare `i16` card IDs so the compiler can
/// separate "a card ID" from "an arbitrary small integer" — IDs must be
/// explicitly converted before they can index arithmetic or narrow to other
/// types, which funnels every conversion into one auditable place.
///
/// Migration is incremental (see docs/CODE_AUDIT_2026-08-23.md QUEUE B2):
/// new APIs take/return `CardId`; legacy i16 call sites bridge via
/// [`CardId::from_raw`] / [`CardId::raw`]. The sentinel [`CardId::EMPTY`]
/// (-1) preserves existing "no card" conventions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct CardId(i16);

impl CardId {
    /// The "no card" placeholder (legacy -1).
    pub const EMPTY: CardId = CardId(-1);

    pub const fn from_raw(v: i16) -> Self {
        CardId(v)
    }

    pub const fn raw(self) -> i16 {
        self.0
    }

    /// True for both the EMPTY sentinel and any negative value (which has
    /// never been a valid ID).
    pub fn is_empty(self) -> bool {
        self.0 < 0
    }
}

impl From<i16> for CardId {
    fn from(v: i16) -> Self {
        CardId(v)
    }
}

/// For indexing into per-card arrays. Negative IDs (EMPTY) would wrap under
/// `as usize`; callers at array boundaries should check `is_empty()` first —
/// this impl deliberately does NOT hide that decision.
impl From<CardId> for usize {
    fn from(id: CardId) -> Self {
        id.0.usize_count()
    }
}

/// The board trigger kinds the trigger scans look for: 登場,
/// ライブ開始時 and ライブ成功時. One const so the index
/// builder and the scans agree on the set.
const BOARD_TRIGGER_KINDS: [crate::triggers::TriggerKind; 3] = [
    crate::triggers::TriggerKind::Debut,
    crate::triggers::TriggerKind::LiveStart,
    crate::triggers::TriggerKind::LiveSuccess,
];

/// Ability indices on a card, grouped by board trigger kind.
///
/// The Debut/LiveStart/LiveSuccess scans in `turn::trigger_scan`
/// run on every live start and every live success and used to walk
/// every ability of every board card, paying an `Arc::clone` per
/// ability to test one trigger bit. This index is built once at
/// load from [`Ability::has_trigger`] — the same predicate those
/// scans use — so a scan iterates only the abilities that can
/// fire. Runtime-gained abilities (「…を得る」) are not indexed:
/// they live in `GameState::gained_card_abilities`, not the card
/// database, and the scans walk them separately.
#[derive(Debug, Default, Clone)]
pub struct TriggerAbilityIndex {
    /// 登場 — [`crate::triggers::TriggerKind::Debut`]
    debut: Vec<u16>,
    /// ライブ開始時 — [`crate::triggers::TriggerKind::LiveStart`]
    live_start: Vec<u16>,
    /// ライブ成功時 — [`crate::triggers::TriggerKind::LiveSuccess`]
    live_success: Vec<u16>,
}

impl TriggerAbilityIndex {
    /// The ability indices carrying `kind` on this card, in
    /// ability order. Empty for kinds this card does not carry.
    pub fn indices_for(&self, kind: crate::triggers::TriggerKind) -> &[u16] {
        match kind {
            crate::triggers::TriggerKind::Debut => &self.debut,
            crate::triggers::TriggerKind::LiveStart => &self.live_start,
            crate::triggers::TriggerKind::LiveSuccess => &self.live_success,
            _ => &[],
        }
    }

    /// Record `ability_index` under `kind`.
    fn push(&mut self, kind: crate::triggers::TriggerKind, ability_index: u16) {
        match kind {
            crate::triggers::TriggerKind::Debut => self.debut.push(ability_index),
            crate::triggers::TriggerKind::LiveStart => self.live_start.push(ability_index),
            crate::triggers::TriggerKind::LiveSuccess => self.live_success.push(ability_index),
            _ => {}
        }
    }

    /// True when no kind carries any ability.
    pub(crate) fn is_empty(&self) -> bool {
        self.debut.is_empty() && self.live_start.is_empty() && self.live_success.is_empty()
    }
}

/// The ability indexes for one card, built in a single pass
/// over its abilities. Shared by the JSON loader
/// (`CardDatabase::load_or_create`) and the compact blob loader
/// (`card_binary::load_cards_from_blob`) so both load paths
/// produce byte-identical indexes.
pub(crate) struct AbilityIndexes {
    /// **自動** ability indices, matched by exact `triggers` text
    /// (the predicate the TAS stage loop gates on).
    pub(crate) auto: Vec<u16>,
    /// Whether the card carries a **常時** ability (exact-text match).
    pub(crate) constant: bool,
    /// Board trigger kinds, matched by `has_trigger`.
    pub(crate) board: TriggerAbilityIndex,
    /// Whether the card carries a `SuppressAbilityTrigger`
    /// action. Matched by `effect.action`, the predicate
    /// `is_trigger_suppressed` uses.
    pub(crate) suppress: bool,
    /// Ability indices that activate from the discard pile,
    /// matched by `activates_from_discard` — the predicate the
    /// waitroom scan in `generate_main_phase_actions` gates on.
    pub(crate) discard: Vec<u16>,
    /// Whether the card carries a `restriction_type == "cannot_play"` ability
    /// (ver.1.09 / `PL!HS-bp8-005`). Lets `is_constant_cannot_play` short-circuit
    /// in O(1) without resolving abilities on all 3.2M hand-card checks.
    pub(crate) cannot_play: bool,
    /// Whether the card carries a 常時 `restriction_type == "block_start_abilities"`
    /// ability (ver.1.09 / `PL!HS-bp8-007-P`). Lets `start_ability_activation_suppressed`
    /// skip non-restricting cards in O(1) without allocating or resolving abilities.
    pub(crate) block_start: bool,
    /// Whether the card carries a `PlayBatonTouch` ability with `count > 1`
    /// (double baton). Replaces the per-hand-card `has_double_baton` loop.
    pub(crate) double_baton: bool,
}

/// Build [`AbilityIndexes`] for `card` in one pass.
///
/// One `resolve()` per ability feeds all four indexes. These used
/// to be three separate passes (`index_auto_ability`,
/// `index_constant_ability`, and an unindexed board scan), each
/// calling `resolve()`. On `no_std` `resolve()` decodes on every
/// call (no cache), so that was three decodes per ability at load;
/// one pass pays it once.
pub(crate) fn build_ability_indexes(card: &Card) -> AbilityIndexes {
    let mut indexes = AbilityIndexes {
        auto: Vec::new(),
        constant: false,
        board: TriggerAbilityIndex::default(),
        suppress: false,
        discard: Vec::new(),
        cannot_play: false,
        block_start: false,
        double_baton: false,
    };
    for (ability_index, ar) in card.abilities.iter().enumerate() {
        let ability = ar.resolve();
        // 自動 and 常時 match the exact `triggers` text, exactly as
        // the TAS stage loop and `recalculate_constants` gate on them
        // — keep the string comparison so the indexed set is
        // byte-for-byte the set the old passes produced.
        let triggers = ability.triggers.as_deref();
        if triggers == Some(crate::triggers::AUTO) {
            indexes.auto.push(ability_index.u16_count());
        }
        if triggers == Some(crate::triggers::CONSTANT) {
            indexes.constant = true;
        }
        // Board trigger kinds match by `has_trigger` — the same
        // predicate the Debut/LiveStart/LiveSuccess scans use — so
        // the index is exactly the set each scan would otherwise
        // resolve its way to.
        for kind in BOARD_TRIGGER_KINDS {
            if ability.has_trigger(kind) {
                indexes.board.push(kind, ability_index.u16_count());
            }
        }
        // SuppressAbilityTrigger matches by `effect.action`, the
        // same predicate `is_trigger_suppressed` uses. Only two
        // printings in the pool carry one (Butterfly Wing
        // `PL!SP-pb2-046-L` and the `みらくらぱーく！` debut-suppress
        // ability), so this stays false for nearly every card and
        // `is_trigger_suppressed`'s empty-set fast path returns
        // before the board walk on synthetic/empty pools.
        if let Some(ef) = ability.effect.as_ref() {
            if ef.action == crate::ability::enums::ActionType::SuppressAbilityTrigger {
                indexes.suppress = true;
            }
            if ef.action == crate::ability::enums::ActionType::PlayBatonTouch
                && ef.count.unwrap_or(1) > 1
            {
                indexes.double_baton = true;
            }
            match ef.restriction_type_any() {
                Some("cannot_play") => indexes.cannot_play = true,
                Some("block_start_abilities")
                    if ability.has_trigger(crate::triggers::TriggerKind::Constant) =>
                {
                    indexes.block_start = true;
                }
                _ => {}
            }
        }
        // Discard activation matches by `activates_from_discard`
        // — the same predicate the waitroom scan gates on — so
        // the index is exactly the set that scan would resolve
        // its way to.
        if crate::ability::util::activates_from_discard(&ability) {
            indexes.discard.push(ability_index.u16_count());
        }
    }
    indexes
}

/// Packed per-card boolean flags stored in [`CardDatabase::card_flags`] (1 byte
/// per card ID, ~2 KB total — fits in L1 cache and replaces 4 separate
/// `Vec<bool>`s plus HashMap/HashSet negative-lookup misses on hot loops).
pub const CARD_FLAG_LIVE: u8 = 1 << 0;
pub const CARD_FLAG_ENERGY: u8 = 1 << 1;
pub const CARD_FLAG_AUTO: u8 = 1 << 2;
pub const CARD_FLAG_CONSTANT: u8 = 1 << 3;
pub const CARD_FLAG_DISCARD: u8 = 1 << 4;
pub const CARD_FLAG_CANNOT_PLAY: u8 = 1 << 5;
pub const CARD_FLAG_BLOCK_START: u8 = 1 << 6;
pub const CARD_FLAG_DOUBLE_BATON: u8 = 1 << 7;

#[derive(Debug, Clone)]

pub struct CardDatabase {
    /// Every physical card, indexed by its dense id.
    ///
    /// This used to be a `HashMap<i16, Card>`, and `get_card` — the
    /// single hottest lookup in the engine, reached from every zone
    /// walk, every condition evaluation and every ability resolution —
    /// paid a SipHash probe per call. Ids are assigned densely from 0
    /// (`load_or_create` sorts by `card_no` and counts up; `create_copy`
    /// hands out `next_id`), so a `Vec` indexed by the id answers the
    /// same question with one bounds check and no hashing. Sparse ids
    /// (a snapshot restore) resize the table on insert; a hole reads as
    /// `None`, exactly like a missing HashMap key.
    pub cards: Vec<Option<Card>>,
    pub card_no_to_id: HashMap<String, i16>,
    /// Normalized (uppercase, fullwidth→halfwidth) card_no → id. Built once at
    /// load so `get_card_id` fallback lookups are O(1) instead of an
    /// O(n)-allocation scan over every key.
    pub normalized_no_to_id: HashMap<String, i16>,
    /// Card ids carrying at least one **自動** ability. Built once at load; the AUTO scan
    /// consults it to skip whole cards whose abilities can never fire. 135 of the pool's
    /// 1574 members qualify, so a typical board skips most of them.
    pub auto_abilities: HashMap<i16, Vec<u16>>,
    /// Per-card ability indices for the board trigger kinds
    /// (登場 / ライブ開始時 / ライブ成功時). See
    /// [`TriggerAbilityIndex`].
    pub trigger_indices: HashMap<i16, TriggerAbilityIndex>,
    /// Card ids carrying at least one `SuppressAbilityTrigger`
    /// action. See [CardDatabase::has_suppress_ability]. Only two
    /// printings in the pool qualify (Butterfly Wing
    /// `PL!SP-pb2-046-L` and the `みらくらぱーく！` debut-suppress
    /// ability); on pools without either, the set is empty and
    /// `is_trigger_suppressed`'s empty-set fast path returns
    /// before walking the board.
    pub suppress_cards: HashSet<i16>,
    /// Per-card ability indices that activate from the discard
    /// pile. The waitroom scan in `generate_main_phase_actions`
    /// iterates this instead of every ability of every waitroom
    /// card: most cards carry no discard-activating ability, so
    /// one HashMap probe skips the card without resolving any
    /// ability. See [`CardDatabase::discard_ability_indices`].
    pub discard_abilities: HashMap<i16, Vec<u16>>,
    /// `is_live` and `is_energy` per card id, as a dense array indexed by the id.
    ///
    /// Card ids are assigned densely from 0, so a direct array index answers "is this a
    /// live card?" with no hashing at all — against the `get_card(id).is_some_and(..)`
    /// hash lookup it replaces.
    ///
    /// This exists because of `check_timing`, not for `is_live()` calls in general. That
    /// function runs ~550k times per 80-game sweep and its own frame measured 6.01 us/call
    /// — MORE than the `recalculate_constants` it wraps (3.52 us) — and most of that is
    /// repair steps that resolve every card in a zone through the database:
    /// `check_invalid_energy_cards` alone walks both energy zones on every call.
    ///
    /// Those steps are hot, not a rarely-taken safety net: skipping all five of them
    /// (`ab_flag("repair_steps")`) changed the game by 16% of its actions, so there is no
    /// empty-input shortcut available here and the only lever is making the work cheaper.
    ///
    /// Measured on identical games (`total_actions` equal in both arms): **-0.7%, -0.1%,
    /// -0.8%** over three interleaved runs. Each reading is inside noise; the consistent
    /// sign is the signal. That figure covers the energy-zone walk and the live-zone
    /// filter — the two sites that run on EVERY call. Extending the same lookup to
    /// `check_duplicate_members`, `check_orphaned_under_cards` and the resolution-zone
    /// cleanup measured WITHIN NOISE, because those loops only execute when there are
    /// pending duplicates or orphans to move.
    /// Packed L1-cache-friendly per-card bitflags (`CARD_FLAG_*`), indexed by
    /// dense card id. Replaces `live_ids`, `energy_ids`, `constant_cards`,
    /// `cannot_play_ids`, `block_start_ids`, and guards `auto_abilities` /
    /// `discard_abilities` HashMap misses with a single byte load.
    pub card_flags: Vec<u8>,
    /// Dense per-card bitset over the five canonical groups (see
    /// [`crate::ability::util::CANONICAL_GROUPS`]): bit `i` is set
    /// when the card matches canonical group `i` via any path
    /// (`card_matches_group_str_card`). Populated once at load by
    /// [`CardDatabase::load_or_create`]; `distinct_stage_groups` reads
    /// a byte here instead of re-running the match per (stage member,
    /// group) pair. A database built without that pass (a hand-constructed
    /// fixture or a snapshot restore) leaves this empty, and
    /// `distinct_stage_groups` falls back to the on-the-fly match for
    /// any id not present — so an empty bitset is always correct, just
    /// slower.
    pub card_group_bits: Vec<u8>,
    /// Constituent name → dense ids of every card carrying that name in its
    /// `name_key` (E5). Built once at load by [`Self::build_name_index`]
    /// alongside `card_group_bits`; `create_copy` appends the copy id.
    /// A database built without that pass (hand-constructed fixture,
    /// snapshot restore) leaves it empty — [`Self::cards_named`] then
    /// returns `None` and callers fall back to their scan, so an empty
    /// index is always correct, just slower.
    pub name_to_ids: HashMap<String, Vec<i16>>,
    /// Pre-decoded バトンタッチ restrictions, with an entry only for cards
    /// that actually carry one. `cannot_baton_touch` is a pure function of
    /// printed card data, and the decode (an ability walk plus group-name
    /// copies) used to run for all three stage slots on every main-phase
    /// action-generation pass. `baton_scan_done` records whether the load
    /// pass ran, so an empty map means "no card has one" rather than "the
    /// index was never built" (a fixture/snapshot database falls back to the
    /// on-the-fly decode, exactly as before the cache existed).
    pub baton_protections: HashMap<i16, crate::ability::util::BatonTouchProtection>,
    pub baton_scan_done: bool,
    pub next_id: i16,
}

impl CardDatabase {
    #[inline]
    fn card_flag(&self, card_id: i16) -> u8 {
        self.card_flags
            .get(card_id.max(0).usize_count())
            .copied()
            .unwrap_or(0)
    }

    #[inline]
    fn ensure_flag_slot(&mut self, card_id: i16) -> &mut u8 {
        let i = card_id.max(0).usize_count();
        if i >= self.card_flags.len() {
            self.card_flags.resize(i + 1, 0);
        }
        &mut self.card_flags[i]
    }

    /// Is `card_id` a ライブ card? O(1) L1-cached bitflag check.
    #[inline]
    pub fn is_live_card(&self, card_id: i16) -> bool {
        (self.card_flag(card_id) & CARD_FLAG_LIVE) != 0
    }

    /// Is `card_id` an energy card? O(1) L1-cached bitflag check.
    #[inline]
    pub fn is_energy_card(&self, card_id: i16) -> bool {
        (self.card_flag(card_id) & CARD_FLAG_ENERGY) != 0
    }

    /// Does `card_id` carry any `cannot_play` restriction ability? O(1) bitflag check.
    #[inline]
    pub fn has_cannot_play_ability(&self, card_id: i16) -> bool {
        (self.card_flag(card_id) & CARD_FLAG_CANNOT_PLAY) != 0
    }

    /// Tri-state 常時 answer from the dense flag array.
    ///
    /// `Some(true)` / `Some(false)` when `card_flags` covers the id (the
    /// authoritative answer); `None` when the database was built without the
    /// index pass (snapshot restore, hand-built fixture), where the caller
    /// must fall back to walking the card's abilities. Lets hot scans skip
    /// the per-ability decode for the common card that carries no 常時
    /// ability at all.
    #[inline]
    pub fn constant_ability_flag(&self, card_id: i16) -> Option<bool> {
        if card_id < 0 || card_id as usize >= self.card_flags.len() {
            return None;
        }
        Some((self.card_flags[card_id as usize] & CARD_FLAG_CONSTANT) != 0)
    }

    /// Does `card_id` carry any 常時 `block_start_abilities` restriction? O(1) bitflag check.
    #[inline]
    pub fn has_block_start_ability(&self, card_id: i16) -> bool {
        (self.card_flag(card_id) & CARD_FLAG_BLOCK_START) != 0
    }

    /// Does `card_id` carry any double-baton (`PlayBatonTouch` count > 1) ability? O(1) bitflag check.
    #[inline]
    pub fn has_double_baton_ability(&self, card_id: i16) -> bool {
        (self.card_flag(card_id) & CARD_FLAG_DOUBLE_BATON) != 0
    }

    /// Decoded `cannot_baton_touch` restrictions for `card_id`.
    ///
    /// A pure function of the card's printed abilities, precomputed at load
    /// (see [`Self::baton_protections`]); a database built without that pass
    /// decodes `card` on the fly, exactly as every caller did before the
    /// cache existed.
    pub fn baton_protection(
        &self,
        card_id: i16,
        card: &Card,
    ) -> crate::ability::util::BatonTouchProtection {
        if self.baton_scan_done {
            self.baton_protections
                .get(&card_id)
                .cloned()
                .unwrap_or_default()
        } else {
            crate::ability::util::BatonTouchProtection::of(card)
        }
    }

    fn index_card_types(&mut self, card_id: i16, card: &Card) {
        let slot = self.ensure_flag_slot(card_id);
        *slot &= !(CARD_FLAG_LIVE | CARD_FLAG_ENERGY);
        if card.is_live() {
            *slot |= CARD_FLAG_LIVE;
        }
        if card.is_energy() {
            *slot |= CARD_FLAG_ENERGY;
        }
    }

    pub fn new() -> Self {
        Self {
            cards: Vec::new(),
            card_no_to_id: HashMap::default(),
            normalized_no_to_id: HashMap::default(),
            auto_abilities: HashMap::default(),
            trigger_indices: HashMap::default(),
            suppress_cards: HashSet::default(),
            discard_abilities: HashMap::default(),
            card_flags: Vec::new(),
            card_group_bits: Vec::new(),
            name_to_ids: HashMap::default(),
            baton_protections: HashMap::default(),
            baton_scan_done: false,
            next_id: 0,
        }
    }

    /// (Re)build the constituent-name index over `0..next_id` (E5). One
    /// pass at load; `create_copy` maintains it incrementally afterwards.
    pub fn build_name_index(&mut self) {
        self.name_to_ids.clear();
        for id in 0..self.next_id {
            // Collect constituents first: holding `card` (a borrow of
            // `self`) across the mutable index insert would not compile.
            let parts: Vec<String> = match self.get_card(id) {
                Some(card) => card.name_key.split('&').map(String::from).collect(),
                None => Vec::new(),
            };
            for part in parts {
                self.name_to_ids.entry(part).or_default().push(id);
            }
        }
    }

    /// Ids of every card carrying constituent `name`, when the index was
    /// built; `None` when it was not (empty index = load pass did not run),
    /// so callers can fall back to scanning instead of reading a wrong
    /// empty result.
    pub fn cards_named(&self, name: &str) -> Option<&[i16]> {
        if self.name_to_ids.is_empty() {
            return None;
        }
        Some(
            self.name_to_ids
                .get(name)
                .map(|v| v.as_slice())
                .unwrap_or(&[]),
        )
    }

    /// The **自動** ability indices of a card, in ability order.
    #[inline]
    pub fn auto_ability_indices(&self, card_id: i16) -> &[u16] {
        if (self.card_flag(card_id) & CARD_FLAG_AUTO) == 0 {
            return &[];
        }
        self.auto_abilities
            .get(&card_id)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    /// Does this card carry ANY **常時** ability? O(1) L1-cached bitflag check.
    #[inline]
    pub fn has_constant_ability(&self, card_id: i16) -> bool {
        (self.card_flag(card_id) & CARD_FLAG_CONSTANT) != 0
    }

    /// Does this card carry ANY `SuppressAbilityTrigger`
    /// action? O(1) form of the `suppress_cards` set, for
    /// `is_trigger_suppressed`, which walks the board and
    /// used to resolve every ability of every board card to
    /// answer it.
    #[inline]
    pub fn has_suppress_ability(&self, card_id: i16) -> bool {
        // Empty-set guard first: on pools with no suppress printing
        // (synthetic test DBs) this avoids a HashSet probe entirely,
        // matching `is_trigger_suppressed`'s fast path.
        !self.suppress_cards.is_empty() && self.suppress_cards.contains(&card_id)
    }

    /// The ability indices on `card_id` carrying `kind`, in
    /// ability order. The Debut/LiveStart/LiveSuccess scans in
    /// `turn::trigger_scan` iterate this instead of every
    /// ability of every board card.
    #[inline]
    pub fn trigger_ability_indices(
        &self,
        card_id: i16,
        kind: crate::triggers::TriggerKind,
    ) -> &[u16] {
        self.trigger_indices
            .get(&card_id)
            .map(|idx| idx.indices_for(kind))
            .unwrap_or(&[])
    }

    /// The ability indices on `card_id` that activate from the
    /// discard pile, in ability order. The waitroom scan in
    /// `generate_main_phase_actions` iterates this instead of
    /// every ability of every waitroom card on every
    /// action-generation call.
    #[inline]
    pub fn discard_ability_indices(&self, card_id: i16) -> &[u16] {
        if (self.card_flag(card_id) & CARD_FLAG_DISCARD) == 0 {
            return &[];
        }
        self.discard_abilities
            .get(&card_id)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    fn index_abilities(&mut self, card_id: i16, card: &Card) {
        let indexes = build_ability_indexes(card);
        let mut flags = 0u8;
        if !indexes.auto.is_empty() {
            self.auto_abilities.insert(card_id, indexes.auto);
            flags |= CARD_FLAG_AUTO;
        }
        if indexes.constant {
            flags |= CARD_FLAG_CONSTANT;
        }
        if !indexes.board.is_empty() {
            self.trigger_indices.insert(card_id, indexes.board);
        }
        if indexes.suppress {
            self.suppress_cards.insert(card_id);
        }
        if !indexes.discard.is_empty() {
            self.discard_abilities.insert(card_id, indexes.discard);
            flags |= CARD_FLAG_DISCARD;
        }
        if indexes.cannot_play {
            flags |= CARD_FLAG_CANNOT_PLAY;
        }
        if indexes.block_start {
            flags |= CARD_FLAG_BLOCK_START;
        }
        if indexes.double_baton {
            flags |= CARD_FLAG_DOUBLE_BATON;
        }
        let slot = self.ensure_flag_slot(card_id);
        *slot = (*slot & (CARD_FLAG_LIVE | CARD_FLAG_ENERGY)) | flags;
    }

    /// Create a copy of an existing card with a new unique ID.
    /// Used to give each card copy its own ID for per-copy modifier tracking.
    pub fn create_copy(&mut self, template_id: i16) -> i16 {
        let card = self
            .get_card(template_id)
            .expect("Template card not found")
            .clone();
        let copy_id = self.next_id;
        // Loud failure, never a wrap. `next_id` is an i16 (a compact-state
        // design choice), so a process that builds enough decks exhausts it -
        // and wrapping produces DUPLICATE ids, i.e. two different cards that
        // are the same entity (observed: `[DECK_DUP] insert_at card 23693 but
        // main_deck already holds it`, then an add overflow). Callers that
        // build decks in bulk (the arena batch) must reset the database per
        // job; this guard makes the next one fail visibly instead of
        // corrupting silently in release.
        self.next_id = self.next_id.checked_add(1).expect(
            "card id space exhausted: the i16 copy-id counter overflowed - \
             reset the card database per deck (see bot_arena's batch loop)",
        );
        if let Some(indices) = self.auto_abilities.get(&template_id).cloned() {
            self.auto_abilities.insert(copy_id, indices);
        }
        if let Some(board) = self.trigger_indices.get(&template_id).cloned() {
            self.trigger_indices.insert(copy_id, board);
        }
        if let Some(discard) = self.discard_abilities.get(&template_id).cloned() {
            self.discard_abilities.insert(copy_id, discard);
        }
        if self.has_suppress_ability(template_id) {
            self.suppress_cards.insert(copy_id);
        }
        if let Some(protection) = self.baton_protections.get(&template_id).cloned() {
            self.baton_protections.insert(copy_id, protection);
        }
        let template_flags = self.card_flag(template_id);
        *self.ensure_flag_slot(copy_id) = template_flags;
        // The copy carries the template's printed data, so it
        // inherits the template's canonical-group membership
        // bit-for-bit. Only when the bitset is in sync with the
        // id space (the load-time pass ran and nothing has
        // desynced it); a hand-built database (e.g. a snapshot
        // restore) leaves it empty and `distinct_stage_groups`
        // falls back to the on-the-fly match.
        if self.card_group_bits.len() == copy_id as usize {
            let bits = self
                .card_group_bits
                .get(template_id.max(0) as usize)
                .copied()
                .unwrap_or(0);
            self.card_group_bits.push(bits);
        }
        // E5: keep the constituent-name index in sync for copies (only
        // when the load-time index exists; an unbuilt index stays unbuilt).
        if !self.name_to_ids.is_empty() {
            for part in card.name_key.split('&') {
                self.name_to_ids
                    .entry(String::from(part))
                    .or_default()
                    .push(copy_id);
            }
        }
        self.insert_card(copy_id, card);
        copy_id
    }

    /// Reclaim every per-copy card id handed out since `base`.
    ///
    /// Card ids are `i16`, so a caller that builds thousands of deck templates
    /// in one process (arena `--fuzz-decks`) runs out of ids long before it runs
    /// out of games. Games are played in bounded chunks; once a chunk's
    /// templates are no longer referenced, this returns the database to the
    /// exact state it had at `base` and the next chunk reuses those ids.
    /// Template ids `0..base` are never touched.
    pub fn truncate_copies(&mut self, base: i16) {
        if base >= self.next_id {
            return;
        }
        let keep = base.max(0).usize_count();
        self.cards.truncate(keep);
        self.card_flags.truncate(keep);
        self.card_group_bits.truncate(keep);
        self.auto_abilities.retain(|id, _| *id < base);
        self.trigger_indices.retain(|id, _| *id < base);
        self.discard_abilities.retain(|id, _| *id < base);
        self.suppress_cards.retain(|id| *id < base);
        self.baton_protections.retain(|id, _| *id < base);
        for ids in self.name_to_ids.values_mut() {
            ids.retain(|id| *id < base);
        }
        self.next_id = base;
    }

    pub fn load_or_create(mut cards: Vec<Card>) -> Self {
        let mut db = Self::new();

        // Sort by card_no for deterministic ID assignment across runs
        cards.sort_by(|a, b| a.card_no.cmp(&b.card_no));

        for card in cards {
            if !db.card_no_to_id.contains_key(card.card_no.as_ref()) {
                db.card_no_to_id
                    .insert(card.card_no.to_string(), db.next_id);
                db.next_id += 1;
            }
            let card_id = db.card_no_to_id[card.card_no.as_ref()];
            db.index_abilities(card_id, &card);
            db.index_card_types(card_id, &card);
            db.insert_card(card_id, card);
        }

        // Dense per-card canonical-group bitset (see
        // `ability::util::card_group_bits`). A second pass over the
        // just-assigned dense ids: each card's membership is a pure
        // function of its printed data, so it is computed once here and
        // `distinct_stage_groups` reads a byte per member instead of
        // re-running the `card_matches_group_str_card` match — string
        // normalization plus a `SetCardIdentity` ability walk — for
        // every (stage member, group) pair, once per main-phase
        // generation and once per activatable ability.
        let mut card_group_bits = Vec::with_capacity(db.next_id as usize);
        let mut baton_protections = HashMap::default();
        for id in 0..db.next_id {
            let Some(card) = db.get_card(id) else {
                card_group_bits.push(0);
                continue;
            };
            card_group_bits.push(crate::ability::util::card_group_bits(&db, card, id));
            // Same pass: the baton-touch restriction decode is also a pure
            // function of the card's printed abilities. Only cards that carry
            // one get an entry; the map is consulted per stage slot per
            // main-phase generation pass.
            let protection = crate::ability::util::BatonTouchProtection::of(card);
            if !protection.is_empty() {
                baton_protections.insert(id, protection);
            }
        }
        db.card_group_bits = card_group_bits;
        db.baton_protections = baton_protections;
        db.baton_scan_done = true;
        // E5: constituent-name index in the same settled-id pass.
        db.build_name_index();

        // R1-adjacent perf fix: pre-build the normalized lookup index once so
        // get_card_id's fallback is O(1) instead of an allocating scan over
        // every key on each miss.
        db.normalized_no_to_id = db
            .card_no_to_id
            .keys()
            .map(|k| {
                (
                    Self::normalize_card_no(k),
                    *db.card_no_to_id.get(k).unwrap(),
                )
            })
            .collect();

        db
    }

    pub fn get_card(&self, card_id: i16) -> Option<&Card> {
        if card_id < 0 {
            return None;
        }
        self.cards
            .get(card_id as usize)
            .and_then(|slot| slot.as_ref())
    }

    /// Insert `card` at `id` in the dense slot table, resizing to
    /// fit. Mirrors `HashMap::insert`: returns the card previously
    /// stored at `id`, if any. Ids are assigned densely from 0, so
    /// the common path is an append; the resize exists for the
    /// exception — a snapshot restore that hands back sparse ids.
    /// Negative ids are refused rather than silently aliasing
    /// slot 0 (no caller inserts one; `bot_arena`'s restore
    /// rejects them up front).
    pub fn insert_card(&mut self, id: i16, card: Card) -> Option<Card> {
        if id < 0 {
            return None;
        }
        let i = id as usize;
        if i >= self.cards.len() {
            self.cards.resize(i + 1, None);
        }
        self.cards[i].replace(card)
    }

    /// Iterate every stored card as `(id, &Card)`, in id order.
    /// The dense table's equivalent of the old `cards.iter()`.
    pub fn iter_cards(&self) -> impl Iterator<Item = (i16, &Card)> {
        self.cards
            .iter()
            .enumerate()
            .filter_map(|(i, slot)| slot.as_ref().map(|c| (i as i16, c)))
    }

    /// Look up a card by its printed number.
    ///
    /// Thin wrapper over [`Self::get_card_id`], which owns the resolution
    /// algorithm. This used to be a second, hand-maintained copy of the same
    /// five steps, and the two drifted: `get_card_id`'s "any rarity of this
    /// base" and "contains" fallbacks had been fixed to take the LOWEST matching
    /// key (HashMap iteration order is randomised per process, so first-match
    /// made the answer non-deterministic), while this copy still returned
    /// whichever key the HashMap happened to yield first. The same card_no could
    /// therefore resolve to different cards depending on which accessor was used
    /// or which run you were in. Delegating makes that divergence impossible.
    pub fn get_card_by_no(&self, card_no: &str) -> Option<&Card> {
        self.get_card_id(card_no).and_then(|id| self.get_card(id))
    }

    /// Parse card_no into (base, rarity) where base is everything before last dash.
    fn parse_base_and_rarity(s: &str) -> Option<(String, String)> {
        s.rfind('-').map(|idx| (s[..idx].to_string(), s[idx + 1..].to_string()))
    }

    /// Return equivalent rarities for fallback lookup.
    /// Order matters: prefer closer matches.
    fn equivalent_rarities(rarity: &str) -> Vec<String> {
        match rarity {
            // Parallel family (canonical: P＋)
            "P+" | "P＋" | "P2" => vec!["P＋".to_string()],
            // Rare family (canonical: R＋)
            "R+" | "R＋" | "R2" => vec!["R＋".to_string()],
            // Love/Launch family (canonical: L＋)
            "L+" | "L＋" | "L2" => vec!["L＋".to_string()],
            // Normal family (canonical: N＋)
            "N+" | "N＋" | "N2" => vec!["N＋".to_string()],
            // Promo family (canonical: PR＋)
            "PR+" | "PR＋" => vec!["PR＋".to_string()],
            // Others map to themselves (no equivalents)
            _ => vec![],
        }
    }

    pub fn get_card_id(&self, card_no: &str) -> Option<i16> {
        // 1. Exact match
        if let Some(&id) = self.card_no_to_id.get(card_no) {
            return Some(id);
        }
        // 2. Normalized (fullwidth→halfwidth, lowercase→uppercase)
        let normalized = Self::normalize_card_no(card_no);
        if let Some(&id) = self.normalized_no_to_id.get(&normalized) {
            return Some(id);
        }
        // 3. Parse base + requested rarity, try exact, then equivalents, then any
        if let Some((base, requested_rarity)) = Self::parse_base_and_rarity(&normalized) {
            let exact = format!("{}-{}", base, requested_rarity);
            if let Some(&id) = self.normalized_no_to_id.get(&exact) {
                return Some(id);
            }
            for eq in Self::equivalent_rarities(&requested_rarity) {
                let variant = format!("{}-{}", base, eq);
                if let Some(&id) = self.normalized_no_to_id.get(&variant) {
                    return Some(id);
                }
            }
            // "Any rarity of this base" fallback. The lowest key wins, NOT the
            // first one HashMap iteration happens to yield: HashMap order is
            // randomised per process, so taking the first match made
            // get_card_id non-deterministic — the same card_no could resolve to
            // a different print on different runs, and nothing in the engine or
            // the test suite may depend on which print that is.
            let prefix = format!("{}-", base);
            if let Some(id) = self
                .normalized_no_to_id
                .iter()
                .filter(|(k, _)| k.starts_with(&prefix))
                .min_by(|a, b| a.0.cmp(b.0))
                .map(|(_, &id)| id)
            {
                return Some(id);
            }
        }
        // 4. Strip trailing rarity suffixes and retry normalized (legacy)
        for stripped in Self::strip_rarity_suffixes(&normalized) {
            if let Some(&id) = self.normalized_no_to_id.get(&stripped) {
                return Some(id);
            }
        }
        // 5. Contains fallback (last resort). Same determinism rule as step 3:
        // lowest matching key, not the first HashMap iteration yields.
        let narrow = normalized.replace('+', "＋");
        self.card_no_to_id
            .iter()
            .filter(|(k, _)| k.contains(&normalized) || k.contains(&narrow))
            .min_by(|a, b| a.0.cmp(b.0))
            .map(|(_, &id)| id)
    }

    /// Normalize card_no for lookup: uppercase, fullwidth → halfwidth.
    /// Avoids allocation when input is already ASCII uppercase with no
    /// fullwidth characters (the common case after initial load).
    pub fn normalize_card_no(card_no: &str) -> String {
        let mut result = String::with_capacity(card_no.len());
        let mut changed = false;
        for ch in card_no.chars() {
            match ch {
                'a'..='z' => {
                    result.push(ch.to_ascii_uppercase());
                    changed = true;
                }
                'ａ'..='ｚ' => {
                    // Fullwidth lowercase → ASCII uppercase: the offset from
                    // 'ａ' maps 1:1 onto 'A'..'Z'.
                    let upper = u32::from(ch) - u32::from('ａ') + u32::from('A');
                    // 'ａ'..='ｚ' maps 1:1 onto 'A'..='Z', so `upper` is always
                    // a valid scalar value; the fallback is unreachable.
                    result.push(char::from_u32(upper).unwrap_or('?'));
                    changed = true;
                }
                '０'..='９' => {
                    let digit = u32::from(ch) - u32::from('０') + u32::from('0');
                    result.push(char::from_u32(digit).unwrap_or('?'));
                    changed = true;
                }
                'ー' => {
                    // Prolonged sound mark, used as a hyphen in some card
                    // numbers (nitro_shared's normalizer already folds it).
                    result.push('-');
                    changed = true;
                }
                '＋' => {
                    result.push('+');
                    changed = true;
                }
                '！' => {
                    result.push('!');
                    changed = true;
                }
                '－' => {
                    result.push('-');
                    changed = true;
                }
                '＊' => {
                    result.push('*');
                    changed = true;
                }
                '＃' => {
                    result.push('#');
                    changed = true;
                }
                _ => result.push(ch),
            }
        }
        if !changed {
            card_no.to_string()
        } else {
            result
        }
    }

    /// Strip trailing rarity suffixes for fallback lookup.
/// Uses parse_base_and_rarity to extract base card number.
    fn strip_rarity_suffixes(s: &str) -> Vec<String> {
        if let Some((base, _)) = Self::parse_base_and_rarity(s) {
            vec![base]
        } else {
            vec![s.to_string()]
        }
    }

    /// Canonical comparison form of a card name: no whitespace, ASCII `&` only.
    ///
    /// This is the Rust twin of `name_key()` in `cards/scrape_expansion.py` and
    /// `needle_key()` in `cards/ability_extraction/parser_utils.py`. It is used
    /// where a key has to be derived at runtime: the embedded compact blob has
    /// no `name_key` column (`core/card_binary.rs`), and a hand-added JSON card
    /// may omit one (`Card::deserialize`). Both must produce the same key as the
    /// precomputed corpus, or a DUO card such as `PL!SP-pb2-000-DUO` stays one
    /// unsplittable part and name filters cannot see its constituent characters.
    ///
    /// Always returns an owned `String`: both callers store it in an `ArcStr`.
    pub fn normalize_name(name: &str) -> String {
        if !name.chars().any(|c| c.is_whitespace() || c == '＆') {
            return name.to_string();
        }
        name.chars()
            .filter(|c| !c.is_whitespace())
            .map(|c| if c == '＆' { '&' } else { c })
            .collect()
    }

    /// Borrowed parts of a card's name, **without** the per-call `Vec`.
    ///
    /// `get_card_names` collects these into a `Vec<&str>`; that allocation is
    /// wasted for callers that only iterate, and condition evaluation reaches
    /// this per candidate card. `split('&')` is a zero-cost iterator over
    /// `name_key` (already whitespace-free with `＆` folded, see
    /// `get_card_names`), so this is the hot-path form. A missing card yields
    /// no parts, matching the empty `Vec` the collecting form returns.
    #[inline]
    pub fn card_name_parts(&self, card_id: i16) -> impl Iterator<Item = &str> {
        self.get_card(card_id)
            .map(|card| card.name_key.split('&'))
            .into_iter()
            .flatten()
    }

    /// Get all names from a multi-name card (e.g., "A&B&C" -> ["A", "B", "C"])
    /// Used for multi-name card handling (Q65, Q69, Q81)
    ///
    /// Borrows the parts instead of cloning them into owned `String`s.
    /// `name_key` lives in the `CardDatabase`, which outlives every
    /// caller, so the split is a pure borrow: the old owned return was
    /// one `Vec` plus one `String` per name part at every one of the
    /// ~12 call sites, several of which run per candidate card during
    /// condition evaluation. Callers that must own the strings (the
    /// `CardFilter` boundary, whose field type is shared with the
    /// effect's printed `card_names`) map `String::from` at their site.
    pub fn get_card_names(&self, card_id: i16) -> Vec<&str> {
        // `name_key` is already whitespace-free and has '＆' folded to '&'
        // (cards/scrape_expansion.py), so this is a plain split. It used to be
        // `normalize_name(name).replace('＆', "&").split('&')` — four heap
        // allocations, the last two unconditional no-ops for 2610 of the
        // 2639 cards, measured at 2.99us/call on multi-name cards in a debug
        // build and reached during ability-condition evaluation.
        self.card_name_parts(card_id).collect()
    }
}

#[cfg(feature = "serde_support")]
impl<'de> Deserialize<'de> for Card {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Debug, Clone)]
        #[cfg_attr(feature = "serde_support", derive(Deserialize))]
        struct CardHelper {
            pub card_no: String,
            #[cfg(not(feature = "compact_cards"))]
            pub img: Option<ArcStr>,
            pub name: String,
            #[cfg_attr(feature = "serde_support", serde(default))]
            pub name_key: Option<String>,
            #[cfg(not(feature = "compact_cards"))]
            #[cfg_attr(feature = "serde_support", serde(default))]
            pub product: String,
            #[cfg_attr(feature = "serde_support", serde(rename = "type"))]
            pub card_type: CardType,
            #[cfg_attr(feature = "serde_support", serde(default))]
            pub series: String,
            pub unit: Option<ArcStr>,
            pub cost: Option<u8>,
            pub base_heart: Option<BaseHeart>,
            pub blade_heart: Option<BladeHeart>,
            #[cfg_attr(feature = "serde_support", serde(default = "default_blade"))]
            pub blade: u8,
            #[cfg(not(feature = "compact_cards"))]
            #[cfg_attr(feature = "serde_support", serde(default))]
            pub rare: String,
            #[cfg(not(feature = "compact_cards"))]
            #[cfg_attr(feature = "serde_support", serde(default))]
            pub ability: String,
            #[cfg(not(feature = "compact_cards"))]
            #[cfg_attr(feature = "serde_support", serde(default))]
            pub faq: Vec<FAQEntry>,
            pub score: Option<u8>,
            pub need_heart: Option<BaseHeart>,
            pub special_heart: Option<SpecialHeart>,
        }

        let helper = CardHelper::deserialize(deserializer)?;
        let group = map_series_to_group(&helper.series);

        // Computed BEFORE the struct literal because `name:` moves
        // `helper.name`. A card added by hand may lack the key, so derive it
        // rather than leaving every name comparison silently failing to match.
        let name_key = ArcStr::from(
            helper
                .name_key
                .filter(|k| !k.is_empty())
                .unwrap_or_else(|| CardDatabase::normalize_name(&helper.name))
                .as_str(),
        );

        Ok(Card {
            card_no: ArcStr::from(helper.card_no),
            #[cfg(not(feature = "compact_cards"))]
            img: helper.img,
            name: ArcStr::from(helper.name),
            name_key,
            #[cfg(not(feature = "compact_cards"))]
            product: helper.product.into(),
            card_type: helper.card_type,
            series: helper.series.into(),
            group,
            unit: helper.unit,
            cost: helper.cost,
            base_heart: helper.base_heart,
            blade_heart: helper.blade_heart,
            blade: helper.blade,
            #[cfg(not(feature = "compact_cards"))]
            rare: helper.rare.into(),
            #[cfg(not(feature = "compact_cards"))]
            ability: helper.ability.into(),
            #[cfg(not(feature = "compact_cards"))]
            faq: helper.faq,
            score: helper.score,
            need_heart: helper.need_heart,
            special_heart: helper.special_heart,
            abilities: Vec::new(),
        })
    }
}

impl Default for CardDatabase {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "serde_support")]
fn map_series_to_group(series: &str) -> Box<str> {
    match series {
        "ラブライブ！" => "μ's".into(),
        "ラブライブ！サンシャイン!!" => "Aqours".into(),
        "ラブライブ！虹ヶ咲学園スクールアイドル同好会" => "虹ヶ咲".into(),
        "ラブライブ！スーパースター!!" => "Liella!".into(),
        "蓮ノ空女学院スクールアイドルクラブ" | "ラブライブ！蓮ノ空女学院スクールアイドルクラブ" => {
            "蓮ノ空".into()
        }
        _ => Box::from(""),
    }
}

#[cfg(feature = "serde_support")]
fn default_blade() -> u8 {
    0
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct SpecialHeart {
    #[cfg_attr(feature = "serde_support", serde(flatten))]
    pub hearts: HeartMap,
}


#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct FAQEntry {
    pub title: String,
    pub question: String,
    pub answer: String,
    pub relation: Vec<CardRelation>,
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct CardRelation {
    pub card_no: String,
    pub name: String,
}

impl Card {
    /// Card identity without the rarity/printing suffix: sibling printings of
    /// one card number (`LL-E-002` / `LL-E-002-PR` / `LL-E-002-SD`) are ONE
    /// card for deck construction, so the ≤4 copy limit counts them together.
    pub fn base_card_no(&self) -> String {
        CardDatabase::parse_base_and_rarity(self.card_no.as_ref())
            .map(|(base, _)| base)
            .unwrap_or_else(|| self.card_no.to_string())
    }

    pub fn is_member(&self) -> bool {
        matches!(self.card_type, CardType::Member)
    }

    pub fn is_live(&self) -> bool {
        matches!(self.card_type, CardType::Live)
    }

    pub fn is_energy(&self) -> bool {
        matches!(self.card_type, CardType::Energy)
    }

    /// Iterate abilities, decoding each from bytecode on demand.
    /// Each call to the iterator decodes one ability. The returned `Arc`s
    /// are dropped when the iterator or their binding goes out of scope.
    pub fn resolved_abilities(&self) -> impl Iterator<Item = crate::Arc<Ability>> + '_ {
        self.abilities.iter().map(|ar| ar.resolve())
    }

    /// Raw ability text for frontend display. Returns `""` when compact_cards
    /// feature is enabled (the text is stripped from the struct).
    pub fn ability_text(&self) -> &str {
        #[cfg(not(feature = "compact_cards"))]
        {
            &self.ability
        }
        #[cfg(feature = "compact_cards")]
        {
            ""
        }
    }

    /// Total hearts this card has (printed hearts for member cards).
    ///
    /// Returns base_heart (printed hearts) for member cards, falling back to
    /// need_heart (live-card cost hearts) for live cards.
    ///
    /// Per QA Q149 (qa_data.json:1957-1958): when conditions check "ハートの総数",
    /// they count "メンバーが持つ基本ハート" (members' basic hearts), which is
    /// base_heart.  Per Q172 (lines 1405-1406): ability-granted hearts ARE
    /// included but blade hearts from yell are NOT ("基本ハートとエールで獲得した
    /// ブレードハート").  Note: this method returns only the printed value and
    /// does NOT include runtime heart_modifiers from GameModifiers.
    /// Rules 9.9.1.4→9.9.1.5 (ver.1.09 rules.txt) defines the application order:
    /// printed base → set-to-value → add/subtract.
    pub fn total_hearts(&self) -> u8 {
        if let Some(ref base_heart) = self.base_heart {
            base_heart.hearts.values_sum()
        } else if let Some(ref need_heart) = self.need_heart {
            need_heart.hearts.values_sum()
        } else {
            0
        }
    }

    pub fn has_blade_heart(&self) -> bool {
        self.blade_heart.is_some()
            || self
                .special_heart
                .as_ref()
                .is_some_and(|sh| !sh.hearts.is_empty())
    }

    pub fn has_blade_heart_strict(&self) -> bool {
        self.blade_heart.is_some()
    }

    pub fn has_score_icon(&self) -> bool {
        self.special_heart
            .as_ref()
            .is_some_and(|sh| sh.hearts.contains_key(&HeartColor::Score))
    }

    pub fn has_all_blade(&self) -> bool {
        self.blade_heart
            .as_ref()
            .is_some_and(|bh| bh.hearts.contains_key(&HeartColor::BAll))
    }

    /// The ドロー icon, on `special_heart` — the same field as スコア, and a
    /// different one from 全ブレード。
    pub fn has_draw_icon(&self) -> bool {
        self.special_heart
            .as_ref()
            .is_some_and(|sh| sh.hearts.contains_key(&HeartColor::Draw))
    }

    /// 「[無2]を持つ」 — a COLOURLESS blade heart (`b_heart07`, which encodes as
    /// `HeartColor::Heart00`, the colour index 0 bucket).
    ///
    /// The printed count is not available: `scrape_expansion.parse_blade_heart`
    /// collapses 「無N」 to a single icon (`{"b_heart07": 1}`) for every N, so this
    /// answers "has one", never "has exactly two". PL!S-cl1-010-CL's third pick is
    /// the only clause that reads it.
    pub fn has_colourless_blade_heart(&self) -> bool {
        self.blade_heart
            .as_ref()
            .is_some_and(|bh| bh.hearts.contains_key(&HeartColor::Heart00))
    }

    pub fn get_score(&self) -> u8 {
        self.score.unwrap_or(0)
    }
}

pub fn check_heart_requirement(need: &BaseHeart, provided: &BaseHeart) -> bool {
    if need.hearts.is_empty() {
        return true;
    }
    let total_provided: u8 = provided.hearts.values_sum();
    let total_required: u8 = need.hearts.values_sum();
    if total_provided < total_required {
        return false;
    }
    let wildcard_00 = provided
        .hearts
        .get(&HeartColor::Heart00)
        .copied()
        .unwrap_or(0);
    let wildcard_all = provided.hearts.get(&HeartColor::All).copied().unwrap_or(0);
    let mut wildcard_remaining = (wildcard_00 + wildcard_all) as i32;
    let mut remaining = provided.hearts.clone();
    for &(color, needed_amount) in &need.hearts {
        if color == HeartColor::Heart00 {
            continue;
        }
        let provided_val = remaining.get(&color).copied().unwrap_or(0) as i32;
        if provided_val + wildcard_remaining < needed_amount as i32 {
            return false;
        }
        let shortfall = (needed_amount as i32 - provided_val).max(0);
        wildcard_remaining -= shortfall;
        let consumed = needed_amount.min(remaining.get(&color).copied().unwrap_or(0));
        if let Some(rem) = remaining.get_mut(&color) {
            *rem -= consumed;
        }
    }
    if let Some(heart00_needed) = need.hearts.get(&HeartColor::Heart00).copied() {
        let leftover_sum: i32 = remaining
            .iter()
            .filter(|&(c, _)| c != &HeartColor::Heart00 && c != &HeartColor::All)
            .map(|(_, v)| *v as i32)
            .sum();
        if leftover_sum + wildcard_remaining.max(0) < heart00_needed as i32 {
            return false;
        }
    }
    true
}

