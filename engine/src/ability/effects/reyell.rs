//! `re_yell`, `perform_yell` and `modify_yell_count`.
//!
//! Named for the `re_yell` wire string in `cards/abilities.json`, which is
//! the action this file is chiefly about. 1 of the 936 unique abilities
//! emits `modify_yell_count`; the other two are the yell step the
//! `live_start` trigger runs.

use super::super::resolver::AbilityResolver;



use crate::card::{AbilityEffect};

use crate::game_state::GameState;




#[cfg(feature = "no_std")]
use alloc::{
    string::ToString,
    vec::Vec,
};

impl AbilityResolver {
    pub(crate) fn execute_re_yell(&mut self, gs: &mut GameState, effect: &AbilityEffect) {
        let lose_blade_hearts = effect.filter().lose_blade_hearts.unwrap_or(false);
        let target = effect.target_name();
        let Some(player) = gs.try_resolve_target_player(target) else {
            return;
        };
        let performer_id = player.id.to_string();
        let re_yell_seat = if gs.player2.id == performer_id { 1 } else { 0 };
        log::debug!(
            target: "rabuka_engine::ability::effects::misc",
            "[RE_YELL] performer={} lose_blade_hearts={}",
            performer_id,
            lose_blade_hearts
        );
        // NOTE: 「そのエールで得たブレードハートを失い」 refers ONLY to the
        // blade hearts obtained from the discarded yell — NOT stage member
        // modifiers (blade/heart/orientation/recolor buffs on stage members
        // MUST remain intact for the re-yell and live success check).
        //
        // Clear the old yell cards so perform_yell's new cards replace them.
        // initial_yell_revealed_cards was already saved in the phase code before
        // auto abilities fired, so it still contains the initial yell list.
        //
        // MATERIALIZE FIRST: limbo-originated entries (Yell/ReYell/Untracked)
        // still physically sit in the resolution limbo — the snapshot is
        // their only record. Clearing it here made the phases.rs
        // reconciliation find nothing to drain, so replaced originals
        // vanished (conservation gate: 1FX70/2V22R dial decks, cards
        // `found 0`). Shared helper: true-limbo only, owner-scoped.
        gs.materialize_limbo_revealed();
        gs.clear_revealed_cards();
        gs.cheer_revealed_cards_mut(&performer_id).clear();
        let prev_note_icons = gs.cheer_count_by_id(&performer_id);
        gs.pending_reyell_rebuild = Some(crate::types::PendingReyellRebuild {
            owner: performer_id,
            replace: true,
            yell_cards: Vec::new(),
            total_hearts: [0u8; 8],
            note_icons: 0,
            prev_note_icons,
        });
        gs.re_yell_occurred = true;
        gs.emit_shadow(
            re_yell_seat,
            re_yell_seat,
            crate::game_state::EventKind::Yelled {
                seat: re_yell_seat,
                cards: smallvec::SmallVec::new(),
                re_yell: true,
            },
        );
        let pp = self.player_prefix(gs);
        if crate::core::runtime_flags::logging_enabled() {
            let act_name = gs
                .activating_card
                .map(|c| self.card_name(c))
                .unwrap_or_default();
            gs.push_rule_log_fmt(format_args!("{} {}: [[log_re_yell]]", pp, act_name));
        }
    }

    /// Perform a re-yell or additional yell.
    ///
    /// Two distinct modes encoded by `effect.filter().operation .map(|op| op.as_str())`:
    /// - `"replace"` (or preceded by `execute_re_yell` when absent): full re-yell
    ///   (「もう一度エールを行う」 — Dia `PL!S-bp2-004`, Daisuki `PL!S-bp3-020-L`).
    ///   Repeats `count` full yells of `effective_cheer_checks_required(total_blades)`
    ///   cards and replaces the prior yell's cards, blade hearts, and score icons.
    /// - `"add"` (default for standalone `perform_yell`): additional N-card yell
    ///   (「追加でN枚エールを行う」 / 「N枚のエールを追加で行う」 — Umi `PL!-pb2-004`,
    ///   Natsumi `PL!SP-pb2-020`, MIRAI TICKET `PL!S-bp6-021-L`, 月夜見海月 `PL!HS-bp6-027-L`).
    ///   Reveals `count` additional cards (NOT `count × total_blades`) and appends
    ///   their blade hearts and score icons onto the existing yell.
    pub(crate) fn execute_perform_yell(&mut self, gs: &mut GameState, effect: &AbilityEffect) {
        let count: u8 = if effect.filter().per_unit.unwrap_or(false) {
            // Two different pools can feed a per-unit yell, and the wire says which
            // (`per_unit_source`), the same discriminator `calculate_gain_multiplier`
            // uses. Clamped so a decoded `per_unit_count: 0` cannot panic.
            let divisor = effect.filter().per_unit_count.unwrap_or(1).max(1);
            let units = if effect.filter().per_unit_source.as_deref() == Some("previous_moved_cards") {
                // 「これにより控え室に置いたカードのコスト5につき」 — MIRAI TICKET.
                let total_cost: u8 = self
                    .selection
                    .moved_cards
                    .iter()
                    .filter_map(|&cid| gs.card_database.get_card(cid).and_then(|c| c.cost))
                    .sum();
                total_cost / divisor
            } else {
                // 「エールにより公開された自分のカードの中にある…1枚につき」 — Umi.
                let revealed =
                    crate::ability::util::revealed_cards_of(gs, effect.target_name());
                let filter = crate::ability::util::CardFilter::from_effect(effect);
                crate::ability::util::count_filtered(
                    &revealed,
                    &gs.card_database,
                    &filter,
                    &[],
                    false,
                ) / divisor
            };
            match effect.filter().repeat_limit {
                Some(cap) => units.min(cap),
                None => units,
            }
        } else if let Some(dc) = effect.filter().dynamic_count.as_deref() {
            self.resolve_dynamic_count(gs, dc)
        } else {
            effect.count_or(1)
        };

        // Typed operation (X14): the former `Some("replace")` arm was
        // already dead — both decode paths map spellings through
        // `parse_operation`, which has no "replace" variant (unknown
        // spellings decode to None), so `filter().operation` could never
        // yield "replace". Its fall-through (`_ => re_yell_occurred`)
        // is preserved exactly.
        let is_replace = match effect.operation_typed() {
            Some(crate::card::Operation::Add) => false,
            _ => gs.re_yell_occurred,
        };

        let target = effect.target_name();
        let Some(player) = gs.try_resolve_target_player(target) else {
            return;
        };
        let performer_id = player.id.to_string();
        let card_db = gs.card_database.clone();
        let bm = gs.mods.blade_modifiers.clone();
        let om = gs.mods.orientation_modifiers.clone();
        let override_color = {
            let Some(performer) = gs.try_resolve_target_player(target) else {
                return;
            };
            crate::turn::live::blade_type_override_for_stage(
                &performer.stage.stage,
                &gs.mods.blade_type_modifiers,
            )
            .map(crate::turn::live::blade_color_to_heart)
        };

        // Determine total cards to reveal from deck.
        let cards_to_reveal: usize = if is_replace {
            let Some(performer) = gs.try_resolve_target_player(target) else {
                return;
            };
            let base_blades = performer
                .stage
                .total_blades(&card_db, &bm, &om, false);
            let per_yell = gs.effective_cheer_checks_required(&performer_id, base_blades);
            (count as usize).saturating_mul(per_yell as usize)
        } else {
            count as usize
        };

        let mut all_drawn: Vec<i16> = Vec::with_capacity(cards_to_reveal);
        let mut refreshed_cards: Vec<i16> = Vec::new();
        {
            let Some(player) = gs.try_resolve_target_player_mut(target) else {
                return;
            };
            let from_bottom = player.yell_from_bottom;
            // Q104 / Rule 10.2.1: refresh from waitroom mid-draw.
            // G8 (恋になりたいAQUARIUM / 花丸): reveal from deck bottom when active.
            for _ in 0..cards_to_reveal {
                if player.main_deck.cards.is_empty() && !player.waitroom.cards.is_empty() {
                    refreshed_cards.extend_from_slice(&player.waitroom.cards);
                    player.refresh(&card_db);
                }
                let card_id = if from_bottom {
                    player.main_deck.draw_bottom()
                } else {
                    player.main_deck.draw()
                };
                if let Some(cid) = card_id {
                    all_drawn.push(cid);
                }
            }
            // Exact-empty boundary (mirrors reveal_yell_cards): the last
            // re-yell card emptied the deck — refresh now, while the
            // drawn cards are still in limbo, not after they land.
            if cards_to_reveal > 0
                && player.main_deck.cards.is_empty()
                && !player.waitroom.cards.is_empty()
            {
                refreshed_cards.extend_from_slice(&player.waitroom.cards);
                player.refresh(&card_db);
            }
        }
        // QA Q339: record waitroom -> main_deck refresh movement events.
        for cid in refreshed_cards {
            gs.push_movement_event(cid, "waitroom", "main_deck", None, &performer_id, false);
        }

        if !all_drawn.is_empty() {
            let reyell_source = gs.current_ability_source_card_id();
            let reyell_owner = crate::ability::util::target_player_index(
                target,
                gs.ability_master_id(),
            );
            gs.reveal_cards(
                &all_drawn,
                reyell_source,
                reyell_owner,
                crate::game_state::RevealType::ReYell,
                "re_yell",
            );
            gs.cheer_revealed_cards_mut(&performer_id)
                .extend_from_slice(&all_drawn);
            if is_replace {
                gs.re_yell_revealed_cards = all_drawn.iter().copied().collect();
                // E9: owners mirror the cards (every drawn card is the
                // re-yelling player's).
                gs.re_yell_revealed_card_owners =
                    all_drawn.iter().map(|_| reyell_owner).collect();
            } else {
                gs.re_yell_revealed_cards.extend(all_drawn.iter().copied());
                gs.re_yell_revealed_card_owners
                    .extend(all_drawn.iter().map(|_| reyell_owner));
            }
        }

        // Rule 8.3.12 / 8.3.15.1.1: process the newly revealed cards' blade-heart
        // and special-heart icons through the SAME shared helper as the primary
        // yell, then execute their draws immediately ("エールをすべて行った後",
        // rule 8.3.12.1).
        {
            let mut yell_cards: Vec<crate::core::types::YellCardResult> =
                Vec::with_capacity(all_drawn.len());
            let mut total_hearts = [0u8; 8];
            let mut note_icons = 0u8;
            let mut draw_total = 0u8;
            let mut card_nos: Vec<&str> = Vec::with_capacity(all_drawn.len());
            let mut scratch =
                crate::card::BaseHeart { hearts: crate::card::HeartMap::new() };
            for cid in &all_drawn {
                if let Some(card) = gs.card_database.get_card(*cid) {
                    let outcome = crate::turn::live::process_yell_revealed_card_icons(
                        card,
                        override_color,
                        &mut scratch,
                        &mut total_hearts,
                        &mut note_icons,
                    );
                    draw_total += outcome.draw_icons;
                    card_nos.push(card.card_no.as_ref());
                    yell_cards.push(crate::core::types::YellCardResult {
                        card_id: *cid,
                        blade_hearts: outcome.blade_hearts,
                        note_icons: outcome.note_icons,
                        draw_icons: outcome.draw_icons,
                        card_no: card.card_no.clone(),
                    });
                }
            }
            log::debug!(
                target: "rabuka_engine::ability::effects::misc",
                "[REYELL_REBUILD] performer={} mode={} count={} cards_to_reveal={} n={} cards={:?} draws={} scores={}",
                performer_id,
                if is_replace { "replace" } else { "add" },
                count,
                cards_to_reveal,
                all_drawn.len(),
                card_nos,
                draw_total,
                note_icons
            );
            // Rule 8.3.12.1: each revealed draw icon draws 1 card (with Q104/Q339 refresh).
            let mut draw_refreshed: Vec<i16> = Vec::new();
            {
                let Some(player) = gs.try_resolve_target_player_mut(target) else {
                    return;
                };
                for _ in 0..draw_total {
                    if player.main_deck.cards.is_empty() && !player.waitroom.cards.is_empty() {
                        draw_refreshed.extend_from_slice(&player.waitroom.cards);
                        player.refresh(&card_db);
                    }
                    if let Some(new_card) = player.main_deck.draw() {
                        player.hand.add_card(new_card);
                    }
                }
            }
            for cid in draw_refreshed {
                gs.push_movement_event(cid, "waitroom", "main_deck", None, &performer_id, false);
            }

            // Merge into pending_reyell_rebuild so multiple yell abilities in the
            // same 8.3.14 window (e.g. 2x Umi, Umi + Mitsuki, Dia + Umi, Dia + Daisuki)
            // compose accurately regardless of resolution order.
            match gs.pending_reyell_rebuild.as_mut() {
                Some(existing) if existing.owner == performer_id => {
                    if is_replace && !existing.replace {
                        existing.replace = true;
                        existing.yell_cards = yell_cards;
                        existing.total_hearts = total_hearts;
                        existing.note_icons = note_icons;
                    } else {
                        existing.yell_cards.extend(yell_cards);
                        for i in 0..8 {
                            existing.total_hearts[i] =
                                existing.total_hearts[i].saturating_add(total_hearts[i]);
                        }
                        existing.note_icons = existing.note_icons.saturating_add(note_icons);
                    }
                }
                _ => {
                    let prev_note_icons = gs.cheer_count_by_id(&performer_id);
                    gs.pending_reyell_rebuild = Some(crate::types::PendingReyellRebuild {
                        owner: performer_id.clone(),
                        replace: is_replace,
                        yell_cards,
                        total_hearts,
                        note_icons,
                        prev_note_icons,
                    });
                }
            }
        }

        // Re-arm yell_occurred during performance phase so that once this ability
        // finishes (and its ターン1回 use limit is recorded), execute_performance_phase
        // can scan for any OTHER `自動` yell watchers that now match the new reveals.
        if !all_drawn.is_empty()
            && matches!(
                gs.current_phase,
                crate::game_state::Phase::FirstAttackerPerformance
                    | crate::game_state::Phase::SecondAttackerPerformance
            )
        {
            gs.yell_occurred = true;
        }

        let pp = self.player_prefix(gs);
        let act_name = gs
            .activating_card
            .map(|c| self.card_name(c))
            .unwrap_or_default();
        gs.push_rule_log_fmt(format_args!(
            "{} {}: [[log_yell_execute:n={}]]",
            pp, act_name, count
        ));
    }

    pub(crate) fn execute_modify_yell_count(&mut self, gs: &mut GameState, effect: &AbilityEffect) {
        let has_dynamic = effect.filter().dynamic_count.as_deref().is_some();
        let operation = effect.operation_typed_or(if has_dynamic {
            crate::card::Operation::Add
        } else {
            crate::card::Operation::Subtract
        });
        let count: u8 = if let Some(dc) = effect.filter().dynamic_count.as_deref() {
            let resolved = self.resolve_dynamic_count(gs, dc);
            log::debug!(
                "[MODIFY_YELL_COUNT] ref={:?} resolved={} resolver_moved={:?} recent={:?}",
                dc.reference,
                resolved,
                self.selection.moved_cards,
                gs.recently_moved_cards()
            );
            resolved
        } else {
            effect.count_or(0)
        };
        let pp = self.player_prefix(gs);
        let act_name = gs
            .activating_card
            .map(|c| self.card_name(c))
            .unwrap_or_default();
        gs.push_rule_log_fmt(format_args!(
            "{} {}: [[log_yell_count:op={},n={}]]",
            pp, act_name, operation.as_str(), count
        ));
        // Every modifier is registered as data; the required count is derived
        // from base + Σ deltas at read time (see effective_cheer_checks_required).
        // Registration order and timing (before/after the base exists) do not
        // matter — Q111 semantics fall out naturally.
        let slot: u8 = crate::ability::util::target_player_index(
            effect.target_name(),
            gs.ability_master_id(),
        )
        .map(|idx| idx + 1)
        .unwrap_or_else(|| if pp.contains('2') { 2 } else { 1 });
        match operation {
            crate::card::Operation::Add => gs.add_yell_count_modifier(slot, count as i32),
            crate::card::Operation::Subtract => {
                gs.add_yell_count_modifier(slot, -(count as i32))
            }
            other => log::warn!(
                "[YELL_COUNT] unknown operation '{}' — no-op",
                other.as_str()
            ),
        }
    }
}