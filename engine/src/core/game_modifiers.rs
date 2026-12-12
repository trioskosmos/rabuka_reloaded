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
/// Replaces the old dual-map pattern (`blade_modifiers` + `set_blade_modifiers`).
///
/// **Width rule for this type: both fields are `i16`, and the whole crate
/// keeps modifiers at that width.** A modifier is a delta on a printed stat
/// (a `u8` blade / cost / score / heart requirement), so it is inherently a
/// small signed number. It is NOT an accumulated total and must not be widened
/// to `i32` while passing around — that widening is what produced the `as i32`
/// traffic this file's `total()` doc describes, and it bought nothing.
///
/// `i16` also happens to be the right *storage* width: narrowing `set` to `i8`
/// (the card data only ever sets values 2–10) saves **zero bytes**, because
/// Rust pads the struct to the alignment of the widest field — `i16`+`i8` and
/// `i16`+`i16` are both 4 bytes. Verified, not assumed. Only `i8`+`i8` would
/// halve it, and `additive` cannot safely be an `i8`: it is `saturating_add`-
/// accumulated across every card and ability in a game, and a wide stack is
/// exactly the case a wrapping `i8` would turn into a sign flip.
///
/// Consumers that genuinely need a wider number — a sum over many cards, a
/// score total, a bot feature — should widen at the point of accumulation with
/// `i32::from(..)` or `CountCast`, not by widening this type.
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

// Makes the width decision above enforceable rather than advisory. The
// `i16`+`i16` layout is 4 bytes; widening either field to `i32` would make it
// 8 and pay a rehash of every modifier map, and — the real cost — would let
// the `as i32` traffic creep back in. If this stops compiling, that is the
// signal, not an obstacle to delete.
const _: () = assert!(core::mem::size_of::<ModifierEntry>() == 4);

impl core::fmt::Display for ModifierEntry {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}", self.total())
    }
}

/// Apply a card's need-heart modifiers to its per-colour requirement table.
///
/// This is the single definition of that rule. It lives here because
/// `ModifierEntry` lives here, and because the two places that need it are
/// three files apart: the live-success heart check
/// (`game_state::should_trigger_live_success`) and the live-log needs
/// (`turn::live::build_card_needs`). They had it written out twice.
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
    // survivor depended on `HashMap` iteration order: a set-modifier on one of
    // those colours could be applied or silently dropped, run to run.
    //
    // Fixed by walking the INDEX space rather than the map. Buckets are visited
    // in order, and within a bucket entries are visited by `as_str()` — the card
    // data's own name for the colour, so the tie-break is stable across builds
    // rather than depending on variant declaration order.
    //
    // Where the modifiers do not collide — every real card today — this is
    // identical to iterating the map. It only makes the collision case
    // deterministic, which is what the doc comment above was already promising
    // when it said an out-of-range colour is ignored rather than wrapping.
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
    /// Stays in the storage width. This used to widen to `i32`, and that one
    /// return type was the source of most of the crate's cast traffic: the
    /// storage is two `i16`s, so a caller adding a `u8` printed stat to the
    /// result had to write `printed as i32 + entry.total()` and then narrow
    /// the sum back with `saturate_u8`, at ~70 sites across 14 files. Keeping
    /// the sum in `i16` leaves exactly one widening — into `saturate_u8` — and
    /// makes the entry's natural range visible at the type.
    ///
    /// `saturating_add` rather than `+`: the two fields are independently
    /// `saturating_add`-accumulated, so their sum is not provably in `i16`.
    /// A wrapping sum would silently turn a large positive modifier into a
    /// negative one and invert a comparison; saturating keeps the direction
    /// of the overflow. Unreachable in play (modifiers are single-digit card
    /// deltas), but the type now says it cannot happen, so it must not wrap.
    #[inline]
    pub fn total(&self) -> i16 {
        self.set.saturating_add(self.additive)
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
    /// `i16`, the modifier width. This is a projected modifier — the same
    /// quantity `ModifierEntry` stores — so it was never a computed score and
    /// never needed a wider type.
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
/// It used to be folded into `constant_cost_bonuses`, which meant `effective_cost`
/// (and therefore every 「コストN以下」 / 「コストがそれぞれ異なる」 condition) saw
/// the member as cost+1. Keeping it in its own map makes the scope structural
/// rather than a convention every future cost reader has to remember.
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
/// Extracted to reduce the 99-field GameState struct.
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

impl GameModifiers {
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
            constant_cost_bonuses: HashMap::default(),
            constant_cost_set_bonuses: HashMap::default(),
            constant_baton_discount_grants: HashMap::default(),
            constant_score_bonuses: HashMap::default(),
            constant_heart_bonuses: HashMap::default(),
            constant_global_need_heart: Vec::new(),
            constant_stage_need_heart: Vec::new(),
            p1_constant_total_score_bonus: 0,
            p2_constant_total_score_bonus: 0,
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

    // ============== BLADE ==============

    pub fn add_blade_modifier(&mut self, card_id: i16, delta: i16) {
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
        match self.blade_modifiers.get(&card_id) {
            Some(e) if e.set != 0 => crate::constants::overridden_stat(e.set, e.additive),
            Some(e) => crate::constants::effective_stat(base, e.additive),
            None => base,
        }
    }

    /// Signed variant of [`Self::effective_blade`] for comparisons where a
    /// negative effective blade must survive without flooring at zero.
    pub fn effective_blade_signed(&self, card_id: i16, base: u8) -> i32 {
        match self.blade_modifiers.get(&card_id) {
            Some(e) if e.set != 0 => i32::from(e.set) + i32::from(e.additive),
            Some(e) => i32::from(base) + i32::from(e.additive),
            None => i32::from(base),
        }
    }

    pub fn set_blade_modifier(&mut self, card_id: i16, value: i16) {
        self.blade_modifiers.entry(card_id).or_default().set = value;
    }

    pub fn clear_blade_set_modifier(&mut self, card_id: i16) {
        if let Some(entry) = self.blade_modifiers.get_mut(&card_id) {
            entry.set = 0;
            if entry.additive == 0 && entry.set == 0 {
                self.blade_modifiers.remove(&card_id);
            }
        }
    }

    pub fn set_blade_type_modifier(&mut self, card_id: i16, blade_color: BladeColor) {
        self.blade_type_modifiers.insert(card_id, blade_color);
    }

    pub fn clear_blade_type_modifier(&mut self, card_id: i16) {
        self.blade_type_modifiers.remove(&card_id);
    }

    // ============== HEART ==============

    pub fn add_heart_modifier(&mut self, card_id: i16, color: HeartColor, delta: i16) {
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
        self.heart_override.insert(card_id, (color, count));
    }

    pub fn remove_heart_override(&mut self, card_id: i16) {
        self.heart_override.remove(&card_id);
    }

    pub fn set_heart_copy(&mut self, target_card_id: i16, source_card_id: i16) {
        self.heart_copy.insert(target_card_id, source_card_id);
    }

    pub fn get_heart_copy(&self, target_card_id: i16) -> Option<i16> {
        self.heart_copy.get(&target_card_id).copied()
    }

    // ============== SCORE ==============

    pub fn add_score_modifier(&mut self, card_id: i16, delta: i16) {
        let entry = self.score_modifiers.entry(card_id).or_default();
        entry.additive = entry.additive.saturating_add(delta);
    }

    pub fn remove_score_modifier(&mut self, card_id: i16, delta: i16) {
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
        self.score_modifiers.entry(card_id).or_default().set = value;
    }

    pub fn get_score_set_modifier(&self, card_id: i16) -> i16 {
        self.score_modifiers.get(&card_id).map_or(0, |e| e.set)
    }

    /// Single source of truth for a live card's effective score given its
    /// printed `base`: an active `set` override (`スコアはNになる`) replaces
    /// `base` and `additive` stacks on top, clamped to `[0, 255]`.
    pub fn effective_score(&self, card_id: i16, base: u8) -> u8 {
        match self.score_modifiers.get(&card_id) {
            Some(e) if e.set != 0 => crate::constants::overridden_stat(e.set, e.additive),
            Some(e) => crate::constants::effective_stat(base, e.additive),
            None => base,
        }
    }

    pub fn clear_score_set_modifier(&mut self, card_id: i16) {
        if let Some(entry) = self.score_modifiers.get_mut(&card_id) {
            entry.set = 0;
            if entry.additive == 0 {
                self.score_modifiers.remove(&card_id);
            }
        }
    }

    // ============== NEED HEART ==============

    pub fn add_need_heart_modifier(&mut self, card_id: i16, color: HeartColor, delta: i16) {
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
        if self.orientation_modifiers.get(&card_id) == Some(&card_orient) {
            return;
        }
        self.orientation_modifiers.insert(card_id, card_orient);
    }

    // ============== COST ==============

    pub fn add_cost_modifier(&mut self, card_id: i16, delta: i16) {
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

    /// The absolute set-override cost (コストはNになる) if one exists for the
    /// card, else None. A set override replaces the base cost entirely.
    /// The additive part only, excluding an absolute `set` override. Use this
    /// where a set override is applied separately (Q305: otherwise the 10 set
    /// by 「コストは10になる」 was added a second time as a constant increase).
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
        self.cost_modifiers.entry(card_id).or_default().set = value;
    }

    pub fn remove_cost_modifier_set(&mut self, card_id: i16) {
        if let Some(entry) = self.cost_modifiers.get_mut(&card_id) {
            entry.set = 0;
            if entry.additive == 0 {
                self.cost_modifiers.remove(&card_id);
            }
        }
    }

    pub fn get_orientation_modifier(&self, card_id: i16) -> Option<&str> {
        self.orientation_modifiers.get(&card_id).map(|o| o.as_str())
    }

    // ============== CLEAR ==============

    // ============== DELAYED CANNOT ACTIVATE ==============

    /// Add a per-card "cannot activate" flag for N turns.
    pub fn add_delayed_cannot_active(&mut self, card_id: i16, turns: u8) {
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
    /// tiny, so a linear scan beats hashing (catalogue §4.9).
    pub fn tick_delayed_cannot_active_for(&mut self, owned: &[i16]) {
        self.delayed_cannot_active.retain(|&id, count| {
            if !owned.contains(&id) {
                return true;
            }
            *count = count.saturating_sub(1);
            *count > 0
        });
    }

    pub fn clear_all_for_card(&mut self, card_id: i16) {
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
        self.constant_baton_discount_grants.remove(&card_id);
        self.constant_score_bonuses.remove(&card_id);
        self.constant_heart_bonuses.remove(&card_id);
        self.heart_color_multiplier.remove(&card_id);
        self.heart_copy.remove(&card_id);
        self.delayed_cannot_active.remove(&card_id);
    }
}
