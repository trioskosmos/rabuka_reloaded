use super::ConditionContext;
use crate::ability::enums::ZoneId;
use crate::ability::util::{self, compare_counts};
use crate::card::Condition;
#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};

impl<'a> ConditionContext<'a> {
    pub(crate) fn evaluate_group_condition(&self, condition: &Condition) -> bool {
        let g_target = condition.get_target().unwrap_or("self");
        let g_player = self.try_resolve_condition_player(g_target);
        let g_location = condition.get_location().unwrap_or("");

        // 「エリアすべてに…」 is checked FIRST, before the `all_members` shortcut below.
        //
        // A node may carry BOTH markers, and then they are not equivalent: `all_areas`
        // says every area is occupied by a matching card, `all_members` says every card
        // currently present matches. With two members and an empty third area the
        // second is true and the first is false, and only the first is what the card
        // prints (「自分のステージのエリアすべてに『虹ヶ咲』のメンバーがいて」).
        // Returning on `all_members` first made the area requirement unreachable —
        // PL!N-bp4-031-L granted its draw with an empty area (docs/FINDINGS.md AAR).
        if condition.get_all_areas().unwrap_or(false)
            && ZoneId::from_str(g_location) == Some(ZoneId::Stage)
        {
            let card_db = &self.game_state.card_database;
            let groups = condition.get_group_names().unwrap_or(&[]);
            let card_type = condition.get_card_type().map(|ct| ct.as_str());
            let excluded = condition.get_exclude_characters().unwrap_or(&[]);
            let result = g_player.is_some_and(|gp| gp.stage.stage.iter().all(|&card_id| {
                card_id != -1
                    && (groups.is_empty()
                        || groups.iter().any(|group| {
                            util::card_matches_group_str(card_db, card_id, Some(group))
                        }))
                    && card_type
                        .is_none_or(|ct| util::card_matches_type(card_db, card_id, Some(ct)))
                    && !excluded.iter().any(|name| {
                        card_db.get_card(card_id).is_some_and(|card| {
                            card.name_key.contains(name.as_str())
                                || card.card_no.contains(name)
                        })
                    })
            }));
            log::debug!(
                "[GROUP_ALL_AREAS] target={} result={} stage={:?}",
                g_target,
                result,
                g_player.map_or(&[][..], |gp| &gp.stage.stage[..])
            );
            return result;
        }

        if condition.get_all_members().unwrap_or(false) {
            // `unwrap_or(false)`: an `all_members` over a zone this helper does not
            // enumerate has always answered false on the Group path. Falling through
            // to the ordinary count path instead would silently start passing.
            return self
                .evaluate_all_members_condition(condition)
                .unwrap_or(false);
        }

        // Aggregate total check (sum of heart values, e.g. heart02 >= 6)
        if let Some(res) =
            g_player.and_then(|gp| self.check_aggregate_total(condition, gp, g_location))
        {
            return res;
        }

        // When heart_colors are specified, check that the collective cards in the
        // target zone cover ALL required heart colors (e.g. yell-revealed cards).
        let hc: &[String] = condition.get_heart_colors().unwrap_or(&[]);
        if !hc.is_empty() {
            let target = condition.get_target().unwrap_or("self");
            let player = self.try_resolve_condition_player(target);
            let group_name = condition
                .get_group_names()
                .and_then(|gn| gn.first().map(|s| s.as_str()));
            let location = condition.get_location().unwrap_or("");
            let source_cards: Vec<i16> = match ZoneId::from_str(location) {
                Some(ZoneId::RevealedCards) => self.revealed_cards_scoped(condition),
                Some(ZoneId::Stage) => player.map_or_else(Vec::new, |p| {
                    p.stage
                        .stage
                        .iter()
                        .copied()
                        .filter(|&id| id != -1)
                        .collect()
                }),
                _ => return false,
            };
            let required_colors: Vec<crate::card::HeartColor> = hc
                .iter()
                .map(|s| crate::card::parse_heart_color(s))
                .collect();
            let is_blade = condition.get_heart_source() == Some("blade");
            let card_type = condition.get_card_type().map(|ct| ct.as_str());
            let present = self.count_distinct_heart_types(
                &source_cards,
                &required_colors,
                is_blade,
                group_name,
                card_type,
            );
            return present >= required_colors.len();
        }
        // When multiple group_names are specified, check EACH group has at least `count` members
        if let Some(groups) = condition.get_group_names() {
            if groups.len() > 1 && condition.get_aggregate() != Some("total") {
                let target_count = condition.get_count().unwrap_or(1);
                let ct = condition.get_card_type().map(|ct| ct.as_str());
                let exc = condition.get_exclude_characters();
                let location = condition.get_location().unwrap_or("");
                let Some(gp) = g_player else {
                    return false;
                };
                let cards: &[i16] = match ZoneId::from_str(location) {
                    Some(ZoneId::Stage) => &gp.stage.stage,
                    Some(ZoneId::Hand) => &gp.hand.cards,
                    Some(ZoneId::Discard) | Some(ZoneId::Waitroom) => &gp.waitroom.cards,
                    Some(ZoneId::LiveCardZone) => &gp.live_card_zone.cards,
                    Some(ZoneId::SuccessLiveZone) => &gp.success_live_card_zone.cards,
                    Some(ZoneId::Energy) | Some(ZoneId::EnergyZone) => &gp.energy_zone.cards,
                    _ => return false,
                };
                for group_name in groups {
                    let group_slice = [group_name.clone()];
                    let count =
                        self.count_group_cards_in_cards(cards, Some(&group_slice[..]), ct, exc);
                    if count < target_count {
                        return false;
                    }
                }
                return true;
            }
        }
        if condition.get_temporal() == Some("this_turn")
            && condition.get_self_target().unwrap_or(false)
            && condition.get_group_names().is_some_and(|g| !g.is_empty())
            && condition.get_card_type().map(|ct| ct.as_str()) == Some("member_card")
        {
            if let Some(activating_card_id) = self.activating_card_id {
                let target = condition.get_target().unwrap_or("self");
                let Some(player) = self.try_resolve_condition_player(target) else {
                    return false;
                };
                let card_db = &self.game_state.card_database;
                let groups = condition.get_group_names().unwrap();
                return self.game_state.turn_area_movements().any(|m| {
                    m.moved_card_id == activating_card_id
                        && m.effect_only
                        && m.cause_player_id == player.id.as_str()
                        && m.cause_card_id.is_some_and(|cause_cid| {
                            groups.iter().any(|g| {
                                crate::ability::util::card_matches_group_str(
                                    card_db,
                                    cause_cid,
                                    Some(g),
                                )
                            })
                        })
                });
            }
            return false;
        }

        // 「自分のセンターエリアにブレードを9つ以上持つ『μ's』のメンバーがいる場合」
        // (PL!-bp4-022) / 「…5つ以上持つ…メンバーがいない場合」 (PL!-bp4-005):
        // these group_conditions carry a `blade_limit` AND set `count` to the
        // BLADE threshold (9 / 5), not a member count. The generic group count
        // below counted STAGE MEMBERS against `count`, so a one-member centre
        // scored 1 against a target of 9 and the clause could never fire. Count
        // the members whose CURRENT blade satisfies the blade bound instead,
        // restricted to `position` when printed (centre for bp4-022).
        // Both printed clauses are existence tests (「…がいる/いない場合」), so
        // the compared member count is 0/1; top-level negation handles 「いない」.
        if let Some(blade_bound) = condition.get_blade_limit() {
            let Some(gp) = g_player else {
                return false;
            };
            let card_db = &self.game_state.card_database;
            let groups = condition.get_group_names().unwrap_or(&[]);
            let ct = condition.get_card_type().map(|c| c.as_str());
            let pos = condition.get_position().and_then(|p| p.get_position());
            let blade_op = condition
                .get_blade_limit_operator()
                .map(|o| o.as_str())
                .or(Some(">="));
            let matching = gp
                .stage
                .stage
                .iter()
                .copied()
                .filter(|&cid| {
                    if cid == -1 {
                        return false;
                    }
                    if let Some(p) = pos {
                        if util::card_at_position(gp, p) != Some(cid) {
                            return false;
                        }
                    }
                    if !groups.is_empty()
                        && !groups.iter().any(|g| {
                            util::card_matches_group_str(card_db, cid, Some(g))
                        })
                    {
                        return false;
                    }
                    if ct.is_some_and(|t| !util::card_matches_type(card_db, cid, Some(t))) {
                        return false;
                    }
                    let entry = self
                        .game_state
                        .mods
                        .blade_modifiers
                        .get(&cid)
                        .copied()
                        .unwrap_or_default();
                    let blade = crate::core::stats_pipeline::effective_blade(card_db, cid, entry);
                    compare_counts(blade_op, blade, blade_bound)
                })
                .count();
            let verdict = matching >= 1;
            log::debug!(
                "[GROUP_BLADE_LIMIT] target={} pos={:?} groups={:?} blade_bound={} op={:?} matching={} verdict={}",
                g_target, pos, groups, blade_bound, blade_op, matching, verdict
            );
            return verdict;
        }

        // 「同じユニット名を持つ『G』のメンバーがN人いる場合」
        // (PL!S-pb2-039-L): the threshold counts the LARGEST same-unit
        // bucket among the group-filtered stage members, not distinct
        // units and not the raw group total. Unitless members never
        // share a bucket (each is its own singleton).
        //
        // With distinct=card_name (「それらのメンバーの名前がそれぞれ
        // 異なる場合」second leg of the same card), a bucket scores by
        // its DISTINCT printed names instead of its size: three
        // same-name prints of one unit are one name, not three.
        if condition.get_same_unit_name().unwrap_or(false) {
            let Some(gp) = g_player else {
                return false;
            };
            let card_db = &self.game_state.card_database;
            let groups = condition.get_group_names().unwrap_or(&[]);
            let ct = condition.get_card_type().map(|c| c.as_str());
            let distinct_names = condition
                .get_distinct()
                .is_some_and(|d| d.is_distinct());
            let mut buckets: Vec<(String, Vec<i16>)> = Vec::new();
            for &cid in gp.stage.stage.iter() {
                if cid == -1 {
                    continue;
                }
                if !groups.is_empty()
                    && !groups
                        .iter()
                        .any(|g| util::card_matches_group_str(card_db, cid, Some(g)))
                {
                    continue;
                }
                if ct.is_some_and(|t| !util::card_matches_type(card_db, cid, Some(t))) {
                    continue;
                }
                let unit = card_db
                    .get_card(cid)
                    .and_then(|c| c.unit.as_deref())
                    .unwrap_or("");
                let key = if unit.is_empty() {
                    // Singleton bucket: format! allocates only on this
                    // (unitless) path, never for subunit members.
                    format!("#unitless-{cid}")
                } else {
                    unit.to_string()
                };
                match buckets.iter_mut().find(|(k, _)| *k == key) {
                    Some((_, ids)) => ids.push(cid),
                    None => buckets.push((key, vec![cid])),
                }
            }
            let best = buckets
                .iter()
                .map(|(_, ids)| {
                    if distinct_names {
                        let mut seen = crate::HashSet::<crate::core::types::ArcStr>::default();
                        ids.iter()
                            .filter(|&&cid| {
                                card_db
                                    .get_card(cid)
                                    .is_some_and(|c| seen.insert(c.name_key.clone()))
                            })
                            .count()
                    } else {
                        ids.len()
                    }
                })
                .max()
                .unwrap_or(0);
            let target_count = condition.get_count().unwrap_or(1);
            let operator = condition.get_operator().or(Some(">="));
            let verdict = compare_counts(operator, u8::try_from(best).unwrap_or(u8::MAX), target_count);
            log::debug!(
                "[GROUP_SAME_UNIT] target={} buckets={:?} best={} need={} op={:?} verdict={}",
                g_target, buckets, best, target_count, operator, verdict
            );
            return verdict;
        }

        // Fail closed on the player-dependent final count: a count of 0
        // from an unresolvable target must not satisfy `<=`-style
        // comparisons. The preceding-moved path counts moved cards and
        // never reads the player, so it keeps its verdict.
        if g_player.is_none()
            && !condition.get_source().is_some_and(super::is_moved_source)
        {
            return false;
        }
        let mut count = self.get_group_card_count(condition);
        if condition.get_exclude_self().unwrap_or(false) {
            if let Some(aid) = self.activating_card_id {
                let target = condition.get_target().unwrap_or("self");
                if let Some(player) = self.try_resolve_condition_player(target) {
                    if player.stage.stage.contains(&aid) {
                        count = count.saturating_sub(1);
                    }
                }
            }
        }
        let target_count = condition.get_count().unwrap_or(1);
        let operator = condition.get_operator().or(Some(">="));
        compare_counts(operator, count, target_count)
    }

    /// Apply the shared card_type/group filter to a zone's cards and sum a
    /// per-card value. Used by aggregate zone counts (live_card_zone and
    /// success_live_card_zone).
    pub(crate) fn sum_group_filtered_zone(
        &self,
        cards: &[i16],
        card_type: Option<&str>,
        group_name: Option<&str>,
        value: impl Fn(&crate::card::Card) -> u8,
    ) -> u8 {
        let card_db = &self.game_state.card_database;
        cards
            .iter()
            .filter(|&&cid| cid != -1)
            .filter(|&&cid| card_type.is_none() || util::card_matches_type(card_db, cid, card_type))
            .filter(|&&cid| {
                group_name.is_none() || util::card_matches_group_str(card_db, cid, group_name)
            })
            .filter_map(|&cid| card_db.get_card(cid))
            .map(value)
            .sum()
    }

}
