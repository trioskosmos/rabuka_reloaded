//! `set_heart_type` and its two variants.
//!
//! 3 of the 936 unique abilities (`docs/ABILITY_MATRIX.md`).
use crate::core::constants::CountCast;
use super::super::enums::{ZoneId};
use super::super::resolver::AbilityResolver;
use super::super::types::{Choice};
use super::super::util;
use crate::ability::queue::ConditionalChoice;
use crate::card::{AbilityEffect};

use crate::game_state::GameState;



#[cfg(feature = "no_std")]
use alloc::{
    string::ToString,
    vec::Vec,
};

impl AbilityResolver {

    pub(crate) fn execute_set_heart_type(&mut self, gs: &mut GameState, effect: &AbilityEffect) {
        // C4: heart becomes the same as the card just placed under this member
        // (ref_value="placed_under") — a copy, not a fixed color.
        if effect.filter().ref_value.as_deref() == Some("placed_under") {
            self.execute_set_heart_copy_from_under(gs, effect.filter().duration.as_deref());
            return;
        }
        let is_self_target = effect.is_self_target();
        let needs_target = !is_self_target
            && (effect.filter().heart_selection.unwrap_or(false)
                || effect.filter().group_names.as_deref().is_some()
                || effect.filter().card_type.as_ref() == Some(&crate::card::CardType::Member));
        let ht_binding = effect.filter().heart_type.as_deref();
        let heart_type = ht_binding.or(effect.filter().heart_colors.as_slice().first().map(|s| s.as_str()));

        if is_self_target || !needs_target {
            // Self-target (e.g. Kanan PL!S-pb1-003-R): apply to activating_card.
            // Also fallback for member-card abilities without group/selection signals.
            self.execute_set_heart_type_applied(
                gs,
                heart_type,
                effect.target_name(),
                effect.count_or(1) as i32,
                effect.filter().duration.as_deref(),
            );
        } else if self.selection.cards.is_empty() {
            // Need target selection: find eligible stage members
            let target = effect.target_name();
            let stage_ids: Vec<i16> = {
                let Some(p) = gs.try_resolve_target_player(target) else {
                    return;
                };
                p.stage
                    .stage
                    .iter()
                    .copied()
                    .filter(|&id| id != -1)
                    .collect()
            };
            let card_db = self.card_db();
            let filter = effect.filter_subset();
            let candidates =
                util::matching_ids_filtered(&stage_ids, &card_db, &filter, true, None, None, None);
            if candidates.is_empty() {
                // No eligible targets — no-op
                return;
            }
            let tc = usize::from(effect.filter().target_count.unwrap_or(1));
            if candidates.len() <= tc {
                // Auto-select: push to selected_cards and apply.
                //
                // Cleared first: this branch picks its own targets, so anything left
                // in `selection.cards` by an earlier step of the same sequence is not
                // part of this effect's choice. Without the clear, a previous step's
                // selection would be transformed along with these — which the
                // single-card `.first()` this replaced happened to mask by taking the
                // wrong one instead of all of them.
                self.selection.cards.clear();
                self.selection.chosen_names.clear();
                for &cid in &candidates {
                    self.selection.cards.push(cid);
                }
                self.execute_set_heart_type_applied(
                    gs,
                    heart_type,
                    effect.target_name(),
                    effect.count_or(1) as i32,
                    effect.filter().duration.as_deref(),
                );
            } else {
                // Multiple eligible: create SelectCard choice
                let stage_snapshot: Vec<i16> = {
                    let Some(p) = gs.try_resolve_target_player(target) else {
                        return;
                    };
                    p.stage.stage.to_vec()
                };
                let filtered_indices: Vec<usize> = candidates
                    .iter()
                    .filter_map(|&cid| stage_snapshot.iter().position(|&s| s == cid))
                    .collect();
                let mut saved = effect.clone();
                saved.set_target_count(None);
                let mut pending = gs.ability_queue.take_pending_actions();
                pending.insert(0, saved);
                gs.ability_queue.set_pending_actions(pending);
                let desc_en = format!("Select {} member(s) for heart type conversion", tc);
                let desc_ja = format!("ハート種類変換のメンバーを{}体選択", tc);
                self.awaiting.choice = Some(
                    Choice::select_cards(ZoneId::Stage.to_str().to_string(), tc, desc_en, false)
                        .description_ja(Some(desc_ja))
                        .card_type(effect.filter().card_type.as_ref().map(|s| s.to_string()))
                        .group(effect.group_name().map(|s| s.to_string()))
                        .characters(effect.filter().characters.as_deref().cloned())
                        .filtered_indices(Some(filtered_indices))
                        .target_player_id(Some(target.to_string()))
                        .is_select_action(true)
                        .build(),
                );
                self.awaiting.stage_select_intent =
                    Some(crate::ability::types::StageSelectIntent::CollectTargets);
                self.in_flight.sub_choice_created = true;
            }
        } else {
            // Already have selected target from previous choice resolution
            self.execute_set_heart_type_applied(
                gs,
                heart_type,
                effect.target_name(),
                effect.count_or(1) as i32,
                effect.filter().duration.as_deref(),
            );
        }
    }

    /// Apply a resolved heart type to the target card(s). Split out from
    /// `execute_set_heart_type` so the dispatch stays a pure one-liner.
    pub(crate) fn execute_set_heart_type_applied(
        &mut self,
        gs: &mut GameState,
        heart_type: Option<&str>,
        _target: &str,
        _count: i32,
        duration: Option<&str>,
    ) {
        let pp = self.player_prefix(gs);
        let act_name = gs
            .activating_card
            .map(|c| self.card_name(c))
            .unwrap_or_default();
        // "selected" means the heart type was chosen by a preceding select action
        // in a Sequential effect; look up the choice from the queue entry.
        let resolved_heart_type = match heart_type {
            Some("selected") => {
                gs.ability_queue
                    .current_entry()
                    .and_then(|e| match &e.conditional_choice {
                        Some(ConditionalChoice::Str(s)) => Some(s.as_str()),
                        _ => None,
                    })
            }
            other => other,
        };
        let Some(resolved_heart_type) = resolved_heart_type else {
            // `selected` with no recorded choice (or no heart type at
            // all): applying heart00 would silently recolour the
            // target colourless. Corpus flows record the choice; a
            // miss here is a parser/flow gap (D41).
            log::warn!(
                "[SET_HEART_TYPE] no resolvable heart type (heart_type={heart_type:?}) — skipping"
            );
            return;
        };
        let ht = resolved_heart_type.to_string();
        gs.push_rule_log_fmt(format_args!(
            "{} {}: [[log_set_heart_type:type={}]]",
            pp, act_name, ht
        ));
        // Apply to EVERY card this effect selected, not just the first.
        //
        // The auto-select path in `execute_set_heart_type` pushes all eligible
        // candidates into `self.selection.cards` when they fit within
        // `target_count`, and the interactive path lets the player choose up to
        // `target_count` of them. So the selection legitimately holds 1..=N cards,
        // and taking `.first()` transformed one member while the print said every
        // one of them: 「ステージにいるすべてのメンバーのハートを{{heart_02}}にする」
        // changed a single member's hearts and the rest kept theirs.
        //
        // `selection.cards` is empty for a self-targeting effect, which is the case
        // this falls back to the activating card for.
        //
        // NOT COVERED BY THE SUITE. Every `set_heart_type` in `abilities.json`
        // targets at most one member, so no card reaches the multi-member path:
        // `self_target: true` for 「このメンバーが元々持つハートは…」, an explicit
        // `target_count: 1` for PL!S-bp7-024-L's 「『Aqours』のメンバー1人が」, and
        // PL!HS-bp5-021-L's `all: true` is about the **hearts** of that one member
        // (「元々持つハートはすべて{{heart_01}}になる」) rather than about several
        // members. A test would have to live in this module, because
        // `execute_set_heart_type_applied` is `pub(crate)` and `AbilityResolver` is
        // not public — and `cargo test --test run_all` (the project's gate) does not
        // run lib unit tests, so such a test would never execute. The first card that
        // needs several members transformed should come with a way to reach this.
        let targets: smallvec::SmallVec<[i16; 4]> = if self.selection.cards.is_empty() {
            gs.activating_card.into_iter().collect()
        } else {
            self.selection.cards.clone()
        };
        if targets.is_empty() {
            return;
        }
        let color = crate::card::parse_heart_color(&ht);
        for card_id in targets {
            gs.mods.set_heart_color_multiplier(card_id, color);
            gs.record_ability_application(
                card_id,
                format!("Transform hearts to {}", ht),
                "transform",
                card_id,
                Some(color.index().u8_count()),
                0,
            );
            let ed = crate::core::types::EffectData::SetBladeCount { card_id };
            util::push_temporary_effect(
                gs,
                crate::core::types::TemporaryEffectKind::SetHeartType,
                duration,
                "self",
                &format!("Set heart type to {} for card {}", ht, card_id),
                Some(ed),
            );
        }
    }

    pub(crate) fn execute_set_heart_copy_from_under(
        &mut self,
        gs: &mut GameState,
        duration: Option<&str>,
    ) {
        // "このメンバーが元々持つハートは、これにより下に置いたメンバーカードが持つ
        // ハートと同じになる" — copy the hearts of the card just placed under this
        // member (from the preceding move_cards sub-action) onto the member.
        let member_card = self
            .selection.cards
            .first()
            .copied()
            .or(gs.activating_card)
            .or(self.session.activating_card_id)
            .unwrap_or(-1);
        if member_card == -1 {
            log::warn!("[SET_HEART_COPY] no member card — skipping");
            return;
        }
        let pp = self.player_prefix(gs);
        let act_name = gs
            .activating_card
            .map(|c| self.card_name(c))
            .unwrap_or_default();
        // The source card is the one placed under this member by the move that
        // ran just before this step. Prefer moved_cards (the sequential's own
        // moved cards) that now sit under the member; fall back to scanning the
        // member's under_cards for the most recent card.
        let source_card: Option<i16> = {
            let Some(player) = gs.try_resolve_target_player("self") else {
                return;
            };
            let pos = player.stage.stage.iter().position(|&id| id == member_card);
            let under = pos.and_then(|p| player.stage.under_cards.get(p));
            match under {
                Some(uc) if !uc.is_empty() => uc
                    .iter()
                    .rev()
                    .find(|&&cid| self.selection.moved_cards.contains(&cid))
                    .copied()
                    .or_else(|| uc.last().copied()),
                _ => self.selection.moved_cards.last().copied(),
            }
        };
        let Some(source) = source_card else {
            log::warn!(
                "[SET_HEART_COPY] no source card under member {} — skipping",
                member_card
            );
            return;
        };
        gs.push_rule_log_fmt(format_args!(
            "{} {}: [[log_set_heart_copy:target={},source={}]]",
            pp, act_name, member_card, source
        ));
        gs.mods.set_heart_copy(member_card, source);
        gs.record_ability_application(
            member_card,
            format!("Copy hearts from card {}", source),
            "heart_copy",
            source,
            None,
            0,
        );
        let ed = crate::core::types::EffectData::SetBladeCount {
            card_id: member_card,
        };
        util::push_temporary_effect(
            gs,
            crate::core::types::TemporaryEffectKind::SetHeartType,
            duration,
            "self",
            &format!("Copy hearts from card {} onto card {}", source, member_card),
            Some(ed),
        );
    }

    /// Solitude Rain (PL!N-bp8-026-L): 「そのメンバーが持つheart02とheart05は、
    /// すべてheart06になる」. Modelled as opposing additive heart modifiers so
    /// the existing heart pipeline and `gain_heart` expiry revert both apply:
    /// subtract each source colour's current count, add their sum to the
    /// destination. The amount that actually moved is recorded for the
    /// 「これにより5つ以上…」 follow-up condition.
    pub(crate) fn execute_transform_heart_colors(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) {
        let sources: Vec<crate::card::HeartColor> = effect.filter().heart_colors.as_slice()
            .iter()
            .filter_map(|s| s.parse::<crate::card::HeartColor>().ok())
            .collect();
        let dest = effect.filter().heart_color.as_deref()
            .and_then(|s| s.parse::<crate::card::HeartColor>().ok())
            .unwrap_or(crate::card::HeartColor::Heart06);
        let targets: Vec<i16> = if self.selection.cards.is_empty() {
            gs.activating_card.into_iter().collect()
        } else {
            self.selection.cards.iter().copied().collect()
        };

        gs.mods.last_recolour_changed_count = 0;
        gs.mods.last_recolour_target_card = -1;
        let mut items: Vec<crate::core::types::CardEffectItem> = Vec::new();
        let mut registered_cards: Vec<i16> = Vec::new();

        for card_id in targets {
            let mut hearts = crate::core::stats_pipeline::member_original_hearts(
                &gs.card_database,
                card_id,
                &gs.mods.heart_override,
                &gs.mods.heart_copy,
                &gs.mods.heart_color_multiplier,
            );
            if let Some(mods) = gs.mods.heart_modifiers.get(&card_id) {
                crate::core::stats_pipeline::apply_additive_heart_mods(
                    &mut hearts,
                    mods.iter().map(|(c, e)| (*c, e.total())),
                );
            }
            let mut moved: i16 = 0;
            for color in &sources {
                let n = hearts.get(color).copied().unwrap_or(0) as i16;
                if n > 0 {
                    gs.mods.add_heart_modifier(card_id, *color, -n);
                    items.push(crate::core::types::CardEffectItem {
                        card_id,
                        amount: -n,
                        color: Some(color.to_string()),
                    });
                    moved += n;
                }
            }
            if moved > 0 {
                gs.mods.add_heart_modifier(card_id, dest, moved);
                items.push(crate::core::types::CardEffectItem {
                    card_id,
                    amount: moved,
                    color: Some(dest.to_string()),
                });
                gs.mods.last_recolour_changed_count = moved as u8;
                gs.mods.last_recolour_target_card = card_id;
                log::debug!(
                    "[RECOLOUR] card={} moved={} sources={:?} dest={:?}",
                    card_id,
                    moved,
                    sources,
                    dest
                );
            }
            // Q353: register the STANDING conversion for EVERY target —
            // including one with zero source hearts right now (moved == 0),
            // whose constant source hearts may only arrive later. The
            // snapshot above moved the hearts present now (base + constant
            // gains), but source-colour hearts the member continuously has
            // via constant abilities — Setsuna's per-energy-under heart02 —
            // keep converting as they grow (energy moved under her by a
            // later ライブ開始時 ability included). Record each source's
            // current constant bonus; the constant pass shifts only the
            // increase above it (see GameModifiers::heart_recolour_conversions).
            let per_source: Vec<(crate::card::HeartColor, i16, i16)> = sources
                .iter()
                .map(|color| {
                    let snap = gs
                        .mods
                        .constant_heart_bonuses
                        .get(&card_id)
                        .map(|cols| {
                            cols.iter()
                                .filter(|(cs, _)| {
                                    crate::card::parse_heart_color(cs) == *color
                                })
                                .map(|(_, d)| *d)
                                .sum()
                        })
                        .unwrap_or(0);
                    (*color, snap, 0)
                })
                .collect();
            log::debug!(
                "[Q353] standing recolour card={} moved={} dest={:?} const_snapshot={:?}",
                card_id,
                moved,
                dest,
                per_source
            );
            gs.mods
                .heart_recolour_conversions
                .push(crate::core::game_modifiers::HeartRecolourConversion {
                    card_id,
                    dest,
                    per_source,
                });
            registered_cards.push(card_id);
        }

        // A target that moved zero hearts still needs an expiry vehicle for
        // its standing conversion (registered above): give it a zero-amount
        // dest item so the gain_heart expiry sweep finds and unwinds it.
        // The sweep only unwinds on a snapshot-shaped item (negative source
        // item, or this zero dest marker) — see abilities/effects.rs.
        //
        // Per CARD, not only when the whole list is empty: with two targets,
        // one that moved hearts made `items` non-empty and the other's
        // conversion was never unwound, so it kept shifting hearts for the
        // rest of the game.
        let mut covered: Vec<i16> = items.iter().map(|it| it.card_id).collect();
        for cid in &registered_cards {
            if !covered.contains(cid) {
                covered.push(*cid);
                items.push(crate::core::types::CardEffectItem {
                    card_id: *cid,
                    amount: 0,
                    color: Some(dest.to_string()),
                });
            }
        }
        if !items.is_empty() {
            util::push_temporary_effect(
                gs,
                crate::core::types::TemporaryEffectKind::GainHeart,
                effect.filter().duration.as_deref(),
                "self",
                &format!("Recolour {:?} hearts to {:?} until live end", sources, dest),
                Some(crate::core::types::EffectData::MultiCard { items }),
            );
        }
    }
}