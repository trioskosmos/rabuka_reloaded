//! What a card is, and what it can do.
//!
//! `gain_ability` (11), `gain_ability_from_source` (2), `invalidate_ability`
//! (1), `suppress_ability_trigger` (1), `activate_ability` (1) and
//! `set_card_identity` (1) - 17 of the 936 unique abilities. One group
//! because they are the actions that change a card's ability set or its
//! identity, and nothing else in the engine does.


use super::super::resolver::AbilityResolver;

use super::super::util;

use crate::card::{Ability, AbilityEffect};

use crate::game_state::GameState;



#[cfg(feature = "no_std")]
use alloc::{
    boxed::Box,
    string::{String, ToString},
    vec::Vec,
};

impl AbilityResolver {

    pub(crate) fn execute_gain_ability_effect(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        let text_binding = effect.ability_gain_any();
        let text = text_binding
            .filter(|s| !s.is_empty())
            .or({
                if effect.text.is_empty() {
                    None
                } else {
                    Some(effect.text.as_ref())
                }
            })
            .unwrap_or("");

        // 「自分のステージにいる『Aqours』のメンバー2人までは…を得る」 — the
        // targets chosen STAGE members, not the activating card. Mirror the
        // change_state flow: prompt once (deferred via pending_actions), then
        // register the gained ability on each selection.
        //
        // The node carries `source`/`card_type`/`group_names` describing whichever
        // clause named a stage member group, and a CONDITION is not a usable
        // discriminator: PL!S-bp6-007-R is conditioned and still a member choice.
        // The exact test is whether the text being GRANTED names stage members
        // itself. In PL!-pb2-005 星空凛 — 「…場合、ライブ終了時まで、「{{jyouji}}自分の
        // ステージにいる『μ's』のメンバーは、{{icon_blade}}を得る。」を得る」 — the
        // stage/group vocabulary belongs to the gained 常時, the real subject is
        // herself, and treating it as a member choice made her gain nothing.
        let gained_text = effect.ability_gain_any().unwrap_or("");
        let gained_names_stage_members = gained_text.contains("ステージ")
            && (gained_text.contains("メンバー") || gained_text.contains("メンバーカード"));
        let stage_member_targeting = !gained_names_stage_members
            && effect.source == Some(crate::ability::enums::ZoneId::Stage)
            && effect.card_type_any() == Some(&crate::card::CardType::Member)
            && effect.group_names_any().is_some_and(|g| !g.is_empty());

        if stage_member_targeting && self.selection.cards.is_empty() {
            let card_db = gs.card_database.clone();
            let groups: Vec<String> = effect
                .group_names_any()
                .map(|g| g.to_vec())
                .unwrap_or_default();
            let target_name = effect.target_name();
            let Some(target_player) = gs.try_resolve_target_player(target_name) else {
                return Err(format!(
                    "unresolvable target '{target_name}' — refusing (wrong-player guard)"
                ));
            };
            let candidates: Vec<usize> = target_player
                .stage
                .stage
                .iter()
                .enumerate()
                .filter(|(_, &cid)| {
                    cid != -1
                        && groups.iter().any(|g| {
                            crate::ability::util::card_matches_group_str(&card_db, cid, Some(g))
                        })
                })
                .map(|(i, _)| i)
                .collect();
            if !candidates.is_empty() {
                let pick = (effect.count_or(1) as usize).min(candidates.len());
                self.awaiting.choice = Some(
                    crate::ability::types::Choice::select_cards(
                        crate::ability::enums::ZoneId::Stage.to_str(),
                        pick,
                        format!("Select up to {} member(s) to gain the ability", pick),
                        true,
                    )
                    .description_ja(Some(format!("能力を得るメンバーを{}体選択", pick)))
                    .card_type(effect.card_type_any().map(|ct| format!("{:?}", ct)))
                    .group(groups.first().cloned())
                    .filtered_indices(Some(candidates))
                    .target_player_id(Some(effect.target_name().to_string()))
                    .is_select_action(true)
                    .build(),
                );
                self.awaiting.stage_select_intent =
                    Some(crate::ability::types::StageSelectIntent::CollectTargets);
                self.in_flight.execution_context =
                    crate::ability::types::ExecutionContext::SingleEffect { effect_index: 0 };
                // Re-apply THIS effect after the choice so the non-empty
                // selected_cards branch below registers per member.
                gs.ability_queue.set_pending_actions(vec![effect.clone()]);
                return Ok(());
            }
        }

        // 「ほかのすべてのメンバーより多くのハートを持つメンバーは…を得る」
        // (PL!N-bp8-031-L Eutopia). `picker: "most_hearts"` is the parser's
        // marker for this superlative, which otherwise decays into `all: true`
        // and grants the ability to the activating LIVE card. Recipients are
        // selected by a property, not by a zone/count, so the normal
        // selection/stage-member-targeting paths above do not apply. A tie for
        // the maximum yields no recipient at all.
        if effect.picker_any() == Some("most_hearts") && self.selection.cards.is_empty() {
            let winners =
                crate::ability::condition::most_hearts_on_both_stages(gs);
            log::debug!("[GAIN_ABILITY] most_hearts recipients={winners:?}");
            for target_card in winners {
                self.execute_gain_ability(
                    gs,
                    text,
                    effect.target_name(),
                    effect.duration_any(),
                    effect.gained_effect_any().cloned().map(Box::new),
                    effect.ability_gain_trigger_any(),
                    Some(target_card),
                )?;
            }
            return Ok(());
        }

        let targets: Vec<i16> = if self.selection.cards.is_empty() {
            // 「これによってウェイト状態になったメンバーは…を得る」 — the gain
            // carries no explicit target; the anaphora points at the member(s)
            // put to wait BY THIS ABILITY'S COST, which the engine already
            // tracks in last_cost_waited_members (cleared per cost payment,
            // cost.rs pay_cost_change_state; filled by the stage-select
            // handler). Binding to activating_card instead made Chika
            // PL!S-bp3-001-R＋'s 「常時ライブの合計スコア＋１」 live/die with
            // the source instead of the waited member (printed text:
            // abilities.json — the +1 belongs to これによってウェイト状態に
            // なったメンバー, so a baton touch removing the source must keep
            // the bonus and removing the recipient must drop it).
            let refs_cost_wait = effect.anaphora_any() == Some("cost_waited");
            if refs_cost_wait && !gs.last_cost_waited_members.is_empty() {
                gs.last_cost_waited_members.clone()
            } else {
                gs.activating_card.into_iter().collect()
            }
        } else {
            core::mem::take(&mut self.selection.cards).to_vec()
        };

        // 「このメンバーは、そのカードが持つ【登場】能力1つを得る」 (PL!HS-bp8-004
        // 百生吟子 ab#1) — the gained ability is a COPY of one printed on the
        // card that paid the activation cost, and the clause names it only by
        // its trigger. The generic path below registers the DESCRIPTION string
        // as a synthetic ability, which resolves to nothing; the follow-up
        // 「その【登場】能力を…発動させる」 then had nothing to fire, so the whole
        // second half of the ability was dead (QA Q345/Q346). Copy the printed
        // ability instead — the copy belongs to the GAINING member, which is
        // exactly what Q345's ruling states (「このメンバー（【登場】能力を
        // 得ている吟子）をウェイトにする」), so its 「このメンバー」 resolves to
        // the gainer and not to the card sitting in the discard.
        if gained_text.contains("そのカードが持つ") && effect.gained_effect_any().is_none() {
            self.copy_cost_card_ability(gs, effect, &targets);
            return Ok(());
        }

        for target_card in targets {
            // Propagated rather than discarded: this used to be `let _ =`, so a card
            // that could not receive the ability was skipped and the effect still
            // reported success. `execute_gain_ability` signals "needs a choice" by
            // setting the pending choice and returning Ok, so an Err is a real
            // failure and not control flow.
            self.execute_gain_ability(
                gs,
                text,
                effect.target_name(),
                effect.duration_any(),
                effect.gained_effect_any().cloned().map(Box::new),
                effect.ability_gain_trigger_any(),
                Some(target_card),
            )?;
        }
        Ok(())
    }

    /// Register, on each target, a COPY of an ability printed on the card that
    /// paid the activation cost (「そのカードが持つ【登場】能力1つを得る」).
    ///
    /// The trigger to copy is the one the clause names — the printed text
    /// identifies the ability only by its icon, so `ability_gain_trigger`
    /// (filled by the parser from that icon) is the selector. Nothing is
    /// registered when the cost card cannot be found or carries no ability
    /// with that trigger; the effect then simply grants nothing, which is what
    /// 「得る」 with no matching ability means.
    fn copy_cost_card_ability(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
        targets: &[i16],
    ) {
        let Some(trigger_raw) = effect.ability_gain_trigger_any() else {
            log::debug!(
                "[GAINED_COPY] no ability_gain_trigger on {:?} — nothing to copy",
                effect.text
            );
            return;
        };
        let wanted: Vec<crate::triggers::TriggerKind> =
            crate::triggers::parse_triggers(trigger_raw).collect();
        // 「そのカード」 is the card this ability's cost put into the discard,
        // i.e. the most recent move at effect time. Same resolution the
        // `activate_ability` executor uses for `source_card: "cost_card"`.
        let Some(source_id) = gs
            .recently_moved_cards()
            .as_ref()
            .and_then(|cards| cards.last().copied())
        else {
            log::debug!(
                "[GAINED_COPY] trigger={} but no recently moved cost card",
                trigger_raw
            );
            return;
        };
        // Scoped so the card-database borrow ends before the writes below.
        let copied = {
            let Some(source_card) = gs.card_database.get_card(source_id) else {
                return;
            };
            source_card.abilities.iter().find_map(|ability_ref| {
                let ability = ability_ref.resolve();
                wanted
                    .iter()
                    .any(|kind| ability.has_trigger(*kind))
                    .then_some(ability)
            })
        };
        let Some(ability) = copied else {
            log::debug!(
                "[GAINED_COPY] cost card {} has no {} ability",
                source_id,
                trigger_raw
            );
            return;
        };
        for &target_card in targets {
            gs.gained_card_abilities
                .entry(target_card)
                .or_default()
                .push(crate::Arc::clone(&ability));
            gs.gained_ability_sources
                .entry(target_card)
                .or_default()
                .push(source_id);
            gs.gained_abilities
                .entry(target_card)
                .or_default()
                .push(ability.full_text.to_string());
            log::debug!(
                target: "rabuka_engine::events",
                "[GAINED_COPY] recipient={} copied {} ability from cost card {}",
                target_card,
                trigger_raw,
                source_id
            );
        }
    }

    pub(crate) fn execute_set_card_identity_effect(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        if effect.all_regions_any().unwrap_or(false) {
            self.execute_set_card_identity_all_regions(gs, effect);
        } else {
            self.execute_set_card_identity(
                gs,
                &effect.identities_any().cloned().unwrap_or_default(),
            );
        }
        Ok(())
    }

    // ===== LEAF EFFECTS (all data directly from AbilityEffect params) =====

    /// `modify_yell_source` executed by a non-constant ability.
    ///
    /// The 常時 printing (PL!S-bp7-022-L 恋になりたいAQUARIUM) is applied by
    /// `refresh_yell_sources`'s constant scan. The ライブ開始時 printing
    /// (PL!S-cl1-007-CL 「ライブ終了時まで、自分のエールは、デッキの上から行う代わりに
    /// デッキの下から行う」) reaches dispatch instead, and dispatch used to be a
    /// no-op — the effect never applied, so the paid cost bought nothing.
    ///
    /// The timed flag is kept SEPARATE from `yell_from_bottom` because
    /// `refresh_yell_sources` recomputes that field from the constants on every
    /// `recalculate_constants`; a live-scoped modifier written into it directly
    /// would be wiped by the next recalculation. `refresh_yell_sources` ORs this
    /// flag in, and the `yell_source` temporary effect clears it at expiry.
    pub(crate) fn execute_modify_yell_source(&mut self, gs: &mut GameState, effect: &AbilityEffect) {
        // Only the deck-bottom form exists in the corpus; anything else is a
        // source the yell path does not know, so it must not set the flag.
        if effect.yell_source_any() != Some("deck_bottom") {
            log::warn!(
                "[YELL_SOURCE] unsupported yell_source {:?} — ignored (paid cost buys nothing)",
                effect.yell_source_any()
            );
            return;
        }
        let target = effect.target_name().to_string();
        {
            let Some(player) = gs.try_resolve_target_player_mut(&target) else {
                return;
            };
            player.timed_yell_from_bottom = true;
            player.yell_from_bottom = true;
        }
        log::debug!(
            "[YELL_SOURCE] {} yells from the deck bottom (duration {:?})",
            target,
            effect.duration_any()
        );
        // Register the duration so the flag expires with the live. A permanent
        // (no duration) printing would skip the temporary effect and stay set
        // until the next live's state clear.
        if effect.duration_any().is_some() {
            crate::ability::util::push_temporary_effect(
                gs,
                "yell_source",
                effect.duration_any(),
                &target,
                "Yell from the bottom of the deck",
                None,
            );
        }
    }

    pub(crate) fn execute_activate_ability(&mut self, gs: &mut GameState, effect: &AbilityEffect) {
        let ability_text_binding = effect.ability_text_any();
        let ability_text = ability_text_binding.unwrap_or("");
        let target_trigger_binding = effect.target_trigger_any();
        let target_trigger = target_trigger_binding;
        let source_card_binding = effect.source_card_any();
        let source_card = source_card_binding;

        // Which cards' abilities are fired. "previous_selected" (emitted by the
        // parser for 「そのカーチEそれらが持つ…能力を発動させる、E fires EVERY selected
        // card  Ee.g. 渡辺曁Eab#2: select THIS + 1 other Aqours member, then fire
        // each of their 登場 abilities.
        let use_selected = source_card == Some("previous_selected");
        let card_ids: Vec<i16> = if use_selected {
            self.selection.previous_selected().all_ids().to_vec()
        } else {
            let single = source_card.and_then(|sc| match sc {
                "cost_card" => gs
                    .recently_moved_cards()
                    .as_ref()
                    .and_then(|cards| cards.last().copied()),
                _ => None,
            });
            single.into_iter().collect()
        };

        // The ability trigger to fire. Parser always emits target_trigger
        // (icon markup or plain JP keyword fallback in _try_activate_ability).
        let trigger = target_trigger;

        let player_id = gs
            .ability_queue
            .current_entry()
            .map(|e| e.player_id.clone())
            .unwrap_or_default();

        // 「その【登場】能力をコストを支払わずに発動させる」 (PL!HS-bp8-004 百生吟子
        // ab#1) — the ability was just gained FROM the card that paid the cost,
        // so it lives in `gained_card_abilities` of the GAINING member. Fire it
        // from there: the entry then belongs to that member, which is what
        // makes the fired ability's 「このメンバー」 mean the gainer (Q345), and
        // the cost is waived rather than paid, so a 「そうした場合」 consequence
        // does not happen (Q343).
        if source_card == Some("self_gained") {
            self.fire_self_gained_ability(gs, trigger, player_id.as_str(), effect);
            return;
        }

        if let Some(trig) = trigger {
            for cid in card_ids {
                // Borrow the card, don't clone it: the find_map below is the
                // only reader, and it completes before the `&mut gs` enqueue,
                // so NLL ends the database borrow in between. The old
                // `(card_no.to_string(), name.to_string(), abilities.clone())`
                // paid two String allocations plus a Vec clone per card —
                // `card_no`/`name` are already `ArcStr`, so cloning the handles
                // is a refcount bump.
                let Some(card) = gs.card_database.get_card(cid) else {
                    continue;
                };
                let card_no = card.card_no.clone();
                let name = card.name.clone();
                // `find_map` + `with_ability`: only the first matching
                // ability's text is used, so the eager map/filter/collect of
                // owned `Arc`s (one `Arc::clone` per ability — an atomic RMW
                // on a shared cache line) collapses to one cache peek that
                // stops at the first match.
                let matching = card.abilities.iter().find_map(|a| {
                    a.with_ability(|a| {
                        (a.triggers
                            .as_ref()
                            .and_then(|t| t.split('/').next())
                            .unwrap_or("")
                            == trig)
                            .then(|| a.full_text.clone())
                    })
                });
                if let Some(full_text) = matching {
                    // Q273: fire through the normal ability queue so the 登場
                    // ability's own cost is paid before its effect resolves.
                    let ability_id = format!("{}_{}", card_no, full_text);
                    gs.trigger_auto_ability(
                        ability_id,
                        crate::game_state::AbilityTrigger::Debut,
                        player_id.as_str(),
                        Some(card_no),
                        Some(cid),
                        None,
                        None,
                    );
                    let pp = self.player_prefix(gs);
                    gs.push_rule_log_fmt(format_args!(
                        "{} {}: [[log_activated_ability:trigger={}]]",
                        pp, trig, name
                    ));
                }
            }
            return;
        }

        // Fallback: store gained ability string
        if let Some(card_id) = gs.activating_card {
            let mut text = ability_text.to_string();
            if let Some(trigger) = target_trigger {
                text = format!("{}_trigger:{}", text, trigger);
            }
            gs.gained_abilities.entry(card_id).or_default().push(text);
        }
    }

    /// Fire the ability a card has just GAINED, with its cost waived.
    ///
    /// 「その〈trigger〉能力をコストを支払わずに発動させる」 fires the copy that
    /// `copy_cost_card_ability` registered on the gaining member. The gained
    /// ability is enqueued through the normal queue path
    /// (`{card_no}_gained_{idx}`, which `trigger_auto_ability` routes to
    /// `enqueue_gained_ability`), so it gets a real entry with the gaining
    /// member as its source — and that entry is then marked `cost_waived`, not
    /// `cost_paid`, so its cost phase is skipped without pretending a payment
    /// happened (Q345 skips 桂城泉's self-wait and hand discard; Q343 keeps
    /// 大沢瑠璃乃's 「そうした場合」 consequence from firing).
    ///
    /// Nothing is fired when the member has no gained ability with the named
    /// trigger: the waiver cannot conjure an ability that was never gained
    /// (e.g. the cost card's ability did not match the gain condition).
    fn fire_self_gained_ability(
        &mut self,
        gs: &mut GameState,
        trigger: Option<&str>,
        player_id: &str,
        effect: &AbilityEffect,
    ) {
        let Some(trigger_raw) = trigger else {
            log::debug!("[SELF_GAINED] no target_trigger — nothing to fire");
            return;
        };
        let Some(gainer) = gs.activating_card else {
            return;
        };
        let wanted: Vec<crate::triggers::TriggerKind> =
            crate::triggers::parse_triggers(trigger_raw).collect();
        let Some(card_no) = gs
            .card_database
            .get_card(gainer)
            .map(|card| card.card_no.clone())
        else {
            return;
        };
        // The most recently gained ability of that trigger is the one this
        // clause refers to (「その」 = the ability just gained).
        let gained_idx = gs
            .gained_card_abilities
            .get(&gainer)
            .and_then(|list| {
                list.iter()
                    .enumerate()
                    .rev()
                    .find(|(_, ability)| {
                        wanted.iter().any(|kind| ability.has_trigger(*kind))
                    })
                    .map(|(idx, _)| idx)
            });
        let Some(gained_idx) = gained_idx else {
            log::debug!(
                "[SELF_GAINED] member {} has no gained {} ability to fire",
                gainer,
                trigger_raw
            );
            return;
        };

        // Q344 — 「「徒町小鈴」以外の『蓮ノ空』のメンバーからバトンタッチして
        // 登場した場合」 is a condition on the card whose 登場 ability was
        // COPIED, not on the gainer. `copy_cost_card_ability` records that
        // original in `gained_ability_sources`; the baton touch on record
        // (`baton_touch_arriving_card_id`) belongs to the GAINING 吟子. When the
        // two differ the printed condition is false, so the copy must not be
        // enqueued at all — pinning the hand/deck untouched consequence.
        let copied_ability = gs
            .gained_card_abilities
            .get(&gainer)
            .and_then(|list| list.get(gained_idx))
            .map(crate::Arc::clone);
        let Some(copied_ability) = copied_ability else {
            return;
        };
        let has_baton_debut_gate = copied_ability
            .effect
            .as_ref()
            .and_then(|e| e.condition.as_deref())
            .is_some_and(|c| c.get_baton_touch_trigger() == Some(true));
        if has_baton_debut_gate {
            let copied_from = gs
                .gained_ability_sources
                .get(&gainer)
                .and_then(|sources| sources.get(gained_idx))
                .copied();
            let arrived = gs.baton_touch_arriving_card_id;
            log::debug!(
                "[SELF_GAINED] Q344 baton-debut gate: copied_from={:?} arrived={:?} \
                 verdict={}",
                copied_from,
                arrived,
                copied_from == arrived
            );
            if copied_from != arrived {
                return;
            }
        }

        let ability_id = format!("{}_gained_{}", card_no, gained_idx);
        let before = gs.ability_queue.len();
        gs.trigger_auto_ability(
            ability_id,
            crate::game_state::AbilityTrigger::Debut,
            player_id,
            Some(card_no),
            Some(gainer),
            None,
            None,
        );
        let enqueued = gs.ability_queue.len() > before;
        if !enqueued {
            log::debug!(
                "[SELF_GAINED] gained ability {} on {} was not enqueued",
                gained_idx,
                gainer
            );
            return;
        }
        let waived = gs.ability_queue.mark_last_cost_waived();
        if !waived {
            return;
        }

        // Q342 — the copy has now been fired through the 起動. Even when the
        // printed ability ALSO carries ライブ開始時 (e.g. 村野さやか
        // `PL!HS-pb1-010-R`, whose text is 登場/ライブ開始時), the SAME gained
        // ability must not fire again at that timing. Clear every automatic
        // trigger on the stored copy; the queue entry built above keeps its own
        // Arc and still resolves normally.
        let spent = gs
            .gained_card_abilities
            .get_mut(&gainer)
            .and_then(|list| list.get_mut(gained_idx));
        if let Some(slot) = spent {
            let ability = crate::Arc::make_mut(slot);
            log::debug!(
                "[SELF_GAINED] Q342 consume gained ability {} on {} (was {:?})",
                gained_idx,
                gainer,
                ability.triggers
            );
            ability.triggers = None;
            #[cfg(not(feature = "no_std"))]
            {
                ability.trigger_mask = std::sync::OnceLock::new();
                ability.trigger_position_mask = std::sync::OnceLock::new();
            }
        }

        if effect.skip_cost_any() != Some(true) {
            // Defensive: the parser emits `skip_cost` with `self_gained`, so a
            // missing flag means the clause was decoded from a shape we do not
            // model. The waiver is still the correct reading of `self_gained`,
            // but log it so the parse gap is visible.
            log::debug!(
                "[SELF_GAINED] self_gained without skip_cost on {:?}",
                effect.text
            );
        }
        let pp = self.player_prefix(gs);
        let name = self.card_name(gainer);
        gs.push_rule_log_fmt(format_args!(
            "{} {}: [[log_activated_ability:trigger={}]]",
            pp, trigger_raw, name
        ));
    }

    pub(crate) fn execute_invalidate_ability(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        let trigger = match effect.target_trigger_any() {
            Some("ライブ開始時") => crate::game_state::AbilityTrigger::LiveStart,
            Some("ライブ成功時") => crate::game_state::AbilityTrigger::LiveSuccess,
            _ => {
                self.carried.last_action_result = Some((effect.action, false));
                return Err("invalidate_ability has no supported target_trigger".to_string());
            }
        };
        let duration = match effect.duration_any() {
            Some(code) => match crate::ability::util::parse_duration(code) {
                Some(duration) => duration,
                None => {
                    self.carried.last_action_result = Some((effect.action, false));
                    return Err(format!("unsupported duration code: {code}"));
                }
            },
            None => crate::core::types::Duration::Permanent,
        };

        if effect.is_self_target() {
            let Some(card_id) = gs.activating_card else {
                self.carried.last_action_result = Some((effect.action, false));
                return Err("no activating card for self-targeted invalidation".to_string());
            };
            let succeeded = gs.try_add_ability_invalidation(card_id, trigger, duration);
            self.carried.last_action_result = Some((effect.action, succeeded));
            if succeeded {
                if crate::core::runtime_flags::logging_enabled() {
                    let pp = self.player_prefix(gs);
                    let cn = self.card_name(card_id);
                    gs.push_rule_log_fmt(format_args!(
                        "{} {}: [[log_negate_ability_self]]",
                        pp, cn
                    ));
                }
            }
            return Ok(());
        }

        let target = effect.target.as_deref().unwrap_or("self");
        let Some(player) = gs.try_resolve_target_player(target) else {
            return Err(format!(
                "unresolvable target '{target}' — refusing (wrong-player guard)"
            ));
        };
        let stage_ids: Vec<i16> = player
            .stage
            .stage
            .iter()
            .copied()
            .filter(|&id| id != -1)
            .collect();
        let filter = super::util::CardFilter::from_effect(effect);
        let matching = super::util::matching_ids(&stage_ids, &gs.card_database, &filter, true);
        // Printed targeting is ANY matching member (「相手のステージにいる
        // メンバー1人の…能力を無効にする」); whether the pick actually
        // invalidates something is the RESULT, gated downstream by
        // 「これにより無効にした場合」. Q316 rules the second-Kotori case
        // explicitly: the player may still choose the already-invalidated
        // member, and simply gains no heart. Filtering the prompt to
        // not-yet-invalidated carriers removed that choice (and auto-
        // skipped plain-member stages with no prompt at all).
        let valid: Vec<i16> = matching
            .iter()
            .copied()
            .filter(|card_id| {
                gs.card_has_ability_trigger(*card_id, &trigger)
                    && !gs.is_ability_invalidated(*card_id, &trigger)
            })
            .collect();
        log::debug!(
            "[INVALIDATE] source={:?} target={} trigger={:?} card_type={:?} group={:?} matching={:?} valid={:?}",
            gs.activating_card,
            target,
            trigger,
            effect.card_type_any(),
            effect.group_names_any(),
            matching,
            valid
        );

        if matching.is_empty() {
            self.carried.last_action_result = Some((effect.action, false));
            return Ok(());
        }

        if self.selection.cards.is_empty() {
            let filtered_indices: Vec<usize> = player
                .stage
                .stage
                .iter()
                .enumerate()
                .filter_map(|(index, &card_id)| matching.contains(&card_id).then_some(index))
                .collect();
            self.awaiting.choice = Some(
                crate::ability::types::Choice::select_cards(
                    crate::ability::enums::ZoneId::Stage.to_str(),
                    1,
                    "Select one member whose ability will be invalidated",
                    effect.optional_any().unwrap_or(false),
                )
                .description_ja(Some("無効化する能力のメンバーを選択".to_string()))
                .card_type(
                    effect
                        .card_type_any()
                        .map(|card_type| card_type.as_card_str().to_string()),
                )
                .group(effect.group_names_any().and_then(|g| g.first().cloned()))
                .filtered_indices(Some(filtered_indices))
                .target_player_id(Some(target.to_string()))
                .is_select_action(true)
                .build(),
            );
            self.awaiting.stage_select_intent =
                Some(crate::ability::types::StageSelectIntent::CollectTargets);
            self.in_flight.execution_context = crate::ability::types::ExecutionContext::SingleEffect {
                effect_index: 0,
            };
            gs.ability_queue.set_pending_actions(vec![effect.clone()]);
            return Ok(());
        }

        let selected = self.selection.cards.first().copied();
        let succeeded = selected.is_some_and(|card_id| {
            valid.contains(&card_id)
                && gs.try_add_ability_invalidation(card_id, trigger, duration)
        });
        self.selection.cards.clear();
        self.selection.chosen_names.clear();
        self.carried.last_action_result = Some((effect.action, succeeded));
        if succeeded {
            if crate::core::runtime_flags::logging_enabled() {
                let pp = self.player_prefix(gs);
                let cn = self.card_name(gs.activating_card.unwrap_or_default());
                gs.push_rule_log_fmt(format_args!("{} {}: [[log_negate_ability]]", pp, cn));
            }
        }
        Ok(())
    }

    /// `SuppressAbilityTrigger` — deliberately a log-and-continue.
    ///
    /// The suppression itself is NOT applied here, and must not be. It is a
    /// DECLARATIVE scan: `turn::trigger_scan::is_trigger_suppressed` looks for a
    /// card on the owning player's stage (or in their live card zone) whose
    /// `SuppressAbilityTrigger` ability names the trigger, and
    /// `trigger_live_start_abilities` / `trigger_live_success_abilities` consult it
    /// before enqueuing anything.
    ///
    /// That is the only correct place for it, and it is what the printed rule
    /// 「自分のステージにいるメンバーが持つライブ開始時能力は発動しない」
    /// (PL!SP-pb2-046-L Butterfly Wing) actually says: a property of the current
    /// board, re-read whenever the trigger fires. A state mutation here would be
    /// wrong twice over — it would suppress abilities of cards that left the stage
    /// afterwards, and the `Duration`-keyed pruning in
    /// `invalidation_still_active` has no entry to expire for a 常時 effect that is
    /// simply no longer on the board.
    ///
    /// Covered by `live_success_invalidation_and_live_start_suppression_test.rs`
    /// (own-stage suppression, live-card-zone source, and owner scoping against an
    /// identically-named member on the opponent's stage).
    pub(crate) fn execute_suppress_ability_trigger(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        let trigger_binding = effect.suppressed_trigger_any();
        let trigger = trigger_binding.unwrap_or("unknown");
        if let Some(card_id) = gs.activating_card {
            let pp = self.player_prefix(gs);
            let cn = self.card_name(card_id);
            gs.push_rule_log_fmt(format_args!(
                "{} {}: [[log_suppress_ability:trigger={}]]",
                pp, cn, trigger
            ));
        }
        log::info!(
            "[SUPPRESS] suppressing trigger={} for card={:?}",
            trigger,
            gs.activating_card
        );
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
pub(crate) fn execute_gain_ability(
        &mut self,
        gs: &mut GameState,
        ability_text: &str,
        target: &str,
        duration: Option<&str>,
        gained_effect: Option<Box<AbilityEffect>>,
        trigger: Option<&str>,
        target_card: Option<i16>,
    ) -> Result<(), String> {
        if let Some(card_id) = target_card {
            gs.gained_abilities
                .entry(card_id)
                .or_default()
                .push(ability_text.to_string());
            log::trace!(
                "[GAINED_ABILITY] tracked recipient={} source={:?}",
                card_id,
                gs.activating_card
            );
        }

        // Register the gained ability as a REAL synthetic ability so the
        // constant scanner (recalculate_constants) and trigger scans see it:
        //
        // - LIVE_SUCCESS gains 竊・live_success.png texticon + LiveSuccess
        //   re-trigger support (existing behavior).
        // - 蟶ｸ譎・gains 竊・scanned by collect_constant_ids_for and routed
        //   through the normal constant arms (e.g. ModifyScore target=
        //   "live_total" feeds p1/p2_constant_total_score_bonus).
        //
        // The old "+N digit parse" fallback only remains for legacy cards
        // whose gain_ability carries no structured gained_effect.
        let mut gained_constant = false;
        if let (Some(gained), Some(card_id)) = (gained_effect, target_card) {
            let triggers = trigger.and_then(|t| {
                if t.is_empty() {
                    None
                } else {
                    Some(t.to_string())
                }
            });
            let is_live_total = gained.target_any() == Some("live_total");
            let immediate_val = if gained.action == crate::ability::enums::ActionType::ModifyScore
                && !is_live_total
            {
                // Structured value first; fall back to the "+N"/"＋N" text
                // the old hack parsed (many cards carry no structured value).
                gained.value_any().or_else(|| {
                    ability_text
                        .split(['+', '\u{FF0B}'])
                        .nth(1)
                        .and_then(|s| {
                            s.chars()
                                .take_while(|c| c.is_ascii_digit())
                                .collect::<String>()
                                .parse::<u8>()
                                .ok()
                        })
                })
            } else {
                None
            }
            .unwrap_or(0);
            let gained_ability = Ability {
                full_text: ability_text.to_string(),
                triggerless_text: Some(ability_text.to_string()),
                triggers: triggers.map(Into::into),
                use_limit: None,
                is_null: false,
                cost: None,
                effect: Some(gained),
                keywords: None,
                #[cfg(not(feature = "no_std"))]
                trigger_mask: Default::default(),
                #[cfg(not(feature = "no_std"))]
                trigger_position_mask: Default::default(), #[cfg(not(feature = "no_std"))] activation_overlay: Default::default(), #[cfg(not(feature = "no_std"))] watch_event: Default::default(),
            };
            gained_constant = GameState::ability_matches_trigger(
                &gained_ability,
                &crate::core::types::AbilityTrigger::Constant,
            );
            gs.gained_card_abilities
                .entry(card_id)
                .or_default()
                .push(crate::Arc::new(gained_ability));
            gs.gained_ability_sources
                .entry(card_id)
                .or_default()
                .push(gs.activating_card.unwrap_or(-1));
            log::debug!(
                target: "rabuka_engine::events",
                "[T{} {:?}] {} gains an ability | recipient={} source={:?} trigger={:?} duration={:?} constant={} live_total={}",
                gs.turn_number,
                gs.current_phase,
                gs.card_database.get_card(card_id).map(|card| card.name.as_ref()).unwrap_or("unknown card"),
                card_id,
                gs.activating_card,
                trigger,
                duration,
                gained_constant,
                is_live_total
            );
            // Per-card score gains must ALSO apply immediately: many flows
            // and assertions read mods.score_modifiers right after
            // resolution, and live.rs computes live card scores from it.
            // (target="live_total" gains route through the constant scanner
            // into p*_constant_total_score_bonus instead.)
            if immediate_val != 0 {
                gs.mods.add_score_modifier(card_id, i16::from(immediate_val));
                log::debug!(
                    "[GAINED_ABILITY] immediate +{} score to card {}",
                    immediate_val,
                    card_id
                );
            }
            // A gained 常時 changes the constant landscape — make sure the
            // next recalculation picks it up.
            self.carried.last_gain_effect_data = Some(crate::core::types::EffectData::GainAbility {
                card_id,
                amount: i16::from(immediate_val),
                is_live_total,
            });
        }

        let pp = self.player_prefix(gs);
        let act_name = gs
            .activating_card
            .map(|c| self.card_name(c))
            .unwrap_or_default();
        gs.push_rule_log_fmt(format_args!(
            "{} {}: [[log_gain_ability]]: {}",
            pp, act_name, ability_text
        ));

        util::push_temporary_effect(
            gs,
            &format!("gain_ability:{}", ability_text),
            duration,
            target,
            &format!("Gained ability: {}", ability_text),
            self.carried.last_gain_effect_data.take(),
        );
        if gained_constant {
            gs.recalculate_constants();
            log::debug!(
                target: "rabuka_engine::events",
                "[T{} {:?}] Gained constant applied | recipient={:?} live_total_bonus: p1={} p2={}",
                gs.turn_number,
                gs.current_phase,
                target_card,
                gs.mods.p1_constant_total_score_bonus,
                gs.mods.p2_constant_total_score_bonus
            );
        }
        Ok(())
    }

    pub(crate) fn execute_gain_ability_from_source(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        let activating_card = match gs.activating_card {
            Some(c) => c,
            None => return Ok(()),
        };

        // This 常時 RE-DERIVES the whole copy set every time it runs, so the
        // registration is replaced rather than appended to. But the three
        // tables are NOT owned by this constant alone: `execute_gain_ability`
        // and `copy_cost_card_ability` write the same maps for the same card
        // id, so removing by CARD erased their grants too (twice per action,
        // since `recalculate_constants` runs that often).
        //
        // So remove only what this constant owns:
        //  * text entries are tagged `ability_from_source:<src>:<text>`;
        //  * `gained_card_abilities` and `gained_ability_sources` are pushed
        //    in lockstep by every writer, so the source entry tags the struct
        //    at the same index - one claimed pair per owned text.
        //
        // Clearing only the text table (an earlier behaviour) had two
        // reachable defects, both pinned by
        // `jidou/ability_watch/copied_ability_registration_lifecycle_test`:
        //
        //  * `gained_card_abilities` GREW once per recalculation. A single
        //    eligible under-card produced N copies after N scans, and each
        //    copy got its own `GAINED_ABILITY_INDEX_BASE + gained_idx`, so
        //    `trigger_live_success_abilities`' `(card_id, ability_index)` dedup
        //    could not collapse them and the copied ライブ成功時 fired N times.
        //  * The struct table was never pruned, so when the last source left
        //    the under-area the text table emptied while the `Ability` stayed —
        //    a stale copy the host could still activate.
        const TAG: &str = "ability_from_source:";
        let owned: Vec<(i16, String)> = gs
            .gained_abilities
            .get(&activating_card)
            .map(|texts| {
                texts
                    .iter()
                    .filter_map(|t| {
                        let rest = t.strip_prefix(TAG)?;
                        let (src, triggerless) = rest.split_once(':')?;
                        Some((src.parse::<i16>().ok()?, triggerless.to_string()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        if let Some(texts) = gs.gained_abilities.get_mut(&activating_card) {
            texts.retain(|t| !t.starts_with(TAG));
            if texts.is_empty() {
                gs.gained_abilities.remove(&activating_card);
            }
        }
        if !owned.is_empty() {
            let mut claimed = vec![false; owned.len()];
            let mut drop_idx: Vec<usize> = Vec::new();
            if let (Some(abilities), Some(sources)) = (
                gs.gained_card_abilities.get(&activating_card),
                gs.gained_ability_sources.get(&activating_card),
            ) {
                for (i, (ability, &src)) in abilities.iter().zip(sources.iter()).enumerate() {
                    let tt = ability.triggerless_text.as_deref().unwrap_or("");
                    let hit = owned
                        .iter()
                        .enumerate()
                        .find(|(k, (osrc, ott))| {
                            !claimed[*k] && *osrc == src && ott.as_str() == tt
                        })
                        .map(|(k, _)| k);
                    if let Some(k) = hit {
                        claimed[k] = true;
                        drop_idx.push(i);
                    }
                }
            }
            if !drop_idx.is_empty() {
                let keep = |i: usize| !drop_idx.contains(&i);
                if let Some(abilities) = gs.gained_card_abilities.get_mut(&activating_card) {
                    let mut i = 0;
                    abilities.retain(|_| {
                        i += 1;
                        keep(i - 1)
                    });
                    if abilities.is_empty() {
                        gs.gained_card_abilities.remove(&activating_card);
                    }
                }
                if let Some(sources) = gs.gained_ability_sources.get_mut(&activating_card) {
                    let mut i = 0;
                    sources.retain(|_| {
                        i += 1;
                        keep(i - 1)
                    });
                    if sources.is_empty() {
                        gs.gained_ability_sources.remove(&activating_card);
                    }
                }
            }
        }

        let player = if gs.player1.stage.stage.contains(&activating_card) {
            &gs.player1
        } else if gs.player2.stage.stage.contains(&activating_card) {
            &gs.player2
        } else {
            return Ok(());
        };

        let pos = player
            .stage
            .stage
            .iter()
            .position(|&id| id == activating_card);
        let area = match pos {
            Some(0) => crate::zones::MemberArea::LeftSide,
            Some(1) => crate::zones::MemberArea::Center,
            Some(2) => crate::zones::MemberArea::RightSide,
            _ => return Ok(()),
        };

        let under_cards: Vec<i16> = player.stage.get_under_cards(area).to_vec();
        let card_db = self.card_db();

        let source_cards: Vec<i16> = under_cards
            .iter()
            .filter(|&&id| id != -1)
            .filter(|&&id| {
                let c = match card_db.get_card(id) {
                    Some(c) => c,
                    None => return false,
                };

                if let Some(ct) = effect.card_type_any() {
                    let type_ok = match *ct {
                        crate::card::CardType::Member => {
                            c.card_type == crate::card::CardType::Member
                        }
                        crate::card::CardType::Live => c.card_type == crate::card::CardType::Live,
                        crate::card::CardType::Energy => {
                            c.card_type == crate::card::CardType::Energy
                        }
                    };
                    if !type_ok {
                        return false;
                    }
                }

                if let Some(cl) = effect.cost_limit_any() {
                    let card_cost = c.cost.unwrap_or(0);
                    let op_binding = effect.cost_limit_operator_any();
                    let op = op_binding.as_deref().unwrap_or("<=");
                    // compare_with_operator knows every operator spelling,
                    // including "=" — the canonical form Operator::Eq serialises
                    // to and the VM decodes. This used to hand-roll the list
                    // and omit "=", which sent equality down the unknown branch
                    // and silently turned it into "cost at most". An operator
                    // this engine does not know keeps the old `<=` reading,
                    // because a cost cap defaults to a ceiling.
                    let passes = util::compare_with_operator(op, card_cost, cl)
                        .unwrap_or(card_cost <= cl);
                    if !passes {
                        return false;
                    }
                }

                if let Some(groups) = effect.group_names_any() {
                    if !groups.iter().any(|g| {
                        crate::ability::util::card_matches_group_str(&card_db, id, Some(g))
                    }) {
                        return false;
                    }
                }

                // ver.1.09 (LL-bp8-001-R＋ ab#1): 「このメンバーの下に置かれて
                // いる「矢澤にこ」、「宮下 愛」、「セラス 柳田 リリエンフェルト」
                // のメンバーカードが持つ起動能力とライブ開始時能力をすべて得る」
                // — the three named characters bound WHICH under-cards may donate
                // an ability. Without this the copy set took 起動/ライブ開始時
                // abilities from ANY member card under this member.
                if let Some(chars) = effect.characters_any() {
                    if !crate::ability::util::card_matches_characters(
                        &card_db,
                        id,
                        Some(chars.as_slice()),
                    ) {
                        return false;
                    }
                }

                true
            })
            .copied()
            .collect();

        for &src_id in &source_cards {
            if let Some(src_card) = card_db.get_card(src_id) {
                for ar in &src_card.abilities {
                    // Borrow, don't own: `card_db` is an owned `Arc` (not a
                    // borrow of `gs`), so the peek is disjoint from the
                    // `gs.gained_abilities` mutation below, and `resolve()`
                    // would cost an `Arc::clone` per source ability.
                    let ability_owned;
                    let ability = crate::resolve_ability!(ar, ability_owned);
                    let should_copy = match effect.trigger_filter_any().as_ref() {
                        Some(filters) => filters.iter().any(|f| {
                            ability
                                .triggers
                                .as_ref()
                                .is_some_and(|t| t.contains(f) || f.contains(&**t))
                        }),
                        None => true,
                    };
                    if should_copy {
                        gs.gained_abilities
                            .entry(activating_card)
                            .or_default()
                            .push(format!(
                                "ability_from_source:{}:{}",
                                src_id,
                                ability.triggerless_text()
                            ));
                        let gained = crate::card::Ability {
                            full_text: ability.full_text.clone(),
                            triggerless_text: ability.triggerless_text.clone(),
                            triggers: ability.triggers.clone(),
                            use_limit: ability.use_limit,
                            is_null: ability.is_null,
                            cost: ability.cost.clone(),
                            effect: ability.effect.clone(),
                            keywords: ability.keywords.clone(),
                            #[cfg(not(feature = "no_std"))]
                            trigger_mask: Default::default(),
                            #[cfg(not(feature = "no_std"))]
                            trigger_position_mask: Default::default(), #[cfg(not(feature = "no_std"))] activation_overlay: Default::default(), #[cfg(not(feature = "no_std"))] watch_event: Default::default(),
                        };
                        gs.gained_card_abilities
                            .entry(activating_card)
                            .or_default()
                            .push(crate::Arc::new(gained));
                        gs.gained_ability_sources
                            .entry(activating_card)
                            .or_default()
                            .push(src_id);
                    }
                }
            }
        }

        let pp = self.player_prefix(gs);
        let act_name = self.card_name(activating_card);
        let source_names: Vec<String> = source_cards
            .iter()
            .map(|&cid| self.card_name(cid))
            .collect();
        gs.push_rule_log_fmt(format_args!(
            "{} {}: [[log_gain_ability_from_source]]: {}",
            pp,
            act_name,
            source_names.join(", ")
        ));
        Ok(())
    }

    pub(crate) fn execute_set_card_identity(&mut self, gs: &mut GameState, identities: &[String]) {
        if crate::core::runtime_flags::logging_enabled() {
            let pp = self.player_prefix(gs);
            let act_name = gs
                .activating_card
                .map(|c| self.card_name(c))
                .unwrap_or_default();
            gs.push_rule_log_fmt(format_args!("{} {}: カード同一性変更", pp, act_name));
        }
        if !identities.is_empty() {
            gs.prohibition_effects
                .push(format!("card_identity:{}", identities.join(",")));
        }
    }

    pub(crate) fn execute_set_card_identity_all_regions(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) {
        let identities = effect.identities_any();
        let target = effect.target_name();
        let _target = target;
        let card_id = self.session.activating_card_id.or(gs.activating_card);
        if let Some(card_id) = card_id {
            if let Some(identities) = identities {
                for identity in identities {
                    gs.prohibition_effects
                        .push(format!("card_identity:{}:{}", card_id, identity));
                }
            }
        }
        if crate::core::runtime_flags::logging_enabled() {
            let pp = self.player_prefix(gs);
            let act_name = gs
                .activating_card
                .map(|c| self.card_name(c))
                .unwrap_or_default();
            gs.push_rule_log_fmt(format_args!(
                "{} {}: 全領域カード同一性変更",
                pp, act_name
            ));
        }
    }
}