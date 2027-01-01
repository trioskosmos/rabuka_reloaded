use crate::card::{BladeColor, HeartColor};
use crate::types::AbilityApplication;
use crate::HashMap;
#[cfg(feature = "no_std")]
use alloc::{string::String, vec::Vec};
use smallvec::SmallVec;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum CardOrientation {
    Active,
    Wait,
}

impl CardOrientation {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Active => "active",
            Self::Wait => "wait",
        }
    }
}

impl core::fmt::Display for CardOrientation {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One stat's pending modification, as a base override plus stacked deltas.
///
/// **Width rule for this type: both fields are `i16`, and the whole crate
/// keeps modifiers at that width.** A modifier is a delta on a printed stat
/// (a `u8` blade / cost / score / heart requirement), so it is inherently a
/// small signed number. It is NOT an accumulated total and must not be widened
/// to `i32` while passing around — widen at the point of accumulation with
/// `i32::from(..)` or `CountCast` instead.
///
/// `i16` is also the right *storage* width: narrowing `set` to `i8` saves zero
/// bytes, because Rust pads the struct to the alignment of the widest field —
/// `i16`+`i8` and `i16`+`i16` are both 4 bytes. Only `i8`+`i8` would halve it,
/// and `additive` cannot safely be an `i8`: it is `saturating_add`-accumulated
/// across every card and ability in a game, and a wrapping `i8` would turn a
/// wide stack into a sign flip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct ModifierEntry {
    /// Accumulated via repeated `add_*` / `+=` calls.
    pub additive: i16,
    /// Set via `set_*` calls (absolute override).
    pub set: i16,
}

/// Typed constant modifier (§5.3): the single `Add` / `Set` vocabulary used by
/// the 常時 derivation pass for every stat channel. `ModifierEntry` is the
/// 4-byte journaled storage form; `Modifier` is the value the derivation
/// produces before committing it into a channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modifier {
    /// Additive delta stacked on top of the printed/current value.
    Add(i16),
    /// Absolute override replacing the printed value (`set` channel).
    Set(i16),
}

impl From<Modifier> for ModifierEntry {
    #[inline]
    fn from(m: Modifier) -> Self {
        match m {
            Modifier::Add(delta) => Self { additive: delta, set: 0 },
            Modifier::Set(value) => Self { additive: 0, set: value },
        }
    }
}

impl Modifier {
    /// Apply this modifier to a printed `u8` stat, independent of storage.
    #[inline]
    pub fn apply_to(self, printed: u8) -> u8 {
        ModifierEntry::from(self).apply_to(printed)
    }
}

/// Stat channel addressed by the constant-modifier derivation pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatChannel {
    Blade,
    Score,
    Cost,
}

// Makes the width decision above enforceable rather than advisory. The
// `i16`+`i16` layout is 4 bytes; widening either field to `i32` would make it
// 8 and pay a rehash of every modifier map. If this stops compiling, fix the
// layout, do not delete the assert.
const _: () = assert!(core::mem::size_of::<ModifierEntry>() == 4);

impl core::fmt::Display for ModifierEntry {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}", self.total())
    }
}

/// Apply a card's need-heart modifiers to its per-colour requirement table.
///
/// This is the single definition of that rule, shared by the live-success
/// heart check (`game_state::should_trigger_live_success`) and the live-log
/// needs (`turn::live::build_card_needs`).
///
/// Two details carry the meaning (Q115/Q127), and both are easy to lose:
///
///   - Order: set-to-X applies FIRST, then additive stacks on top. The other
///     order makes 「必要ハートを2以下にする」 followed by 「-1」 come out as 2
///     instead of 1.
///   - The set applies PER COLOUR, not to the whole table. A set modifier on
///     one colour must leave the other colours' requirements alone, which is
///     exactly what replacing the whole table would do.
///
/// `need` is indexed by `HeartColor::index()`. An out-of-range colour is
/// ignored rather than wrapping, so a malformed modifier cannot corrupt an
/// unrelated colour.
pub fn apply_need_heart_modifiers(
    need: &mut [u8; 8],
    color_mods: &HashMap<crate::card::HeartColor, ModifierEntry>,
) {
    // `HeartColor::index()` is NOT injective. `heart_color_table!` in
    // `core/card.rs` maps `Heart00`, `BAll`, `Draw` and `Score` all to index 0,
    // and `All` to 7 — eleven variants, eight buckets. Two distinct keys can
    // therefore write the SAME slot, and `set` being last-write-wins, the
    // survivor would depend on `HashMap` iteration order unless walked
    // deterministically: visit buckets in index order, and within a bucket
    // sort by `as_str()` (the card data's own name for the colour, stable
    // across builds).
    //
    // Out-of-range colours are ignored rather than wrapping.
    let mut by_index: [Vec<(&crate::card::HeartColor, &ModifierEntry)>; 8] = Default::default();
    for (color, me) in color_mods {
        if let Some(bucket) = by_index.get_mut(color.index()) {
            bucket.push((color, me));
        }
    }
    for bucket in by_index.iter_mut() {
        bucket.sort_by_key(|(color, _)| color.as_str());
    }

    // Order: set-to-X first, then additive on top (Q115/Q127). The two passes
    // stay separate — that is the rule, not an implementation detail.
    for (idx, bucket) in by_index.iter().enumerate() {
        for (_, me) in bucket {
            if me.set != 0 {
                if let Some(slot) = need.get_mut(idx) {
                    *slot = crate::constants::saturate_u8(i32::from(me.set));
                }
            }
        }
    }
    for (idx, bucket) in by_index.iter().enumerate() {
        for (_, me) in bucket {
            if me.additive != 0 {
                if let Some(slot) = need.get_mut(idx) {
                    *slot = crate::constants::saturate_u8(i32::from(*slot) + i32::from(me.additive));
                }
            }
        }
    }
}

impl ModifierEntry {
    /// `set` (absolute override) as the base, with `additive` deltas stacked
    /// on top — the one definition of what a modifier entry means.
    ///
    /// Stays in the storage width: callers add a `u8` printed stat and widen
    /// once into `saturate_u8`.
    ///
    /// `saturating_add` rather than `+`: the two fields are independently
    /// `saturating_add`-accumulated, so their sum is not provably in `i16`.
    /// A wrapping sum would silently turn a large positive modifier into a
    /// negative one and invert a comparison; saturating keeps the direction
    /// of the overflow. Unreachable in play (modifiers are single-digit card
    /// deltas), but the type says it cannot happen, so it must not wrap.
    #[inline]
    pub fn total(&self) -> i16 {
        self.set.saturating_add(self.additive)
    }

    /// Clear the absolute-override channel and report whether the whole entry
    /// is now empty (`additive == 0 && set == 0`), so the owning map can drop
    /// it. Shared by blade/score/cost expiry paths so the `set` channel has one
    /// definition of "expired".
    #[inline]
    pub fn clear_set(&mut self) -> bool {
        self.set = 0;
        self.additive == 0
    }

    /// Apply this modifier to a printed `u8` stat: a non-zero `set` replaces
    /// the printed value, `additive` stacks on top, result saturated to `u8`.
    /// One definition of layering shared by blade/score/effective-stat callers.
    #[inline]
    pub fn apply_to(&self, printed: u8) -> u8 {
        if self.set != 0 {
            crate::constants::overridden_stat(self.set, self.additive)
        } else {
            crate::constants::effective_stat(printed, self.additive)
        }
    }

    /// Signed variant of [`Self::apply_to`] for comparisons where a negative
    /// effective value must survive without flooring at zero.
    #[inline]
    pub fn apply_to_signed(&self, printed: u8) -> i32 {
        if self.set != 0 {
            i32::from(self.set) + i32::from(self.additive)
        } else {
            i32::from(printed) + i32::from(self.additive)
        }
    }
}

/// Per-source attribution record for a persistent bonus on a card.
/// Populated wherever a modifier is (re)applied with its origin known:
/// recalculate_constants, success-zone evaluation, gained abilities.
/// Consumed by game_state_to_display → effect_attribution so the UI can
/// show WHERE each bonus on a card comes from.
#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct BonusSource {
    pub source_card_id: i16,
    pub ability_text: String,
    pub target_card_id: i16,
    /// `i16`, the modifier width: a projected modifier, the same quantity
    /// `ModifierEntry` stores, not a computed score.
    pub amount: i16,
    /// Heart color string ("heart01", "all", …) for heart/need-heart bonuses.
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub color: Option<String>,
    /// Bonus category: "blade" | "heart" | "score" | "cost" | "need_heart" |
    /// "gained_ability". Lets the frontend pick the matching texticon badge.
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub kind: String,
}

impl BonusSource {
    /// Construct a provenance record for one bonus contribution. `kind` is the
    /// texticon category: "blade" | "heart" | "score" | "cost" | "need_heart" |
    /// "gained_ability".
    pub fn new(
        source_card_id: i16,
        ability_text: String,
        target_card_id: i16,
        amount: i16,
        color: Option<String>,
        kind: impl Into<String>,
    ) -> Self {
        Self {
            source_card_id,
            ability_text,
            target_card_id,
            amount,
            color,
            kind: kind.into(),
        }
    }
}

/// A baton-touch discount bonus granted by a constant ability.
///
/// 南ことり `PL!-bp8-003` prints 「ウェイト状態のこのメンバーが『μ's』のメンバーと
/// バトンタッチするときに減る値は、このメンバーのコストに1足した値に等しくなる」.
/// The bonus applies to the DISCOUNT VALUE only — it is not the member's cost, and
/// it only applies when the arriving member belongs to `groups`.
///
/// Keeping it in its own map makes the scope structural: it must never make
/// `effective_cost` (or any 「コストN以下」 / 「コストがそれぞれ異なる」 condition)
/// see the member as cost+1.
#[derive(Debug, Clone, Default)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct BatonDiscountGrant {
    /// Added to the replaced member's cost when pricing a baton touch.
    pub bonus: i16,
    /// Groups the ARRIVING member must belong to for the bonus to apply.
    /// Empty means "any arriver".
    pub groups: Vec<String>,
}

/// One standing heart-colour conversion (Q353). `per_source` tracks, per
/// source colour, the constant heart bonus recorded at conversion time and
/// how much of any later INCREASE has already been shifted to `dest`.
#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct HeartRecolourConversion {
    pub card_id: i16,
    pub dest: HeartColor,
    pub per_source: Vec<(HeartColor, i16, i16)>,
}

/// Holds all modifier data for GameState.
#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct GameModifiers {
    pub blade_modifiers: HashMap<i16, ModifierEntry>,
    pub blade_type_modifiers: HashMap<i16, BladeColor>,
    pub heart_modifiers: HashMap<i16, HashMap<HeartColor, ModifierEntry>>,
    pub heart_override: HashMap<i16, (HeartColor, u8)>,
    pub orientation_modifiers: HashMap<i16, CardOrientation>,
    pub cost_modifiers: HashMap<i16, ModifierEntry>,
    pub score_modifiers: HashMap<i16, ModifierEntry>,
    pub need_heart_modifiers: HashMap<i16, HashMap<HeartColor, ModifierEntry>>,
    pub constant_blade_bonuses: HashMap<i16, i16>,
    /// Set-override blade counts ("ブレードの数はNつになる") from constant
    /// abilities. Kept separate from `constant_blade_bonuses` so expiry clears
    /// only the `set` channel of `blade_modifiers`, leaving additive bonuses
    /// untouched — no additive-delta approximation of "set to N".
    pub constant_blade_set_bonuses: HashMap<i16, i16>,
    pub constant_cost_bonuses: HashMap<i16, i16>,
    /// Set-override cost bonuses ("コストはNになる") from constant abilities.
    pub constant_cost_set_bonuses: HashMap<i16, i16>,
    /// Baton-touch-only discount bonuses (Q326 南ことり). Deliberately NOT part
    /// of `constant_cost_bonuses`: these change the discount value, not the cost.
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub constant_baton_discount_grants: HashMap<i16, BatonDiscountGrant>,
    pub constant_score_bonuses: HashMap<i16, i16>,
    pub constant_heart_bonuses: HashMap<i16, HashMap<String, i16>>,
    /// Track need_heart modifiers applied by constant ModifyRequiredHeartsGlobal effects.
    /// Key: (target_card_id, heart_color_str) → total delta applied.
    pub constant_global_need_heart: Vec<(i16, String, i16)>,
    /// ver.1.09 / PL!-bp8-001-P: need_heart modifiers applied by a 常時
    /// `modify_required_hearts` printed on a STAGE card and targeting live
    /// cards in the live zone (the non-`Global`, non-success-zone form).
    /// Same (target_card_id, heart_color_str, delta) shape as
    /// `constant_global_need_heart`, kept separate so the two passes cannot
    /// subtract each other's deltas.
    pub constant_stage_need_heart: Vec<(i16, String, i16)>,
    /// Per-player global constant score bonus from GainAbility (modify_score) effects.
    /// Accumulated in recalculate_constants, added directly to each player's total live score.
    pub p1_constant_total_score_bonus: i16,
    pub p2_constant_total_score_bonus: i16,
    /// Portion of `p*_constant_total_score_bonus` added by the success-zone
    /// constant pass. Remembered so the next pass subtracts exactly what it
    /// added before re-applying (clear-then-reapply, the same ownership the
    /// per-card success-zone channels have); without it every pass stacked
    /// another copy of the same 「ライブの合計スコアを＋１」 bonus.
    pub p1_success_zone_total_score_bonus: i16,
    pub p2_success_zone_total_score_bonus: i16,
    /// ver.1.09 PL!-bp8-013-N: while the owner's success live card zone has
    /// cards, whenever the owner's card effects reference the total score of
    /// live cards in that zone, the referenced total is +2. Indexed [0]=P1,
    /// [1]=P2; consumed by the score-total reference sites
    /// (`count_for_player_target`'s score branch, per-unit score sums) — NOT by
    /// the current live's own score computation, which reads
    /// `p*_constant_total_score_bonus` and is a different reference.
    pub p1_success_zone_score_ref_bonus: i16,
    pub p2_success_zone_score_ref_bonus: i16,
    /// ver.1.09 PL!-bp8-023-L (Snow halation): a ライブ開始時 grant active until
    /// live end — 「ライブ終了時まで、エールによって公開される自分のコスト4以下の
    /// ブレードハートを持たないメンバーカードはb_heart08を持つ」. Indexed
    /// [0]=P1, [1]=P2. Set by `execute_grant_blade_heart`, cleared by the
    /// `grant_blade_heart` expiry arm; read by `process_yell_zone_cards` (adds
    /// the orange blade heart to the heart pools) and by the
    /// `has_orange_blade_heart` condition predicate (counts the +2 batch).
    pub orange_blade_grant: [bool; 2],
    /// Source info for constant score bonuses: (card_id, ability_text, value)
    /// Populated by recalculate_constants for display in breakdown.scores.
    pub constant_score_sources: Vec<(i16, String, i16)>,
    /// Per-source attribution for constant (常時) bonuses, rebuilt on every
    /// recalculate_constants pass. Keyed lists hold one entry per (source
    /// ability, target) pair so the UI can attribute each bonus.
    pub constant_blade_sources: Vec<BonusSource>,
    pub constant_heart_sources: Vec<BonusSource>,
    pub constant_cost_sources: Vec<BonusSource>,
    pub constant_need_heart_sources: Vec<BonusSource>,
    /// Attribution for `constant_stage_need_heart`, rebuilt on every pass.
    pub constant_stage_need_heart_sources: Vec<BonusSource>,
    /// Per-source attribution for success-zone constant bonuses, rebuilt on
    /// every evaluate_success_zone_constant_modifiers pass.
    pub success_zone_blade_sources: Vec<BonusSource>,
    pub success_zone_heart_sources: Vec<BonusSource>,
    pub success_zone_score_sources: Vec<BonusSource>,
    pub heart_color_multiplier: HashMap<i16, HeartColor>,
    /// Copy another card's original hearts onto a member. Key: target member
    /// card_id, value: source card_id whose hearts are copied (e.g. "このメンバーが
    /// 元々持つハートは、下に置いたメンバーカードが持つハートと同じになる").
    pub heart_copy: HashMap<i16, i16>,
    /// Number of cards moved from hand to discard by the most recent cost payment.
    pub last_cost_discard_count: u8,
    /// Card IDs moved from hand to discard by the most recent cost payment.
    pub last_cost_moved_card_ids: SmallVec<[i16; 4]>,
    /// Dedupe keys for opponent-cause watchers (「対戦相手のカードの効果でも
    /// 発動する。」). Keys fold in the movement_event_counter, so they are
    /// PER-MOVE: the same watcher arms again on every DISTINCT move. Cleared
    /// with the movement tracking at turn end.
    pub opp_cause_fired_keys: SmallVec<[u64; 4]>,
    /// Number of energy cards paid by the most recent cost payment.
    pub last_cost_energy_count: u8,
    /// Stage member(s) that hosted cards moved out from under them by the most
    /// recent under_member selection (「そうした場合、そのメンバーは…」 — the gain
    /// that follows targets THIS member, not every stage member matching the
    /// card_type filter). Accumulates across any_number re-prompts; cleared by
    /// `clear_effect_tracking`.
    pub last_under_move_host_ids: SmallVec<[i16; 4]>,
    /// Per-card delayed "cannot activate" flags. Card_id → remaining turns of
    /// activation block. Decremented each Active phase; member stays wait while >0.
    pub delayed_cannot_active: HashMap<i16, u8>,
    /// The surplus heart count just before it was zeroed by gain_resource(surplus_heart).
    /// Used by `delta: true` conditions on subsequent steps.
    pub last_surplus_loss_count: u8,
    /// Hearts that CHANGED colour in the most recent `transform_heart_colors`
    /// (Solitude Rain: 「これにより5つ以上のハートがheart06になった場合」).
    /// The follow-up condition reads this, not the total heart06 on stage.
    pub last_recolour_changed_count: u8,
    /// The member whose hearts were recoloured by that action (-1 = none).
    pub last_recolour_target_card: i16,
    /// Standing heart-colour conversions (Q353, Solitude Rain): after the
    /// snapshot recolour, source-colour hearts the member CONTINUOUSLY has
    /// via constant abilities convert too — including increases from energy
    /// moving under her after the recolour resolved. One-shot gained hearts
    /// are NOT shifted (Q333: they keep their own colour); only the
    /// constant-bonus delta above each entry's snapshot is moved, in the
    /// constant-heart apply step of `recalculate_constants`.
    pub heart_recolour_conversions: Vec<HeartRecolourConversion>,
    /// Blade bonuses contributed by constant abilities on success zone cards.
    /// Key: target member card_id, value: total blade amount from success zone.
    pub success_zone_blade_bonuses: HashMap<i16, i16>,
    /// Heart bonuses contributed by constant abilities on success zone cards.
    /// Key: target member card_id → {heart_color_str → amount}.
    pub success_zone_heart_bonuses: HashMap<i16, HashMap<String, i16>>,
    /// Score bonuses contributed by constant abilities on success zone cards.
    /// Key: target live card card_id, value: total score amount from success zone.
    pub success_zone_score_bonuses: HashMap<i16, i16>,
}

impl Default for GameModifiers {
    fn default() -> Self {
        Self::new()
    }
}

/// Per-op inverse journal for one GameModifiers branch:
/// installed by `begin_op_journal` on the fast-loop journaled path.
/// Map writes are captured copy-on-write on first touch per
/// (map, key); Vec/scalar fields are begin-snapshotted (they are
/// rebuilt wholesale by recalculate_constants, so per-key capture
/// does not apply). Rollback replays captured prev-values and
/// restores vecs/scalars; captures then reset for sibling branches.
pub(crate) struct ModsOpJournal {
    target: usize,
    captured: crate::HashSet<(u8, i64)>,
    backups: Vec<(u8, i64, ModPrev)>,
    vecs: ModsVecSnapshot,
    scalars: ModsScalars,
    /// Begin-snapshots of the wholesale-replaced constant maps
    /// (recalculate_constants mem::takes + reassigns these whole —
    /// per-key capture cannot see them): restored wholesale
    /// at rollback, after per-key backups.
    wholesale: ModsWholesaleSnapshot,
}

#[derive(Clone)]
struct ModsWholesaleSnapshot {
    constant_blade_bonuses: HashMap<i16, i16>,
    constant_blade_set_bonuses: HashMap<i16, i16>,
    constant_cost_bonuses: HashMap<i16, i16>,
    constant_cost_set_bonuses: HashMap<i16, i16>,
    constant_baton_discount_grants: HashMap<i16, BatonDiscountGrant>,
    constant_score_bonuses: HashMap<i16, i16>,
    constant_heart_bonuses: HashMap<i16, HashMap<String, i16>>,
    success_zone_blade_bonuses: HashMap<i16, i16>,
    success_zone_heart_bonuses: HashMap<i16, HashMap<String, i16>>,
    success_zone_score_bonuses: HashMap<i16, i16>,
}

#[derive(Clone)]
pub(crate) enum ModPrev {
    ModEntry(Option<ModifierEntry>),
    BladeColor(Option<BladeColor>),
    HeartMap(Option<HashMap<HeartColor, ModifierEntry>>),
    HeartOverride(Option<(HeartColor, u8)>),
    Orient(Option<CardOrientation>),
    I16(Option<i16>),
    Grant(Option<BatonDiscountGrant>),
    StrMap(Option<HashMap<String, i16>>),
    U8(Option<u8>),
    Color(Option<HeartColor>),
}

#[derive(Clone)]
struct ModsVecSnapshot {
    constant_global_need_heart: Vec<(i16, String, i16)>,
    constant_stage_need_heart: Vec<(i16, String, i16)>,
    constant_score_sources: Vec<(i16, String, i16)>,
    constant_blade_sources: Vec<BonusSource>,
    constant_heart_sources: Vec<BonusSource>,
    constant_cost_sources: Vec<BonusSource>,
    constant_need_heart_sources: Vec<BonusSource>,
    constant_stage_need_heart_sources: Vec<BonusSource>,
    success_zone_blade_sources: Vec<BonusSource>,
    success_zone_heart_sources: Vec<BonusSource>,
    success_zone_score_sources: Vec<BonusSource>,
    heart_recolour_conversions: Vec<HeartRecolourConversion>,
    last_cost_moved_card_ids: SmallVec<[i16; 4]>,
    opp_cause_fired_keys: SmallVec<[u64; 4]>,
    last_under_move_host_ids: SmallVec<[i16; 4]>,
}

#[derive(Clone, Copy)]
struct ModsScalars {
    p1_constant_total_score_bonus: i16,
    p2_constant_total_score_bonus: i16,
    p1_success_zone_total_score_bonus: i16,
    p2_success_zone_total_score_bonus: i16,
    p1_success_zone_score_ref_bonus: i16,
    p2_success_zone_score_ref_bonus: i16,
    orange_blade_grant: [bool; 2],
    last_cost_discard_count: u8,
    last_cost_energy_count: u8,
    last_surplus_loss_count: u8,
    last_recolour_changed_count: u8,
    last_recolour_target_card: i16,
}

thread_local! {
    static MODS_OP_LOG: core::cell::RefCell<Option<ModsOpJournal>> =
        const { core::cell::RefCell::new(None) };
}

fn apply_prev<V: Clone>(map: &mut HashMap<i16, V>, key: i16, prev: &Option<V>) {
    match prev {
        Some(v) => {
            map.insert(key, v.clone());
        }
        None => {
            map.remove(&key);
        }
    }
}

impl GameModifiers {
    /// Begin a per-op rollback branch on this instance.
    /// Replaces any leaked recorder (fast-loop owned states are
    /// discarded per decision; a stale recorder keyed to a dead
    /// instance can never match a live one's address checks below
    /// unless the allocator reuses the address — begin/end symmetry
    /// in the fast loop prevents leaks entirely).
    pub fn begin_op_journal(&mut self) {
        let vecs = ModsVecSnapshot {
            constant_global_need_heart: self.constant_global_need_heart.clone(),
            constant_stage_need_heart: self.constant_stage_need_heart.clone(),
            constant_score_sources: self.constant_score_sources.clone(),
            constant_blade_sources: self.constant_blade_sources.clone(),
            constant_heart_sources: self.constant_heart_sources.clone(),
            constant_cost_sources: self.constant_cost_sources.clone(),
            constant_need_heart_sources: self.constant_need_heart_sources.clone(),
            constant_stage_need_heart_sources: self.constant_stage_need_heart_sources.clone(),
            success_zone_blade_sources: self.success_zone_blade_sources.clone(),
            success_zone_heart_sources: self.success_zone_heart_sources.clone(),
            success_zone_score_sources: self.success_zone_score_sources.clone(),
            heart_recolour_conversions: self.heart_recolour_conversions.clone(),
            last_cost_moved_card_ids: self.last_cost_moved_card_ids.clone(),
            opp_cause_fired_keys: self.opp_cause_fired_keys.clone(),
            last_under_move_host_ids: self.last_under_move_host_ids.clone(),
        };
        let scalars = ModsScalars {
            p1_constant_total_score_bonus: self.p1_constant_total_score_bonus,
            p2_constant_total_score_bonus: self.p2_constant_total_score_bonus,
            p1_success_zone_total_score_bonus: self.p1_success_zone_total_score_bonus,
            p2_success_zone_total_score_bonus: self.p2_success_zone_total_score_bonus,
            p1_success_zone_score_ref_bonus: self.p1_success_zone_score_ref_bonus,
            p2_success_zone_score_ref_bonus: self.p2_success_zone_score_ref_bonus,
            orange_blade_grant: self.orange_blade_grant,
            last_cost_discard_count: self.last_cost_discard_count,
            last_cost_energy_count: self.last_cost_energy_count,
            last_surplus_loss_count: self.last_surplus_loss_count,
            last_recolour_changed_count: self.last_recolour_changed_count,
            last_recolour_target_card: self.last_recolour_target_card,
        };
        let wholesale = ModsWholesaleSnapshot {
            constant_blade_bonuses: self.constant_blade_bonuses.clone(),
            constant_blade_set_bonuses: self.constant_blade_set_bonuses.clone(),
            constant_cost_bonuses: self.constant_cost_bonuses.clone(),
            constant_cost_set_bonuses: self.constant_cost_set_bonuses.clone(),
            constant_baton_discount_grants: self.constant_baton_discount_grants.clone(),
            constant_score_bonuses: self.constant_score_bonuses.clone(),
            constant_heart_bonuses: self.constant_heart_bonuses.clone(),
            success_zone_blade_bonuses: self.success_zone_blade_bonuses.clone(),
            success_zone_heart_bonuses: self.success_zone_heart_bonuses.clone(),
            success_zone_score_bonuses: self.success_zone_score_bonuses.clone(),
        };
        MODS_OP_LOG.with(|log| {
            *log.borrow_mut() = Some(ModsOpJournal {
                target: self as *const Self as usize,
                captured: crate::HashSet::default(),
                backups: Vec::new(),
                vecs,
                scalars,
                wholesale,
            });
        });
    }

    /// End the branch without rolling back.
    pub fn end_op_journal(&mut self) {
        MODS_OP_LOG.with(|log| {
            let mut slot = log.borrow_mut();
            if slot
                .as_ref()
                .is_some_and(|j| j.target == self as *const Self as usize)
            {
                *slot = None;
            }
        });
    }

    /// Roll back to the `begin_op_journal` state, keeping the
    /// recorder installed for sibling branches (captures reset).
    /// Returns false when no journal is active for this instance.
    pub fn rollback_op_journal(&mut self) -> bool {
        let active = MODS_OP_LOG.with(|log| log.borrow_mut().take());
        let Some(mut journal) = active else {
            return false;
        };
        if journal.target != self as *const Self as usize {
            MODS_OP_LOG.with(|log| *log.borrow_mut() = Some(journal));
            return false;
        }
        for (tag, key, prev) in &journal.backups {
            self.apply_backup(*tag, *key, prev);
        }
        self.constant_global_need_heart
            .clone_from(&journal.vecs.constant_global_need_heart);
        self.constant_stage_need_heart
            .clone_from(&journal.vecs.constant_stage_need_heart);
        self.constant_score_sources
            .clone_from(&journal.vecs.constant_score_sources);
        self.constant_blade_sources
            .clone_from(&journal.vecs.constant_blade_sources);
        self.constant_heart_sources
            .clone_from(&journal.vecs.constant_heart_sources);
        self.constant_cost_sources
            .clone_from(&journal.vecs.constant_cost_sources);
        self.constant_need_heart_sources
            .clone_from(&journal.vecs.constant_need_heart_sources);
        self.constant_stage_need_heart_sources
            .clone_from(&journal.vecs.constant_stage_need_heart_sources);
        self.success_zone_blade_sources
            .clone_from(&journal.vecs.success_zone_blade_sources);
        self.success_zone_heart_sources
            .clone_from(&journal.vecs.success_zone_heart_sources);
        self.success_zone_score_sources
            .clone_from(&journal.vecs.success_zone_score_sources);
        self.heart_recolour_conversions
            .clone_from(&journal.vecs.heart_recolour_conversions);
        self.last_cost_moved_card_ids
            .clone_from(&journal.vecs.last_cost_moved_card_ids);
        self.opp_cause_fired_keys
            .clone_from(&journal.vecs.opp_cause_fired_keys);
        self.last_under_move_host_ids
            .clone_from(&journal.vecs.last_under_move_host_ids);
        self.p1_constant_total_score_bonus = journal.scalars.p1_constant_total_score_bonus;
        self.p2_constant_total_score_bonus = journal.scalars.p2_constant_total_score_bonus;
        self.p1_success_zone_total_score_bonus =
            journal.scalars.p1_success_zone_total_score_bonus;
        self.p2_success_zone_total_score_bonus =
            journal.scalars.p2_success_zone_total_score_bonus;
        self.p1_success_zone_score_ref_bonus =
            journal.scalars.p1_success_zone_score_ref_bonus;
        self.p2_success_zone_score_ref_bonus =
            journal.scalars.p2_success_zone_score_ref_bonus;
        self.orange_blade_grant = journal.scalars.orange_blade_grant;
        self.last_cost_discard_count = journal.scalars.last_cost_discard_count;
        self.last_cost_energy_count = journal.scalars.last_cost_energy_count;
        self.last_surplus_loss_count = journal.scalars.last_surplus_loss_count;
        self.last_recolour_changed_count = journal.scalars.last_recolour_changed_count;
        self.last_recolour_target_card = journal.scalars.last_recolour_target_card;
        // Wholesale maps (recalc-replaced): clear+extend reusing buckets.
        macro_rules! wholesale_from {
            ($f:ident) => {{
                self.$f.clear();
                self.$f
                    .extend(journal.wholesale.$f.iter().map(|(k, v)| (*k, v.clone())));
            }};
        }
        wholesale_from!(constant_blade_bonuses);
        wholesale_from!(constant_blade_set_bonuses);
        wholesale_from!(constant_cost_bonuses);
        wholesale_from!(constant_cost_set_bonuses);
        wholesale_from!(constant_baton_discount_grants);
        wholesale_from!(constant_score_bonuses);
        wholesale_from!(constant_heart_bonuses);
        wholesale_from!(success_zone_blade_bonuses);
        wholesale_from!(success_zone_heart_bonuses);
        wholesale_from!(success_zone_score_bonuses);
        // Sibling-ready: captures reset, begin snapshots retained,
        // recorder reinstalled.
        journal.captured.clear();
        journal.backups.clear();
        MODS_OP_LOG.with(|log| *log.borrow_mut() = Some(journal));
        true
    }

    fn apply_backup(&mut self, tag: u8, key: i64, prev: &ModPrev) {
        let k = key as i16;
        match (tag, prev) {
            (0, ModPrev::ModEntry(p)) => apply_prev(&mut self.blade_modifiers, k, p),
            (1, ModPrev::BladeColor(p)) => apply_prev(&mut self.blade_type_modifiers, k, p),
            (2, ModPrev::HeartMap(p)) => apply_prev(&mut self.heart_modifiers, k, p),
            (3, ModPrev::HeartOverride(p)) => apply_prev(&mut self.heart_override, k, p),
            (4, ModPrev::Orient(p)) => apply_prev(&mut self.orientation_modifiers, k, p),
            (5, ModPrev::ModEntry(p)) => apply_prev(&mut self.cost_modifiers, k, p),
            (6, ModPrev::ModEntry(p)) => apply_prev(&mut self.score_modifiers, k, p),
            (7, ModPrev::HeartMap(p)) => apply_prev(&mut self.need_heart_modifiers, k, p),
            (8, ModPrev::I16(p)) => apply_prev(&mut self.constant_blade_bonuses, k, p),
            (9, ModPrev::I16(p)) => apply_prev(&mut self.constant_cost_bonuses, k, p),
            (10, ModPrev::I16(p)) => apply_prev(&mut self.constant_cost_set_bonuses, k, p),
            (11, ModPrev::Grant(p)) => {
                apply_prev(&mut self.constant_baton_discount_grants, k, p)
            }
            (12, ModPrev::I16(p)) => apply_prev(&mut self.constant_score_bonuses, k, p),
            (13, ModPrev::StrMap(p)) => apply_prev(&mut self.constant_heart_bonuses, k, p),
            (14, ModPrev::Color(p)) => apply_prev(&mut self.heart_color_multiplier, k, p),
            (15, ModPrev::I16(p)) => apply_prev(&mut self.heart_copy, k, p),
            (16, ModPrev::U8(p)) => apply_prev(&mut self.delayed_cannot_active, k, p),
            (17, ModPrev::I16(p)) => apply_prev(&mut self.success_zone_blade_bonuses, k, p),
            (18, ModPrev::StrMap(p)) => {
                apply_prev(&mut self.success_zone_heart_bonuses, k, p)
            }
            (19, ModPrev::I16(p)) => apply_prev(&mut self.success_zone_score_bonuses, k, p),
            (20, ModPrev::I16(p)) => apply_prev(&mut self.constant_blade_set_bonuses, k, p),
            _ => {}
        }
    }

    /// Copy-on-write capture: snapshot `key`'s current value in map
    /// `tag` the first time this branch writes it.
    pub(crate) fn journal_touch(&mut self, tag: u8, key: i16) {
        let target = self as *const Self as usize;
        MODS_OP_LOG.with(|log| {
            let mut slot = log.borrow_mut();
            let Some(journal) = slot.as_mut() else { return };
            if journal.target != target {
                return;
            }
            if !journal.captured.insert((tag, i64::from(key))) {
                return;
            }
            let prev = match tag {
                0 => ModPrev::ModEntry(self.blade_modifiers.get(&key).cloned()),
                1 => ModPrev::BladeColor(self.blade_type_modifiers.get(&key).cloned()),
                2 => ModPrev::HeartMap(self.heart_modifiers.get(&key).cloned()),
                3 => ModPrev::HeartOverride(self.heart_override.get(&key).cloned()),
                4 => ModPrev::Orient(self.orientation_modifiers.get(&key).cloned()),
                5 => ModPrev::ModEntry(self.cost_modifiers.get(&key).cloned()),
                6 => ModPrev::ModEntry(self.score_modifiers.get(&key).cloned()),
                7 => ModPrev::HeartMap(self.need_heart_modifiers.get(&key).cloned()),
                8 => ModPrev::I16(self.constant_blade_bonuses.get(&key).copied()),
                9 => ModPrev::I16(self.constant_cost_bonuses.get(&key).copied()),
                10 => ModPrev::I16(self.constant_cost_set_bonuses.get(&key).copied()),
                11 => ModPrev::Grant(self.constant_baton_discount_grants.get(&key).cloned()),
                12 => ModPrev::I16(self.constant_score_bonuses.get(&key).copied()),
                13 => ModPrev::StrMap(self.constant_heart_bonuses.get(&key).cloned()),
                14 => ModPrev::Color(self.heart_color_multiplier.get(&key).copied()),
                15 => ModPrev::I16(self.heart_copy.get(&key).copied()),
                16 => ModPrev::U8(self.delayed_cannot_active.get(&key).copied()),
                17 => ModPrev::I16(self.success_zone_blade_bonuses.get(&key).copied()),
                18 => ModPrev::StrMap(self.success_zone_heart_bonuses.get(&key).cloned()),
                19 => ModPrev::I16(self.success_zone_score_bonuses.get(&key).copied()),
                20 => ModPrev::I16(self.constant_blade_set_bonuses.get(&key).copied()),
                _ => return,
            };
            journal.backups.push((tag, i64::from(key), prev));
        });
    }

    /// Capture every current key of map `tag` (bulk clears/retains).
    pub(crate) fn journal_touch_all(&mut self, tag: u8) {
        let mut keys: Vec<i16> = match tag {
            0 => self.blade_modifiers.keys().copied().collect(),
            1 => self.blade_type_modifiers.keys().copied().collect(),
            2 => self.heart_modifiers.keys().copied().collect(),
            3 => self.heart_override.keys().copied().collect(),
            4 => self.orientation_modifiers.keys().copied().collect(),
            5 => self.cost_modifiers.keys().copied().collect(),
            6 => self.score_modifiers.keys().copied().collect(),
            7 => self.need_heart_modifiers.keys().copied().collect(),
            8 => self.constant_blade_bonuses.keys().copied().collect(),
            9 => self.constant_cost_bonuses.keys().copied().collect(),
            10 => self.constant_cost_set_bonuses.keys().copied().collect(),
            11 => self.constant_baton_discount_grants.keys().copied().collect(),
            12 => self.constant_score_bonuses.keys().copied().collect(),
            13 => self.constant_heart_bonuses.keys().copied().collect(),
            14 => self.heart_color_multiplier.keys().copied().collect(),
            15 => self.heart_copy.keys().copied().collect(),
            16 => self.delayed_cannot_active.keys().copied().collect(),
            17 => self.success_zone_blade_bonuses.keys().copied().collect(),
            18 => self.success_zone_heart_bonuses.keys().copied().collect(),
            19 => self.success_zone_score_bonuses.keys().copied().collect(),
            20 => self.constant_blade_set_bonuses.keys().copied().collect(),
            _ => Vec::new(),
        };
        // C6: canonical capture order (HashMap iteration is hasher-dependent;
        // rollback is per-key independent, but deterministic capture makes
        // journal behavior reproducible across processes/hashers).
        keys.sort_unstable();
        for k in keys {
            self.journal_touch(tag, k);
        }
    }

    /// Reset `self` to `other`'s values reusing live container
    /// buffers (journal-restore path): HashMaps clear+extend
    /// (bucket allocation retained), Vecs/SmallVecs `clone_from`.
    /// Value-identical to `*self = other.clone()`.
    pub fn clone_from_reset(&mut self, other: &Self) {
        macro_rules! map_from {
            ($f:ident) => {{
                self.$f.clear();
                self.$f.extend(other.$f.iter().map(|(k, v)| (k.clone(), v.clone())));
            }};
        }
        map_from!(blade_modifiers);
        map_from!(blade_type_modifiers);
        map_from!(heart_modifiers);
        map_from!(heart_override);
        map_from!(orientation_modifiers);
        map_from!(cost_modifiers);
        map_from!(score_modifiers);
        map_from!(need_heart_modifiers);
        map_from!(constant_blade_bonuses);
        map_from!(constant_blade_set_bonuses);
        map_from!(constant_cost_bonuses);
        map_from!(constant_cost_set_bonuses);
        map_from!(constant_baton_discount_grants);
        map_from!(constant_score_bonuses);
        map_from!(constant_heart_bonuses);
        self.constant_global_need_heart
            .clone_from(&other.constant_global_need_heart);
        self.constant_stage_need_heart
            .clone_from(&other.constant_stage_need_heart);
        self.p1_constant_total_score_bonus = other.p1_constant_total_score_bonus;
        self.p2_constant_total_score_bonus = other.p2_constant_total_score_bonus;
        self.p1_success_zone_total_score_bonus = other.p1_success_zone_total_score_bonus;
        self.p2_success_zone_total_score_bonus = other.p2_success_zone_total_score_bonus;
        self.p1_success_zone_score_ref_bonus = other.p1_success_zone_score_ref_bonus;
        self.p2_success_zone_score_ref_bonus = other.p2_success_zone_score_ref_bonus;
        self.orange_blade_grant = other.orange_blade_grant;
        self.constant_score_sources.clone_from(&other.constant_score_sources);
        self.constant_blade_sources.clone_from(&other.constant_blade_sources);
        self.constant_heart_sources.clone_from(&other.constant_heart_sources);
        self.constant_cost_sources.clone_from(&other.constant_cost_sources);
        self.constant_need_heart_sources.clone_from(&other.constant_need_heart_sources);
        self.constant_stage_need_heart_sources
            .clone_from(&other.constant_stage_need_heart_sources);
        self.success_zone_blade_sources
            .clone_from(&other.success_zone_blade_sources);
        self.success_zone_heart_sources
            .clone_from(&other.success_zone_heart_sources);
        self.success_zone_score_sources
            .clone_from(&other.success_zone_score_sources);
        map_from!(heart_color_multiplier);
        map_from!(heart_copy);
        self.last_cost_discard_count = other.last_cost_discard_count;
        self.last_cost_moved_card_ids.clone_from(&other.last_cost_moved_card_ids);
        self.opp_cause_fired_keys.clone_from(&other.opp_cause_fired_keys);
        self.last_cost_energy_count = other.last_cost_energy_count;
        self.last_under_move_host_ids.clone_from(&other.last_under_move_host_ids);
        map_from!(delayed_cannot_active);
        self.last_surplus_loss_count = other.last_surplus_loss_count;
        self.last_recolour_changed_count = other.last_recolour_changed_count;
        self.last_recolour_target_card = other.last_recolour_target_card;
        self.heart_recolour_conversions.clone_from(&other.heart_recolour_conversions);
        map_from!(success_zone_blade_bonuses);
        map_from!(success_zone_heart_bonuses);
        map_from!(success_zone_score_bonuses);
    }

    pub fn new() -> Self {
        GameModifiers {
            blade_modifiers: HashMap::default(),
            blade_type_modifiers: HashMap::default(),
            heart_modifiers: HashMap::default(),
            heart_override: HashMap::default(),
            orientation_modifiers: HashMap::default(),
            cost_modifiers: HashMap::default(),
            score_modifiers: HashMap::default(),
            need_heart_modifiers: HashMap::default(),
            constant_blade_bonuses: HashMap::default(),
            constant_blade_set_bonuses: HashMap::default(),
            constant_cost_bonuses: HashMap::default(),
            constant_cost_set_bonuses: HashMap::default(),
            constant_baton_discount_grants: HashMap::default(),
            constant_score_bonuses: HashMap::default(),
            constant_heart_bonuses: HashMap::default(),
            constant_global_need_heart: Vec::new(),
            constant_stage_need_heart: Vec::new(),
            p1_constant_total_score_bonus: 0,
            p2_constant_total_score_bonus: 0,
            p1_success_zone_total_score_bonus: 0,
            p2_success_zone_total_score_bonus: 0,
            p1_success_zone_score_ref_bonus: 0,
            p2_success_zone_score_ref_bonus: 0,
            orange_blade_grant: [false; 2],
            constant_score_sources: Vec::new(),
            constant_blade_sources: Vec::new(),
            constant_heart_sources: Vec::new(),
            constant_cost_sources: Vec::new(),
            constant_need_heart_sources: Vec::new(),
            constant_stage_need_heart_sources: Vec::new(),
            success_zone_blade_sources: Vec::new(),
            success_zone_heart_sources: Vec::new(),
            success_zone_score_sources: Vec::new(),
            heart_color_multiplier: HashMap::default(),
            heart_copy: HashMap::default(),
            last_cost_discard_count: 0,
            last_cost_moved_card_ids: SmallVec::new(),
            last_cost_energy_count: 0,
            last_under_move_host_ids: SmallVec::new(),
            opp_cause_fired_keys: SmallVec::new(),
            delayed_cannot_active: HashMap::default(),
            last_surplus_loss_count: 0,
            last_recolour_changed_count: 0,
            last_recolour_target_card: -1,
            heart_recolour_conversions: Vec::new(),
            success_zone_blade_bonuses: HashMap::default(),
            success_zone_heart_bonuses: HashMap::default(),
            success_zone_score_bonuses: HashMap::default(),
        }
    }

    // ============== LAST-EVENT TRACKING ==============

    /// Record an opponent-cause watcher dedupe key. Returns true iff newly
    /// recorded (this watcher had not fired for the key yet).
    pub fn record_opp_cause_fired(&mut self, key: u64) -> bool {
        if self.opp_cause_fired_keys.contains(&key) {
            return false;
        }
        self.opp_cause_fired_keys.push(key);
        true
    }

    pub fn clear_opp_cause_fired(&mut self) {
        self.opp_cause_fired_keys.clear();
    }

    /// Record a host member that hosted cards moved out from under it,
    /// deduped (see the field doc at `last_under_move_host_ids`).
    pub fn record_under_move_host(&mut self, host: i16) {
        if !self.last_under_move_host_ids.contains(&host) {
            self.last_under_move_host_ids.push(host);
        }
    }

    pub fn clear_under_move_hosts(&mut self) {
        self.last_under_move_host_ids.clear();
    }

    /// Record the hand cards discarded by the most recent cost payment
    /// (count + ids together, so the pair can never disagree).
    pub fn record_last_cost_discards(&mut self, cards: &[i16]) {
        self.last_cost_discard_count = u8::try_from(cards.len()).unwrap_or(u8::MAX);
        self.last_cost_moved_card_ids = cards.iter().copied().collect();
    }

    /// Accumulate further cost discards onto the recorded batch.
    pub fn add_last_cost_discards(&mut self, cards: &[i16]) {
        self.last_cost_discard_count += u8::try_from(cards.len()).unwrap_or(u8::MAX);
        self.last_cost_moved_card_ids.extend(cards.iter().copied());
    }

    /// Accumulate energy paid by the most recent cost payment.
    pub fn add_last_cost_energy(&mut self, count: u8) {
        self.last_cost_energy_count += count;
    }

    /// Reset all last-cost tracking (called from `clear_effect_tracking`).
    pub fn clear_last_cost_tracking(&mut self) {
        self.last_cost_discard_count = 0;
        self.last_cost_moved_card_ids.clear();
        self.last_cost_energy_count = 0;
    }

    /// Set (or replace) a card's standing heart-colour multiplier.
    pub fn set_heart_color_multiplier(&mut self, card_id: i16, color: HeartColor) {
        self.journal_touch(14, card_id);
        self.heart_color_multiplier.insert(card_id, color);
    }

    pub fn remove_heart_color_multiplier(&mut self, card_id: i16) {
        self.journal_touch(14, card_id);
        self.heart_color_multiplier.remove(&card_id);
    }

    pub fn clear_heart_color_multipliers(&mut self) {
        self.journal_touch_all(14);
        self.heart_color_multiplier.clear();
    }

    /// Clear every need-heart modifier (journaled form of the recalc pass's
    /// direct map clear).
    pub fn clear_need_heart_modifiers(&mut self) {
        self.journal_touch_all(7);
        self.need_heart_modifiers.clear();
    }

    /// Record the surplus heart count just zeroed by a surplus-heart gain.
    pub fn set_last_surplus_loss_count(&mut self, count: u8) {
        self.last_surplus_loss_count = count;
    }

    // ============== BLADE ==============

    pub fn add_blade_modifier(&mut self, card_id: i16, delta: i16) {
        self.journal_touch(0, card_id);
        let entry = self.blade_modifiers.entry(card_id).or_default();
        log::debug!(
            "[ADD_BLADE_DEBUG] card_id={} delta={} before_additive={} before_set={}",
            card_id,
            delta,
            entry.additive,
            entry.set
        );
        entry.additive = entry.additive.saturating_add(delta);
    }

    /// Like add_blade_modifier but also records the source for snapshot tracing.
    pub fn add_blade_modifier_with_trace(
        &mut self,
        card_id: i16,
        delta: i16,
        trace: &mut SmallVec<[AbilityApplication; 4]>,
        source_card_id: i16,
        ability_text: &str,
    ) {
        self.add_blade_modifier(card_id, delta);
        #[cfg(feature = "compact_state")]
        if trace.len() >= 500 {
            trace.remove(0);
        }
        trace.push(AbilityApplication {
            source_card_id,
            ability_text: ability_text.into(),
            effect_type: crate::types::EffectType::BladeBonus,
            target_card_id: card_id,
            heart_color: None,
            amount: delta,
        });
    }

    pub fn remove_blade_modifier(&mut self, card_id: i16, delta: i16) {
        self.journal_touch(0, card_id);
        if let Some(entry) = self.blade_modifiers.get_mut(&card_id) {
            log::debug!(
                "[REMOVE_BLADE_DEBUG] card_id={} delta={} before_additive={} before_set={}",
                card_id,
                delta,
                entry.additive,
                entry.set
            );
            entry.additive = entry.additive.saturating_sub(delta);
            if entry.additive == 0 && entry.set == 0 {
                self.blade_modifiers.remove(&card_id);
            }
        }
    }

    pub fn get_blade_modifier(&self, card_id: i16) -> i16 {
        self.blade_modifiers.get(&card_id).map_or(0, |e| e.total())
    }

    pub fn get_blade_set_modifier(&self, card_id: i16) -> i16 {
        self.blade_modifiers
            .get(&card_id)
            .map_or(0, |e| e.set)
    }

    /// Single source of truth for a card's effective blade count given its
    /// printed `base`: an active `set` override replaces `base` and `additive`
    /// stacks on top, clamped to `[0, 255]`.
    pub fn effective_blade(&self, card_id: i16, base: u8) -> u8 {
        self.blade_modifiers
            .get(&card_id)
            .map_or(base, |e| e.apply_to(base))
    }

    /// Signed variant of [`Self::effective_blade`] for comparisons where a
    /// negative effective blade must survive without flooring at zero.
    pub fn effective_blade_signed(&self, card_id: i16, base: u8) -> i32 {
        self.blade_modifiers
            .get(&card_id)
            .map_or(i32::from(base), |e| e.apply_to_signed(base))
    }

    pub fn set_blade_modifier(&mut self, card_id: i16, value: i16) {
        self.journal_touch(0, card_id);
        self.blade_modifiers.entry(card_id).or_default().set = value;
    }

    pub fn clear_blade_set_modifier(&mut self, card_id: i16) {
        self.journal_touch(0, card_id);
        if let Some(entry) = self.blade_modifiers.get_mut(&card_id) {
            if entry.clear_set() {
                self.blade_modifiers.remove(&card_id);
            }
        }
    }

    pub fn set_blade_type_modifier(&mut self, card_id: i16, blade_color: BladeColor) {
        self.journal_touch(1, card_id);
        self.blade_type_modifiers.insert(card_id, blade_color);
    }

    pub fn clear_blade_type_modifier(&mut self, card_id: i16) {
        self.journal_touch(1, card_id);
        self.blade_type_modifiers.remove(&card_id);
    }

    // ============== HEART ==============

    pub fn add_heart_modifier(&mut self, card_id: i16, color: HeartColor, delta: i16) {
        self.journal_touch(2, card_id);
        let colors = self.heart_modifiers.entry(card_id).or_default();
        let entry = colors.entry(color).or_default();
        entry.additive = entry.additive.saturating_add(delta);
    }

    /// Like add_heart_modifier but also records the source for snapshot tracing.
    pub fn add_heart_modifier_with_trace(
        &mut self,
        card_id: i16,
        color: HeartColor,
        delta: i16,
        trace: &mut SmallVec<[AbilityApplication; 4]>,
        source_card_id: i16,
        ability_text: &str,
    ) {
        self.add_heart_modifier(card_id, color, delta);
        #[cfg(feature = "compact_state")]
        if trace.len() >= 500 {
            trace.remove(0);
        }
        trace.push(AbilityApplication {
            source_card_id,
            ability_text: ability_text.into(),
            effect_type: crate::types::EffectType::HeartBonus,
            target_card_id: card_id,
            heart_color: Some(u8::try_from(color.index()).unwrap()),
            amount: delta,
        });
    }

    pub fn get_heart_modifier(&self, card_id: i16, color: HeartColor) -> i16 {
        let by_color = self.heart_modifiers.get(&card_id);
        let color_val = || -> i16 {
            by_color
                .and_then(|colors| colors.get(&color))
                .map_or(0, |e| e.total())
        };
        // Asking for the wildcard bucket itself must not add it twice: both
        // branches would read the SAME Heart00 entry when color == Heart00
        // (stage_buff_hearts loops over ALL_COLORS, whose first element is
        // Heart00, so a colourless buff would be reported at double strength).
        if color == HeartColor::Heart00 {
            return color_val();
        }
        let wildcard_val = || -> i16 {
            by_color
                .and_then(|colors| colors.get(&HeartColor::Heart00))
                .map_or(0, |e| e.total())
        };
        // Two independent entries on the same card. `saturating_add` for the
        // same reason as `total()`: neither is individually bounded by the
        // other, and a wrap here would show up as a wrong per-colour need.
        color_val().saturating_add(wildcard_val())
    }

    pub fn remove_heart_modifier(&mut self, card_id: i16, color: HeartColor, delta: i16) {
        self.journal_touch(2, card_id);
        if let Some(colors) = self.heart_modifiers.get_mut(&card_id) {
            if let Some(entry) = colors.get_mut(&color) {
                entry.additive = entry.additive.saturating_sub(delta);
                if entry.additive == 0 && entry.set == 0 {
                    colors.remove(&color);
                }
            }
            if colors.is_empty() {
                self.heart_modifiers.remove(&card_id);
            }
        }
    }

    pub fn set_heart_override(&mut self, card_id: i16, color: HeartColor, count: u8) {
        self.journal_touch(3, card_id);
        self.heart_override.insert(card_id, (color, count));
    }

    pub fn remove_heart_override(&mut self, card_id: i16) {
        self.journal_touch(3, card_id);
        self.heart_override.remove(&card_id);
    }

    pub fn set_heart_copy(&mut self, target_card_id: i16, source_card_id: i16) {
        self.journal_touch(15, target_card_id);
        self.heart_copy.insert(target_card_id, source_card_id);
    }

    pub fn get_heart_copy(&self, target_card_id: i16) -> Option<i16> {
        self.heart_copy.get(&target_card_id).copied()
    }

    // ============== SCORE ==============

    pub fn add_score_modifier(&mut self, card_id: i16, delta: i16) {
        self.journal_touch(6, card_id);
        let entry = self.score_modifiers.entry(card_id).or_default();
        entry.additive = entry.additive.saturating_add(delta);
    }

    pub fn remove_score_modifier(&mut self, card_id: i16, delta: i16) {
        self.journal_touch(6, card_id);
        if let Some(entry) = self.score_modifiers.get_mut(&card_id) {
            entry.additive = entry.additive.saturating_sub(delta);
            if entry.additive == 0 && entry.set == 0 {
                self.score_modifiers.remove(&card_id);
            }
        }
    }

    pub fn get_score_modifier(&self, card_id: i16) -> i16 {
        self.score_modifiers.get(&card_id).map_or(0, |e| e.total())
    }

    pub fn set_score_modifier(&mut self, card_id: i16, value: i16) {
        self.journal_touch(6, card_id);
        self.score_modifiers.entry(card_id).or_default().set = value;
    }

    /// Replace both players' constant live-total score bonuses (the
    /// `recalculate_constants` recompute writes the pair together).
    ///
    /// The pair is rebuilt from the STAGE scan only, so any success-zone
    /// contribution the previous success-zone pass added is gone now: clear the
    /// pass's bookkeeping with it, or the next pass would withdraw a bonus that
    /// is no longer in the accumulator.
    pub fn set_constant_total_score_bonuses(&mut self, p1: i16, p2: i16) {
        self.p1_constant_total_score_bonus = p1;
        self.p2_constant_total_score_bonus = p2;
        self.p1_success_zone_total_score_bonus = 0;
        self.p2_success_zone_total_score_bonus = 0;
    }

    /// Add to one player's constant live-total score bonus (`is_p1` =
    /// the live owner's seat). Saturating, matching the success-zone
    /// constant path.
    pub fn add_constant_total_score_bonus(&mut self, is_p1: bool, delta: i16) {
        if is_p1 {
            self.p1_constant_total_score_bonus =
                self.p1_constant_total_score_bonus.saturating_add(delta);
        } else {
            self.p2_constant_total_score_bonus =
                self.p2_constant_total_score_bonus.saturating_add(delta);
        }
    }

    pub fn get_score_set_modifier(&self, card_id: i16) -> i16 {
        self.score_modifiers.get(&card_id).map_or(0, |e| e.set)
    }

    /// Single source of truth for a live card's effective score given its
    /// printed `base`: an active `set` override (`スコアはNになる`) replaces
    /// `base` and `additive` stacks on top, clamped to `[0, 255]`.
    pub fn effective_score(&self, card_id: i16, base: u8) -> u8 {
        self.score_modifiers
            .get(&card_id)
            .map_or(base, |e| e.apply_to(base))
    }

    pub fn clear_score_set_modifier(&mut self, card_id: i16) {
        self.journal_touch(6, card_id);
        if let Some(entry) = self.score_modifiers.get_mut(&card_id) {
            if entry.clear_set() {
                self.score_modifiers.remove(&card_id);
            }
        }
    }

    // ============== NEED HEART ==============

    pub fn add_need_heart_modifier(&mut self, card_id: i16, color: HeartColor, delta: i16) {
        self.journal_touch(7, card_id);
        let colors = self.need_heart_modifiers.entry(card_id).or_default();
        let entry = colors.entry(color).or_default();
        entry.additive = entry.additive.saturating_add(delta);
    }

    pub fn get_need_heart_modifier(&self, card_id: i16, color: HeartColor) -> i16 {
        self.need_heart_modifiers
            .get(&card_id)
            .and_then(|colors| colors.get(&color))
            .map_or(0, |e| e.total())
    }

    pub fn set_need_heart_modifier(&mut self, card_id: i16, color: HeartColor, value: i16) {
        self.journal_touch(7, card_id);
        self.need_heart_modifiers
            .entry(card_id)
            .or_default()
            .entry(color)
            .or_default()
            .set = value;
    }

    // ============== ORIENTATION ==============

    pub fn add_orientation_modifier(&mut self, card_id: i16, orientation: &str) {
        let card_orient = match orientation {
            "active" => CardOrientation::Active,
            "wait" => CardOrientation::Wait,
            _ => return,
        };
        self.journal_touch(4, card_id);
        if self.orientation_modifiers.get(&card_id) == Some(&card_orient) {
            return;
        }
        self.orientation_modifiers.insert(card_id, card_orient);
    }

    // ============== COST ==============

    pub fn add_cost_modifier(&mut self, card_id: i16, delta: i16) {
        self.journal_touch(5, card_id);
        let entry = self.cost_modifiers.entry(card_id).or_default();
        entry.additive = entry.additive.saturating_add(delta);
    }

    /// Undo a cost modifier this much, restoring whatever else is still in effect.
    ///
    /// `delta` is the value that was ADDED, sign included — undoing `-2` means
    /// passing `-2`, because a cost reduction is a negative modifier and has to be
    /// subtracted back out. Passing the magnitude instead moves every modifier the
    /// wrong way (see `cost_modifier_expiry_sign_test`).
    ///
    /// The result is deliberately NOT clamped at zero. `add_cost_modifier` does not
    /// clamp either, so a negative `additive` is a legitimate, reachable state — it
    /// is exactly what 「…コストは2減る」 means. Clamping here could produce a
    /// residue that no add path can build: a +6 increase alongside a -2 reduction
    /// sums to +4, and undoing the +6 must leave the -2 showing, but `4 - 6 = -2`
    /// clamped to 0 destroyed a reduction the player was entitled to.
    pub fn remove_cost_modifier(&mut self, card_id: i16, delta: i16) {
        self.journal_touch(5, card_id);
        if let Some(entry) = self.cost_modifiers.get_mut(&card_id) {
            entry.additive = entry.additive.saturating_sub(delta);
            if entry.additive == 0 && entry.set == 0 {
                self.cost_modifiers.remove(&card_id);
            }
        }
    }

    pub fn get_cost_modifier(&self, card_id: i16) -> i16 {
        self.cost_modifiers.get(&card_id).map_or(0, |e| e.total())
    }

    /// The additive part of the cost modifier only, excluding an absolute
    /// `set` override. Use this where a set override is applied separately
    /// (Q305: otherwise the 10 set by 「コストは10になる」 would be added a
    /// second time as a constant increase).
    pub fn get_cost_modifier_additive(&self, card_id: i16) -> i16 {
        self.cost_modifiers
            .get(&card_id)
            .map_or(0, |e| e.additive)
    }

    /// The baton-touch-only discount grant on `card_id`, if any (Q326 南ことり).
    /// Read ONLY by baton pricing — see [`BatonDiscountGrant`].
    #[inline]
    pub fn baton_discount_grant(&self, card_id: i16) -> Option<&BatonDiscountGrant> {
        self.constant_baton_discount_grants.get(&card_id)
    }

    pub fn get_cost_modifier_set(&self, card_id: i16) -> Option<i16> {
        self.cost_modifiers.get(&card_id).map(|e| e.set).filter(|&v| v != 0)
    }

    /// Single source of truth for a card's effective cost given its printed `base`:
    /// an active `set` override (`コストはNになる`) replaces `base`, and `additive`
    /// deltas apply on top via `floored_cost` (OCG floor of 1, clamped to `u8::MAX`).
    /// Never double-counts `set` onto `base` (Q305) and never subtracts positive increases.
    pub fn effective_cost(&self, card_id: i16, base: u8) -> u8 {
        match self.cost_modifiers.get(&card_id) {
            Some(e) if e.set != 0 => {
                crate::constants::floored_cost(crate::constants::saturate_u8(i32::from(e.set)), e.additive)
            }
            Some(e) => crate::constants::floored_cost(base, e.additive),
            None => base,
        }
    }

    pub fn set_cost_modifier(&mut self, card_id: i16, value: i16) {
        self.journal_touch(5, card_id);
        self.cost_modifiers.entry(card_id).or_default().set = value;
    }

    pub fn remove_cost_modifier_set(&mut self, card_id: i16) {
        self.journal_touch(5, card_id);
        if let Some(entry) = self.cost_modifiers.get_mut(&card_id) {
            if entry.clear_set() {
                self.cost_modifiers.remove(&card_id);
            }
        }
    }

    /// Apply one typed constant modifier to a journaled stat channel.
    ///
    /// The exhaustive `(StatChannel, Modifier)` match is the single place that
    /// maps §5.3's `Add`/`Set` vocabulary onto the `additive`/`set` storage
    /// channels; adding a stat or modifier kind cannot silently pick a channel.
    pub fn apply_stat_modifier(&mut self, stat: StatChannel, card_id: i16, modifier: Modifier) {
        match (stat, modifier) {
            (StatChannel::Blade, Modifier::Add(delta)) => self.add_blade_modifier(card_id, delta),
            (StatChannel::Blade, Modifier::Set(value)) => self.set_blade_modifier(card_id, value),
            (StatChannel::Score, Modifier::Add(delta)) => self.add_score_modifier(card_id, delta),
            (StatChannel::Score, Modifier::Set(value)) => self.set_score_modifier(card_id, value),
            (StatChannel::Cost, Modifier::Add(delta)) => self.add_cost_modifier(card_id, delta),
            (StatChannel::Cost, Modifier::Set(value)) => self.set_cost_modifier(card_id, value),
        }
    }

    pub fn get_orientation_modifier(&self, card_id: i16) -> Option<&str> {
        self.orientation_modifiers.get(&card_id).map(|o| o.as_str())
    }

    // ============== CLEAR ==============

    // ============== DELAYED CANNOT ACTIVATE ==============

    /// Add a per-card "cannot activate" flag for N turns.
    pub fn add_delayed_cannot_active(&mut self, card_id: i16, turns: u8) {
        self.journal_touch(16, card_id);
        // If already set, keep the larger remaining duration
        let current = self
            .delayed_cannot_active
            .get(&card_id)
            .copied()
            .unwrap_or(0);
        self.delayed_cannot_active
            .insert(card_id, current.max(turns));
    }

    /// Returns true if this card's activation is blocked by a delayed flag.
    pub fn is_delayed_cannot_active(&self, card_id: i16) -> bool {
        self.delayed_cannot_active
            .get(&card_id)
            .copied()
            .unwrap_or(0)
            > 0
    }

    /// Q280: Owner-scoped tick — decrement delayed_cannot_active counters ONLY for
    /// cards currently owned by `owned` (the active turn player). Flags belonging
    /// to other players are left untouched so they persist until that player's own
    /// next active phase ("このエネルギーは次のターンのアクティブフェイズにアクティブしない"
    /// must survive an opponent's intervening turn).
    ///
    /// Takes a slice, not a `HashSet`: the caller's id set is a
    /// `SmallVec` and both it and `delayed_cannot_active` are
    /// tiny, so a linear scan beats hashing.
    pub fn tick_delayed_cannot_active_for(&mut self, owned: &[i16]) {
        self.journal_touch_all(16);
        self.delayed_cannot_active.retain(|&id, count| {
            if !owned.contains(&id) {
                return true;
            }
            *count = count.saturating_sub(1);
            *count > 0
        });
    }

    pub fn clear_all_for_card(&mut self, card_id: i16) {
        for tag in 0u8..20 {
            self.journal_touch(tag, card_id);
        }
        self.blade_modifiers.remove(&card_id);
        self.blade_type_modifiers.remove(&card_id);
        self.heart_modifiers.remove(&card_id);
        self.heart_recolour_conversions
            .retain(|c| c.card_id != card_id);
        self.heart_override.remove(&card_id);
        self.score_modifiers.remove(&card_id);
        self.need_heart_modifiers.remove(&card_id);
        self.orientation_modifiers.remove(&card_id);
        self.cost_modifiers.remove(&card_id);
        self.constant_blade_bonuses.remove(&card_id);
        self.constant_cost_bonuses.remove(&card_id);
        // The SET half of the same pair: written together with
        // `constant_cost_bonuses` by the constant rebuild, so it must be
        // cleared with it or a 「コストはNになる」 constant would survive its
        // card's zone exit.
        self.constant_cost_set_bonuses.remove(&card_id);
        self.constant_baton_discount_grants.remove(&card_id);
        self.constant_score_bonuses.remove(&card_id);
        self.constant_heart_bonuses.remove(&card_id);
        self.heart_color_multiplier.remove(&card_id);
        self.heart_copy.remove(&card_id);
        self.delayed_cannot_active.remove(&card_id);
    }
}
