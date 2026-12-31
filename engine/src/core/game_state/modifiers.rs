use crate::core::constants::CountCast;
use super::{
    GameState, PendingOpponentLiveStartHeartMod, RevealType, RevealedCardMeta,
};
#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};
use crate::ability::enums::ZoneId;
use crate::core::types::TemporaryEffect;
use crate::{HashMap, HashSet};
use smallvec::SmallVec;

extern "C" {
    // Outputs to both debug console (svcOutputDebugString) AND top screen (consoleSelect+printf)
    fn _3ds_tdbg(msg: *const u8);
}

#[cfg(feature = "3ds")]
macro_rules! tdbg {
    ($($arg:tt)*) => {{
        let msg = format!($($arg)*);
        let s = format!("{}\0", msg);
        unsafe { _3ds_tdbg(s.as_ptr()); }
    }};
}
#[cfg(not(feature = "3ds"))]
macro_rules! tdbg {
    ($($arg:tt)*) => {};
}

mod success_zone;
mod constant_cost;
mod tracking;
mod accumulate;

/// Saturating `i16` accumulator update: constant layers can stack past
/// `i16::MAX`, where plain `+=` panics in debug builds and wraps in release.
#[inline]
fn add_constant_i16<K: Eq + core::hash::Hash>(
    map: &mut crate::HashMap<K, i16>,
    key: K,
    delta: i16,
) {
    let slot = map.entry(key).or_insert(0);
    *slot = slot.saturating_add(delta);
}

/// UI-only provenance string: empty (no alloc) when training has logs off.
#[inline]
fn ui_text(s: &str) -> String {
    if crate::core::runtime_flags::logging_enabled() {
        s.to_string()
    } else {
        String::new()
    }
}

/// UI-only per-source attribution accumulator. Sits beside [`ui_text`], which
/// already made the *strings* free when logs are off; this makes the
/// *containers* free too.
///
/// Every `*_sources` field on `GameModifiers` is read only by `game/display.rs`
/// (plus one display-only push in `turn/phases.rs`) — never by `ability/`,
/// `core/`, `turn/` or `bot/`. They exist so the UI can show WHERE a bonus came
/// from. But they were rebuilt on every `recalculate_constants`, which runs
/// twice per action: a `Vec` allocation plus growth reallocs each, for data no
/// engine code reads. `runtime_flags::action_display_enabled()` is already
/// consulted in 16 places — all in `game/game_setup.rs`; the layers that do the
/// re-derivation never asked.
///
/// A no-op `push` rather than nine `if` guards, so every call site reads exactly
/// as it did before. Off means never allocates, and `into_vec` yields empty.
///
/// **Do not move a reader for one of these fields into `core/` or `ability/`.**
/// That makes the gate unsound and the compiler will not catch it.
enum DisplaySources {
    On(Vec<crate::core::game_modifiers::BonusSource>),
    Off,
}

impl Default for DisplaySources {
    fn default() -> Self {
        Self::Off
    }
}

impl DisplaySources {
    #[inline]
    fn new() -> Self {
        if crate::core::runtime_flags::action_display_enabled() {
            DisplaySources::On(Vec::new())
        } else {
            DisplaySources::Off
        }
    }

    /// C1 (POST_TECH_DEBT): the record is built inside the closure, so when
    /// this accumulator is Off the caller's argument expressions (color
    /// `String` clones at six sites) never evaluate. When On, the closure
    /// builds exactly the record the eager form built.
    #[inline]
    fn push(
        &mut self,
        make: impl FnOnce() -> crate::core::game_modifiers::BonusSource,
    ) {
        if let DisplaySources::On(v) = self {
            v.push(make());
        }
    }

    #[inline]
    fn into_vec(self) -> Vec<crate::core::game_modifiers::BonusSource> {
        match self {
            DisplaySources::On(v) => v,
            DisplaySources::Off => Vec::new(),
        }
    }
}

/// UI-only kind label for BonusSource.
#[inline]
fn ui_kind(s: &str) -> String {
    ui_text(s)
}

/// Does `requirement` name `slot`? This is only the comparison — the
/// position vocabulary itself lives in
/// `core::types::stage_position_index` (`STAGE_AREA_WIRE`), its single source
/// of truth. "front", an unstated position and a card that is not on stage all
/// read as "does not name this slot"; callers decide whether that means pass.
fn slot_named(requirement: &str, slot: Option<u8>) -> bool {
    slot.is_some_and(|s| {
            crate::types::stage_position_index(requirement) == Some(usize::from(s))
    })
}

/// Every accumulator the 常時 registration pass builds.
///
/// These were a dozen separate locals threaded through one ~550-line loop, which is what
/// blocked extracting the accumulation half of `recalculate_constants`: a helper needs ten
/// `&mut` arguments, and ten `&mut` arguments plus `&mut self` do not borrow-check. One
/// local struct keeps `&mut self` and `&mut acc` disjoint, so the accumulation can become
/// a real method taking both.
///
/// Grouping only — no behaviour change. Three of the buffers come off `self`'s scratch
/// pool so the steady state still allocates nothing; the other four never had a scratch
/// buffer and still allocate only when first pushed, exactly as the locals did. The
/// round-trip deliberately lives in `take_from` rather than a field initialiser because
/// the scratch fields are `mem::take`-shaped and must come back even on an early return.
struct ConstantAccum {
    exp_blade: HashMap<i16, i16>,
    /// Absolute blade-count overrides from constant `set_blade_count`
    /// ("ブレードの数はNつになる"), committed to the `set` channel of
    /// `mods.blade_modifiers` rather than faked as an additive delta.
    exp_blade_set: HashMap<i16, i16>,
    exp_score: HashMap<i16, i16>,
    exp_heart: HashMap<i16, HashMap<String, i16>>,
    exp_prohibition: Vec<crate::core::types::Prohibition>,
    exp_delayed_gained_effects: SmallVec<[(i16, crate::card::AbilityEffect); 2]>,
    expected_gained_texts: HashMap<i16, Vec<String>>,
    exp_global_need_heart: Vec<(i16, String, i16)>,
    exp_blade_sources: DisplaySources,
    exp_heart_sources: DisplaySources,
    exp_global_nh_sources: DisplaySources,
    p1_constant_score_bonus: i16,
    p2_constant_score_bonus: i16,
    /// ver.1.09 / PL!-bp8-013-N: constant 「…成功ライブカード置き場にあるライブ
    /// カードのスコアの合計を参照するとき…その合計の値を＋２する」 reference
    /// bonus, keyed per player (target = "success_zone_score_ref").
    p1_success_zone_score_ref_bonus: i16,
    p2_success_zone_score_ref_bonus: i16,
    /// ver.1.09 / PL!HS-bp8-008-P: the 常時 half of `cannot_wait_by_effect`,
    /// rebuilt from scratch on every pass and committed into
    /// `GameState::constant_wait_immune_members`.
    constant_wait_immune: SmallVec<[(i16, String); 8]>,
    /// ver.1.09 / PL!-bp8-001-P: `modify_required_hearts` printed as a 常時 on a
    /// STAGE card, targeting live cards in the live zone. Rebuilt from scratch
    /// on every pass and committed into `mods.constant_stage_need_heart`.
    exp_constant_need_heart: Vec<(i16, String, i16)>,
    exp_constant_nh_sources: DisplaySources,
    jyouji_statuses: Vec<crate::types::ConstantAbilityStatus>,
}

impl ConstantAccum {
    /// Take every accumulator off the shared scratch pool, cleared.
    fn take_from(gs: &mut GameState) -> Self {
        gs.constant_cannot_activate_members.clear();
        gs.constant_cannot_play_members.clear();
        Self {
            exp_blade: core::mem::take(&mut gs.scratch_exp_blade),
            exp_blade_set: HashMap::default(),
            exp_score: core::mem::take(&mut gs.scratch_exp_score),
            exp_heart: core::mem::take(&mut gs.scratch_exp_heart),
            // No scratch buffer exists for these; they allocate only when first pushed,
            // exactly as the locals they replace did.
            exp_prohibition: Vec::new(),
            exp_delayed_gained_effects: SmallVec::new(),
            expected_gained_texts: HashMap::default(),
            exp_global_need_heart: Vec::new(),
            exp_blade_sources: DisplaySources::new(),
            exp_heart_sources: DisplaySources::new(),
            exp_global_nh_sources: DisplaySources::new(),
            p1_constant_score_bonus: 0,
            p2_constant_score_bonus: 0,
            p1_success_zone_score_ref_bonus: 0,
            p2_success_zone_score_ref_bonus: 0,
            constant_wait_immune: SmallVec::new(),
            exp_constant_need_heart: Vec::new(),
            exp_constant_nh_sources: DisplaySources::new(),
            jyouji_statuses: Vec::new(),
        }
        .cleared()
    }

    /// Empty every buffer. The three scratch-backed maps come off the pool with stale
    /// contents — the locals they replace cleared them immediately after `mem::take`, and
    /// that has to keep happening or a previous game's constants leak into this one.
    fn cleared(mut self) -> Self {
        self.exp_blade.clear();
        self.exp_score.clear();
        self.exp_heart.clear();
        self
    }
}

/// Walk a 常時 `sequential` tree down to its actionable leaves.
///
/// Returns each leaf with its nearest enclosing sequential wrapper. A per-unit
/// clause is often declared on the WRAPPER rather than on the leaves it scales:
/// 「…1枚につき、＋２し、heart01 ブレードを得る」 parses to
/// `sequential[modify_cost(per_unit), sequential[gain blade, gain heart](per_unit)]`.
/// Looking only one level deep saw the second `sequential` instead of the gains,
/// so the whole aura was silently dropped.
fn collect_constant_sequential_leaves<'a>(
    actions: &'a [crate::Arc<crate::card::AbilityEffect>],
    wrapper: Option<&'a crate::card::AbilityEffect>,
    out: &mut Vec<(
        &'a crate::card::AbilityEffect,
        Option<&'a crate::card::AbilityEffect>,
    )>,
) {
    for sub in actions {
        if sub.action == crate::ability::enums::ActionType::Sequential {
            if let Some(inner) = sub.actions() {
                collect_constant_sequential_leaves(inner, Some(sub.as_ref()), out);
            }
        } else {
            out.push((sub.as_ref(), wrapper));
        }
    }
}

/// Scale one 常時 sequential leaf's printed amount by its own (or inherited)
/// per-unit clause. A leaf with no per-unit clause keeps its printed amount, so
/// the seven other 常時 sequential abilities in the corpus are unchanged.
fn constant_sequential_units(
    gs: &GameState,
    card_id: i16,
    per_unit: Option<&crate::card::AbilityEffect>,
    base: u8,
) -> i16 {
    let Some(pu) = per_unit else {
        return i16::from(base);
    };
    let host_cost = gs.constant_host_cost(card_id);
    let player = gs.constant_per_unit_player(card_id, pu.target.as_deref());
    crate::ability::util::constant_per_unit_units(
        pu,
        player,
        &gs.card_database,
        &gs.mods.orientation_modifiers,
        &gs.mods,
        card_id,
        host_cost,
    )
    .saturating_mul(i16::from(base))
}

impl GameState {
    /// Compute the opponent-front targets for a constant "正面のエリア" (front area)
    /// ability. Given the activating card's stage slot, mirrors to the opponent's
    /// slot via MemberArea::front_area (your left ↔ opp right, center ↔ center,
    /// right ↔ opp left) and applies the effect's card filter (cost_limit etc.).
    /// Returns an empty vec when no qualifying member occupies the front slot.
    fn constant_front_targets(
        &self,
        cid: i16,
        effect: &crate::card::AbilityEffect,
    ) -> Vec<i16> {
        use crate::zones::MemberArea;
        let (is_p1, area) = if let Some(pos) =
            self.player1.stage.stage.iter().position(|&x| x == cid)
        {
            (true, MemberArea::from_index(pos))
        } else if let Some(pos) = self.player2.stage.stage.iter().position(|&x| x == cid) {
            (false, MemberArea::from_index(pos))
        } else {
            return Vec::new();
        };
        let Some(area) = area else {
            return Vec::new();
        };
        let opp_area = area.front_area();
        let opp_stage = if is_p1 {
            &self.player2.stage.stage
        } else {
            &self.player1.stage.stage
        };
        let opp_cid = opp_stage[opp_area.to_index()];
        if opp_cid == -1 {
            return Vec::new();
        }
        let filter = effect.filter_subset();
        if filter.matches(&self.card_database, opp_cid, false) {
            vec![opp_cid]
        } else {
            Vec::new()
        }
    }


    /// Grant blade to host members from constant under-card abilities.
    /// A first-class phase of the constant derivation: writes into the same
    /// `ConstantAccum` as the main stage loop so no separate commit path exists.
    #[cfg(not(feature = "no_std"))]
    fn grant_under_card_constant_blades(&mut self, acc: &mut ConstantAccum) {
        for (under_cid, host) in self
            .player1
            .stage
            .under_cards_with_hosts()
            .into_iter()
            .chain(self.player2.stage.under_cards_with_hosts())
        {
            let card = match self.card_database.get_card(under_cid) {
                Some(c) => c,
                None => continue,
            };
            for (ab_idx, ar) in card.abilities.iter().enumerate() {
                // Borrow, don't own: read-only predicate, and `resolve()` is an
                // atomic RMW on a cache line shared by every worker thread.
                let ability_owned;
                let ability = crate::resolve_ability!(ar, ability_owned);
                if !GameState::ability_matches_trigger(
                    &ability,
                    &crate::game_state::AbilityTrigger::Constant,
                ) {
                    continue;
                }
                let Some(ref effect) = ability.effect else {
                    continue;
                };
                crate::core::runtime_flags::trace_resolve_card(
                    &self.card_database,
                    under_cid,
                    ab_idx,
                    "constant",
                );
                if effect.action != crate::ability::enums::ActionType::GainResource
                    || !matches!(effect.filter().resource.as_deref(), Some("blade"))
                {
                    continue;
                }
                let Some(ref cond) = effect.condition else {
                    continue;
                };
                // Only under-member-scoped grants route to the host; a generic
                // constant gain on an under-card has no such meaning.
                if cond.get_location() != Some("under_member") {
                    continue;
                }
                let Some(groups) = cond.get_group_names() else {
                    continue;
                };
                // Condition met iff this card is under a host of the group.
                if !crate::ability::util::card_matches_any_group(
                    &self.card_database,
                    host,
                    groups,
                ) {
                    continue;
                }
                let count = effect.filter().resource_icon_count
                    .unwrap_or(effect.count.unwrap_or(1))
                    as i16;
                add_constant_i16(&mut acc.exp_blade, host, count);
                acc.exp_blade_sources.push(|| crate::core::game_modifiers::BonusSource::new(
                    under_cid,
                    ui_text(&effect.text),
                    host,
                    count,
                    None,
                    ui_kind("blade"),
                ));
            }
        }
    }

    /// How many cards `counted` is worth when a card counted by `counting_card`'s
    /// effect is counted — normally 1.
    ///
    /// PL!-pb2-041-L 春情ロマンティック: 「自分の『lily white』のカードの効果によって、
    /// 自分の成功ライブカード置き場にあるカードの枚数を数えるとき、このカードは2枚と
    /// して扱う」. The weight applies only to effects in a listed group, and only while
    /// the rule's own condition holds (the card is in the success live zone — which,
    /// when counting that zone, it is by definition).
    pub fn count_as_multiple_weight(&self, counted: i16, counting_card: Option<i16>) -> u32 {
        // "Which card is counting" is the card whose ability is running. Read it from
        // the ability queue first: `activating_card` is frequently unset while a
        // condition is evaluated, and the count belongs to the effect, not to
        // whatever card happens to be marked active.
        let counting_card = counting_card
            .filter(|&c| c != -1)
            .or_else(|| {
                self.ability_queue
                    .current_entry()
                    .and_then(|e| e.card_id)
                    .filter(|&c| c != -1)
            })
            .or(self.activating_card)
            .filter(|&c| c != -1);
        let Some(counting) = counting_card else {
            return 1;
        };
        let card = match self.card_database.get_card(counted) {
            Some(c) => c,
            None => return 1,
        };
        for ar in &card.abilities {
            // Borrow, don't own — read-only trigger/effect field checks.
            let ability_owned;
            let ability = crate::resolve_ability!(ar, ability_owned);
            if !ability
                .triggers
                .as_ref()
                .is_some_and(|t| t.contains(crate::triggers::CONSTANT))
            {
                continue;
            }
            let Some(effect) = ability.effect.as_ref() else {
                continue;
            };
            if effect.action != crate::ability::enums::ActionType::CountAsMultiple {
                continue;
            }
            // The rule's own condition — for this card, "is in the success live zone".
            let cond_met = {
                use crate::ability::condition::ConditionContext;
                let owner = self.owner_of_card(counted);
                let ctx = ConditionContext::new_with_self(self, owner);
                effect
                    .condition
                    .as_ref()
                    .is_none_or(|c| ctx.evaluate_condition(c))
            };
            if !cond_met {
                continue;
            }
            // `counted_by` is the list of groups whose effects SEE the weight. An
            // empty list means any effect sees it. Borrowed, not cloned: this runs
            // once per card in the zone on the count path, and the deep copy
            // (a Vec plus one String per group) was pure waste — `effect` borrows
            // `card_database`, not `self`, so the borrow lives for the whole block.
            let seen_by: &[String] = match effect.filter().counted_by.as_deref() {
                Some(v) => v.as_slice(),
                None => &[],
            };
            if !seen_by.is_empty() {
                let ok = seen_by
                    .iter()
                    .any(|g| crate::ability::util::card_matches_group_str(
                        &self.card_database,
                        counting,
                        Some(g.as_str()),
                    ));
                if !ok {
                    continue;
                }
            }
            return u32::from(effect.filter().count_as.unwrap_or(2).max(1));
        }
        1
    }

    /// Count of a zone, honouring any `count_as_multiple` weights on the cards in it.
    ///
    /// `counting_card` is the card whose effect is asking — the weight only applies to
    /// the groups that card belongs to. `group_names` filters which cards are counted
    /// at all, exactly as the unweighted path does.
    pub fn weighted_zone_count(
        &self,
        cards: &[i16],
        card_type: Option<&str>,
        group_names: Option<&[String]>,
        counting_card: Option<i16>,
    ) -> u32 {
        let card_db = &self.card_database;
        // An empty card_type means "any", not "matches the empty type" — passing
        // Some("") through would match nothing and silently count zero cards.
        let ct = card_type.filter(|c| !c.is_empty());
        cards
            .iter()
            .filter(|&&cid| {
                if cid == -1 {
                    return false;
                }
                if let Some(ct) = ct {
                    if !crate::ability::util::card_matches_type(card_db, cid, Some(ct)) {
                        return false;
                    }
                }
                if let Some(groups) = group_names {
                    if !groups.is_empty()
                        && !groups.iter().any(|g| {
                            crate::ability::util::card_matches_group_str(card_db, cid, Some(g))
                        })
                    {
                        return false;
                    }
                }
                true
            })
            .map(|&cid| self.count_as_multiple_weight(cid, counting_card))
            .sum()
    }

    /// Does an on-stage `replacement_appear_wait` rule hold `incoming` in wait as it
    /// appears in `area_idx`?
    ///
    /// PL!-pb2-002-PP 絢瀬絵里 — 「このメンバーの正面のエリアには、元々持つハートの数が
    /// 4つ以下のメンバーは、ウェイト状態で登場する」. It is a REPLACEMENT rule, so it is
    /// resolved once here at placement rather than in the constant scan: a constant
    /// would re-apply on every recalculation and the member could never leave wait.
    ///
    /// 「正面のエリア」 is read as the CENTRE area for every stage slot, which is the
    /// reading recorded in docs/PBLL02_ABILITY_REVIEW.md — the card does not say
    /// which area 正面 is for a member standing in a side slot, and this is the
    /// conservative reading of the printed text.
    ///
    /// The rule applies to ANY member appearing there, on either side, so both stages
    /// are scanned.
    pub fn replacement_appear_wait_applies(&self, incoming: i16, area_idx: usize) -> bool {
        let Some(card) = self.card_database.get_card(incoming) else {
            return false;
        };
        if !card.is_member() {
            return false;
        }
        let printed_hearts: u8 = card
            .base_heart
            .as_ref()
            .map(|bh| bh.hearts.values().fold(0u8, |a, n| a.saturating_add(*n)))
            .unwrap_or(0);
        // 正面 resolves to the centre area for every stage slot. See the doc comment.
        const FRONT_SLOT: usize = 1;
        let _ = FRONT_SLOT;

        for player in [&self.player1, &self.player2] {
            for &stage_id in player.stage.stage.iter() {
                if stage_id == -1 {
                    continue;
                }
                // The card being placed cannot be its own host. Without this, the
                // host's own rule matched her on the very turn she arrived (she is on
                // the stage by the time the check runs) and she entered in wait —
                // which then disabled her rule for every other member afterwards.
                // A member is never in front of itself.
                if stage_id == incoming {
                    continue;
                }
                let Some(host) = self.card_database.get_card(stage_id) else {
                    continue;
                };
                for ar in &host.abilities {
                    // Borrow, don't own — read-only trigger/effect field checks.
                    let ability_owned;
                    let ability = crate::resolve_ability!(ar, ability_owned);
                    if !ability
                        .triggers
                        .as_ref()
                        .is_some_and(|t| t.contains(crate::triggers::CONSTANT))
                    {
                        continue;
                    }
                    let Some(effect) = ability.effect.as_ref() else {
                        continue;
                    };
                    if effect.action
                        != crate::ability::enums::ActionType::ReplacementAppearWait
                    {
                        continue;
                    }
                    // Host must still be active: a waited host's rule does not apply.
                    if self.mods.get_orientation_modifier(stage_id) == Some("wait") {
                        continue;
                    }
                    if let Some(pos) = effect.filter().position.as_deref() {
                        let pos_str = pos.get_position().unwrap_or("?");
                        let Some(slot) = crate::ability::util::stage_position_index(pos_str)
                        else {
                            continue;
                        };
                        // The rule governs the AREA the incoming member is entering.
                        // Comparing the host's own position against the host's own
                        // position is always true, so without comparing it to
                        // `area_idx` the rule applied to every area.
                        if slot != area_idx {
                            continue;
                        }
                    }
                    if let Some(ct) = effect.filter().card_type.as_ref() {
                        if *ct != crate::card::CardType::Member {
                            continue;
                        }
                    }
                    let limit = effect.filter().heart_total_limit;
                    if let Some(limit) = limit {
                        let op = effect.filter().heart_total_operator.as_deref().unwrap_or("<=");
                        if !crate::ability::util::compare_counts(
                            Some(op),
                            printed_hearts,
                            limit,
                        ) {
                            continue;
                        }
                    } else if effect.filter().blade_limit.is_some() {
                        // A blade-bounded variant is not modelled; do not guess.
                        continue;
                    }
                    return true;
                }
            }
        }
        false
    }

    fn collect_reusable_constant_stage_effect_ids(&self, ids: &mut Vec<(i16, usize)>) {
        for cid in self
            .player1
            .stage
            .stage
            .iter()
            .chain(self.player2.stage.stage.iter())
            .copied()
            .filter(|cid| *cid != -1)
        {
            // Dense flag first: skip the whole ability walk for a card that
            // carries no 常時 ability (most of the board). Gained abilities
            // below are checked separately, so the skip only guards the
            // printed list. `None` (index never built) keeps the old walk.
            if self.card_database.constant_ability_flag(cid) != Some(false) {
                if let Some(card) = self.card_database.get_card(cid) {
                    for (idx, ar) in card.abilities.iter().enumerate() {
                        // `peek()` first: this is a read-only predicate over ~6 stage
                        // cards x ~3 abilities on every `recalculate_constants`, and
                        // `resolve()` would cost an `Arc::clone` (an atomic RMW on a
                        // line shared across all worker threads) per ability. The
                        // `resolve()` arm is the fallback for a not-yet-decoded slot
                        // on std, and the only path on `no_std` (no slot cache).
                        //
                        // Both arms compute the boolean rather than binding a
                        // reference: the `Arc` from `resolve()` is a temporary that
                        // dies at the end of the `let`, so `&*ar.resolve()` would
                        // dangle.
                        let constant_ability = match ar.peek() {
                            Some(a) => {
                                Self::ability_matches_trigger(
                                    a,
                                    &crate::game_state::AbilityTrigger::Constant,
                                ) && a.effect.is_some()
                            }
                            None => {
                                let a = ar.resolve();
                                Self::ability_matches_trigger(
                                    &a,
                                    &crate::game_state::AbilityTrigger::Constant,
                                ) && a.effect.is_some()
                            }
                        };
                        if constant_ability {
                            ids.push((cid, idx));
                        }
                    }
                }
            }
            for (gidx, ability) in self
                .gained_card_abilities
                .get(&cid)
                .into_iter()
                .flatten()
                .enumerate()
            {
                if Self::ability_matches_trigger(
                    ability,
                    &crate::game_state::AbilityTrigger::Constant,
                ) && ability.effect.is_some()
                {
                    ids.push((cid, crate::ability::types::GAINED_ABILITY_INDEX_BASE + gidx));
                }
            }
        }
    }

    /// The position + condition gate for one 常時 entry during registration.
    ///
    /// Split out of `recalculate_constants`, which was 782 lines and doing four separable
    /// things. This half only READS state, so it stands alone; the accumulation half is not
    /// extracted because it needs `activating_card` still set for target resolution and
    /// `resolve_dynamic_count`, which is why the caller saves and restores that field
    /// around BOTH halves.
    fn constant_entry_gate_met(
        &mut self,
        card_id: i16,
        ability_idx: usize,
        effect: &crate::card::AbilityEffect,
        entry_positions: &HashMap<i16, Option<u8>>,
    ) -> bool {
        // Both stages checked (D41): the pre-D41 else defaulted to P2
        // when the card was on neither stage. Callers iterate stage
        // entries so it was unreachable, but `None` (owner fallback in
        // the context) is the honest answer.
        let self_player = self
            .card_owner_seat(card_id)
            .map(|seat| self.seat_player(seat));
        let mut ctx = crate::ability::condition::ConditionContext::new_with_self(self, self_player);
        // Constant abilities register regardless of the current phase — the phase gate only
        // matters at trigger evaluation time, not during constant registration.
        ctx.skip_phase_gate = true;

        // `activation_position` ("左サイド,右サイド" etc.) is the AUTHORITATIVE gate when
        // present — 鬼塚夏美 SP-bp7-009 prints 「（この能力は左サイド/右サイドエリアにいる
        // 場合のみ発動する）」 and the parser encodes BOTH slots there. Checking only
        // `position` (which may name a single slot) broke the second listed side: moving
        // her right never re-granted heart02.
        let card_pos = entry_positions.get(&card_id).copied().flatten();
        let pos_ok = if let Some(act) = effect.filter().activation_position.as_deref() {
            // Any one of the listed sides satisfies the condition.
            act.split(',')
                .map(|p| p.trim())
                .any(|p| slot_named(p, card_pos))
        } else {
            // Otherwise the targeting rule, naming at most one slot. "front" and an
            // unstated position are not slot constraints.
            match effect.filter().position.as_deref().and_then(|p| p.get_position()) {
                Some(pos) if pos != "front" => slot_named(pos, card_pos),
                _ => true,
            }
        };
        if !pos_ok {
            return false;
        }
        let cond_met = effect
            .condition
            .as_ref()
            .is_none_or(|c| ctx.evaluate_condition(c));
        log::debug!(
            "[CONSTANT_CONDITION] zone=stage source={} ability={} action={} passes={}",
            card_id,
            ability_idx,
            effect.action,
            cond_met
        );
        cond_met
    }

    /// Apply the accumulated constant-effect scratch results onto the live
    /// modifier state: clear old constant-derived bonuses and re-apply the new
    /// ones (blade, score, per-player score bonus, heart, prohibition, and
    /// global need_heart).
    #[allow(clippy::too_many_arguments)]
fn commit_constant_results(&mut self, acc: &mut ConstantAccum) {
        // One accumulator crosses the derive/commit boundary instead of twelve
        // positional collections; each field is moved out with `mem::take` so
        // the caller retains ownership of fields committed later.
        let exp_blade = core::mem::take(&mut acc.exp_blade);
        let exp_blade_set = core::mem::take(&mut acc.exp_blade_set);
        let exp_score = core::mem::take(&mut acc.exp_score);
        let exp_heart = core::mem::take(&mut acc.exp_heart);
        let exp_prohibition = core::mem::take(&mut acc.exp_prohibition);
        let exp_global_need_heart = core::mem::take(&mut acc.exp_global_need_heart);
        let exp_blade_sources = core::mem::take(&mut acc.exp_blade_sources);
        let exp_heart_sources = core::mem::take(&mut acc.exp_heart_sources);
        let exp_global_nh_sources = core::mem::take(&mut acc.exp_global_nh_sources);
        let exp_constant_need_heart = core::mem::take(&mut acc.exp_constant_need_heart);
        let exp_constant_nh_sources = core::mem::take(&mut acc.exp_constant_nh_sources);
        let p1_constant_score_bonus = acc.p1_constant_score_bonus;
        let p2_constant_score_bonus = acc.p2_constant_score_bonus;
        // Blade
        tdbg!("RC:7 BLADE");
        let old_blade = core::mem::take(&mut self.mods.constant_blade_bonuses);
        if old_blade != exp_blade {
            for (cid, val) in &old_blade {
                self.mods.remove_blade_modifier(*cid, *val);
            }
            for (&cid, &val) in &exp_blade {
                self.mods.apply_stat_modifier(
                    crate::core::game_modifiers::StatChannel::Blade,
                    cid,
                    crate::core::game_modifiers::Modifier::Add(val),
                );
            }
        }
        self.mods.constant_blade_bonuses = exp_blade;
        self.mods.constant_blade_sources = exp_blade_sources.into_vec();
        let mut old_blade = old_blade;
        old_blade.clear();
        self.scratch_exp_blade = old_blade;

        // Constant `set_blade_count` overrides live on `ModifierEntry.set`,
        // separate from the additive channel. Clear stale overrides before
        // installing new ones; `clear_blade_set_modifier` leaves additive
        // bonuses intact.
        let old_blade_set = core::mem::take(&mut self.mods.constant_blade_set_bonuses);
        if old_blade_set != exp_blade_set {
            for cid in old_blade_set.keys() {
                if !exp_blade_set.contains_key(cid) {
                    self.mods.clear_blade_set_modifier(*cid);
                }
            }
            for (&cid, &value) in &exp_blade_set {
                self.mods.apply_stat_modifier(
                    crate::core::game_modifiers::StatChannel::Blade,
                    cid,
                    crate::core::game_modifiers::Modifier::Set(value),
                );
            }
        }
        self.mods.constant_blade_set_bonuses = exp_blade_set;

        // Score
        tdbg!("RC:9 SCORE");
        let mut old_score = core::mem::take(&mut self.mods.constant_score_bonuses);
        if old_score != exp_score {
            for (cid, val) in &old_score {
                self.mods.remove_score_modifier(*cid, *val);
            }
            for (&cid, &val) in &exp_score {
                self.mods.apply_stat_modifier(
                    crate::core::game_modifiers::StatChannel::Score,
                    cid,
                    crate::core::game_modifiers::Modifier::Add(val),
                );
            }
        }
        if log::log_enabled!(log::Level::Debug) && old_score != exp_score {
            log::debug!("[CONSTANT_SCORE] per-card bonuses: {:?} -> {:?}", old_score, exp_score);
        }
        self.mods.constant_score_bonuses = exp_score;
        old_score.clear();
        self.scratch_exp_score = old_score;

        // Per-player global score bonus (from GainAbility modify_score)
        if log::log_enabled!(log::Level::Debug)
            && (self.mods.p1_constant_total_score_bonus != p1_constant_score_bonus
                || self.mods.p2_constant_total_score_bonus != p2_constant_score_bonus)
        {
            log::debug!(
                "[CONSTANT_SCORE] live-total bonus: p1 {} -> {}, p2 {} -> {}",
                self.mods.p1_constant_total_score_bonus, p1_constant_score_bonus,
                self.mods.p2_constant_total_score_bonus, p2_constant_score_bonus
            );
        }
        // Plain assignment (both values are already `i16` — no narrowing
        // conversion is involved; see `set_constant_total_score_bonuses`).
        self.mods
            .set_constant_total_score_bonuses(p1_constant_score_bonus, p2_constant_score_bonus);

        // Heart — clear old constant heart modifiers first, then re-apply new ones.
        tdbg!("RC:10 HEART");
        // Must drain the OLD map so bonuses from cards that left the stage are removed.
        {
            let mut old_heart = core::mem::take(&mut self.mods.constant_heart_bonuses);
            if old_heart != exp_heart {
                for (cid, cols) in &old_heart {
                    for (color_str, &delta) in cols {
                        let hc = crate::card::parse_heart_color(color_str);
                        self.mods.remove_heart_modifier(*cid, hc, delta);
                    }
                }
                for (cid, cols) in &exp_heart {
                    for (color_str, delta) in cols {
                        let hc = crate::card::parse_heart_color(color_str);
                        self.mods.add_heart_modifier(*cid, hc, *delta);
                    }
                }
            }
            old_heart.clear();
            self.scratch_exp_heart = old_heart;
        }
        self.mods.constant_heart_bonuses = exp_heart;
        // Q353 — standing recolour conversions (Solitude Rain): shift any
        // INCREASE in a converted member's constant source-colour bonuses
        // (above the snapshot taken when the recolour resolved) from the
        // source colour to the destination colour. Decreases unshift, so
        // the member's total hearts always equal base + constants, with
        // the constant-derived source hearts recoloured. One-shot gained
        // hearts never enter `constant_heart_bonuses`, so Q333's
        // "gained after resolution keeps its colour" is untouched.
        {
            let mods = &mut self.mods;
            let mut adjustments: Vec<(i16, crate::card::HeartColor, crate::card::HeartColor, i16)> =
                Vec::new();
            for conv in mods.heart_recolour_conversions.iter_mut() {
                for (src, snap, shifted) in conv.per_source.iter_mut() {
                    let cur = mods
                        .constant_heart_bonuses
                        .get(&conv.card_id)
                        .map(|cols| {
                            cols.iter()
                                .filter(|(cs, _)| {
                                    crate::card::parse_heart_color(cs) == *src
                                })
                                .map(|(_, d)| *d)
                                .sum::<i16>()
                        })
                        .unwrap_or(0);
                    // No floor at 0 (review finding): when the constant
                    // falls BELOW its snapshot level, the snapshot dest
                    // credit contains hearts whose constant has since
                    // vanished — the shift must go negative to give them
                    // back, or displayed hearts over-count by (snap − cur).
                    let want = cur - *snap;
                    let delta = want - *shifted;
                    *shifted = want;
                    if delta != 0 {
                        adjustments.push((conv.card_id, *src, conv.dest, delta));
                    }
                }
            }
            for (cid, src, dest, delta) in adjustments {
                log::debug!(
                    "[Q353] standing recolour shift card={} {:?}->{:?} delta={}",
                    cid,
                    src,
                    dest,
                    delta
                );
                mods.add_heart_modifier(cid, src, -delta);
                mods.add_heart_modifier(cid, dest, delta);
            }
        }
        self.mods.constant_heart_sources = exp_heart_sources.into_vec();

        tdbg!("RC:11 PROHIBITION");
        // Apply restriction effects from constant abilities.
        // ConstRestriction entries are cleared and re-added on each recalculate call.
        self.prohibition_effects
            .retain(|p| !p.is_const_restriction());
        for p in &exp_prohibition {
            self.prohibition_effects.push(p.clone());
        }

        tdbg!("RC:12 GLOBAL_NEED_HEART");
        // Clear old constant global need_heart modifiers, then re-apply new ones.
        let old_global_nh = core::mem::take(&mut self.mods.constant_global_need_heart);
        if old_global_nh != exp_global_need_heart {
            for (card_id, color_str, delta) in &old_global_nh {
                let hc = crate::card::parse_heart_color(color_str);
                self.mods
                    .add_need_heart_modifier(*card_id, hc, -*delta);
            }
            for (card_id, color_str, delta) in &exp_global_need_heart {
                let hc = crate::card::parse_heart_color(color_str);
                self.mods
                    .add_need_heart_modifier(*card_id, hc, *delta);
            }
        }
        self.mods.constant_global_need_heart = exp_global_need_heart;
        self.mods.constant_need_heart_sources = exp_global_nh_sources.into_vec();
        tdbg!("RC:12b GLOBAL_NEED_HEART_DONE");

        // Same subtract-then-re-add contract for the STAGE-side 常時
        // `modify_required_hearts` (PL!-bp8-001-P). Kept separate from the
        // global list so neither pass can undo the other's deltas.
        let old_stage_nh = core::mem::take(&mut self.mods.constant_stage_need_heart);
        if old_stage_nh != exp_constant_need_heart {
            for (card_id, color_str, delta) in &old_stage_nh {
                let hc = crate::card::parse_heart_color(color_str);
                self.mods.add_need_heart_modifier(*card_id, hc, -*delta);
            }
            for (card_id, color_str, delta) in &exp_constant_need_heart {
                let hc = crate::card::parse_heart_color(color_str);
                self.mods.add_need_heart_modifier(*card_id, hc, *delta);
            }
        }
        self.mods.constant_stage_need_heart = exp_constant_need_heart;
        self.mods.constant_stage_need_heart_sources = exp_constant_nh_sources.into_vec();
    }

    /// Re-evaluate all constant (常時) abilities on all stage members.
    /// Handles gain_resource(blade, heart), modify_score, modify_cost.
    /// Clears old constant-derived values and re-applies those whose conditions pass.
    ///
    /// NOTE: deliberately runs unconditionally (no staleness gating). Constant
    /// ability *conditions* read live state (energy counts, positions, success
    /// zone) that mutates on paths a dirty-flag scheme cannot see (e.g. paying
    /// energy costs); gating breaks 51 tests (wien dynamic energy, ruby front
    /// blade, ayumu/ayumu-style zone-leave constants).
    ///
    /// A fast path skipping this pass when no 常時 is derivable was attempted three times
    /// and reverted each time. The approach is RIGHT — the gate has to be built from this
    /// pass's own discovery, because `gain_ability` grants 常時 that never appear in
    /// `card.abilities` — and the failures narrowed as the discovery set narrowed:
    ///
    ///   * a `CardDatabase` index over PRINTED abilities -> 68 failures: it missed gained
    ///     常時 entirely, and the success live card zone;
    ///   * `collect_reusable_constant_stage_effect_ids` (printed stage AND gained in one
    ///     call) + success zone + `collect_constant_hand_effect_ids` -> 5 failures, and
    ///     still 5 after the success zone stopped consulting the index.
    ///
    /// The two survivors are PLAY-COST reductions no collector above names:
    /// `pb2_optional_two_distinct_printemps_wait_costs_two_less` and
    /// `hand_card_cost_reduced_by_hand_count`. Both are consumed by
    /// `recalculate_constant_cost_modifiers_with_ids`, whose only inputs are `stage_ids`
    /// and `hand_ids` — so either a 常時 reaches it by a path bypassing both, or
    /// `collect_constant_hand_effect_ids` does not see a 常時 whose effect merely READS the
    /// hand count. Whoever finishes this starts from those two tests and reads outward
    /// from `recalculate_constant_cost_modifiers_with_ids`, not from the card database.
    /// That mistake was made twice here.
    /// Does any of `cards` carry a 常時 ability?
    ///
    /// **Two O(1) lookups per card, not an ability walk.** The soundness question and the
    /// speed question are separate here:
    ///
    /// * Soundness: a printed-ability index alone is WRONG, because `gain_ability` grants
    ///   常時 that never appear in `card.abilities`. An index-only gate failed 68 tests.
    ///   So this asks the index OR `gained_constant_for`, which covers both — that pairing
    ///   is what makes it sound, and it is why the index is used as a *term* here rather
    ///   than as the answer.
    /// ── No skip gate, and that is now a MEASURED decision rather than a guess ──
    ///
    /// Five attempts, all recorded, all failing on the same root cause until the last
    /// one: **under-counting the sources.** `recalculate_constants` derives from FIVE
    /// independent sources —
    ///
    /// 1. printed 常時 on a stage slot      \
    /// 2. gained 常時 (`gain_ability`)      } -> `entries`, which walks stage SLOTS only
    /// 3. hand-resident cost modifiers       -> `hand_ids`
    /// 4. the live and success zones        -> Part B below
    /// 5. a card UNDER a stage member       -> in no zone collection at all
    ///
    /// — and each omitted source produced failures that named itself. Attempt 2 missed
    /// (4) and cost 17 failures; attempt 4 missed (5) and cost 7; and attempt 5, the
    /// first to check all five exhaustively, passed the whole suite on its second
    /// correction (the flag also has to include (5), or a departing host skips the pass
    /// that removes its blade — `under_liella_host_blade_leaving_removes_blade`).
    ///
    /// Attempt 5 is sound, its gate is free (six emptiness tests on already
    /// materialised slices), and its skip rate is **13.4%**. It measures at **+0.2% —
    /// noise.** So the correct gate is worth nothing, and that is the useful result:
    ///
    /// **this pass is already cheap when there is nothing to do.**
    ///
    /// The obvious estimate said otherwise — 13.4% of ~3.5 us of "skippable work" is
    /// ~2.6% of engine time — but the estimate assumed the empty case still costs 3.5 us.
    /// It does not. `recalculate_constant_cost_modifiers_with_ids` iterates
    /// `stage_ids.chain(hand_ids)`, so on the very inputs the gate tests for emptiness it
    /// is already doing nothing; its 1.52 us average is carried by the 86% of calls that
    /// are NOT empty, which a gate cannot touch. What the gate skips is the clearing and
    /// the bookkeeping, and those are cheap.
    ///
    /// So the fat is only in the NON-empty case, and the only lever that reaches it is
    /// making the per-常時 evaluation cheaper — which is the same work whether or not a
    /// card is on the board. An incremental constant-source count (O(1) and complete by
    /// construction) was the remaining idea and is unnecessary: the gate it would feed is
    /// already worth nothing.
    ///
    /// Measurement note: trust the skip RATE, never gps. It is deterministic and
    /// per-mechanism; gps is not comparable across builds because a faster engine fits
    /// more games into the same warmup window.
    /// Measurement note, and the reason the phase table above is not the whole story:
    /// **each `Timer::start` in this function costs ~0.44 us.** Measured by adding two
    /// more and watching the pass go from 5.53 us to 6.40 us — +0.87 us for two timers.
    ///
    /// That is the same order as most of the phases it is measuring: a pass at ~5-6 us
    /// is roughly one timer. So the per-phase figures are each inflated by about that
    /// amount (`cost_mods` 1.48 -> ~1.04 true, `main_loop` 0.54 -> ~0.10 true), the
    /// residual "unaccounted" gap is largely the timers themselves, and adding
    /// instrumentation to find the remaining cost costs more than what it finds.
    ///
    /// It also explains a pattern worth keeping: eleven separate micro-optimisations of
    /// this pass measured between -5% and +5%, i.e. nothing, while the profile kept
    /// showing a 20% hotspot. They were all being measured through an instrument that
    /// costs ~0.44 us per reading, on a function with ~0.5 us of real work outside them.
    ///
    /// What to trust is the skip RATE and the end-to-end `mean_aps`, both of which are
    /// read outside this function. gps is not comparable across builds because a faster
    /// engine fits more games into the same warmup window.
    #[inline(never)]
    /// The stage whose units a per-unit constant counts: the opposing side when
    /// `target: "opponent"` (相手のステージにいる…), otherwise the host's own side.
    fn constant_per_unit_player(
        &self,
        card_id: i16,
        target: Option<&str>,
    ) -> &crate::player::Player {
        let host_on_p1 = self.card_owner_seat(card_id) == Some(0);
        match target {
            Some("opponent") => {
                if host_on_p1 {
                    &self.player2
                } else {
                    &self.player1
                }
            }
            _ => {
                if host_on_p1 {
                    &self.player1
                } else {
                    &self.player2
                }
            }
        }
    }

    /// Effective (displayed) cost of a card, including constant cost modifiers.
    ///
    /// Used by cost-keyed per-unit constants (「このメンバーのコストNにつき」).
    /// Matches `crate::constants::floored_cost` so the blade count agrees with
    /// the cost the player sees; an absolute `set` override wins over additive
    /// modifiers just as it does when the cost is displayed.
    fn constant_host_cost(&self, card_id: i16) -> u8 {
        let base = self
            .card_database
            .get_card(card_id)
            .and_then(|c| c.cost)
            .unwrap_or(0);
        self.mods.effective_cost(card_id, base)
    }

    /// E3 extraction: the former prologue of `recalculate_constants` --
    /// scratch takes, constant-effect collection, accumulator take and the
    /// `entry_positions` build. Kept verbatim (incl. phase-timer markers);
    /// the wall timer itself stays in the caller so it spans the whole pass.
    fn recalc_prologue(
        &mut self,
    ) -> (Vec<(i16, usize)>, ConstantAccum, HashMap<i16, Option<u8>>, crate::Arc<crate::card::CardDatabase>) {
        let mut entries = core::mem::take(&mut self.scratch_constant_effect_ids);
        entries.clear();
        self.collect_reusable_constant_stage_effect_ids(&mut entries);
        tdbg!("RC:2 COLLECT_EFFECTS_OK len={}", entries.len());
        self.mods.constant_score_sources.clear();

        // Clone the Arc once (cheap: atomic increment) — all effect lookups
        // go through this local reference instead of self.card_database,
        // avoiding 152B × N AbilityEffect clones per recalculation.
        let card_db = self.card_database.clone();

        // Reuse pre-allocated scratch buffers to avoid allocation storm
        // All accumulators for the 常時 pass, in one struct. These were a dozen
        // separate locals threaded through one ~550-line loop, which is what blocked
        // extracting the accumulation half: any helper needs ten `&mut` arguments.
        // A single local struct keeps `&mut self` and `&mut acc` disjoint.
        let acc = ConstantAccum::take_from(self);
        tdbg!("RC:3 VEC_HASHMAP_INIT_OK");

        let mut entry_positions = core::mem::take(&mut self.scratch_entry_positions);
        entry_positions.clear();
        for (pos, &cid) in self.player1.stage.stage.iter().enumerate() {
            if cid != -1 {
                entry_positions.insert(cid, Some(u8::try_from(pos).unwrap()));
            }
        }
        for (pos, &cid) in self.player2.stage.stage.iter().enumerate() {
            if cid != -1 {
                entry_positions.entry(cid).or_insert(Some(u8::try_from(pos).unwrap()));
            }
        }
        tdbg!("RC:4 ENTRY_POSITIONS_DONE count={}", entry_positions.len());
        (entries, acc, entry_positions, card_db)
    }

    pub fn recalculate_constants(&mut self) {
        crate::core::runtime_flags::trace_recompute(self, "recalc_enter");
        #[cfg(not(feature = "no_std"))]
        let _t = crate::timer::Timer::start("recalculate_constants");
        #[cfg(feature = "alloc_tracker")]
        let _alloc_trace = crate::alloc_counter::maybe_arm("recalculate_constants");
        tdbg!("RC:0 ENTERED");
        // Measures the PROLOGUE — scratch takes, the `entry_positions` map, and the
        // `mods.constant_*` clears — which the `recalc::collect` timer starts after and so
        // never accounted for. Those three phases summed to 2.21 us of a 4.51 us pass,
        // leaving roughly half the function unmeasured; this closes that gap.
        // HANG WORKAROUND (3DS ARMv6K): AtomicBool::load uses 8-bit atomics
        // that may deadlock via Mutex fallback. Use a plain bool on GameState
        // OR skip the debug check entirely on 3DS.
        #[cfg(not(feature = "3ds"))]
        if crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed) {
            log::trace!("[SZ_DEBUG] recalculate_constants");
        }
        tdbg!("RC:1 ATOMIC_LOAD_OK");
        let (entries, mut acc, entry_positions, card_db) = {
            #[cfg(not(feature = "no_std"))]
            let _t = crate::timer::Timer::start("recalc::prologue");
            self.recalc_prologue()
        };
        #[cfg(not(feature = "no_std"))]
        let _t_loop = crate::timer::Timer::start("recalc::entry_loop");
        for &(card_id, ability_idx) in &entries {
            // Coverage record: the constant scan actually exercised this ability.
            crate::core::runtime_flags::trace_resolve_card(
                &self.card_database,
                card_id,
                ability_idx,
                "constant",
            );
            tdbg!("RC:5_LOOP card_id={}", card_id);
            // Re-lookup effect through the local Arc clone — avoids 152B clone.
            // The reference borrows card_db (not self), so there's no borrow
            // conflict with &mut self operations later in this iteration.
            let ability = match self.resolve_constant_ability(card_id, ability_idx) {
                Some(a) => a,
                None => continue,
            };
            let Some(ref effect) = ability.effect else {
                continue;
            };
            // Set activating_card so condition evaluators (e.g. exclude_self in
            // location_condition) know which card is "self" for this entry.
            let prev_activating = self.activating_card;
            self.activating_card = Some(card_id);
            // Card info and owner for jyouji status tracking are captured
            // lazily inside the `cond_met` branch below — computing them here
            // allocated per entry even when the condition failed.

            {
                // Gate only: position + condition. The accumulation below still needs
                // `activating_card` set (target resolution and `resolve_dynamic_count` read
                // it), so `activating_card` is saved and restored by the CALLER around both
                // halves — which is why this half is extracted and the other is not.
                //
                let cond_met = self.constant_entry_gate_met(
                    card_id,
                    ability_idx,
                    effect,
                    &entry_positions,
                );

                if cond_met {
                    self.accumulate_constant_entry(&mut acc, card_id, effect, &card_db, cond_met);
                    }
                }


            // Restore the previous activating_card
            self.activating_card = prev_activating;
        }
        #[cfg(not(feature = "no_std"))]
        drop(_t_loop);
        {
            #[cfg(not(feature = "no_std"))]
            let _t = crate::timer::Timer::start("recalc::commit");
            self.commit_recalculated_constants(acc, entries, entry_positions);
        }
    }
    /// E3 extraction: the commit tail of `recalculate_constants` --
    /// gained-ability text expiry/registration, scratch recycling,
    /// under-card constant blades, `commit_constant_results`, cost
    /// modifiers, success-zone constants, yell sources, delayed gains.
    /// Verbatim move; `acc`/`entries`/`entry_positions` are the caller's.
    /// `mut acc` is only needed by the host-only under-card blade pass.
    #[cfg_attr(feature = "no_std", allow(unused_mut))]
    fn commit_recalculated_constants(
        &mut self,
        mut acc: ConstantAccum,
        mut entries: Vec<(i16, usize)>,
        mut entry_positions: HashMap<i16, Option<u8>>,
    ) {
        let previous_gained_texts = core::mem::take(&mut self.constant_gained_abilities);
        for (card_id, texts) in previous_gained_texts {
            for text in texts {
                if acc.expected_gained_texts
                    .get(&card_id)
                    .is_some_and(|expected| expected.contains(&text))
                {
                    self.constant_gained_abilities.entry(card_id).or_default().push(text);
                } else {
                    if let Some(gained) = self.gained_abilities.get_mut(&card_id) {
                        gained.retain(|entry| entry != &text);
                        if gained.is_empty() {
                            self.gained_abilities.remove(&card_id);
                        }
                    }
                    log::debug!(
                        "[GAINED_ABILITY] constant expired card={} source_on_stage={} text_chars={}",
                        card_id,
                        entry_positions.contains_key(&card_id),
                        text.chars().count()
                    );
                }
            }
        }
        for (card_id, texts) in core::mem::take(&mut acc.expected_gained_texts) {
            for text in texts {
                let gained = self.gained_abilities.entry(card_id).or_default();
                if !gained.contains(&text) {
                    log::debug!(
                        "[GAINED_ABILITY] constant registered card={} text_chars={}",
                        card_id,
                        text.chars().count()
                    );
                    gained.push(text.clone());
                    let owned = self.constant_gained_abilities.entry(card_id).or_default();
                    if !owned.contains(&text) {
                        owned.push(text);
                    }
                }
            }
        }
        // Recycle entry_positions allocation into scratch buffer (cleared so
        // `GameState::clone()` allocates zero bytes for this scratch map).
        entry_positions.clear();
        self.scratch_entry_positions = entry_positions;
        let _jyouji_len = acc.jyouji_statuses.len();
        self.constant_ability_statuses = core::mem::take(&mut acc.jyouji_statuses).into();
tdbg!("RC:6 MAIN_LOOP_DONE jyouji={}", _jyouji_len);
        // `Option` + `take` rather than a plain `let _t = Timer::start(..)` binding: a
        // guard dropped at end of scope NESTS, so three of them report as
        // `collect > main_loop > cost_mods` and every row reads as inclusive of the rest.
        // Dropping each one at its own boundary makes the three disjoint, which is the
        // only way the report says anything.
        #[cfg(not(feature = "no_std"))]


        // Under-card constant blade abilities ("常時：このカードが『X』のメンバーの
        // 下に置かれているかぎり、そのメンバーはブレードを得る"). The blade is
        // granted to the HOST member the card is stacked under, not the card itself
        // (which isn't on stage). It walks `stage.under_cards`, which is outside the
        // stage `entries` collection, so it is a named phase feeding the one
        // `ConstantAccum` rather than a hidden fifth source.
        self.grant_under_card_constant_blades(&mut acc);

        // Commit the whole accumulator in one value pass (no positional arg list).
        self.commit_constant_results(&mut acc);
        self.mods.p1_success_zone_score_ref_bonus = acc.p1_success_zone_score_ref_bonus;
        self.mods.p2_success_zone_score_ref_bonus = acc.p2_success_zone_score_ref_bonus;
        // The 常時 wait-immunity is REBUILT, not accumulated: if the printed
        // condition stops holding (the named partner left the stage) the
        // protection has to disappear with it. Triggered registrations live in
        // `wait_immune_members` and are deliberately untouched here.
        self.constant_wait_immune_members = acc.constant_wait_immune;

        // Also recalculate cost modifiers from hand cards (hand-based cost reductions)
        // Pass pre-collected stage effects to avoid re-scanning the stage.
        // Hand ids ride a scratch buffer ping-ponged the same way as the
        // stage `entries` above, instead of a fresh Vec per pass.
        tdbg!("RC:13 COST_MODIFIERS_WITH_ENTRIES");
        let mut hand_ids = core::mem::take(&mut self.scratch_constant_hand_ids);
        self.collect_constant_hand_effect_ids_into(&mut hand_ids);
        self.recalculate_constant_cost_modifiers_with_ids(&entries, &hand_ids);
        hand_ids.clear();
        self.scratch_constant_hand_ids = hand_ids;
        entries.clear();
        self.scratch_constant_effect_ids = entries;
        // Dropped HERE, not at end of scope. A `let _t = Timer::start(..)` guard nests, so
        // leaving this one alive would fold `recalc::success_zone` into `recalc::cost_mods`
        // and report it as 2.46 us when it is ~2.13. Every phase timer in this function is
        // dropped at its own boundary for that reason.
        // Evaluate constant abilities from success live card zone (e.g. Love wing bell)
        tdbg!("RC:14 SUCCESS_ZONE");
        self.evaluate_success_zone_constant_modifiers();
        tdbg!("RC:14b SUCCESS_ZONE_DONE");
        self.refresh_yell_sources();
        self.delayed_gained_effects = acc.exp_delayed_gained_effects;
        crate::core::runtime_flags::trace_recompute(self, "recalc_exit");
    }


    pub fn set_heart_override(
        &mut self,
        card_id: i16,
        color: crate::card::HeartColor,
        count: u8,
        duration: &str,
    ) {
        let Some(duration) = crate::ability::util::parse_duration(duration) else {
            log::error!(
                "unsupported heart override duration '{}' for card {}",
                duration,
                card_id
            );
            return;
        };
        self.mods.set_heart_override(card_id, color, count);
        #[cfg(feature = "serde_support")]
        {
            let mut data = serde_json::Map::new();
            data.insert(
                "card_id".to_string(),
                serde_json::Value::Number(card_id.into()),
            );
            data.insert(
                "color".to_string(),
                serde_json::Value::String(format!("{:?}", color)),
            );
            data.insert("count".to_string(), serde_json::Value::Number(count.into()));
        }
        self.temporary_effects.push(TemporaryEffect {
            effect_type: crate::core::types::TemporaryEffectKind::HeartOverride,
            duration,
            created_turn: self.turn_number,
            created_phase: self.current_phase,
            target_player_id: String::new(),
            description: format!("Heart override: card {} = {:?} x{}", card_id, color, count),
            effect_data: Some(crate::core::types::EffectData::HeartOverride {
                card_id,
                color: format!("{:?}", color),
                count,
            }),
        });
    }

}
