//! Unified card filter (E4 split from `util.rs` along its section
//! headers; re-exported from `util` so paths are unchanged).

#[cfg(feature = "no_std")]
use alloc::string::ToString;

use super::{
    card_matches_all_heart_colors_for, card_matches_characters_for, card_matches_cost_limit_op_for,
    card_matches_cost_limit_op_for_mods, card_matches_group_str_with_card,
    card_matches_heart_colors_for, card_matches_type_for, compare_counts, eq_canonical_name,
    CardDatabase, DistinctType, Unconstrained,
};
use crate::card::{AbilityEffect, AbilityFilter, Card, Operator};
use crate::core::constants::CountCast;
#[cfg(feature = "no_std")]
use alloc::{string::String, vec::Vec};

// ============== UNIFIED FILTER STRUCT ==============

/// Unified card filter: all fields are Optional — None = match anything.
#[derive(Default, Clone)]
pub struct CardFilter<'a> {
    pub card_type: Option<&'a str>,
    pub group: Option<&'a str>,
    pub groups: Option<&'a [String]>,
    pub cost_limit: Option<u8>,
    pub cost_operator: Option<&'a str>,
    /// Discrete set of allowed cost values (OR) — e.g. "コストが10か20" → [10, 20].
    pub cost_values: Option<&'a Vec<u8>>,
    /// Minimum cost bound for range filters (e.g. cost >= 4)
    pub cost_limit_min: Option<u8>,
    /// Maximum cost bound for range filters (e.g. 「コスト4以上9以下」 -> 9)
    pub cost_limit_max: Option<u8>,
    /// Sum-total cost constraint — checked post-selection, not in per-card matches()
    pub cost_total: Option<u8>,
    pub cost_total_operator: Option<&'a str>,
    /// "元々持つブレード" — printed/base blade value filter (checked in matches()).
    pub original_blade_limit: Option<u8>,
    pub original_blade_operator: Option<&'a str>,
    /// 「元々持つハートの数がN以下」 — the SUM of the card's printed (base) hearts,
    /// compared against a bound. Printed hearts are static card data, so unlike the
    /// current-blade bound this is checkable in matches(). Used by
    /// 「相手のステージにいる元々持つハートの数が1つ以下のメンバー」 (PL!-pb2-006).
    pub original_heart_total: Option<u8>,
    pub original_heart_total_operator: Option<&'a str>,
    /// "ブレードをNつ以上持つ" (no 元々) — CURRENT blade total filter (base or
    /// set + additive modifiers). Cannot be evaluated in matches() (no mods
    /// access), so it is applied as a post-filter by the caller via
    /// filter_current_blade().
    pub current_blade_limit: Option<u8>,
    pub current_blade_operator: Option<&'a str>,
    pub characters: Option<&'a Vec<String>>,
    pub exclude_characters: Option<&'a Vec<String>>,
    pub heart_colors: &'a [String],
    /// When true, card must match ALL heart_colors (AND).
    /// When false, card matches ANY heart_colors (OR, default).
    pub require_all_heart_colors: bool,
    /// Minimum count per heart color (e.g. 2 for "heart05を2個以上").
    pub heart_color_count: Option<u8>,
    pub need_heart_total: Option<u8>,
    pub need_heart_operator: Option<&'a str>,
    pub need_heart_color: Option<&'a str>,
    pub name_fragments: Option<&'a Vec<String>>,
    pub distinct: Option<DistinctType>,
    pub exclude_self: Option<i16>,
    /// Group names to exclude from matching (e.g. 「スリーズブーケ」以外)
    pub exclude_group_names: Option<&'a [String]>,
    /// Card IDs to exclude from matching (e.g. previously selected by a prior sequential action)
    pub exclude_cards: Option<&'a [i16]>,
    /// Card names to exclude from matching (resolved at runtime from
    /// exclude_by_name_source on the AbilityEffect).
    pub exclude_names: Option<&'a Vec<String>>,
    /// Ability filter: "no_ability" / "has_ability" / "no_ability_type"
    pub ability_filter: Option<&'a str>,
    /// Trigger types to check when ability_filter is "no_ability_type"
    pub ability_filter_triggers: Option<&'a [String]>,
    /// OR'd ability filter branches — card passes if ANY branch matches.
    pub or_ability_filters: Option<&'a [crate::card::AbilityFilterBranch]>,
    /// Card property filter (e.g. "has_blade_heart")
    pub card_property: Option<&'a str>,
    /// Negate the card_property check (e.g. "does NOT have blade heart")
    pub negation: bool,
}

/// How many hearts of `color` a card carries, for a threshold test such as
/// 「heart05を2個以上」. Whichever of the printed base heart and the need heart
/// is larger counts, because either one satisfies the phrase.
fn heart_count_for_threshold(card: Option<&Card>, color: &str) -> u8 {
    let hc = crate::card::parse_heart_color(color);
    let of = |hearts: Option<&crate::card::BaseHeart>| {
        hearts.map(|h| *h.hearts.get(&hc).unwrap_or(&0)).unwrap_or(0)
    };
    let base = of(card.and_then(|c| c.base_heart.as_ref()));
    let need = of(card.and_then(|c| c.need_heart.as_ref()));
    base.max(need)
}

impl<'a> CardFilter<'a> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn card_type(mut self, ct: &'a str) -> Self {
        self.card_type = Some(ct);
        self
    }
    pub fn card_type_opt(mut self, ct: Option<&'a str>) -> Self {
        self.card_type = ct;
        self
    }
    pub fn group(mut self, g: &'a str) -> Self {
        self.group = Some(g);
        self
    }
    pub fn heart_colors(mut self, hc: &'a [String]) -> Self {
        self.heart_colors = hc;
        self
    }
    pub fn distinct(mut self, d: DistinctType) -> Self {
        self.distinct = Some(d);
        self
    }
    pub fn original_blade_limit(mut self, obl: Option<u8>, obo: Option<&'a str>) -> Self {
        self.original_blade_limit = obl;
        self.original_blade_operator = obo;
        self
    }
    pub fn original_heart_total(mut self, oht: Option<u8>, oho: Option<&'a str>) -> Self {
        self.original_heart_total = oht;
        self.original_heart_total_operator = oho;
        self
    }
    pub fn exclude_self(mut self, id: i16) -> Self {
        self.exclude_self = Some(id);
        self
    }
    pub fn exclude_self_opt(mut self, id: Option<i16>) -> Self {
        self.exclude_self = id;
        self
    }

    /// Returns true if any filter field is set that could cause cards to be rejected.
    pub fn has_filter(&self) -> bool {
        self.card_type.is_some()
            || self.group.is_some()
            || self.groups.is_some()
            || self.exclude_group_names.is_some()
            || self.cost_limit.is_some()
            || self.cost_limit_min.is_some()
            || self.cost_limit_max.is_some()
            || self.characters.is_some()
            || self.exclude_characters.is_some()
            || !self.heart_colors.is_empty()
            || self.need_heart_total.is_some()
            || self.need_heart_color.is_some()
            || self.name_fragments.is_some()
            || self.original_blade_limit.is_some()
            || self.original_heart_total.is_some()
            || self.ability_filter.is_some()
            || self.ability_filter_triggers.is_some()
            || self.or_ability_filters.is_some()
            || self.card_property.is_some()
            || self.distinct.is_some()
    }

    fn check_exclude_self(&self, id: i16) -> bool {
        if let Some(exclude_id) = self.exclude_self {
            // The field must hold a REAL card id. The -1 sentinel two
            // producers used to write could never match (ids are never
            // negative), so the exclusion silently did nothing - a filter
            // that claims to exclude self and does not is worse than one that
            // admits it cannot decide here.
            debug_assert!(
                exclude_id >= 0,
                "exclude_self holds {exclude_id}, not a real card id: the producers must \
                 leave it None and the caller set the activating card"
            );
            if id == exclude_id {
                log::debug!("[DBG matches] exclude_self id={} matched, excluding", id);
                return false;
            }
        }
        true
    }

    fn check_exclude_cards(&self, id: i16) -> bool {
        if let Some(ex) = self.exclude_cards {
            if ex.contains(&id) {
                return false;
            }
        }
        true
    }

    fn check_exclude_names(&self, card: Option<&Card>) -> bool {
        if let Some(ex_names) = self.exclude_names {
            if let Some(card) = card {
                let canonical_name = card.name_key.as_ref();
                if ex_names
                    .iter()
                    .any(|n| eq_canonical_name(canonical_name, n))
                {
                    return false;
                }
            }
        }
        true
    }

    fn check_group(&self, db: &CardDatabase, id: i16, card: Option<&Card>) -> bool {
        if let Some(g) = self.group {
            if !card_matches_group_str_with_card(db, card, id, Some(g)) {
                if let Some(gs) = self.groups {
                    if !gs.iter().any(|gn| card_matches_group_str_with_card(db, card, id, Some(gn))) {
                        return false;
                    }
                } else {
                    return false;
                }
            }
        } else if let Some(gs) = self.groups {
            if !gs.iter().any(|gn| card_matches_group_str_with_card(db, card, id, Some(gn))) {
                return false;
            }
        }
        if let Some(ex_gns) = self.exclude_group_names {
            for g in ex_gns {
                if card_matches_group_str_with_card(db, card, id, Some(g.as_str())) {
                    return false;
                }
            }
        }
        true
    }

    fn check_heart_colors(&self, card: Option<&Card>) -> bool {
        if !self.heart_colors.is_empty() {
            let matches = if self.require_all_heart_colors {
                card_matches_all_heart_colors_for(card, self.heart_colors)
            } else {
                card_matches_heart_colors_for(card, self.heart_colors)
            };
            if !matches {
                return false;
            }
        }
        // Heart color count threshold check (e.g. "heart05を2個以上").
        if let Some(min_count) = self.heart_color_count {
            let threshold = min_count;
            let meets = |color: &String| heart_count_for_threshold(card, color) >= threshold;
            // 「require_all」 means EVERY named colour must meet the count;
            // otherwise any one of them does.
            let passes = if self.require_all_heart_colors {
                self.heart_colors.iter().all(meets)
            } else {
                self.heart_colors.iter().any(meets)
            };
            if !passes {
                return false;
            }
        }
        // Heart threshold check.
        // Per Q149 (qa_data.json:1957-1958): "ハートの総数" = 基本ハート
        // (basic hearts counted regardless of color). Per Q172 (lines 1405-1406):
        // ability-granted hearts ARE included but blade hearts from yell are NOT.
        // total_hearts() returns base_heart (printed) for member cards, which
        // matches "基本ハート". Note: this does NOT include ability-granted
        // heart modifiers (heart_modifiers in GameModifiers) — those require
        // game-state access which CardFilter::matches() doesn't have.
        // Rules 9.9.1.4→9.9.1.5 (ver.1.09 rules.txt) defines the application
        // order: printed base → set-to-value → add/subtract.
        if let Some(need_total) = self.need_heart_total {
            if let Some(color_str) = self.need_heart_color {
                // Per-color check (e.g. heart06 >= 3 for specific-color
                // live-card require conditions, not member base hearts).
                let color = crate::card::parse_heart_color(color_str);
                let card_amount = card
                    .and_then(|c| c.need_heart.as_ref())
                    .map(|nh| *nh.hearts.get(&color).unwrap_or(&0))
                    .unwrap_or(0);
                let op = self.need_heart_operator.unwrap_or(">=");
                if !compare_counts(Some(op), card_amount, need_total) {
                    return false;
                }
            } else {
                // Total sum check — use total_hearts() which returns base_heart
                // for member cards (the card's printed hearts) and falls back to
                // need_heart for live cards. need_heart_total() only checks the
                // live card cost field which is always 0 for members, so we use
                // total_hearts() instead. Per Q149 + Q172.
                let card_total = card.map(|c| c.total_hearts()).unwrap_or(0);
                let op = self.need_heart_operator.unwrap_or(">=");
                if !compare_counts(Some(op), card_total, need_total) {
                    return false;
                }
            }
        }
        true
    }

    /// Does `card` satisfy one ability-filter branch?
    ///
    /// `unconstrained` is what a branch that names a kind of trigger but lists
    /// no triggers degrades to. A standalone filter cannot reject anything in
    /// that state; a branch of an OR list still requires the card to have some
    /// ability, because the OTHER branches are what make the disjunction
    /// meaningful — otherwise 「能力を持たない、またはOO」 would accept any
    /// ability-less card for the wrong reason.
    fn card_passes_ability_filter(
        card: &Card,
        ability_filter: Option<&str>,
        triggers: Option<&[String]>,
        unconstrained: Unconstrained,
    ) -> bool {
        let has_ability = !card.abilities.is_empty();
        let unconstrained = match unconstrained {
            Unconstrained::Pass => true,
            Unconstrained::RequireAbility => has_ability,
        };
        let any_trigger = |wanted: &[String]| {
            card.abilities.iter().any(|ar| {
                // `with_ability`: pure boolean over one field read, so no
                // caller-declared storage and no `Arc::clone`.
                ar.with_ability(|ability| {
                    ability
                        .triggers
                        .as_ref()
                        .is_some_and(|t| wanted.iter().any(|w| t.starts_with(w.as_str())))
                })
            })
        };
        match ability_filter.unwrap_or("") {
            "no_ability" => !has_ability,
            "has_ability" => has_ability,
            "no_ability_type" => match triggers {
                Some(excluded) if !excluded.is_empty() => !any_trigger(excluded),
                _ => unconstrained,
            },
            "has_ability_type" => match triggers {
                Some(included) if !included.is_empty() => any_trigger(included),
                _ => unconstrained,
            },
            // An unrecognised filter name constrains nothing in either form.
            _ => true,
        }
    }

    fn check_ability_filter(&self, card: Option<&Card>) -> bool {
        // ability_filter: filter by presence/absence of abilities or trigger types
        if let (Some(af), Some(card)) = (self.ability_filter, card) {
            if !Self::card_passes_ability_filter(
                card,
                Some(af),
                self.ability_filter_triggers,
                Unconstrained::Pass,
            ) {
                return false;
            }
        }
        // or_ability_filters: card passes if ANY branch matches. NOTE this is
        // ANDed with the single ability_filter above, NOT a replacement for
        // it — both must pass. The parser therefore never emits both on one
        // node: `/cards/ability_extraction/parser.py::_apply_or_select_criteria`
        // pops the single filter when it writes the OR pair, because a naive
        // single read of an OR text (「能力を持たない」 + 「能力を持つ」 both
        // printed) would silently kill the branch it failed to parse
        // (PL!-bp6-002-P/R 絢瀬絵里).
        if let Some(branches) = self.or_ability_filters {
            if !branches.is_empty() {
                if let Some(card) = card {
                    let passes_or = branches.iter().any(|branch| {
                        Self::card_passes_ability_filter(
                            card,
                            branch.ability_filter.as_deref(),
                            branch.ability_filter_triggers.as_deref(),
                            Unconstrained::RequireAbility,
                        )
                    });
                    if !passes_or {
                        return false;
                    }
                }
            }
        }
        true
    }

    fn check_card_property(&self, card: Option<&Card>) -> bool {
        if let Some(prop) = self.card_property {
            let has_property = match prop {
                "has_blade_heart" => card.is_some_and(|c| c.has_blade_heart()),
                "has_score_icon" => card.is_some_and(|c| c.has_score_icon()),
                "has_all_blade" => card.is_some_and(|c| c.has_all_blade()),
                "has_draw_icon" => card.is_some_and(|c| c.has_draw_icon()),
                "has_colourless_blade_heart" => {
                    card.is_some_and(|c| c.has_colourless_blade_heart())
                }
                // 「ブレードハートを持たない」 — polarity carried by the property itself,
                // so `negation` must stay false for it. See CardProperty::NoBladeHeart.
                "no_blade_heart" => card.is_some_and(|c| !c.has_blade_heart()),
                _ => false,
            };
            let passes = if self.negation {
                !has_property
            } else {
                has_property
            };
            if !passes {
                return false;
            }
        }
        true
    }

    /// Check whether a single card matches ALL present filter fields.
    /// Cost fields read the PRINTED cost; callers holding the game modifiers
    /// must use [`Self::matches_with_mods`] so the same clause cannot answer
    /// differently per path (E2).
    pub fn matches(&self, db: &CardDatabase, id: i16, skip_empty: bool) -> bool {
        self.matches_with_mods(db, id, skip_empty, None)
    }

    /// [`Self::matches`] with effective cost: when `mods` is supplied, the
    /// cost fields (`cost_limit`, `cost_values`, `cost_total`) read
    /// `GameModifiers::effective_cost` over the printed base — the semantics
    /// the old location-side `effective_cost_gate` enforced for `cost_limit`
    /// (Q304/Q319), now inside the one filter. Basis follows EVALUATION
    /// KIND (QA-pinned both ways): condition-context callers pass mods
    /// (Q304: SET-to-10 partner fails 「コスト15以上」); effect tallies pass
    /// `None` and read printed (Q298: per-unit 「コスト4以上」 counts the
    /// printed 15 lowered to 2). `cost_limit_min/max` always read printed
    /// (the gate never covered them). Deliberately printed-only companions:
    /// `original_blade_limit`, `original_heart_total` (Q195) and
    /// `need_heart_total` in `check_heart_colors`.
    pub fn matches_with_mods(
        &self,
        db: &CardDatabase,
        id: i16,
        skip_empty: bool,
        mods: Option<&crate::core::game_modifiers::GameModifiers>,
    ) -> bool {
        if skip_empty && id == -1 {
            return false;
        }
        if !self.check_exclude_self(id) {
            return false;
        }
        if !self.check_exclude_cards(id) {
            return false;
        }
        // ONE database probe for every field check below. Previously each helper
        // re-ran `db.get_card(id)` for the SAME key, up to ten times per
        // candidate (each a bounds-checked dense-Vec index probe plus a
        // dependent L1 miss). `Option<&Card>` is Copy, so the single lookup
        // is threaded through freely (E5: every check_* helper now takes
        // this binding instead of re-probing by id).
        let card = db.get_card(id);
        if !self.check_exclude_names(card) {
            return false;
        }
        if let Some(ct) = self.card_type {
            if !card_matches_type_for(card, Some(ct)) {
                return false;
            }
        }
        if !self.check_group(db, id, card) {
            return false;
        }
        if let Some(lim) = self.cost_limit {
            // Cost basis follows EVALUATION KIND, as the QA pins encode:
            // condition-context callers pass mods (location/card_count
            // conditions read the CURRENT cost — a partner SET 15→10 fails
            // 「コスト15以上」, Q304), while effect tallies (per-unit counts
            // via resolve_per_unit_*) pass None and read PRINTED (a
            // printed-15 member lowered to 2 still clears the per-unit
            // 「コスト4以上」 tally, Q298). The old location-only gate is
            // now this parameter — callers choose deliberately.
            if !card_matches_cost_limit_op_for_mods(card, id, Some(lim), self.cost_operator, mods) {
                return false;
            }
        }
        if let Some(vals) = self.cost_values {
            let card_cost = card
                .and_then(|c| c.cost.or(c.score))
                .map(|v| mods.map_or(v, |m| m.effective_cost(id, v)));
            if !card_cost.is_some_and(|v| vals.contains(&v)) {
                return false;
            }
        }
        // cost_limit_min/max read the PRINTED cost (Q298: 「コスト4以上」
        // counts a printed-15 member lowered to effective 2). The old
        // effective_cost_gate covered only `cost_limit`; applying mods to
        // the min/max bounds broke that pin, so printed semantics stay
        // here even under matches_with_mods.
        if let Some(min) = self.cost_limit_min {
            if !card_matches_cost_limit_op_for(card, Some(min), Some(">=")) {
                return false;
            }
        }
        if let Some(max) = self.cost_limit_max {
            if !card_matches_cost_limit_op_for(card, Some(max), Some("<=")) {
                return false;
            }
        }
        if let Some(ch) = self.characters {
            if !card_matches_characters_for(card, Some(ch)) {
                return false;
            }
        }
        if let Some(ex_ch) = self.exclude_characters {
            if card_matches_characters_for(card, Some(ex_ch)) {
                return false;
            }
        }
        if !self.check_heart_colors(card) {
            return false;
        }
        if let Some(name) = self.name_fragments {
            if !card_matches_name_fragments(card, name) {
                return false;
            }
        }
        // "元々持つブレード" — checks the card's base/printed blade value
        // (card.blade from DB, no modifiers applied). Per Q195 (qa_data.json:1071-1074):
        // "元々持つブレードの数を変更した後、ブレードを得る効果が適用される" —
        // setting the original blade changes the base, then +blade effects stack
        // on top. Rules 9.9.1.4→9.9.1.5 (ver.1.09 rules.txt) defines this order:
        // printed base → set-to-value → add/subtract.
        // For current/modified blade checks (e.g. "ブレードの合計"), use
        // evaluate_card_blade_condition() which sums base + blade_modifiers.
        // Per Q116 (lines 2487-2488): current total blade ≥ 10 condition uses
        // modified values.
        if let Some(bl) = self.original_blade_limit {
            // §6.12: `card` is already bound above —
            // this was a second probe of the same key.
            let card_blade = card.map(|c| c.blade).unwrap_or(0);
            if !compare_counts(self.original_blade_operator, card_blade, bl) {
                return false;
            }
        }
        // 「元々持つハートの数がN以下/つ以上」 — total PRINTED hearts. A member with
        // no printed hearts totals 0 and so satisfies 「1つ以下」.
        if let Some(hl) = self.original_heart_total {
            let total = card
                .and_then(|c| c.base_heart.as_ref())
                .map(|bh| bh.hearts.values().fold(0u8, |acc, n| acc.saturating_add(*n)))
                .unwrap_or(0);
            if !compare_counts(self.original_heart_total_operator, total, hl) {
                return false;
            }
        }
        // Per-card cost_total check — each individual card's cost must
        // satisfy the total-budget comparison (e.g. card.cost <= 4).
        if let Some(ct) = self.cost_total {
            if let Some(op) = self.cost_total_operator {
                // §6.12: `card` is already bound above.
                // E2: cost_total is a CURRENT-cost check (its own from_effect
                // doc says modified cost) — apply mods when supplied; the
                // missing-cost sentinel stays 99.
                let card_cost = card
                    .and_then(|c| c.cost)
                    .map(|v| mods.map_or(v, |m| m.effective_cost(id, v)))
                    .unwrap_or(99);
                if !compare_counts(Some(op), card_cost, ct) {
                    return false;
                }
            }
        }
        if !self.check_ability_filter(card) {
            return false;
        }
        if !self.check_card_property(card) {
            return false;
        }
        true
    }

    pub fn matches_card(&self, db: &CardDatabase, id: i16) -> bool {
        self.matches(db, id, false)
    }

    pub fn matches_card_with_mods(
        &self,
        db: &CardDatabase,
        id: i16,
        mods: &crate::core::game_modifiers::GameModifiers,
    ) -> bool {
        self.matches_with_mods(db, id, false, Some(mods))
    }

    pub fn count(&self, cards: &[i16], db: &CardDatabase) -> u8 {
        cards
            .iter()
            .filter(|&&id| self.matches(db, id, false))
            .count().u8_count()
    }

    pub fn count_with_mods(
        &self,
        cards: &[i16],
        db: &CardDatabase,
        mods: &crate::core::game_modifiers::GameModifiers,
    ) -> u8 {
        cards
            .iter()
            .filter(|&&id| self.matches_with_mods(db, id, false, Some(mods)))
            .count().u8_count()
    }

    /// Build a full CardFilter from all AbilityEffect fields.
    ///
    /// This is the complete filter including heart thresholds (Q149/Q172:
    /// need_heart_total uses total_hearts() for member base_heart checks),
    /// blade limits (Q195: original_blade_limit checks card.blade from DB),
    /// cost totals (Q129: modified/current cost is used for cost conditions),
    /// ability filters, card properties, distinct, etc.
    /// Use filter_subset() only for minimal zone lookups.
    pub fn from_effect(effect: &'a crate::card::AbilityEffect) -> Self {
        let card_type = effect.card_type_any().map(|ct| ct.as_card_str());
        let group_names = effect.group_names_any();

        let cost_operator = effect.cost_limit_operator_any().map(Operator::as_str);
        let cost_total_operator = effect.cost_total_operator_any().map(Operator::as_str);
        let need_heart_operator = effect.need_heart_operator_any().map(Operator::as_str);
        let need_heart_color = effect.need_heart_color_any();
        let distinct = effect.distinct_any();
        let original_blade_operator = effect.blade_limit_operator_any().map(Operator::as_str);
        let ability_filter = effect.ability_filter_any().map(AbilityFilter::as_str);
        let card_property = effect.card_property_any();
        // An inclusion and an exclusion of the SAME group set cannot both be
        // satisfied, and when the extractor hoists a clause's group onto the effect that
        // also carries the clause's `exclude_group_names`, that is exactly what it
        // produces. 百生 吟子 (PL!HS-bp5-004) parses with both
        // `group_names: ["スリーズブーケ"]` and `exclude_group_names: ["スリーズブーケ"]`
        // on one effect object (cards/abilities.json:8144-8153), so `matches` demanded a
        // card be スリーズブケット AND not スリーズブケット: the candidate set was always
        // empty and the ability could never grant anything.
        //
        // The exclusion is the intended reading — the text is 『スリーズブーケ以外』, an
        // exclusion — so where the two sets are equal the inclusion is redundant and is
        // dropped. There is no card that is both, so no reading is lost; and a card that
        // is neither still fails the exclusion.
        let exclude_group_names = effect.exclude_group_names_any();
        let group_names = match (group_names, exclude_group_names) {
            (Some(included), Some(excluded)) if included == excluded => None,
            (included, _) => included,
        };
        CardFilter {
            card_type,
            group: group_names
                .as_ref()
                .and_then(|v| v.first())
                .map(|s| s.as_str()),
            groups: group_names.map(Vec::as_slice),
            cost_limit: effect.cost_limit_any(),
            cost_operator,
            // C3 (POST_TECH_DEBT): was hardcoded None; wire the effect's own
            // discrete cost set (corpus carries none today, matches() checks it).
            cost_values: effect.cost_values_any(),
            cost_limit_min: effect.cost_limit_min_any(),
            cost_limit_max: effect.cost_limit_max_any(),
            cost_total: effect.cost_total_any(),
            cost_total_operator,
            characters: effect.characters_any(),
            exclude_characters: effect.exclude_characters_any(),
            exclude_group_names: exclude_group_names.map(Vec::as_slice),
            heart_colors: effect.heart_colors_any(),
            require_all_heart_colors: effect.require_all_heart_colors_any().unwrap_or(false),
            heart_color_count: effect.heart_color_count_any(),
            need_heart_total: effect.need_heart_total_any(),
            need_heart_operator,
            need_heart_color,
            name_fragments: if effect.card_names_any().is_none_or(|v| v.is_empty()) {
                None
            } else {
                effect.card_names_any()
            },
            distinct,
            // See AbilityEffect::filter_subset: no game state here to resolve
            // the activating card, and -1 can never match.
            exclude_self: None,
            original_blade_operator: if effect.original_value_any().unwrap_or(false) {
                original_blade_operator
            } else {
                None
            },
            original_blade_limit: if effect.original_value_any().unwrap_or(false) {
                effect.blade_limit_any()
            } else {
                None
            },
            current_blade_operator: if effect.original_value_any().unwrap_or(false) {
                None
            } else {
                original_blade_operator
            },
            current_blade_limit: if effect.original_value_any().unwrap_or(false) {
                None
            } else {
                effect.blade_limit_any()
            },
            // 「元々持つハート」 only ever means the printed total, so this is not
            // gated on `original_value` the way the blade bounds are.
            original_heart_total: effect.heart_total_limit_any(),
            original_heart_total_operator: effect.heart_total_operator_any().or(Some("<=")),
            exclude_cards: None,
            exclude_names: None,
            ability_filter,
            ability_filter_triggers: effect.ability_filter_triggers_any().map(|v| &**v),
            or_ability_filters: effect.or_ability_filters_any().map(|v| &**v),
            card_property,
            negation: effect.negation_any().unwrap_or(false),
        }
    }

    /// Whether this filter needs a post-`matches()` current-blade check.
    pub fn has_current_blade_filter(&self) -> bool {
        self.current_blade_limit.is_some()
    }
}

/// Card names that `CardFilter::exclude_names` should drop for `effect`,
/// resolved from `exclude_by_name_source` on the effect.
///
/// This is the single resolution point for that field. Every site that builds
/// a stage filter from an effect must route through it, so a source kind the
/// site does not itself care about is still honoured rather than dropped —
/// the three call sites previously each matched on the string inline and two
/// of them only knew `"preceding_moved"`, which silently overcounted
/// 「このメンバーと名前の異なる」 clauses carried by a gain or target effect.
///
/// * `"preceding_moved"` — cards moved by an earlier step of this ability
///   (「このカードで移動した…」): their printed names are the exclusion.
/// * `"activating_card"` — the card executing the effect. Used by
///   「このメンバーと名前の異なる」 (米女メイ PL!SP-pb2-018-R / -P＋, rulings
///   Q281/Q282): the printed comparison target is THIS member, so every stage
///   card sharing the source's name drops out while other copies stay in.
/// * `"selected"` — the member picked by an earlier step of this ability
///   (「そのメンバーと名前の異なる」 on SUNNY DAY SONG PL!-bp8-024-L). The
///   printed comparison target is the selected member, not the activating
///   card, so callers with a resolver selection pass it in explicitly.
///
/// Callers apply the result through `CardFilter::exclude_names`, which
/// compares names ignoring whitespace. An empty vec means "set nothing".
pub fn resolve_excluded_names(
    gs: &crate::game_state::GameState,
    effect: &AbilityEffect,
    preceding_moved: &[i16],
) -> Vec<String> {
    resolve_excluded_names_with_selection(gs, effect, preceding_moved, &[])
}

/// Same as [`resolve_excluded_names`], with the resolver's current selection
/// available for the `"selected"` source. Kept as a separate entry point so
/// the three existing callers without a selection stay unchanged.
pub fn resolve_excluded_names_with_selection(
    gs: &crate::game_state::GameState,
    effect: &AbilityEffect,
    preceding_moved: &[i16],
    selected: &[i16],
) -> Vec<String> {
    match effect.exclude_by_name_source_any() {
        Some("preceding_moved") => preceding_moved
            .iter()
            .filter_map(|&cid| gs.card_database.get_card(cid).map(|c| c.name.to_string()))
            .collect(),
        Some("activating_card") => gs
            .activating_card
            .and_then(|aid| gs.card_database.get_card(aid))
            .map(|c| c.name.to_string())
            .into_iter()
            .collect(),
        Some("selected") => {
            let db = &gs.card_database;
            let names: Vec<String> = selected
                .iter()
                .filter_map(|&cid| {
                    db.get_card(cid).map(|c| {
                        // Q331 — a DUO prints two names but the rules treat it as
                        // EITHER one for the whole ability. Using the compound
                        // name here would exclude neither half, so SUNNY DAY SONG
                        // would count both opponent names as "different" and
                        // grant +2 blades where the print says +1. Pick one
                        // canonical constituent consistently; single-name cards
                        // are unchanged. (The corpus has one card on this path,
                        // and its ruling's scenario is symmetric in the choice.)
                        db.get_card_names(cid)
                            .first()
                            .map(|n| (*n).to_string())
                            .unwrap_or_else(|| c.name.to_string())
                    })
                })
                .collect();
            log::debug!("[EXCLUDE_NAMES] selected source names={:?}", names);
            names
        }
        other => {
            if other.is_some() {
                log::warn!(
                    "[EXCLUDE_NAMES] unknown exclude_by_name_source {:?} on {} — no names excluded",
                    other,
                    effect.effect_type().unwrap_or("<none>")
                );
            }
            Vec::new()
        }
    }
}

/// Filter member candidates by their CURRENT blade total (base or set +
/// additive modifiers), matching "ブレードをNつ以上持つ" (no 元々) semantics.
/// `matches()` cannot evaluate this (no modifier access), so the gain/change
/// resolution calls this post-filter after computing candidates.
pub fn filter_current_blade(
    candidates: Vec<i16>,
    gs: &crate::game_state::GameState,
    blade_limit: Option<u8>,
    blade_operator: Option<&str>,
) -> Vec<i16> {
    let Some(bl) = blade_limit else {
        return candidates;
    };
    let op = blade_operator.unwrap_or(">=");
    candidates
        .into_iter()
        .filter(|&cid| {
            let base = gs.card_database.get_card(cid).map(|c| c.blade).unwrap_or(0);
            let total = gs.mods.effective_blade(cid, base);
            compare_counts(Some(op), total, bl)
        })
        .collect()
}

/// Whether this effect draws its cards from the selected-card pool, at any
/// depth. Recurses through `compound.actions` because a sequential or
/// conditional step that reads the pool inherits the property from its parent.
///
/// This was duplicated byte-for-byte in `choice.rs` and `cost/handlers.rs`;
/// both call sites are in the same ability-resolution flow, so a divergence
/// would have been a silent behavioural split.
pub fn effect_uses_selected_cards(effect: &AbilityEffect) -> bool {
    effect.source == Some(crate::ability::enums::ZoneId::SelectedCards)
        || effect
            .compound_branch()
            .and_then(|c| c.actions.as_ref())
            .is_some_and(|actions| {
                actions
                    .iter()
                    .any(|action| effect_uses_selected_cards(action))
            })
}

fn card_matches_name_fragments(card: Option<&Card>, fragments: &[String]) -> bool {
    card.is_some_and(|card| {
        // Both sides canonical: `name_key` at load, `card_names` at parse time.
        let norm_name = card.name_key.as_ref();
        fragments
            .iter()
            .all(|f| norm_name.contains(f.as_str()))
    })
}

