//! Per-card and per-zone predicate checks used by location conditions.
//! Split out of `location.rs` so the predicate layer and the evaluating
//! dispatch layer are separate cohesive modules. All methods are on
//! `ConditionContext`.

use super::ConditionContext;
use crate::ability::enums::ZoneId;
use crate::ability::util::{self, compare_counts};
use crate::card::{AbilityFilter, BladeColor, CardProperty, Condition};
use crate::HashSet;
use smallvec::SmallVec;
#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};

impl<'a> ConditionContext<'a> {
    pub(crate) fn check_card_property(
        &self,
        condition: &Condition,
        player: &crate::player::Player,
        location: &str,
    ) -> bool {
        let prop = match condition.get_card_property() {
            Some(CardProperty::HasBladeHeart) => "has_blade_heart",
            Some(CardProperty::HasScoreIcon) => "has_score_icon",
            Some(CardProperty::HasAllBlade) => "has_all_blade",
            Some(CardProperty::HasDrawIcon) => "has_draw_icon",
            Some(CardProperty::HasColourlessBladeHeart) => "has_colourless_blade_heart",
            Some(CardProperty::NoBladeHeart) => "no_blade_heart",
            // `_ => return true` is a trap for a new variant. A property that reaches
            // here unmapped is treated as "no restriction", so the clause fires on
            // every card in the zone. That is exactly what happened to
            // 「…{{icon_draw}}を持つカードがある場合」
            // (PL!-pb2-001-PP): the variant existed, the parser emitted it, and this
            // arm swallowed it.
            _ => return true,
        };
        let card_db = &self.game_state.card_database;
        // Every zone has to contribute its cards, not just the two that were
        // special-cased. The old fallback was `vec![]`, and the empty case below
        // returns TRUE, so a `card_property` on a condition naming any other zone
        // — 「自分の成功ライブカード置き場に{{icon_score}}を持つ『μ's』のカードが
        // ある場合」 (PL!-pb2-005) — was silently never checked, and the ability
        // fired off cards that do not carry the icon.
        let check_cards: Vec<i16> = match ZoneId::from_str(location) {
            Some(ZoneId::RevealedCards) => self.revealed_cards_scoped(condition),
            Some(ZoneId::Stage) => player
                .stage
                .stage
                .iter()
                .filter(|&&id| id != -1)
                .copied()
                .collect(),
            _ => crate::ability::util::zone_cards(player, location)
                .iter()
                .copied()
                .filter(|&id| id != -1)
                .collect(),
        };
        let neg = condition.get_negation().unwrap_or(false);
        // An EMPTY zone satisfies a negated clause vacuously (「…がない」 is true when
        // there is nothing to find) and can never satisfy a positive one (「…がある」
        // is false). The old `return true` here answered "true" for BOTH, so a
        // positive `card_property` on an empty zone passed unconditionally.
        if check_cards.is_empty() {
            return neg;
        }
        let blade_type_override = if location == "revealed_cards" {
            crate::turn::live::blade_type_override_for_stage(
                &player.stage.stage,
                &self.game_state.mods.blade_type_modifiers,
            )
        } else {
            None
        };
        // The blade-heart predicate, shared by BOTH polarities so `has_blade_heart`
        // and `no_blade_heart` can never drift apart.
        //
        // It counts ALLブレード / スコア / ドロー as ブレードハート, on every path
        // including a yell-triggered `revealed_cards` check.
        //
        // Ruling: cards/qa_data.json Q112 (2025.05.30), asked about exactly this
        // printed shape —
        //   『…エールにより公開された自分のカードの中にブレードハートを持つカードが
        //     ないとき、…』について。ALLブレード、スコア、ドローはブレードハートに
        //     含まれますか？
        //   「はい、含まれます。」
        //
        // This used to prefer `has_blade_heart_strict()` (blade_heart only) on the
        // yell-revealed path, which excludes the スコア/ドロー icons Q112 says to
        // include.
        //
        // I tried removing that special case. All 22 tests in
        // tests/test_modules/jidou/yell/no_blade_heart_reveal_gain/ pass IDENTICALLY
        // with and without it — including the three Q112 cards that do set
        // `yell_trigger` (PL!SP-bp2-015-N / -020-N / -021-N, confirmed the only three
        // parses carrying has_blade_heart + revealed_cards + yell_trigger together).
        // So this site is NOT what evaluates them: the loose, ruled predicate is
        // reached by others (condition/state.rs, condition/compound.rs,
        // util::check_card_property), and the edit was unobservable.
        //
        // Therefore it is left in place and NOT claimed as a fix. It is either dead
        // for these cards or serves a path with no coverage. Resolving that needs a
        // test that exercises THIS site, or the `has_blade_heart` sites consolidated
        // the way F1 consolidated `exclude_self`. See docs/EDGE_CASE_FINDINGS.md.
        let blade_heart = |id: i16| -> bool {
            let c = card_db.get_card(id);
            if location == "revealed_cards" && condition.get_yell_trigger() == Some(true) {
                c.is_some_and(|c| c.has_blade_heart_strict())
            } else {
                c.is_some_and(|c| c.has_blade_heart())
            }
        };
        let has_prop = |id: i16| -> bool {
            let c = card_db.get_card(id);
            match prop {
                "has_blade_heart" => blade_heart(id),
                // 「ブレードハートを持たない…」 — the PROPERTY is negated, the clause is
                // not. See `CardProperty::NoBladeHeart` and docs/FINDINGS.md NEG.
                "no_blade_heart" => !blade_heart(id),
                "has_score_icon" => c.is_some_and(|c| c.has_score_icon()),
                "has_draw_icon" => c.is_some_and(|c| c.has_draw_icon()),
                "has_colourless_blade_heart" => {
                    c.is_some_and(|c| c.has_colourless_blade_heart())
                }
                "has_all_blade" => {
                    let effective_override = self
                        .game_state
                        .mods
                        .blade_type_modifiers
                        .get(&id)
                        .copied()
                        .or(blade_type_override);
                    c.is_some_and(|c| c.has_all_blade())
                        && !matches!(
                            effective_override,
                            Some(
                                BladeColor::Peach
                                    | BladeColor::Red
                                    | BladeColor::Yellow
                                    | BladeColor::Green
                                    | BladeColor::Blue
                                    | BladeColor::Purple
                            )
                        )
                }
                _ => false,
            }
        };
        // ONE predicate for both polarities. The negated case used to return
        // `property_cards.is_empty()` straight after filtering on `has_prop` alone, so
        // every qualifier the clause printed — `card_type`, `group_names`,
        // `cost_limit`, the original-blade/heart bounds — was silently dropped, while
        // the positive path applied all four. `PL!N-bp5-005-AR`'s 「コスト15以上の
        // ブレードハートを持たない『虹ヶ咲』のメンバー」 therefore never tested the
        // cost or the group at all. See docs/FINDINGS.md NEG.
        // `filter_subset()` is loop-invariant here: it reads only `condition`
        // (21-arm `common()` match + 9 field reads + a 40-field `CardFilter`
        // construction), so building it per candidate card meant rebuilding the
        // same filter up to `check_cards.len()` times. Only `heart_colors` was
        // actually varying, and it is now set once alongside.
        let mut filter = condition.filter_subset();
        filter.heart_colors = condition.get_heart_colors().unwrap_or(&[]);
        let mut matching = Vec::new();
        for &id in &check_cards {
            let other_filters_match = filter.matches_with_mods(card_db, id, true, Some(&self.game_state.mods))
                && self.check_original_blade_filter(condition, id)
                && self.check_original_heart_filter(condition, id)
                && self.check_heart_type_all_per_card(condition, card_db, id);
            if has_prop(id) && other_filters_match {
                matching.push(id);
            }
        }
        log::debug!(
            "[CARD_PROPERTY_FILTER] zone={} property={} negated={} override={:?} candidates={:?} matches={:?}",
            location,
            prop,
            neg,
            blade_type_override,
            check_cards,
            matching
        );
        // 「…がある」 asks whether one exists; 「…がない」 asks whether NONE does.
        //
        // When the clause ALSO states a count (「…を持たないカードが0枚」) the
        // comparison is over the FILTERED set, not the raw zone: `route_location_condition`
        // used to send every count-bearing location condition to the plain card counter,
        // which has no notion of `card_property`, so `PL!S-bp3-019-L`'s branch A asked
        // only "was anything revealed?" and answered true for a reveal full of blade
        // hearts. `matched` is the count that question should have used.
        let matched = u8::try_from(matching.len()).unwrap_or(u8::MAX);
        let base = match condition.get_count() {
            Some(threshold) => compare_counts(condition.get_operator(), matched, threshold),
            None => !matching.is_empty(),
        };
        if neg {
            !base
        } else {
            base
        }
    }

    pub(crate) fn check_baton_touch(&self, condition: &Condition) -> bool {
        if !condition.get_baton_touch_trigger().unwrap_or(false) {
            return true;
        }
        // Resolve the player to check baton touch count for
        let target = condition.get_target().unwrap_or("self");
        let Some(player) = self.try_resolve_condition_player(target) else {
            return false;
        };
        let player_id = player.id.as_str();
        let count = self.game_state.get_baton_touch_count(player_id);
        if count == 0 {
            return false;
        }
        if condition
            .get_min_baton_touch_count()
            .is_some_and(|min| count < min)
        {
            return false;
        }
        let card_db = &self.game_state.card_database;

        // A group qualifier describes the member that was replaced, so a
        // condition with no observed replacement cannot satisfy it.
        if let Some(groups) = self.group_names(condition).filter(|g| !g.is_empty()) {
            let Some(replaced_id) = self.game_state.baton_touch_replaced_member_id else {
                return false;
            };
            if !groups.iter().any(|g| {
                crate::ability::util::card_matches_group_str(card_db, replaced_id, Some(g))
            }) {
                return false;
            }
        }

        // The source qualifier names a member that must be sitting in some
        // waitroom — a baton touch always leaves the replaced card there.
        if let Some(src) = condition.get_baton_touch_source() {
            // Both sides are canonical already: `src` was squashed by the parser
            // (`parser_utils.squash_name_needles`) and `name_key` at card load.
            let in_any_waitroom = self
                .game_state
                .player1
                .waitroom
                .cards
                .iter()
                .chain(self.game_state.player2.waitroom.cards.iter())
                .any(|&id| {
                    card_db.get_card(id).is_some_and(|c| c.name_key.contains(src))
                });
            if !in_any_waitroom {
                return false;
            }
        }

        // Cost comparison is between the replaced member's cost and the
        // activating card's. Absent either value there is nothing to compare.
        if condition.get_comparison_type() == Some("cost") {
            let replaced_cost = self.game_state.baton_touch_replaced_member_cost;
            let activating_cost = self
                .game_state
                .activating_card
                .and_then(|act| card_db.get_card(act))
                .and_then(|c| c.cost);
            if let (Some(replaced), Some(cost)) = (replaced_cost, activating_cost) {
                if !compare_counts(condition.get_operator(), replaced, cost) {
                    return false;
                }
            }
        }
        true
    }

    pub(crate) fn check_ability_filter(
        &self,
        condition: &Condition,
        player: &crate::player::Player,
        location: &str,
    ) -> bool {
        let filter = match condition.get_ability_filter() {
            Some(f) => f,
            None => return true,
        };
        let card_db = &self.game_state.card_database;
        // Shared scope with the ability_filter evaluator (stage/hand/
        // discard/energy/live zones; unknown location falls back to the
        // activating card). Previously every other zone returned true
        // here, silently ignoring the filter there.
        let Some(card_ids) = self.ability_filter_scope(player, location) else {
            return true;
        };
        let triggers: Vec<&str> = condition
            .get_ability_filter_triggers()
            .as_ref()
            .map(|t| t.iter().map(|s| s.as_str()).collect())
            .unwrap_or_default();
        match filter {
            AbilityFilter::HasAbility => {
                if triggers.is_empty() {
                    card_ids.iter().any(|&id| {
                        card_db
                            .get_card(id)
                            .is_some_and(|c| !c.abilities.is_empty())
                    })
                } else {
                    card_ids.iter().any(|&id| {
                        card_db.get_card(id).is_some_and(|c| {
                            c.abilities.iter().any(|ar| {
                                ar.resolve()
                                    .triggers
                                    .as_ref()
                                    .is_some_and(|t| triggers.iter().any(|et| t.contains(et)))
                            })
                        })
                    })
                }
            }
            AbilityFilter::NoAbility => card_ids
                .iter()
                .any(|&id| card_db.get_card(id).is_some_and(|c| c.abilities.is_empty())),
            AbilityFilter::NoAbilityType => {
                // Mirror evaluate_ability_filter_condition: SOME scanned
                // card lacks every listed trigger type. Was `_ => true`
                // (filter ignored) on this path.
                if triggers.is_empty() || card_ids.is_empty() {
                    return false;
                }
                card_ids.iter().any(|&id| {
                    card_db.get_card(id).is_some_and(|c| {
                        !c.abilities.iter().any(|ar| {
                            ar.resolve()
                                .triggers
                                .as_ref()
                                .is_some_and(|t| triggers.iter().any(|et| t.contains(et)))
                        })
                    })
                })
            }
            _ => {
                log::warn!("[ABILITY_FILTER] unhandled AbilityFilter variant — failing closed");
                false
            }
        }
    }

    pub(crate) fn check_aggregate_total(
        &self,
        condition: &Condition,
        player: &crate::player::Player,
        location: &str,
    ) -> Option<bool> {
        if condition.get_aggregate() != Some("total") {
            return None;
        }
        let hc: &[String] = condition.get_heart_colors().unwrap_or(&[]);
        if !hc.is_empty() {
            let card_type = condition
                .get_card_type()
                .map(|ct| ct.as_str())
                .unwrap_or("");
            let group_name: Option<&str> = self.group_names(condition)
                .and_then(|gn| gn.first().map(|s| s.as_str()));
            match ZoneId::from_str(location) {
                Some(ZoneId::Stage) => {
                    let occupied: Vec<i16> = player
                        .stage
                        .stage
                        .iter()
                        .copied()
                        .filter(|&cid| cid != -1)
                        .collect();
                    let total_heart: u8 = self
                        .eligible_cards(&occupied, card_type, group_name)
                        .into_iter()
                        .map(|(cid, card)| {
                            let base: u8 = card
                                .base_heart
                                .as_ref()
                                .map(|bh| {
                                    hc.iter()
                                        .map(|color_str| {
                                            let color = crate::card::parse_heart_color(color_str);
                                            bh.hearts.get(&color).copied().unwrap_or(0)
                                        })
                                        .sum::<u8>()
                                })
                                .unwrap_or(0);
                            let modifier: i16 = hc
                                .iter()
                                .map(|color_str| {
                                    let color = crate::card::parse_heart_color(color_str);
                                    self.game_state
                                        .mods
                                        .heart_modifiers
                                        .get(&cid)
                                        .and_then(|hm| hm.get(&color))
                                        .map(|e| e.total())
                                        .unwrap_or(0)
                                })
                                .sum();
                            crate::constants::effective_stat(base, modifier)
                        })
                        .sum();
                    Some(compare_counts(
                        condition.get_operator(),
                        total_heart,
                        condition.get_count().unwrap_or(0),
                    ))
                }
                Some(ZoneId::LiveCardZone) | Some(ZoneId::SuccessLiveZone) => {
                    let mut cards: Vec<i16> = player.live_card_zone.cards.to_vec();
                    cards.extend(player.success_live_card_zone.cards.iter().copied());
                    // 「このカードの必要ハート…」 (ディストーション) is a
                    // self-scoped total, not a zone-wide one. Without this
                    // restriction the same aggregate path sums every live and
                    // success card, so an unrelated live card's heart02 could
                    // close this card's own >=9 gate.
                    if condition.get_self_target() == Some(true) {
                        if let Some(activating) = self.activating_card_id {
                            cards.retain(|&cid| cid == activating);
                        }
                        log::debug!(
                            "[AGGREGATE_TOTAL] self_only=true card={:?} candidates={:?}",
                            self.activating_card_id,
                            cards
                        );
                    }
                    // If an operator is set (e.g. >=), sum all heart colors and compare
                    if let Some(op) = condition.get_operator() {
                        let total_need: u8 = self
                            .eligible_cards(&cards, card_type, group_name)
                            .into_iter()
                            .map(|(cid, card)| {
                                card.need_heart
                                    .as_ref()
                                    .map(|nh| {
                                        hc.iter()
                                            .map(|color_str| {
                                                let color =
                                                    crate::card::parse_heart_color(color_str);
                                                // Base need_heart + live modifier (e.g.
                                                // ディストーション reduces heart00 / adds
                                                // heart02 per CatChu member before this gate)
                                                let base =
                                                    nh.hearts.get(&color).copied().unwrap_or(0);
                                                let modifier = self
                                                    .game_state
                                                    .mods
                                                    .get_need_heart_modifier(cid, color);
                                                crate::constants::effective_stat(base, modifier)
                                            })
                                            .sum::<u8>()
                                    })
                                    .unwrap_or(0)
                            })
                            .sum();
                        Some(compare_counts(
                            Some(op),
                            total_need,
                            condition.get_count().unwrap_or(0),
                        ))
                    } else {
                        // No operator: check each color individually across all cards
                        let threshold = condition.get_count().unwrap_or(1);
                        let all_ok = hc.iter().all(|color_str| {
                            let color = crate::card::parse_heart_color(color_str);
                            let total: u8 = self
                                .eligible_cards(&cards, card_type, group_name)
                                .into_iter()
                                .map(|(cid, card)| {
                                    let base = card
                                        .need_heart
                                        .as_ref()
                                        .and_then(|nh| nh.hearts.get(&color))
                                        .copied()
                                        .unwrap_or(0);
                                    let modifier =
                                        self.game_state.mods.get_need_heart_modifier(cid, color);
                                    crate::constants::effective_stat(base, modifier)
                                })
                                .sum();
                            total >= threshold
                        });
                        Some(all_ok)
                    }
                }
                _ => None,
            }
        } else if ZoneId::from_str(location) == Some(ZoneId::Deck) && !self.moved_cards.is_empty() {
            // 「これによりデッキの下に置いたメンバーカードが持つハートの総数がN以上」
            // (PL!N-PR-037 ab#0): the gate is the HEART TOTAL of the cards just
            // placed by the optional cost, not the number of members in the
            // whole deck. `moved_cards` is that exact cost-placed batch.
            let card_db = &self.game_state.card_database;
            let total: u8 = self
                .moved_cards
                .iter()
                .filter_map(|&cid| card_db.get_card(cid))
                .map(|card| {
                    card.base_heart
                        .as_ref()
                        .map(|bh| bh.hearts.values_sum())
                        .unwrap_or(0)
                })
                .sum();
            log::debug!(
                "[HEART_TOTAL_MOVED] moved={:?} total={} threshold={:?} op={:?}",
                self.moved_cards,
                total,
                condition.get_count(),
                condition.get_operator()
            );
            Some(compare_counts(
                condition.get_operator(),
                total,
                condition.get_count().unwrap_or(0),
            ))
        } else if ZoneId::from_str(location) == Some(ZoneId::Stage)
            && self.group_names(condition).is_some()
            && condition.get_card_type() == Some(crate::card::ConditionCardType::MemberCard)
        {
            // 「メンバーが持つハートの総数がN以上」 — aggregate=total with
            // group_names but NO specific heart_colors on Stage: sum ALL
            // base_heart values of matching members and compare.
            let card_db = &self.game_state.card_database;
            let group = self.group_names(condition)
                .and_then(|gn| gn.first().map(|s| s.as_str()));
            let total: u8 = player
                .stage
                .stage
                .iter()
                .filter(|&&id| id != -1)
                .filter(|&&id| {
                    group.is_none_or(|g| util::card_matches_group_str(card_db, id, Some(g)))
                })
                .filter_map(|&id| card_db.get_card(id))
                .map(|card| {
                    card.base_heart
                        .as_ref()
                        .map(|bh| bh.hearts.values_sum())
                        .unwrap_or(0)
                })
                .sum();
            log::debug!(
                "[HEART_TOTAL_STAGE] group={:?} total={} threshold={:?} op={:?}",
                group,
                total,
                condition.get_count(),
                condition.get_operator()
            );
            Some(compare_counts(
                condition.get_operator(),
                total,
                condition.get_count().unwrap_or(0),
            ))
        } else if ZoneId::from_str(location) == Some(ZoneId::Stage)
            // The Stage branch sums BLADE totals for 「自分のステージ…ブレードの
            // 合計」 conditions (target=self). Cross-player member counts
            // (「自分と相手のステージにメンバーが合計6人」, target=both) must
            // fall through to the normal combined counting path instead.
            && condition.get_target().map(|t| t != "both").unwrap_or(true)
        {
            Some(compare_counts(
                condition.get_operator(),
                player.stage.total_blades(
                    &self.game_state.card_database,
                    &self.game_state.mods.blade_modifiers,
                    &self.game_state.mods.orientation_modifiers,
                    true,
                ),
                condition.get_count().unwrap_or(0),
            ))
        } else {
            None
        }
    }

    pub(crate) fn check_distinct_names(
        &self,
        condition: &Condition,
        player: &crate::player::Player,
        location: &str,
    ) -> bool {
        let is_distinct = condition.get_distinct().is_some_and(|d| d.is_distinct());
        if !is_distinct {
            return true;
        }
        let card_db = &self.game_state.card_database;

        let group = self.group_names(condition)
            .and_then(|g| g.first().map(|s| s.as_str()));
        let mut cards: Vec<i16> = match ZoneId::from_str(location) {
            Some(ZoneId::Stage) => player
                .stage
                .stage
                .iter()
                .filter(|&&id| id != -1)
                .copied()
                .collect(),
            Some(ZoneId::Hand) => player.hand.cards.to_vec(),
            Some(ZoneId::Discard) | Some(ZoneId::Waitroom) => player.waitroom.cards.to_vec(),
            Some(ZoneId::Energy) | Some(ZoneId::EnergyZone) => {
                player.energy_zone.cards.to_vec()
            }
            Some(ZoneId::LiveCardZone) => player.live_card_zone.cards.to_vec(),
            Some(ZoneId::SuccessLiveZone) => player.success_live_card_zone.cards.to_vec(),
            Some(ZoneId::RevealedCards) => self.revealed_cards_scoped(condition),
            _ => return true,
        };
        // If a group filter is specified, only check distinctness within that group
        if let Some(g) = group {
            cards.retain(|&cid| util::card_matches_group_str(card_db, cid, Some(g)));
        }

        let distinct_type = match condition.get_distinct() {
            Some(crate::core::card::DistinctInfo::String(s)) => s.as_str(),
            _ => "card_name",
        };
        let distinct_only = condition.get_count().map(|c| c as usize);

        let pass = match distinct_type {
            "cost" => {
                let mut seen_costs: HashSet<u8> = HashSet::default();
                for &cid in cards.iter() {
                    if let Some(modified_cost) = self.modified_cost(cid) {
                        seen_costs.insert(modified_cost);
                    }
                }
                if let Some(n) = distinct_only {
                    seen_costs.len() >= n
                } else {
                    seen_costs.len() == cards.len()
                }
            }
            "group_name" => {
                let mut seen: HashSet<String> = HashSet::default();
                for &cid in cards.iter() {
                    if let Some(card) = card_db.get_card(cid) {
                        if !card.group.is_empty() {
                            seen.insert(card.group.to_string());
                        }
                    }
                }
                if let Some(n) = distinct_only {
                    seen.len() >= n
                } else {
                    seen.len() == cards.len()
                }
            }
            _ => {
                // Collect each card's possible names (multi-name cards contribute
                // all constituent names from `card_name_parts`). Inline on both
                // levels: a stage is at most 3 cards with at most 3 names each,
                // and this runs on every evaluation of a name-distinct
                // condition — the old `Vec<Vec<&str>>` was two allocations per
                // card for data that never leaves this function.
                let name_sets: SmallVec<[SmallVec<[&str; 4]>; 4]> = cards
                    .iter()
                    .map(|&cid| card_db.card_name_parts(cid).collect::<SmallVec<[&str; 4]>>())
                    .filter(|ns| !ns.is_empty())
                    .collect();

                // Brute-force: try every combination of picking one name per card
                // to find the maximum distinct count.  At most 3 stage positions ×
                // 3 names each = 27 combos — easily fits in a small stack.
                let best = util::max_distinct_names(&name_sets);
                if let Some(n) = distinct_only {
                    best.distinct >= n
                } else {
                    !best.collision
                }
            }
        };
        pass
    }

    pub(crate) fn check_no_excess_heart(
        &self,
        condition: &Condition,
        player: &crate::player::Player,
        target: &str,
    ) -> bool {
        if !condition.get_no_excess_heart().unwrap_or(false) && !self.no_excess_heart_flag(target) {
            return true;
        }
        let card_db = &self.game_state.card_database;
        let h: u8 = player
            .stage
            .stage
            .iter()
            .filter(|&&id| id != -1)
            .map(|&id| {
                card_db
                    .get_card(id)
                    .map(|c| {
                        if c.blade > 0
                            || c.base_heart
                                .as_ref()
                                .is_some_and(|bh| !bh.hearts.is_empty())
                        {
                            c.total_hearts()
                        } else {
                            0
                        }
                    })
                    .unwrap_or(0)
            })
            .sum();
        let need: u8 = player
            .live_card_zone
            .cards
            .iter()
            .chain(player.success_live_card_zone.cards.iter())
            .map(|&id| card_db.get_card(id).map(|c| c.total_hearts()).unwrap_or(0))
            .sum();
        h <= need
    }

    /// 「自分のステージの**エリアすべてに**…」 — is every area occupied?
    ///
    /// `None` means "this condition does not ask for it"; `Some(false)` means it asks
    /// and the board does not satisfy it. Callers must not treat `None` as a failure.
    ///
    /// Deliberately counts OCCUPANCY only. Which cards are allowed to occupy the areas
    /// is the group/type filter's job, applied separately by the count path — the
    /// printed clause 「エリアすべてに『虹ヶ咲』のメンバーがいて」 is satisfied by
    /// occupancy *and* the filter together, and keeping the two apart is what lets this
    /// helper be reused by the `all_members` branch, which does its own filtering.
    pub(crate) fn all_areas_occupied(&self, condition: &Condition) -> Option<bool> {
        if !condition.get_all_areas().unwrap_or(false) {
            return None;
        }
        let target = self.resolve_target_for_scope(condition);
        let full = |p: &crate::player::Player| {
            p.stage.stage.iter().filter(|&&c| c != -1).count() == 3
        };
        Some(if target == "both" {
            self.try_resolve_condition_player("self").is_some_and(full)
                && self.try_resolve_condition_player("opponent").is_some_and(full)
        } else {
            self.try_resolve_condition_player(target).is_some_and(full)
        })
    }
}
