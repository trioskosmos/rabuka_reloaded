//! Read-only "actual value" descriptions for the `/api/debug/conditions`
//! endpoint. Split out of `mod.rs` so condition dispatch and route classifiers
//! stay readable; every method is `#[cfg(feature = "serde_support")]`.

#![cfg(feature = "serde_support")]

#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec,
    vec::Vec,
};

use super::ConditionContext;
use crate::ability::enums::{ConditionType, ZoneId};
use crate::card::{CardState, Condition};
use serde_json::json;

impl<'a> ConditionContext<'a> {
    /// Evaluate condition and return structured actual value for debug display.
    /// Same as evaluate_condition but also returns the measured runtime value
    /// (count, score, bool, etc.) that was compared against the condition threshold.
    /// Used by the /api/debug/conditions endpoint — purely read-only.
    pub fn evaluate_condition_debug(&self, condition: &Condition) -> (bool, serde_json::Value) {
        let passed = self.evaluate_condition(condition);
        let actual_str = self.describe_condition_actual(condition);
        let count = self.get_count_for_condition(condition);
        let ct = condition.condition_type();
        let threshold = match ct {
            Some(ConditionType::ComparisonCondition) => condition.get_count().unwrap_or(0),
            Some(ConditionType::ScoreThresholdCondition) => condition.get_count().unwrap_or(0),
            Some(ConditionType::CardCountCondition) => condition.get_count().unwrap_or(1),
            Some(ConditionType::CardBladeCondition) => condition.get_count().unwrap_or(1),
            _ => condition.get_count().unwrap_or(0),
        };
        (
            passed,
            json!({
                "measure": actual_str,
                "threshold": threshold,
                "count": count,
            }),
        )
    }

    /// Query game state to produce a human-readable "actual" string for this condition.
    /// This runs immediately after evaluation (game state is fresh).
    pub(super) fn describe_condition_actual(&self, condition: &Condition) -> String {
        let ct = condition.condition_type();
        match ct {
            Some(ConditionType::AppearanceCondition) => self.describe_appearance_actual(condition),
            Some(ConditionType::ComparisonCondition) => {
                let count = self.get_count_for_condition(condition);
                format!("{}", count)
            }
            Some(ConditionType::BothCondition) => {
                let count = self.get_count_for_condition(condition);
                let vals = condition
                    .get_values()
                    .map(|v| format!("{:?}", v))
                    .unwrap_or_default();
                format!("count={}, values={}", count, vals)
            }
            Some(ConditionType::CardCountCondition) => {
                let count = self.get_count_for_condition(condition);
                format!("{}", count)
            }
            Some(ConditionType::CardBladeCondition) => {
                if let Some(op) = condition.get_operator() {
                    format!(
                        "{} {} {}",
                        "ブレード",
                        op,
                        condition.get_count().unwrap_or(1)
                    )
                } else {
                    String::new()
                }
            }
            Some(ConditionType::GroupCondition) => {
                let player =
                    self.try_resolve_condition_player(condition.get_target().unwrap_or("self"));
                let loc = condition.get_location().unwrap_or("stage");
                let ids: Vec<i16> = match ZoneId::from_str(loc) {
                    Some(ZoneId::Stage) => player.map_or_else(Vec::new, |p| {
                        p.stage
                            .stage
                            .iter()
                            .filter(|&&id| id != -1)
                            .copied()
                            .collect()
                    }),
                    _ => vec![],
                };
                let names: Vec<String> = ids
                    .iter()
                    .filter_map(|&cid| {
                        self.game_state
                            .card_database
                            .get_card(cid)
                            .map(|c| c.name.to_string())
                    })
                    .collect();
                if names.is_empty() {
                    "不在".into()
                } else {
                    format!("在籍=[{}]", names.join(","))
                }
            }
            Some(ConditionType::PositionCondition) => {
                let player =
                    self.try_resolve_condition_player(condition.get_target().unwrap_or("self"));
                let ids: Vec<(usize, &i16)> = player.map_or_else(Vec::new, |p| {
                    p.stage
                        .stage
                        .iter()
                        .enumerate()
                        .filter(|(_, &id)| id != -1)
                        .collect()
                });
                if ids.is_empty() {
                    "不在".into()
                } else {
                    let pos_names = ["左", "中", "右"];
                    let desc: Vec<String> = ids
                        .iter()
                        .map(|(i, &id)| {
                            let name = self
                                .game_state
                                .card_database
                                .get_card(id)
                                .map(|c| c.name.to_string())
                                .unwrap_or_default();
                            format!("{}:{}", pos_names[*i], name)
                        })
                        .collect();
                    desc.join(", ")
                }
            }
            Some(ConditionType::LocationCondition) => {
                let loc = condition.get_location().unwrap_or("");
                if let Some(pos) = condition.get_position() {
                    let pos_str = pos.get_position().unwrap_or("?");
                    format!("位置={}", pos_str)
                } else {
                    loc.to_string()
                }
            }
            Some(ConditionType::StateCondition) => {
                let state = condition.get_state().map(|s| s.as_str()).unwrap_or("状態");
                let target = condition.get_target().unwrap_or("self");
                let player = self.try_resolve_condition_player(target);
                let resource_type = condition.get_resource_type();
                if resource_type == Some("energy") {
                    let active = player.map_or(0, |p| p.energy_zone.active_count());
                    let total = player.map_or(0, |p| p.energy_zone.cards.len());
                    format!("エネルギー active={}/{}", active, total)
                } else {
                    let loc = condition.get_location().unwrap_or("stage");
                    let stage_cards: Vec<i16> = match ZoneId::from_str(loc) {
                        Some(ZoneId::Stage) => player.map_or_else(Vec::new, |p| {
                            p.stage
                                .stage
                                .iter()
                                .filter(|&&id| id != -1)
                                .copied()
                                .collect()
                        }),
                        _ => vec![],
                    };
                    let matching = stage_cards
                        .iter()
                        .filter(|&&cid| {
                            crate::ability::util::orientation_matches_state(
                                self.game_state.mods.get_orientation_modifier(cid),
                                state,
                            )
                        })
                        .count();
                    format!(
                        "{}状態のメンバー={}枚 (ステージ計{}枚)",
                        state,
                        matching,
                        stage_cards.len()
                    )
                }
            }
            Some(ConditionType::MovementCondition) => {
                let mov = condition.get_movement().unwrap_or("?");
                let count = self
                    .game_state
                    .recently_moved_cards()
                    .as_ref()
                    .map(|v| v.len())
                    .unwrap_or(0);
                format!("移動={}, 移動枚数={}", mov, count)
            }
            Some(ConditionType::TemporalCondition) => {
                let appeared = self.game_state.cards_appeared_this_turn.len();
                let moved = self.game_state.cards_moved_this_turn.len();
                format!("登場={}, 移動={}", appeared, moved)
            }
            Some(ConditionType::NoExcessHeart) => {
                if self.no_excess_heart_flag(condition.get_target().unwrap_or("self")) {
                    "余剰ハートなし".into()
                } else {
                    "余剰ハートあり".into()
                }
            }
            Some(ConditionType::AnyOfCondition) => {
                if let Some(ref any_of) = condition.get_any_of() {
                    format!("条件={:?}", any_of)
                } else {
                    String::new()
                }
            }
            Some(ConditionType::ChoiceCondition) => {
                if let Some(opts) = condition.get_options() {
                    format!("選択肢={}個", opts.len())
                } else {
                    "選択肢なし".into()
                }
            }
            Some(ConditionType::EnergyStateCondition) => condition
                .get_state()
                .map(CardState::as_str)
                .map(|s| format!("エネルギー状態={}", s))
                .unwrap_or_default(),
            Some(ConditionType::StateChangeCondition) => {
                let from = condition.get_from_state().unwrap_or("?");
                let to = condition.get_to_state().unwrap_or("?");
                format!("状態変化: {}→{}", from, to)
            }
            Some(ConditionType::AllCostComparisonCondition) => {
                let op = condition.get_operator().unwrap_or(">");
                format!("全コスト比較{}?", op)
            }
            Some(ConditionType::ScoreThresholdCondition) => {
                let op = condition.get_operator().unwrap_or(">=");
                format!("スコア{} {}?", op, condition.get_count().unwrap_or(1))
            }
            Some(ConditionType::ResourceCondition) => {
                format!("資源={}", condition.get_resource_type().unwrap_or("?"))
            }
            _ => String::new(),
        }
    }

    fn describe_appearance_actual(&self, condition: &Condition) -> String {
        let target = condition.get_target().unwrap_or("self");
        let player = self.try_resolve_condition_player(target);
        let location = condition.get_location().unwrap_or("");

        // Check position constraints first
        let mut position_str = String::new();
        if let Some(pos) = condition.get_position() {
            position_str = format!("位置={}", pos.get_position().unwrap_or("?"));
        } else if let Some(ref act_pos) = condition.get_activation_position() {
            let card_id = self.activating_card_id;
            let ok = player.is_some_and(|pl| {
                act_pos.split(',').any(|p| {
                    let Some(idx) = crate::ability::util::stage_position_index(p) else {
                        return true;
                    };
                    idx < pl.stage.stage.len()
                        && card_id.is_some()
                        && pl.stage.stage[idx] == card_id.unwrap()
                })
            });
            if ok {
                position_str = format!("位置=OK({})", act_pos);
            } else {
                let actual_pos = card_id
                    .and_then(|id| {
                        player.and_then(|pl| {
                            pl.stage
                                .stage
                                .iter()
                                .position(|&c| c == id)
                                .map(|i| ["左", "中", "右"][i])
                        })
                    })
                    .unwrap_or("?");
                position_str = format!("位置=不適合(現在{}、期待{})", actual_pos, act_pos);
            }
        }

        match ZoneId::from_str(location) {
            Some(ZoneId::Stage) => {
                let stage_ids: Vec<i16> = player.map_or_else(Vec::new, |p| {
                    p.stage
                        .stage
                        .iter()
                        .filter(|&&id| id != -1)
                        .copied()
                        .collect()
                });
                if stage_ids.is_empty() {
                    return format!("不在 {}", position_str).trim().to_string();
                }
                // Card side reads the precomputed key; needles are canonical
                // from the parser, so nothing below normalises.
                let stage_names: Vec<crate::core::types::ArcStr> = stage_ids
                    .iter()
                    .filter_map(|&cid| {
                        self.game_state
                            .card_database
                            .get_card(cid)
                            .map(|c| c.name_key.clone())
                    })
                    .collect();
                // Check character match. `chars` is squashed at generation time
                // and `stage_names` is `name_key`, so no normalisation here.
                if let Some(chars) = condition.get_characters() {
                    for ch in chars {
                        let found = stage_names.iter().any(|n| n.contains(ch.as_str()));
                        if !found {
                            return format!("{}不在 {}", ch, position_str).trim().to_string();
                        }
                    }
                    // All matched — check cost_reference
                    if let Some(ref ref_char) = condition.get_cost_reference_character() {
                        let subject = &chars[0];
                        let cost_of_named = |want: &str| {
                            stage_ids
                                .iter()
                                .filter_map(|&cid| {
                                    let card = self.game_state.card_database.get_card(cid)?;
                                    let n = &card.name_key;
                                    n.contains(want).then_some(card.cost).flatten()
                                })
                                .next()
                        };
                        let sub_cost = cost_of_named(subject);
                        let ref_cost = cost_of_named(ref_char);
                        let op = condition
                            .get_cost_reference_operator()
                            .map(|o| o.as_str())
                            .unwrap_or(">");
                        let cost_part = match (sub_cost, ref_cost) {
                            (Some(sc), Some(rc)) => format!(
                                "{}コスト({}) {} {}コスト({})",
                                subject, sc, op, ref_char, rc
                            ),
                            (Some(sc), None) => {
                                format!("{}コスト({}) {} {} (不在)", subject, sc, op, ref_char)
                            }
                            (None, Some(rc)) => {
                                format!("{}(不在) {} {}コスト({})", subject, op, ref_char, rc)
                            }
                            (None, None) => format!("{}も{}も不在", subject, ref_char),
                        };
                        let cost_part = if position_str.is_empty() {
                            cost_part
                        } else {
                            format!("{} {}", cost_part, position_str)
                        };
                        return cost_part;
                    }
                }
                // No cost reference, or no characters named: the roster itself is
                // the description. Both branches are the same text.
                let names: Vec<String> = stage_ids
                    .iter()
                    .filter_map(|&cid| {
                        self.game_state
                            .card_database
                            .get_card(cid)
                            .map(|c| c.name.to_string())
                    })
                    .collect();
                if position_str.is_empty() {
                    format!("在籍=[{}]", names.join(", "))
                } else {
                    format!("在籍=[{}] {}", names.join(", "), position_str)
                }
            }
            Some(ZoneId::Hand) => {
                format!("手札={}枚", player.map_or(0, |p| p.hand.cards.len()))
            }
            Some(ZoneId::Discard) => format!(
                "控え室={}枚",
                player.map_or(0, |p| p.waitroom.cards.len())
            ),
            _ => String::new(),
        }
    }
}
