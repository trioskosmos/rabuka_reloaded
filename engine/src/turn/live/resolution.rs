use crate::ability::debug::ABILITY_DEBUG;
use crate::ability::enums::ZoneId;
use crate::card::{CardDatabase, HeartColor};
use crate::core::game_modifiers::ModifierEntry;
use crate::game_state::GameState;
use crate::turn::TurnEngine;
use crate::types::{
    AdjustmentType, LivePerformanceData,
    MemberContribution,
};
use crate::HashMap;
#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};
use core::sync::atomic::Ordering;

use super::scoring::EMPTY_H8;
use super::cheer::record_pretrigger_live_results;
use super::fmt_player_id;
use super::hearts_satisfy;
impl TurnEngine {
    fn drain_pending_live_success_choices(
        game_state: &mut GameState,
        p1_id: &str,
        p2_id: &str,
    ) -> bool {
        game_state.process_pending_auto_abilities(p1_id);
        if game_state.has_pending_choice() {
            log::debug!(
                "[LIVE] pending choice after draining p1 live_success queue — early return"
            );
            return true;
        }
        game_state.process_pending_auto_abilities(p2_id);
        if game_state.has_pending_choice() {
            log::debug!(
                "[LIVE] pending choice after draining p2 live_success queue — early return"
            );
            return true;
        }
        false
    }

    fn compute_pregame_scores(
        game_state: &GameState,
        need_heart_flat: &HashMap<i16, HashMap<HeartColor, ModifierEntry>>,
        pre_score_flat: &HashMap<i16, i16>,
        p1_extra: u8,
        p2_extra: u8,
    ) -> (u8, u8) {
        let p1 = game_state.player1.live_card_zone.calculate_live_score(
            &game_state.card_database,
            game_state.player1_cheer_blade_heart_count,
            game_state.player1.stage_hearts.as_ref(),
            Some(need_heart_flat),
            Some(pre_score_flat),
            game_state.mods.p1_constant_total_score_bonus,
        ) + p1_extra;
        let p2 = game_state.player2.live_card_zone.calculate_live_score(
            &game_state.card_database,
            game_state.player2_cheer_blade_heart_count,
            game_state.player2.stage_hearts.as_ref(),
            Some(need_heart_flat),
            Some(pre_score_flat),
            game_state.mods.p2_constant_total_score_bonus,
        ) + p2_extra;
        log::debug!(
            "[LIVE_SCORE] p1={} p2={} extras p1={} p2={}",
            p1,
            p2,
            p1_extra,
            p2_extra
        );
        (p1, p2)
    }

    /// Verdict stored by a previous determination pass for this live.
    ///
    /// Victory determination re-enters after the winner's success-zone
    /// choice pauses placement (`move_live_to_success_and_handle_wins` ->
    /// `pause_success_zone_choice` -> `handle_live_success_choice` sweeps
    /// only the winner's zone). Recomputing winners from the zones on
    /// re-entry sees the winner's zone empty and can award the loser
    /// instead (isolated by cross-engine replay diffing: both sides
    /// all-passed, winner score 5 vs loser 1, yet the loser was still
    /// placed in the success zone). `finalize_snapshot_fields` stamps
    /// the verdict pair + scores on every snapshot, so a re-entry for
    /// the same turn reuses them rather than recomputing.
    fn stored_live_verdict(
        game_state: &GameState,
        p1_id: &str,
        p2_id: &str,
    ) -> Option<(bool, bool, u8, u8)> {
        let turn = game_state.turn_number;
        let s1 = game_state
            .performance_snapshots
            .iter()
            .rev()
            .find(|s| s.player_id == p1_id && s.turn == turn)?;
        let s2 = game_state
            .performance_snapshots
            .iter()
            .rev()
            .find(|s| s.player_id == p2_id && s.turn == turn)?;
        if s1.p0_wins || s1.p1_wins {
            log::debug!(
                "[LIVE_VERDICT_REUSE] turn={turn} p1_won={} p2_won={} scores={}/{}",
                s1.p0_wins,
                s1.p1_wins,
                s1.total_score,
                s2.total_score
            );
            Some((s1.p0_wins, s1.p1_wins, s1.total_score, s2.total_score))
        } else {
            None
        }
    }

    fn determine_winners(
        game_state: &GameState,
        p1_id: &str,
        p2_id: &str,
        p1_score: u8,
        p2_score: u8,
    ) -> (bool, bool) {
        let p1_has = !game_state.player1.live_card_zone.cards.is_empty();
        let p2_has = !game_state.player2.live_card_zone.cards.is_empty();
        let p1_all = p1_has
            && game_state
                .performance_snapshots
                .iter()
                .rev()
                .find(|s| s.player_id == p1_id)
                .is_some_and(|s| !s.lives.is_empty() && s.lives.iter().all(|l| l.passed));
        let p2_all = p2_has
            && game_state
                .performance_snapshots
                .iter()
                .rev()
                .find(|s| s.player_id == p2_id)
                .is_some_and(|s| !s.lives.is_empty() && s.lives.iter().all(|l| l.passed));
        if ABILITY_DEBUG.load(Ordering::Relaxed) {
            log::debug!("[LIVE-DBG] === VICTORY DETERMINATION ===");
            log::debug!(
                "[LIVE-DBG] P1 score={} has={} all_passed={} zone={:?}",
                p1_score,
                p1_has,
                p1_all,
                game_state.player1.live_card_zone.cards
            );
            log::debug!(
                "[LIVE-DBG] P2 score={} has={} all_passed={} zone={:?}",
                p2_score,
                p2_has,
                p2_all,
                game_state.player2.live_card_zone.cards
            );
        }
        let res = if !p1_all && !p2_all {
            (false, false)
        } else if p1_all && !p2_all {
            (true, false)
        } else if !p1_all && p2_all {
            (false, true)
        } else if p1_score > p2_score {
            (true, false)
        } else if p2_score > p1_score {
            (false, true)
        } else {
            (true, true)
        };
        log::debug!(
            "[LIVE_WINNERS] p1_won={} p2_won={} p1_all={} p2_all={}",
            res.0,
            res.1,
            p1_all,
            p2_all
        );
        res
    }

    /// Pass 1: populate snap.lives[].passed / required / filled / adjustments.
    /// Extracted from execute_live_victory_determination to keep that function
    /// focused on orchestration (B1). Logic unchanged — A4 pipeline helpers used inside.
    fn populate_live_verdicts(game_state: &mut GameState) {
        let turn = game_state.turn_number;
        for snap in game_state.performance_snapshots.iter_mut() {
            // The Vec is the WHOLE game's history, and this pass runs once per
            // turn: a past turn's verdict was final when that turn ended, so
            // recomputing it with the CURRENT modifiers and the CURRENT
            // breakdown would overwrite it (leaving N copies of the last
            // turn's verdict).
            if snap.turn != turn {
                continue;
            }
            if ABILITY_DEBUG.load(Ordering::Relaxed) {
                log::debug!(
                    "[LIVE-DBG] === PASS/FAIL CHECK player={} lives={} total_hearts={:?} ===",
                    snap.player_id,
                    snap.lives.len(),
                    snap.total_hearts
                );
            }
            for i in 0..snap.lives.len() {
                let lc_id = snap.lives[i].card_id;
                // Borrowed, not cloned: everything below only reads, and the
                // borrow of `game_state` is immutable, so it does not conflict
                // with the `snap` writes. `.cloned()` copied the whole Card
                // (328 B, up to ten heap allocations) for every live card in
                // every performance-phase snapshot.
                let Some(card) = game_state.card_database.get_card(lc_id) else {
                    continue;
                };
                snap.lives[i].card_id = lc_id;
                // `card_no` is the card's printed number — immutable,
                // and already stamped onto every live card by
                // `build_snapshot` when the performance snapshot was
                // first pushed. This pass runs once per turn but
                // walks EVERY snapshot accumulated so far, so an
                // unconditional re-`ArcStr::from` here re-allocated
                // the same handle for every prior performance on
                // every turn rollover (O(turns²) allocations). The
                // value can only ever be the one `build_snapshot`
                // already wrote, so fill it only when a snapshot
                // somehow arrived without it.
                if snap.lives[i].card_no.is_empty() {
                    snap.lives[i].card_no =
                        crate::types::ArcStr::from(card.card_no.as_ref());
                }
                if card.need_heart.is_none() {
                    snap.lives[i].passed = true;
                    snap.lives[i].score = game_state.mods.effective_score(lc_id, card.get_score());
                    continue;
                }
                let nh = card.need_heart.as_ref().unwrap();
                let mut filled = EMPTY_H8;
                for alloc in &snap.breakdown.allocations {
                    if alloc.target_idx == u8::try_from(i).unwrap() {
                        filled[alloc.color as usize] += alloc.amount;
                    }
                }
                if ABILITY_DEBUG.load(Ordering::Relaxed) {
                    log::debug!(
                        "[LIVE-DBG] live[{}] card={} filled_from_allocs={:?}",
                        i,
                        card.card_no,
                        filled
                    );
                }
                // Use stats_pipeline::effective_need_heart for required array
                let eff = crate::core::stats_pipeline::effective_need_heart(
                    Some(nh),
                    lc_id,
                    &game_state.mods.need_heart_modifiers,
                )
                .unwrap_or_else(|| nh.clone());
                let mut required_arr = EMPTY_H8;
                for (color, needed) in &eff.hearts {
                    required_arr[color.index()] = *needed;
                }
                if ABILITY_DEBUG.load(Ordering::Relaxed) {
                    log::debug!(
                        "[LIVE-DBG] live[{}] required (via pipeline)={:?}",
                        i,
                        required_arr
                    );
                }
                let passed = {
                    if ABILITY_DEBUG.load(Ordering::Relaxed) {
                        log::debug!(
                            "[LIVE-DBG] live[{}] total_filled={} total_required={} icon_all={}",
                            i,
                            filled.iter().fold(0u8, |a, &v| a.saturating_add(v)),
                            required_arr.iter().fold(0u8, |a, &v| a.saturating_add(v)),
                            filled[7]
                        );
                    }
                    let ok = hearts_satisfy(&filled, &required_arr);
                    if ABILITY_DEBUG.load(Ordering::Relaxed) {
                        log::debug!(
                            "[LIVE-DBG] live[{}] VERDICT: passed={} filled={:?} required={:?}",
                            i,
                            ok,
                            filled,
                            required_arr
                        );
                    }
                    ok
                };
                let mut adjustments = Vec::new();
                if let Some(color_mods) = game_state.mods.need_heart_modifiers.get(&lc_id) {
                    let verbose = ABILITY_DEBUG.load(Ordering::Relaxed);
                    let req_source = verbose.then(|| format!("{} req modifier", card.name));
                    // `need_heart_modifiers` is a HashMap keyed by HeartColor.
                    // Walking it directly makes the order of `adjustments` (and of
                    // `breakdown.requirements`) depend on that map's per-instance
                    // RandomState, so two replays of the SAME seed emit different
                    // final board snapshots even though the game is identical —
                    // see seed_reproduces_game_test. Sort on the colour's stable
                    // numeric index so the snapshot is a function of game state.
                    let mut ordered_mods: Vec<_> = color_mods.iter().collect();
                    ordered_mods.sort_by_key(|(color, _)| color.index());
                    for (color, entry) in ordered_mods {
                        let total = entry.total();
                        if total != 0 {
                            let color_label = color.to_string();
                            adjustments.push(crate::types::Adjustment {
                                adjustment_type: AdjustmentType::Requirement,
                                desc: if verbose {
                                    format!(
                                        "{} {}",
                                        if entry.set != 0 {
                                            "="
                                        } else if total > 0 {
                                            "+"
                                        } else {
                                            ""
                                        },
                                        total,
                                    )
                                } else {
                                    String::new()
                                },
                                // `total` is already the i16 `Adjustment.value`
                                // type; the `try_from` only existed to undo an
                                // i32 widening that no longer happens.
                                value: total,
                                color: u8::try_from(color.index()).unwrap(),
                                source: if verbose {
                                    format!("{} req modifier ({})", card.name, color_label)
                                } else {
                                    String::new()
                                },
                            });
                            let op_str = if verbose && entry.set != 0 {
                                format!("= {}", entry.set)
                            } else if verbose && entry.additive > 0 {
                                format!("+{}", entry.additive)
                            } else if verbose {
                                format!("{}", entry.additive)
                            } else {
                                String::new()
                            };
                            let req_desc = if verbose {
                                format!("Requirement {}", op_str)
                            } else {
                                String::new()
                            };
                            if crate::core::runtime_flags::review_capture_enabled() {
                                snap.breakdown.requirements.push(crate::types::EffectEntry {
                                    source: req_source.clone().unwrap_or_default(),
                                    value: op_str,
                                    desc: req_desc,
                                });
                            }
                        }
                    }
                }
                snap.lives[i].adjustments = adjustments;
                snap.lives[i].required = required_arr;
                snap.lives[i].filled = filled;
                snap.lives[i].passed = passed;
                snap.lives[i].score = game_state.mods.effective_score(lc_id, card.get_score());
            }
        }
    }

    fn finalize_snapshot_fields(
        game_state: &mut GameState,
        p1_won: bool,
        p2_won: bool,
        p1_score: u8,
        p2_score: u8,
        p1_id: &str,
    ) {
        let turn = game_state.turn_number;
        for snap in game_state.performance_snapshots.iter_mut() {
            // Same rule as pass 1: only the current turn's snapshots are still
            // open. Writing this turn's winners and score into a past
            // snapshot overwrote the history these exist for.
            if snap.turn != turn {
                continue;
            }
            let mut cumulative_used = EMPTY_H8;
            for i in 0..snap.lives.len() {
                for alloc in &snap.breakdown.allocations {
                    if alloc.target_idx == u8::try_from(i).unwrap() {
                        let source_idx = match alloc.phase {
                            crate::types::AllocPhase::H00Wild
                            | crate::types::AllocPhase::Wildcard => 0,
                            crate::types::AllocPhase::AllWild
                            | crate::types::AllocPhase::CAll
                            | crate::types::AllocPhase::AllCleanup => 7,
                            _ => alloc.color as usize,
                        };
                        cumulative_used[source_idx] += alloc.amount;
                    }
                }
                let mut spare = EMPTY_H8;
                for (idx, (&cum, &tot)) in cumulative_used
                    .iter()
                    .zip(snap.total_hearts.iter())
                    .enumerate()
                {
                    spare[idx] = tot.saturating_sub(cum);
                }
                snap.lives[i].spare = spare;
            }
            let is_first = snap.player_id == p1_id;
            snap.p0_wins = p1_won;
            snap.p1_wins = p2_won;
            snap.total_score = if is_first { p1_score } else { p2_score };
            let zone_empty = if is_first {
                game_state.player1.live_card_zone.cards.is_empty()
            } else {
                game_state.player2.live_card_zone.cards.is_empty()
            };
            if zone_empty {
                if ABILITY_DEBUG.load(Ordering::Relaxed) {
                    log::debug!(
                        "[LIVE-DBG] player={} live_card_zone empty → total_score forced to 0",
                        snap.player_id
                    );
                }
                snap.total_score = 0;
            }
            // The `> 0` here used to double as the "no live was performed"
            // guard, conflating a passed live that scored 0 with a seat that
            // never performed. Key on the empty zone instead - success is
            // passing the check, and the score only feeds the comparison.
            snap.success = !zone_empty && snap.lives.iter().all(|l| l.passed);
            if ABILITY_DEBUG.load(Ordering::Relaxed) {
                log::debug!(
                    "[LIVE-DBG] player={} SUCCESS={} total_score={} all_passed={}",
                    snap.player_id,
                    snap.success,
                    snap.total_score,
                    snap.lives.iter().all(|l| l.passed)
                );
            }
            snap.base_score_total = snap
                .lives
                .iter()
                .filter(|l| l.passed)
                .map(|l| l.score)
                .sum();
            snap.card_bonus_total = snap
                .lives
                .iter()
                .filter(|l| l.passed)
                .map(|l| l.score.saturating_sub(l.base_score))
                .sum();
            for mc in &mut snap.member_contributions {
                let mut ability_per_color = [0u8; 8];
                for ab in &mc.ability_heart_bonuses {
                    if let Some(color_idx) = ab.color {
                        if color_idx < 8 {
                            ability_per_color[color_idx as usize] += ab.amount;
                        }
                    }
                }
                for (i, (&bh, &apc)) in mc
                    .bonus_hearts
                    .iter()
                    .zip(ability_per_color.iter())
                    .enumerate()
                {
                    mc.transform_delta[i] = bh.saturating_sub(apc);
                }
            }
        }
        log::debug!(
            "[FINALIZE_SNAPSHOT] p1_won={} p2_won={} p1_score={} p2_score={}",
            p1_won,
            p2_won,
            p1_score,
            p2_score
        );
    }

    fn revert_live_success_score_modifiers(
        game_state: &mut GameState,
        pre_score_flat: &HashMap<i16, i16>,
    ) {
        let post: HashMap<i16, i16> = game_state
            .mods
            .score_modifiers
            .iter()
            .map(|(&k, e)| (k, e.total()))
            .collect();
        for (&cid, post_total) in &post {
            let pre = pre_score_flat.get(&cid).copied().unwrap_or(0);
            // `saturating_sub`/`saturating_neg` rather than `-`: both
            // operands are a card's running score modifier, and a wrap would
            // produce a small delta that then looks like a legitimate small
            // correction. Saturating keeps the direction of any overflow.
            let delta = post_total.saturating_sub(pre);
            if delta != 0 {
                game_state.mods.apply_stat_modifier(
                    crate::core::game_modifiers::StatChannel::Score,
                    cid,
                    crate::core::game_modifiers::Modifier::Add(delta.saturating_neg()),
                );
            }
        }
        for (&cid, &pre_total) in pre_score_flat {
            if !post.contains_key(&cid) {
                // Restores a card whose modifier entry was dropped entirely.
                // NOTE: this writes the *total* into the `set` half of the
                // entry, so the value is later read back as a set-override
                // rather than as an additive delta. That is pre-existing
                // behaviour and is preserved exactly here; it is correct only
                // because the entry's `additive` is zero at this point.
                game_state.mods.apply_stat_modifier(
                    crate::core::game_modifiers::StatChannel::Score,
                    cid,
                    crate::core::game_modifiers::Modifier::Set(pre_total),
                );
            }
        }
        log::debug!(
            "[REVERT_SCORE] reverted {} late score modifiers",
            post.len()
        );
    }

    fn process_delayed_gained_effects(game_state: &mut GameState) {
        if game_state.delayed_gained_effects.is_empty() {
            return;
        }
        let saved_revealed = core::mem::take(&mut game_state.revealed_cards);
        let saved_revealed_meta = core::mem::take(&mut game_state.revealed_card_meta);
        let saved_activating_card = game_state.activating_card;
        let saved_queue = core::mem::take(&mut game_state.ability_queue);
        let delayed = core::mem::take(&mut game_state.delayed_gained_effects);
        for (card_id, gained) in &delayed {
            let Some(owner) = game_state.owner_of_card(*card_id) else {
                continue;
            };
            let Some(snap) = game_state
                .performance_snapshots
                .iter()
                .rev()
                .find(|snap| snap.player_id == owner.id && snap.turn == game_state.turn_number)
            else {
                continue;
            };
            if owner.live_card_zone.cards.is_empty()
                || snap.lives.is_empty()
                || !snap.lives.iter().all(|live| live.passed)
            {
                log::debug!(
                    "[DELAYED_GAINED] source={} owner={} skipped unsuccessful performance",
                    card_id,
                    owner.id
                );
                continue;
            }
            log::debug!(
                "[DELAYED_GAINED] source={} owner={} yell_cards={}",
                card_id,
                owner.id,
                snap.yell_cards.len()
            );
            let Some(seat) = game_state.try_seat_index_by_id(&owner.id) else {
                log::error!(
                    "[DELAYED_GAINED] owner id '{}' matches neither seat — skipping delayed effect",
                    owner.id
                );
                continue;
            };
            game_state.revealed_cards = snap.yell_cards.iter().map(|yc| yc.card_id).collect();
            // Owner tags for the swapped-in snapshot: every yell card in it was
            // revealed by the snapshot's performer, so a `target=self` condition
            // still sees its own reveals. Meta stays index-aligned with the
            // temporary card list; the saved meta is restored below.
            game_state.revealed_card_meta = snap
                .yell_cards
                .iter()
                .map(|_| crate::game_state::RevealedCardMeta {
                    source: None,
                    is_private: false,
                    owner: Some(seat),
                    reveal_type: crate::game_state::RevealType::Yell,
                })
                .collect();
            game_state.activating_card = Some(*card_id);
            use crate::ability::condition::ConditionContext;
            use crate::ability::enums::ActionType;
            use crate::ability::resolver::AbilityResolver;
            let ctx = ConditionContext::new(game_state);
            if gained.action == ActionType::ConditionalAlternative {
                let alt_cond = gained.alternative_condition();
                let base_cond = gained.condition.as_ref();
                let alt_met = alt_cond.is_some_and(|c| ctx.evaluate_condition(c));
                let base_met = base_cond.is_some_and(|c| ctx.evaluate_condition(c));
                if alt_met || base_met {
                    let alt_eff = gained.filter().alternative_effect.as_deref();
                    let prim_eff = gained.primary_effect().map(|pe| pe.as_ref());
                    let effect_to_apply = if alt_met { alt_eff } else { prim_eff };
                    if let Some(apply) = effect_to_apply {
                        let mut resolver =
                            AbilityResolver::new(game_state.card_database.clone(), Some(*card_id));
                        resolver.session.activating_card_id = Some(*card_id);
                        // A3: a failed delayed-gained application must be
                        // visible, not indistinguishable from success.
                        if let Err(e) = resolver.execute_effect(game_state, apply) {
                            log::warn!(
                                "[DELAYED_GAINED] applying delayed effect for card {} failed: {}",
                                card_id,
                                e
                            );
                        }
                    }
                }
            }
        }
        game_state.revealed_cards = saved_revealed;
        game_state.revealed_card_meta = saved_revealed_meta;
        game_state.activating_card = saved_activating_card;
        game_state.ability_queue = saved_queue;
        log::debug!(
            "[DELAYED_GAINED] processed {} delayed effects",
            delayed.len()
        );
    }

    /// Merge abilities gated during LiveVictoryDetermination
    /// (ライブ成功時 timing) into the owner's snapshot.
    ///
    /// Their conditions are evaluated outside the performance
    /// phases, so the per-performance snapshot build never
    /// sees them: without this merge a live_success ability
    /// that recorded no application (e.g. a draw, or a
    /// failed condition) was invisible to the performance
    /// review. Abilities that DID record an application are
    /// already represented by it (score apps merge into the
    /// breakdown) and are skipped via the applied-keys set.
    fn merge_late_considered(game_state: &mut GameState, p1_id: &str, p2_id: &str) {
        if !crate::core::runtime_flags::review_capture_enabled() {
            game_state.considered_abilities.clear();
            return;
        }
        let late_considered = core::mem::take(&mut game_state.considered_abilities);
        if late_considered.is_empty() {
            return;
        }
        // Ownership mirrors the snapshot build's `performer_owns`:
        // the player whose stage / live / success zones hold the
        // source card owns the ability's review window. At this
        // point the live cards have not moved to the success zone
        // yet (that happens in move_to_success_and_update_attacker
        // below), so the live zone still holds them.
        let p1_owned: crate::HashSet<i16> = game_state.player1.stage.stage
            .iter()
            .chain(game_state.player1.live_card_zone.cards.iter())
            .chain(game_state.player1.success_live_card_zone.cards.iter())
            .copied()
            .collect();
        let p2_owned: crate::HashSet<i16> = game_state.player2.stage.stage
            .iter()
            .chain(game_state.player2.live_card_zone.cards.iter())
            .chain(game_state.player2.success_live_card_zone.cards.iter())
            .copied()
            .collect();
        // An ability that recorded an application is represented
        // by it — only application-less abilities need the
        // considered entry so the review does not double-count.
        let applied_keys: crate::HashSet<(i16, &crate::types::ArcStr)> = game_state
            .ability_applications
            .iter()
            .map(|a| (a.source_card_id, &a.ability_text))
            .collect();
        for snap in game_state.performance_snapshots.iter_mut() {
            let owned = if snap.player_id == p1_id {
                &p1_owned
            } else if snap.player_id == p2_id {
                &p2_owned
            } else {
                continue;
            };
            // Already-surfaced (source, text) pairs: a
            // live_success ability re-gated at victory
            // determination must not duplicate the entry
            // the performance-phase snapshot build added.
            let existing: crate::HashSet<(i16, &crate::types::ArcStr)> = snap
                .triggered_abilities
                .iter()
                .map(|ta| (ta.source_card_id, &ta.effect_text))
                .collect();
            let mine: Vec<crate::types::ConsideredAbility> = late_considered
                .iter()
                .filter(|c| {
                    c.source_card_id != -1
                        && owned.contains(&c.source_card_id)
                        && !applied_keys.contains(&(c.source_card_id, &c.effect_text))
                        && !existing.contains(&(c.source_card_id, &c.effect_text))
                })
                .cloned()
                .collect();
            drop(existing);
            if mine.is_empty() {
                continue;
            }
            crate::turn::live::enrich_from_applications(
                &mut snap.member_contributions,
                &mut snap.breakdown,
                &mut snap.triggered_abilities,
                &[],
                &mine,
                &game_state.card_database,
            );
        }
        log::debug!(
            "[LATE_CONSIDERED] merged {} late considered abilities",
            late_considered.len()
        );
    }

    fn merge_late_score_apps(game_state: &mut GameState, p1_id: &str, p2_id: &str) {
        if !crate::core::runtime_flags::review_capture_enabled() {
            game_state.ability_applications.clear();
            return;
        }
        let late_apps = core::mem::take(&mut game_state.ability_applications);
        if late_apps.is_empty() {
            return;
        }
        let p1_cards = &game_state.player1.live_card_zone.cards;
        let p2_cards = &game_state.player2.live_card_zone.cards;
        for snap in game_state.performance_snapshots.iter_mut() {
            let player_cards = if snap.player_id == p1_id {
                p1_cards
            } else if snap.player_id == p2_id {
                p2_cards
            } else {
                continue;
            };
            for app in &late_apps {
                if (app.effect_type == crate::types::EffectType::ScoreBonus
                    || app.effect_type == crate::types::EffectType::ScoreSet)
                    && player_cards.contains(&app.target_card_id)
                {
                    snap.breakdown.scores.push(crate::types::ScoreLine {
                        source: app.ability_text.to_string(),
                        value: u8::try_from(app.amount.unsigned_abs()).unwrap(),
                    });
                }
            }
        }
        log::debug!("[LATE_SCORE] merged {} late score apps", late_apps.len());
    }

    fn compute_surplus_and_flags(
        game_state: &mut GameState,
        p1_won: bool,
        p2_won: bool,
        p1_id: &str,
        p2_id: &str,
    ) {
        let mut p2_surplus = 0u8;
        let mut p1_surplus = 0u8;
        for snap in &mut game_state.performance_snapshots {
            // Surplus only exists for successful lives (Q142: surplus means hearts exceed requirements).
            // Rule 8.3.16: failed lives have no surplus. Q259: heart calculation only at success timing.
            if !snap.success {
                snap.surplus_hearts = [0u8; 8];
                log::debug!(
                    "[SURPLUS] player={} FAILED live → surplus_hearts=0",
                    snap.player_id
                );
                continue;
            }
            // u16: eight colours of u8 hearts exceed u8::MAX on real boards
            // (found by playing deck 1J896 seed 7 - this panicked in debug and
            // would WRAP in release). The surplus counts stay u8 (saturated).
            let total_available: u16 = snap
                .total_hearts
                .iter()
                .map(|&h| u16::from(h))
                .sum();
            let total_filled: u16 = snap
                .lives
                .iter()
                .flat_map(|l| l.filled.iter())
                .map(|&f| u16::from(f))
                .sum();
            let surplus = u8::try_from(total_available.saturating_sub(total_filled))
                .unwrap_or(u8::MAX);
            let mut per_color_surplus = [0u8; 8];
            for (color, &total_color) in snap.total_hearts.iter().enumerate() {
                let filled_color: u8 = snap
                    .lives
                    .iter()
                    .map(|l| l.filled[color])
                    .fold(0u8, u8::saturating_add);
                per_color_surplus[color] = total_color.saturating_sub(filled_color);
            }
            snap.surplus_hearts = per_color_surplus;
            log::debug!(
                "[SURPLUS] player={} total_avail={} total_filled={} surplus={} per_color={:?}",
                snap.player_id,
                total_available,
                total_filled,
                surplus,
                per_color_surplus
            );
            if snap.player_id == p1_id {
                p1_surplus = surplus;
            } else if snap.player_id == p2_id {
                p2_surplus = surplus;
            }
        }
        game_state.opponent_live_surplus_count = p2_surplus;
        game_state.self_live_surplus_count = p1_surplus;
        game_state.live_surplus_ready_this_turn = true;
        if p2_won {
            game_state.set_opponent_live_success(p2_surplus == 0);
        }
        if p1_won {
            game_state.self_no_excess_heart_this_turn = p1_surplus == 0;
        }
        game_state.p1_live_success_this_turn = p1_won;
        game_state.p1_live_success_no_excess = p1_surplus == 0;
        game_state.p2_live_success_this_turn = p2_won;
        game_state.p2_live_success_no_excess = p2_surplus == 0;
        log::debug!(
            "[SURPLUS_FLAGS] p1_surplus={} p2_surplus={} p1_won={} p2_won={}",
            p1_surplus,
            p2_surplus,
            p1_won,
            p2_won
        );
    }

    fn apply_deferred_reyell(game_state: &mut GameState) {
        // Fallback path for synthetic flows that resolve a re-yell / additional
        // yell after a snapshot already exists. In normal gameplay,
        // execute_performance_phase suspends at 8.3.14 until choices finish, so
        // pending_reyell_rebuild is already consumed before check_live_success.
        let Some(rb) = game_state.pending_reyell_rebuild.take() else {
            return;
        };
        log::debug!(
            "[REYELL_APPLY_DEFERRED] owner={} replace={} n={} note_icons={} prev={}",
            rb.owner,
            rb.replace,
            rb.yell_cards.len(),
            rb.note_icons,
            rb.prev_note_icons
        );
        let stage_hearts = {
            let p = if rb.owner == game_state.player1.id {
                &game_state.player1
            } else {
                &game_state.player2
            };
            p.calculate_stage_hearts(
                &game_state.card_database,
                &game_state.mods.heart_color_multiplier,
                &game_state.mods.heart_override,
                &game_state.mods.heart_modifiers,
                &game_state.mods.heart_copy,
            )
        };
        if let Some(snap) = game_state
            .performance_snapshots
            .iter_mut()
            .rev()
            .find(|s| s.player_id == rb.owner)
        {
            if rb.replace {
                snap.yell_cards = rb.yell_cards.clone();
                snap.note_icons = rb.note_icons;
            } else {
                snap.yell_cards.extend(rb.yell_cards.iter().cloned());
                snap.note_icons = snap.note_icons.saturating_add(rb.note_icons);
            }
            let mut total = [0u8; 8];
            for (color, count) in &stage_hearts.hearts {
                let idx = color.index();
                if idx < 8 {
                    total[idx] = total[idx].saturating_add(*count);
                }
            }
            for yc in &snap.yell_cards {
                for i in 0..8 {
                    total[i] = total[i].saturating_add(yc.blade_hearts[i]);
                }
            }
            snap.total_hearts = total;
            let final_notes = snap.note_icons;
            game_state.set_cheer_count_by_id(&rb.owner.clone(), final_notes);
        } else {
            let final_notes = if rb.replace {
                rb.note_icons
            } else {
                rb.prev_note_icons.saturating_add(rb.note_icons)
            };
            game_state.set_cheer_count_by_id(&rb.owner.clone(), final_notes);
        }
        game_state.re_yell_occurred = false;
        log::debug!(
            "[REYELL_DEFERRED] applied pending rebuild for owner={}",
            rb.owner
        );
    }

    fn rebuild_stage_hearts_with_yell(game_state: &mut GameState) {
        // A1: now delegates to unified stats_pipeline::stage_hearts internally
        let mult_ref = &game_state.mods.heart_color_multiplier;
        let mut p1_stage = game_state.player1.calculate_stage_hearts(
            &game_state.card_database,
            mult_ref,
            &game_state.mods.heart_override,
            &game_state.mods.heart_modifiers,
            &game_state.mods.heart_copy,
        );
        let mut p2_stage = game_state.player2.calculate_stage_hearts(
            &game_state.card_database,
            mult_ref,
            &game_state.mods.heart_override,
            &game_state.mods.heart_modifiers,
            &game_state.mods.heart_copy,
        );
        // Only THIS live's yell contributes to this live's hearts. The
        // snapshot list is the whole game's history (`bound_sim_bookkeeping`
        // is the only clearer, and only on speculative clones), so iterating
        // all of it re-added every previous live's yell blade hearts at every
        // check - the stage heart pool grew monotonically and overflowed u8
        // (measured: 258-283 total, heart01 147+, deck 10003 seed 1). Every
        // other snapshot reader already scopes by turn; this one did not.
        let turn = game_state.turn_number;
        for snap in game_state
            .performance_snapshots
            .iter()
            .filter(|s| s.turn == turn)
        {
            let target = if snap.player_id == game_state.player1.id {
                &mut p1_stage
            } else {
                &mut p2_stage
            };
            for yc in &snap.yell_cards {
                for (i, &count) in yc.blade_hearts.iter().enumerate() {
                    if count > 0 {
                        let color = crate::card::HeartColor::from_index(i);
                        // Saturating: a long live's yell blade hearts accumulate
                        // past u8::MAX on a real board (found by playing deck
                        // 10003 seed 1 - this line panicked in debug and would
                        // WRAP in release, silently changing the live result).
                        let slot = target.hearts.entry_or_default(color);
                        *slot = slot.saturating_add(count);
                    }
                }
            }
        }
        if ABILITY_DEBUG.load(Ordering::Relaxed) {
            log::debug!("[LIVE-DBG] === STAGE HEARTS AFTER YELL ===");
            log::debug!("[LIVE-DBG] P1 stage_hearts={:?}", p1_stage.hearts);
            log::debug!("[LIVE-DBG] P2 stage_hearts={:?}", p2_stage.hearts);
        }
        game_state.player1.stage_hearts = Some(p1_stage);
        game_state.player2.stage_hearts = Some(p2_stage);
    }

    /// Pre-trigger score-modifier snapshots (flat maps) so LiveSuccess
    /// deltas are measured without double-counting. ONE home for the two
    /// `mods.*.iter().map(|(&k, e)| ...)` snapshots below.
    fn snapshot_score_flats(
        game_state: &GameState,
    ) -> (
        HashMap<i16, i16>,
        HashMap<i16, HashMap<HeartColor, ModifierEntry>>,
    ) {
        // Capture pre-trigger score modifiers so we can avoid double-counting:
        // calculate_live_score gets the PRE values, and pX_extra carries only
        // the delta from LiveSuccess-triggered abilities.
        let pre_score_flat: HashMap<i16, i16> = game_state
            .mods
            .score_modifiers
            .iter()
            .map(|(&k, e)| (k, e.total()))
            .collect();
        // Determine winner — use PRE-trigger modifiers so LiveSuccess
        // triggered changes only apply via pX_extra (no double-count).
        let need_heart_flat: HashMap<i16, HashMap<HeartColor, ModifierEntry>> = game_state
            .mods
            .need_heart_modifiers
            .iter()
            .map(|(&k, colors)| {
                let flat: HashMap<HeartColor, ModifierEntry> =
                    colors.iter().map(|(&c, e)| (c, *e)).collect();
                (k, flat)
            })
            .collect();
        (pre_score_flat, need_heart_flat)
    }

    /// Per-snapshot heart surplus, computed BEFORE LiveSuccess abilities
    /// fire (allocation is already finalised). Feeds color-filtered surplus
    /// conditions (e.g. La Bella Patria heart04 >= 1, Q174).
    fn compute_snapshot_surplus(game_state: &mut GameState, player2_id: &str) {
        for snap in &mut game_state.performance_snapshots {
            // u16 totals: eight colours of u8 can exceed u8::MAX, and a live
            // with several cards can require more than 255 hearts in total.
            // Summing in u8 panicked in debug / wrapped in release.
            let total_hearts: u16 = snap
                .total_hearts
                .iter()
                .map(|&h| u16::from(h))
                .sum();
            // Disjoint-field borrows (same shape as the inline original):
            // compare ids without holding a whole-state borrow.
            let is_p1 = snap.player_id == game_state.player1.id;
            let player = if is_p1 {
                &game_state.player1
            } else {
                &game_state.player2
            };
            let required: u16 = player
                .live_card_zone
                .cards
                .iter()
                .filter_map(|&id| game_state.card_database.get_card(id))
                .filter_map(|c| c.need_heart.as_ref())
                .flat_map(|nh| nh.hearts.values())
                .map(|&v| u16::from(v))
                .sum();
            let surplus = total_hearts.saturating_sub(required);
            let surplus = u8::try_from(surplus).unwrap_or(u8::MAX);
            if snap.player_id == player2_id {
                game_state.opponent_live_surplus_count = surplus;
            } else {
                game_state.self_live_surplus_count = surplus;
            }
            // NOTE: snap.lives[i].filled is NOT yet populated at this point —
            // that happens later in this function. Derive filled from
            // snap.breakdown.allocations, which are already finalised.
            let mut per_color = [0u8; 8];
            {
                let mut filled_per_color = [0u8; 8];
                for alloc in &snap.breakdown.allocations {
                    if alloc.color < 8 {
                        filled_per_color[alloc.color as usize] =
                            filled_per_color[alloc.color as usize].saturating_add(alloc.amount);
                    }
                }
                for color in 0..8 {
                    per_color[color] =
                        snap.total_hearts[color].saturating_sub(filled_per_color[color]);
                }
            }
            snap.surplus_hearts = per_color;
        }
        game_state.live_surplus_ready_this_turn = true;
    }

    /// Score delta since the pre-trigger snapshot for one side's live zone.
    fn side_score_extra(
        game_state: &GameState,
        pre_score_flat: &HashMap<i16, i16>,
        live_zone: &[i16],
    ) -> u8 {
        // Wide accumulator kept deliberately: each term is a signed difference
        // and this sums one per live card, so `i32` stops a single addition
        // from being the thing that wraps. Each term is an i16 difference.
        let mut total = 0i32;
        for &cid in live_zone {
            let current = game_state
                .mods
                .score_modifiers
                .get(&cid)
                .map_or(0, |entry| entry.total());
            total += i32::from(
                current.saturating_sub(pre_score_flat.get(&cid).copied().unwrap_or(0)),
            );
        }
        crate::constants::saturate_u8(total)
    }

    /// Fire a gained `自動` ability whose whole effect is 「相手の余剰ハートを
    /// すべて失う」 once this live's surplus counters are final.
    ///
    /// PL!S-pb2-017 小原鞠莉 gains 「【自動】相手のパフォーマンスフェイズ
    /// 終了時、相手の余剰ハートをすべて失う」. The engine has no phase-end
    /// trigger event, and this is the ONLY `自動` gained ability in the card
    /// pool, so it is realised where its timing is observable: right after
    /// [`Self::compute_snapshot_surplus`] writes the per-seat surplus
    /// counters, and before ライブ成功時 abilities resolve (the only consumers
    /// of those counters). Firing at the literal performance-phase boundary
    /// would reach the same turn state, but the surplus recomputation here
    /// would overwrite the loss and the ability would do nothing.
    ///
    /// Identification is by the PARSED effect (gain_resource, resource
    /// surplus_heart, sign negative, target opponent), never by card text.
    fn fire_gained_surplus_loss_autos(game_state: &mut GameState) {
        let mut pending: Vec<(String, String, i16, crate::core::types::ArcStr)> = Vec::new();
        for seat in [&game_state.player1, &game_state.player2] {
            for &cid in seat.stage.stage.iter().filter(|&&c| c != -1) {
                let Some(list) = game_state.gained_card_abilities.get(&cid) else {
                    continue;
                };
                for (idx, ability) in list.iter().enumerate() {
                    let fires = ability.has_trigger(crate::triggers::TriggerKind::Auto)
                        && ability.effect.as_ref().is_some_and(|e| {
                            e.action == crate::ability::enums::ActionType::GainResource
                                && e.filter().resource.as_deref() == Some("surplus_heart")
                                && e.filter().sign.as_deref() == Some("negative")
                                && e.target_name() == "opponent"
                        });
                    if !fires {
                        continue;
                    }
                    let Some(card_no) = game_state
                        .card_database
                        .get_card(cid)
                        .map(|c| c.card_no.clone())
                    else {
                        continue;
                    };
                    pending.push((
                        format!("{}_gained_{}", card_no, idx),
                        seat.id.to_string(),
                        cid,
                        card_no,
                    ));
                }
            }
        }
        for (ability_id, owner, cid, card_no) in pending {
            log::debug!(
                "[GAINED_AUTO] firing {} for {} at live determination (surplus loss)",
                ability_id,
                owner
            );
            game_state.trigger_auto_ability(
                ability_id,
                crate::game_state::AbilityTrigger::Auto,
                owner.as_str(),
                Some(card_no),
                Some(cid),
                None,
                None,
            );
            game_state.process_pending_auto_abilities(&owner);
        }
    }

    /// LiveSuccess trigger orchestration across re-entries: restores saved
    /// extras when both sides resolved, otherwise fires the pending side's
    /// triggers and measures its score delta. Returns `None` when a choice
    /// pends (caller must return early).
    fn resolve_live_success_extras(
        game_state: &mut GameState,
        player1_id: &str,
        player2_id: &str,
        pre_score_flat: &HashMap<i16, i16>,
    ) -> Option<(u8, u8)> {
        if !game_state.live_success_triggered_this_turn {
            game_state.live_success_triggered_this_turn = true;
            let live_seat = if game_state.player1.is_first_attacker { 0 } else { 1 };
            let lives: smallvec::SmallVec<[i16; 4]> = if live_seat == 0 {
                game_state.player1.live_card_zone.cards.iter().copied().collect()
            } else {
                game_state.player2.live_card_zone.cards.iter().copied().collect()
            };
            game_state.emit_shadow(
                live_seat,
                live_seat,
                crate::game_state::EventKind::LiveSuccess { seat: live_seat, lives },
            );
            game_state.live_success_p1_fired = false;
            game_state.live_success_p2_fired = false;
            Self::compute_snapshot_surplus(game_state, player2_id);
            Self::fire_gained_surplus_loss_autos(game_state);
            if game_state.has_pending_choice() {
                return None;
            }
        }

        if !game_state.player1.is_first_attacker && !game_state.live_success_p2_fired {
            game_state.live_success_p2_fired = true;
            game_state.live_success_claim_side = 1;
            Self::trigger_live_success_abilities(game_state, player2_id);
            Self::trigger_auto_abilities_for_player(game_state, player2_id);
            game_state.process_pending_auto_abilities(player2_id);
            if game_state.has_pending_choice() {
                return None;
            }
            game_state.live_success_p2_extra = Self::side_score_extra(
                game_state,
                pre_score_flat,
                &game_state.player2.live_card_zone.cards,
            );
        }

        if !game_state.live_success_p1_fired {
            game_state.live_success_p1_fired = true;
            game_state.live_success_claim_side = 0;
            Self::trigger_live_success_abilities(game_state, player1_id);
            Self::trigger_auto_abilities_for_player(game_state, player1_id);
            game_state.process_pending_auto_abilities(player1_id);
            if game_state.has_pending_choice() {
                return None;
            }
            game_state.live_success_p1_extra = Self::side_score_extra(
                game_state,
                pre_score_flat,
                &game_state.player1.live_card_zone.cards,
            );
        }

        if !game_state.live_success_p2_fired {
            game_state.live_success_p2_fired = true;
            game_state.live_success_claim_side = 1;
            Self::trigger_live_success_abilities(game_state, player2_id);
            Self::trigger_auto_abilities_for_player(game_state, player2_id);
            game_state.process_pending_auto_abilities(player2_id);
            if game_state.has_pending_choice() {
                return None;
            }
            game_state.live_success_p2_extra = Self::side_score_extra(
                game_state,
                pre_score_flat,
                &game_state.player2.live_card_zone.cards,
            );
        }

        Some((game_state.live_success_p1_extra, game_state.live_success_p2_extra))
    }

    /// Debug-only per-snapshot performance lines for the rule log.
    fn log_performance_summary(game_state: &mut GameState) {
        if !ABILITY_DEBUG.load(Ordering::Relaxed) {
            return;
        }
        for snap in &game_state.performance_snapshots {
            let player = fmt_player_id(&snap.player_id);
            let mut live_details = String::new();
            for (i, live) in snap.lives.iter().enumerate() {
                let live_result = if live.passed { "PASS" } else { "FAIL" };
                if i > 0 {
                    live_details.push_str(", ");
                }
                let _ = core::fmt::Write::write_fmt(
                    &mut live_details,
                    format_args!("live score+{} → {}", live.score, live_result),
                );
            }
            let perf_result = if snap.success { "PASS" } else { "FAIL" };
            let detail_str = if live_details.is_empty() {
                String::new()
            } else {
                format!(" [{}]", live_details)
            };
            GameState::push_rule_log_to(
                &mut game_state.rule_log,
                format!(
                    "[Turn {}] {} [[log_performance:score={},result={}]]{}",
                    snap.turn, player, snap.total_score, perf_result, detail_str,
                ),
            );
            // Ability involvement: every ability that reached its
            // condition gate during the window — applied ones and
            // considered-but-skipped ones — with the verdict and
            // the gate condition, so the log explains what the
            // performance involved without per-action tracing.
            for ta in &snap.triggered_abilities {
                let verdict = match (ta.condition_passed, ta.applied) {
                    (Some(true), true) => "OK",
                    (Some(true), false) => "OK*",
                    (Some(false), _) => "NG",
                    (None, _) => "--",
                };
                GameState::push_rule_log_to(
                    &mut game_state.rule_log,
                    format!(
                        "  ability {} [{}] {}",
                        ta.card_name, verdict, ta.effect_text,
                    ),
                );
                if let Some(cond) =
                    ta.condition_text.as_deref().filter(|s| !s.is_empty())
                {
                    GameState::push_rule_log_to(
                        &mut game_state.rule_log,
                        format!("    condition: {}", cond),
                    );
                }
            }
        }
    }

    /// Move live cards to success and apply Rule 8.4.13 (sole mover becomes
    /// first attacker). Returns `(p1_now, p1_added, p2_now, p2_added)` for
    /// the structured summary below.
    fn move_to_success_and_update_attacker(
        game_state: &mut GameState,
        player1_won: bool,
        player2_won: bool,
    ) -> (usize, bool, usize, bool) {
        let p1_before = game_state.player1.success_live_card_zone.cards.len();
        let p2_before = game_state.player2.success_live_card_zone.cards.len();
        log::debug!(
            "[MULTI_DEBUG] About to call move_live_to_success p1_won={} p2_won={}",
            player1_won,
            player2_won
        );
        Self::move_live_to_success_and_handle_wins(game_state, player1_won, player2_won);

        // Rule 8.4.13: If only one player moved a card to success this live, they become first attacker
        let p1_now = game_state.player1.success_live_card_zone.cards.len();
        let p2_now = game_state.player2.success_live_card_zone.cards.len();
        // Re-entry after a success-zone choice pause: the winner's card
        // was already placed by handle_live_success_choice, so the
        // before-counts above (taken this call) miss it. A card from
        // this turn's performance snapshot sitting in a success zone
        // proves that player moved a card this live.
        let placed_this_live = |player_id: &str, success: &[i16]| -> bool {
            let turn = game_state.turn_number;
            let Some(snap) = game_state
                .performance_snapshots
                .iter()
                .rev()
                .find(|s| s.player_id == player_id && s.turn == turn)
            else {
                return false;
            };
            snap.lives.iter().any(|l| success.contains(&l.card_id))
        };
        let p1_placed_now = placed_this_live(
            &game_state.player1.id.clone(),
            &game_state.player1.success_live_card_zone.cards,
        );
        let p2_placed_now = placed_this_live(
            &game_state.player2.id.clone(),
            &game_state.player2.success_live_card_zone.cards,
        );
        let p1_added = p1_now > p1_before || p1_placed_now;
        let p2_added = p2_now > p2_before || p2_placed_now;
        if p1_added && !p2_added {
            game_state.player1.is_first_attacker = true;
            game_state.player2.is_first_attacker = false;
        } else if p2_added && !p1_added {
            game_state.player1.is_first_attacker = false;
            game_state.player2.is_first_attacker = true;
        }
        (p1_now, p1_added, p2_now, p2_added)
    }

    pub fn execute_live_victory_determination(game_state: &mut GameState) {
        let _action_guard = crate::core::runtime_flags::EngineActionGuard::enter();
        Self::apply_deferred_reyell(game_state);

        game_state.evaluate_success_zone_constant_abilities();
        game_state.restore_performance_need_heart_modifiers();

        Self::rebuild_stage_hearts_with_yell(game_state);

        let player1_id = game_state.player1.id.clone();
        let player2_id = game_state.player2.id.clone();

        let (pre_score_flat, need_heart_flat) = Self::snapshot_score_flats(game_state);

        // BUG#5: record per-seat outcomes BEFORE LiveSuccess triggers fire
        // (Q36: they resolve at determination timing and must see both
        // performances' results).
        record_pretrigger_live_results(game_state);

        // Q48: A live can be won even with total score 0 or less
        // (score comparison determines the winner regardless of absolute value).
        let (p1_extra, p2_extra) = match Self::resolve_live_success_extras(
            game_state,
            &player1_id,
            &player2_id,
            &pre_score_flat,
        ) {
            Some(extras) => extras,
            None => return,
        };

        // Drain any remaining LiveSuccess auto-abilities (choice-gated re-entries)
        if Self::drain_pending_live_success_choices(game_state, &player1_id, &player2_id) {
            return;
        }

        Self::populate_live_verdicts(game_state);
        // NOTE: populate_live_verdicts must run before victory determination so
        // snap.lives[i].passed is populated (Q47/Q48). Removed duplicated inline
        // pass/fail block here — the extracted helper above is now the single source.
        // Re-entry after a success-zone choice pause: reuse the stored
        // verdict/scores (zones have already been partially swept — see
        // stored_live_verdict). Fresh determination otherwise.
        let (player1_score, player2_score, player1_won, player2_won) =
            match Self::stored_live_verdict(game_state, &player1_id, &player2_id) {
                Some((w1, w2, sc1, sc2)) => (sc1, sc2, w1, w2),
                None => {
                    let (sc1, sc2) = {
                        // Q36: ライブ成功時 delayed gains (e.g. Mari bp2-008R＋ gained
                        // ライブの合計スコア) resolve in the victory-determination phase
                        // BEFORE the winner is decided, so they must land in the owner
                        // accumulator before compute_pregame_scores reads it. The success
                        // gate inside uses the pass/fail verdicts populated directly above.
                        Self::process_delayed_gained_effects(game_state);
                        Self::compute_pregame_scores(
                            game_state,
                            &need_heart_flat,
                            &pre_score_flat,
                            p1_extra,
                            p2_extra,
                        )
                    };
                    let (w1, w2) = Self::determine_winners(
                        game_state,
                        &player1_id,
                        &player2_id,
                        sc1,
                        sc2,
                    );
                    (sc1, sc2, w1, w2)
                }
            };

        Self::finalize_snapshot_fields(
            game_state,
            player1_won,
            player2_won,
            player1_score,
            player2_score,
            &player1_id,
        );
        Self::revert_live_success_score_modifiers(game_state, &pre_score_flat);
        log::debug!(
            "[LIVE_TOTAL_TIMING] post-finalize accum p1={} p2={} snap_totals={:?}",
            game_state.mods.p1_constant_total_score_bonus,
            game_state.mods.p2_constant_total_score_bonus,
            game_state
                .performance_snapshots
                .iter()
                .map(|s| (s.player_id.clone(), s.total_score))
                .collect::<Vec<_>>()
        );
        Self::merge_late_considered(game_state, &player1_id, &player2_id);
        Self::merge_late_score_apps(game_state, &player1_id, &player2_id);
        Self::compute_surplus_and_flags(
            game_state,
            player1_won,
            player2_won,
            &player1_id,
            &player2_id,
        );

        // Push performance summary to rule log
        Self::log_performance_summary(game_state);

        // NOTE: cannot-place restrictions (メビウスループ PL!S-pb1-022-L) are NOT
        // pre-discarded here. Their conditions (「合計スコアが同じ場合」) are
        // evaluated when the ライブ成功時 ability resolves: on a tie it pushes a
        // dynamic prohibition_effects entry and move_live_to_success_and_
        // handle_wins routes the card to the waitroom via can_place_card_in_zone;
        // untied, no prohibition exists and the winner places normally.
        let (p1_now, p1_added, p2_now, p2_added) =
            Self::move_to_success_and_update_attacker(game_state, player1_won, player2_won);

        // ── Structured live-check summary (one line: verdict + both sides).
        // Only the engine knows pass/fail/scores — emit them here so replays
        // and benchmark logs are readable WITHOUT per-action tracing.
        {
            let summarize = |gs: &crate::game_state::GameState, pid: &str| -> String {
                let Some(snap) = gs
                    .performance_snapshots
                    .iter()
                    .rev()
                    .find(|s| s.player_id == pid)
                else {
                    return "no-performance".to_string();
                };
                let mut parts: Vec<String> = Vec::new();
                for l in &snap.lives {
                    let name = gs
                        .card_database
                        .get_card(l.card_id)
                        .map(|c| c.name.to_string())
                        .unwrap_or_else(|| l.card_no.to_string());
                    if l.passed {
                        parts.push(format!("{}:{}pt", name, l.score));
                    } else {
                        let deficit: Vec<String> = (0..8)
                            .filter(|&i| l.filled[i] < l.required[i])
                            .map(|i| format!("c{} {}/{}", i, l.filled[i], l.required[i]))
                            .collect();
                        parts.push(format!("{}:FAIL({})", name, deficit.join(",")));
                    }
                }
                let hits: usize = snap
                    .yell_cards
                    .iter()
                    .map(|y| {
                        y.blade_hearts
                            .iter()
                            .fold(0u8, |a, &v| a.saturating_add(v)) as usize
                    })
                    .sum();
                format!(
                    "set[{}] yell {}/{}flips score={}",
                    parts.join(" "),
                    hits,
                    snap.yell_count,
                    snap.total_score
                )
            };
            // Check whether this summary is wanted BEFORE building it.
            //
            // `summarize` allocates a card-name String per live card, a
            // `format!` per live, and for every *failed* live up to eight
            // `format!`s plus a `join`. The `logging_enabled` guard used to sit
            // *below* this line, so all of that was built and then discarded
            // whenever logging was off — which is the case for the benchmark,
            // every bot rollout, and every training run.
            //
            // `summarize` only reads game state and returns a String, so
            // hoisting the guard above it is behaviour-preserving. Measured
            // 10,848,527 -> 10,794,138 allocations over a 78,036-action run
            // (139.02 -> 138.33 per action), deterministically.
            if !crate::core::runtime_flags::logging_enabled() {
                return;
            }
            let p1_sum = summarize(game_state, &player1_id);
            let p2_sum = summarize(game_state, &player2_id);
            let verdict = match (player1_won, player2_won) {
                (true, true) => "TIE-both-place",
                (true, false) => "P1-WINS",
                (false, true) => "P2-WINS",
                _ => "NO-CONTEST",
            };
            game_state.push_structured_log(crate::types::LogEntry {
                text: format!(
                    "LIVE {} | P1 {} → succ={}(+{}) | P2 {} → succ={}(+{})",
                    verdict, p1_sum, p1_now, p1_added as u8, p2_sum, p2_now, p2_added as u8
                ),
                turn: game_state.turn_number,
                player_label: "SYSTEM".into(),
                source_card_id: None,
                source_card_name: None,
                category: "live_result".into(),
                metadata: None,
            });
        }
    }

    fn process_player_live_result(
        player: &mut crate::player::Player,
        won: bool,
        must_skip: bool,
        place_index: Option<usize>,
    ) -> (Option<i16>, Vec<i16>) {
        let card_count = player.live_card_zone.cards.len();
        let mut placed_in_success = None;
        let mut moved_to_waitroom = Vec::new();
        if won && !must_skip && card_count > 0 {
            // Place a card that is LEGAL for the success zone. `place_index`
            // is computed from `can_place_card_in_zone`, so a printed
            // 常時 cannot_place restriction (PL!S-bp2-024-L, Q125) means
            // `None` and the whole zone goes to the waitroom.
            match place_index.filter(|&i| i < card_count) {
                Some(i) => {
                    let card_id = player.live_card_zone.remove_at(i);
                    player.success_live_card_zone.add_card(card_id);
                    placed_in_success = Some(card_id);
                }
                None => {
                    log::debug!(
                        "[LIVE_SUCCESS] no placeable card in live zone ({} cards) — all to waitroom",
                        card_count
                    );
                }
            }
        }
        let remaining = player.live_card_zone.clear();
        moved_to_waitroom.extend_from_slice(&remaining);
        player.waitroom.add_cards(remaining);
        (placed_in_success, moved_to_waitroom)
    }

    /// Index of the first card in `player.live_card_zone` that may legally be
    /// placed in the success zone, or `None` when every card is prohibited.
    fn first_placeable_index(
        game_state: &GameState,
        player: &crate::player::Player,
        player_id: &str,
    ) -> Option<usize> {
        player.live_card_zone.cards.iter().position(|&cid| {
            // Rule 8.4.7 only a LIVE card may be placed in the success zone.
            // `can_place_card_in_zone` checks printed/dynamic restrictions but
            // not card type, so a member still in the zone (e.g. Q213 eviction
            // skipped for one seat) must be rejected here as well — same filter
            // `build_success_zone_choice` already applies.
            #[cfg(not(feature = "no_std"))]
            let old_q213 = std::env::var("V15_OLD_Q213").as_deref() == Ok("1");
            #[cfg(feature = "no_std")]
            let old_q213 = false;
            (old_q213
                || game_state
                    .card_database
                    .get_card(cid)
                    .is_some_and(|c| c.is_live()))
                && game_state.can_place_card_in_zone(cid, ZoneId::SuccessLiveZone.to_str(), player_id)
        })
    }

    fn build_success_zone_choice(
        game_state: &GameState,
        won: bool,
        must_skip: bool,
        cards_count: usize,
        cards: &[i16],
        player_id: &str,
    ) -> Option<crate::ability::types::Choice> {
        if !won || must_skip || cards_count <= 1 {
            return None;
        }
        // Offer ONLY live cards that may legally sit in the success zone.
        // This choice used to enumerate the whole zone and
        // `handle_live_success_choice` pushed the pick in unconditionally, so
        // a card whose 常時 text says it cannot be placed there
        // (PL!S-bp2-024-L, Q125) was selectable AND placed. `card_index` must
        // stay the index INTO `live_card_zone.cards` — that is what the
        // answer carries back.
        let options: Vec<crate::ability::types::LiveSuccessOption> = cards
            .iter()
            .enumerate()
            .filter(|(_, &cid)| {
                game_state
                    .card_database
                    .get_card(cid)
                    .is_some_and(|c| c.is_live())
                    && game_state.can_place_card_in_zone(
                        cid,
                        ZoneId::SuccessLiveZone.to_str(),
                        player_id,
                    )
            })
            .map(|(i, &cid)| crate::ability::types::LiveSuccessOption {
                card_name: game_state
                    .card_database
                    .get_card(cid)
                    .map(|c| c.name.to_string())
                    .unwrap_or_default(),
                card_index: i,
            })
            .collect();
        // No real decision left: the caller places the single legal card.
        if options.len() <= 1 {
            log::debug!(
                "[LIVE_SUCCESS] choice skipped for {} — {} of {} cards placeable",
                player_id,
                options.len(),
                cards_count
            );
            return None;
        }
        Some(crate::ability::types::Choice::SelectLiveSuccess {
            player_id: player_id.to_string(),
            count: 1,
            options,
            description: "Choose which live card goes to your success zone".to_string(),
            description_en: Some("Choose which live card goes to your success zone".to_string()),
            description_ja: Some("ライブエリアからサクセスゾーンに送るカードを選択".to_string()),
        })
    }

    fn pause_success_zone_choice(
        game_state: &mut GameState,
        choice: crate::ability::types::Choice,
        player_id: &str,
    ) {
        game_state.ability_queue.pause_for_choice(choice);
        if let Some(entry) = game_state.ability_queue.current_entry_mut() {
            entry.choice.player_id = Some(crate::core::player::PlayerId::from(player_id));
        }
    }

    pub fn move_live_to_success_and_handle_wins(
        game_state: &mut GameState,
        player1_won: bool,
        player2_won: bool,
    ) {
        let _trace_direct = crate::core::runtime_flags::trace_direct_move_live_success_enter(
            game_state,
            player1_won,
            player2_won,
        );
        let _action_guard = crate::core::runtime_flags::EngineActionGuard::enter();
        let p1_id = game_state.player1.id.clone();
        let p2_id = game_state.player2.id.clone();
        let p1_cards = game_state.player1.live_card_zone.cards.len();
        let p2_cards = game_state.player2.live_card_zone.cards.len();
        let p1_successes = game_state.player1.success_live_card_zone.cards.len();
        let p2_successes = game_state.player2.success_live_card_zone.cards.len();
        // Rule 8.4.7.1: 「この時点で自身のライブ置き場にカードが2枚ある player
        // は、カードを移動しません」 — ライブ置き場 here is the LIVE card zone
        // (the word 8.4.8 uses for the cards still sitting there), not the
        // success live card zone (audit X-1).
        let p1_must_skip = player1_won && player2_won && p1_cards >= 2;
        let p2_must_skip = player1_won && player2_won && p2_cards >= 2;

        log::debug!(
            "[MULTI_LIVE] p1_won={} p2_won={} p1_cards={} p2_cards={} p1_successes={} p2_successes={} p1_must={} p2_must={}",
            player1_won,
            player2_won,
            p1_cards,
            p2_cards,
            p1_successes,
            p2_successes,
            p1_must_skip,
            p2_must_skip
        );
        if let Some(choice) = Self::build_success_zone_choice(
            game_state,
            player1_won,
            p1_must_skip,
            p1_cards,
            &game_state.player1.live_card_zone.cards,
            &p1_id,
        ) {
            Self::pause_success_zone_choice(game_state, choice, &p1_id);
            return;
        }
        if let Some(choice) = Self::build_success_zone_choice(
            game_state,
            player2_won,
            p2_must_skip,
            p2_cards,
            &game_state.player2.live_card_zone.cards,
            &p2_id,
        ) {
            Self::pause_success_zone_choice(game_state, choice, &p2_id);
            return;
        }

        // Single card or no choice needed — process normally
        let p1_top = game_state.player1.live_card_zone.cards.last().copied();
        let p2_top = game_state.player2.live_card_zone.cards.last().copied();
        let p1_place =
            Self::first_placeable_index(game_state, &game_state.player1, &p1_id);
        let p2_place =
            Self::first_placeable_index(game_state, &game_state.player2, &p2_id);

        for (won, must_skip, cards_count, top, player_id) in [
            (player1_won, p1_must_skip, p1_cards, p1_top, &p1_id),
            (player2_won, p2_must_skip, p2_cards, p2_top, &p2_id),
        ] {
            if won && !must_skip && cards_count == 1 {
                if let Some(card_id) = top {
                    if Self::try_create_success_replacement_choice(game_state, card_id, player_id) {
                        return;
                    }
                }
            }
        }

        let (p1_placed, p1_waitroom) = Self::process_player_live_result(
            &mut game_state.player1,
            player1_won,
            p1_must_skip,
            p1_place,
        );
        let (p2_placed, p2_waitroom) = Self::process_player_live_result(
            &mut game_state.player2,
            player2_won,
            p2_must_skip,
            p2_place,
        );

        let mut moved_cards = Vec::new();
        if let Some(cid) = p1_placed {
            game_state.emit_caused_event(
                0,
                0,
                crate::game_state::EventKind::PlacedInSuccess { card: cid, seat: 0 },
            );
            moved_cards.push(cid);
        }
        if let Some(cid) = p2_placed {
            game_state.emit_caused_event(
                1,
                1,
                crate::game_state::EventKind::PlacedInSuccess { card: cid, seat: 1 },
            );
            moved_cards.push(cid);
        }
        moved_cards.extend(p1_waitroom);
        moved_cards.extend(p2_waitroom);

        Self::cleanup_and_trigger_post_live_placement_autos(game_state, moved_cards);
    }

    /// Q330: sweep any remaining yell/resolution-zone cards to the waitroom and
    /// clear the reveal buffer BEFORE flushing event-driven and legacy
    /// post-live-placement 自動 abilities (such as `PL!-bp8-021-L`).
    pub(crate) fn cleanup_and_trigger_post_live_placement_autos(
        game_state: &mut GameState,
        moved_cards: Vec<i16>,
    ) {
        let p1_id = game_state.player1.id.clone();
        let p2_id = game_state.player2.id.clone();
        let res_before = game_state.resolution_zone.cards.len();
        let rev_before = game_state.revealed_cards.len();
        Self::check_invalid_resolution_zone(game_state);
        // Materialize any TRUE-limbo snapshot cards before clearing
        // (chained re-yells leave replaced yell cards that were revealed
        // but never entered the resolution zone).
        game_state.materialize_limbo_revealed();
        game_state.clear_revealed_cards();
        let event_enqueued = game_state.flush_events();
        log::debug!(
            "[LVD_POST_PLACEMENT] moved={:?} swept_res_zone={} cleared_revealed={} event_enqueued={}",
            moved_cards,
            res_before,
            rev_before,
            event_enqueued
        );
        if !moved_cards.is_empty() || event_enqueued > 0 {
            if !moved_cards.is_empty() {
                // The batch holds two different destinations: the live card
                // PLACED INTO THE SUCCESS ZONE, and the yell/resolution cards
                // SWEPT TO THE WAITROOM. A bare id list cannot tell a
                // destination-sensitive watcher (「…控え室に置かれるたび」) which
                // is which, and the success-zone placement is not in the
                // movement log, so record the typed entries here, where the
                // placements have just happened and the zones are exact.
                let typed: smallvec::SmallVec<[crate::types::MovedCard; 4]> = moved_cards
                    .iter()
                    .map(|&card_id| game_state.moved_fact_now(card_id))
                    .collect();
                game_state.set_recently_moved_batch_typed(typed, Some("live_card_zone"));

                // Scan and queue legacy triggers for both players
                Self::trigger_auto_abilities_for_player(game_state, &p1_id);
                Self::trigger_auto_abilities_for_player(game_state, &p2_id);
            }

            game_state.process_pending_auto_abilities(&p1_id);
            game_state.process_pending_auto_abilities(&p2_id);
        }
    }

    /// Check if a card has a success zone replacement ability (常時 + conditional_alternative).
    /// Returns the group names from the effect if found.
    pub(crate) fn get_success_replacement_info(
        game_state: &GameState,
        card_id: i16,
    ) -> Option<Vec<String>> {
        let card = game_state.card_database.get_card(card_id)?;
        for ar in &card.abilities {
            // Borrow, don't own — read-only trigger/effect/condition checks.
            let ability_owned;
            let ability = crate::resolve_ability!(ar, ability_owned);
            let is_constant = ability.has_trigger(crate::triggers::TriggerKind::Constant);
            if !is_constant {
                continue;
            }
            let effect = match &ability.effect {
                Some(e) => e,
                None => continue,
            };
            if effect.action != crate::ability::enums::ActionType::ConditionalAlternative {
                continue;
            }
            let cond_matches = effect.condition.as_ref().is_some_and(|c| {
                c.get_location()
                    .is_some_and(|loc| ZoneId::from_str(loc) == Some(ZoneId::SuccessLiveZone))
            });
            if !cond_matches {
                continue;
            }
            let alt_binding = effect.filter().alternative_effect.as_deref();
            let alt = match alt_binding.as_ref() {
                Some(a) => a,
                None => continue,
            };
            if alt.action != crate::ability::enums::ActionType::MoveCards {
                continue;
            }
            let alt_source = alt.source.map(|z| z.as_str()).unwrap_or("");
            if ZoneId::from_str(alt_source) != Some(ZoneId::Discard) && alt_source != "discard" {
                continue;
            }
            let group_names = effect.filter().group_names.as_deref().cloned().unwrap_or_default();
            if group_names.is_empty() {
                let alt_groups = alt.filter().group_names.as_deref().cloned().unwrap_or_default();
                if !alt_groups.is_empty() {
                    return Some(alt_groups);
                }
                return Some(group_names);
            }
            return Some(group_names);
        }
        None
    }

    /// Try to create a success zone replacement choice for a player's card.
    /// Returns true if a choice was created (caller should return early).
    fn try_create_success_replacement_choice(
        game_state: &mut GameState,
        card_id: i16,
        player_id: &str,
    ) -> bool {
        let group_names = match Self::get_success_replacement_info(game_state, card_id) {
            Some(gn) => gn,
            None => return false,
        };
        let player = if player_id == game_state.player1.id {
            &game_state.player1
        } else {
            &game_state.player2
        };
        let has_valid_targets = player.waitroom.cards.iter().any(|&cid| {
            game_state.card_database.get_card(cid).is_some_and(|c| {
                c.is_live()
                    && group_names.iter().any(|gn| {
                        crate::ability::util::card_matches_group_str(
                            &game_state.card_database,
                            cid,
                            Some(gn),
                        )
                    })
                    // Same rule as the live-check picker: a card that cannot be
                    // placed in the success zone (printed 常時 cannot_place, or
                    // the turn-long 逃走迷走メビウスループ prohibition) must not
                    // be offered by the replacement prompt either. Its twin in
                    // `ability/effects/move/placement.rs`
                    // (`maybe_prompt_success_replacement`) already filtered here;
                    // this copy did not, so the same effect was enforced on the
                    // ability route and not on the live-victory route.
                    && game_state.can_place_card_in_zone(
                        cid,
                        ZoneId::SuccessLiveZone.to_str(),
                        player_id,
                    )
            })
        });
        if !has_valid_targets {
            return false;
        }
        let group_name = group_names.into_iter().next().unwrap_or_default();
        game_state.pending_success_replacement_return_to_hand = false;
        game_state.pending_success_replacement_card_id = Some(card_id);
        game_state.pending_success_replacement_player_id = Some(player_id.to_string());
        let description = "Choose a μ's live card from discard to place in your success zone (or skip to place the original card)".to_string();
        let choice = crate::ability::types::Choice::select_cards(
            crate::ability::enums::ZoneId::Discard.to_str(),
            1,
            description,
            true,
        )
        .description_ja(Some("控え室から成功ゾーンに置くμ'sのライブカードを選んでください（スキップで元のカードを置きます）".to_string()))
        .card_type(Some("live_card".to_string()))
        .group(Some(group_name))
        .target_player_id(Some("self".to_string()))
        .build();
        game_state.ability_queue.pause_for_choice(choice);
        if let Some(entry) = game_state.ability_queue.current_entry_mut() {
            entry.card_id = Some(card_id);
            entry.player_id = crate::core::player::PlayerId::from(player_id);
            entry.choice.player_id = Some(crate::core::player::PlayerId::from(player_id));
            if let Some(card) = game_state.card_database.get_card(card_id) {
                entry.card_no = card.card_no.clone();
            }
        }
        true
    }

    /// Handle the result of a live success zone card choice.
    /// Returns all cards moved out of `live_card_zone` (the chosen card plus
    /// the remaining cards sent to waitroom) so post-placement autos can fire.
    pub(crate) fn handle_live_success_choice(
        game_state: &mut GameState,
        selected_index: usize,
        player_id: &str,
    ) -> Result<Vec<i16>, String> {
        let is_p1 = player_id == game_state.player1.id;
        let is_p2 = player_id == game_state.player2.id;
        if !is_p1 && !is_p2 {
            return Err("Player not found for live success choice".to_string());
        }
        let zone = if is_p1 {
            &game_state.player1.live_card_zone
        } else {
            &game_state.player2.live_card_zone
        };
        if selected_index >= zone.cards.len() {
            return Err("Invalid card index for live success choice".to_string());
        }
        let card_id = zone.cards[selected_index];
        // The choice's options are filtered by `is_live() && can_place_card_in_zone`,
        // but this answer can also arrive from a client/bot that skipped the menu.
        // Rule 4.10.1: the success live card area holds ライブカード only, and a
        // printed 常時 cannot_place restriction (PL!S-bp2-024-L, Q125) must still
        // hold here: the card goes to the waitroom, not the success zone.
        let placeable = game_state
            .card_database
            .get_card(card_id)
            .is_some_and(|c| c.is_live())
            && game_state.can_place_card_in_zone(
                card_id,
                ZoneId::SuccessLiveZone.to_str(),
                player_id,
            );
        let player = if is_p1 {
            &mut game_state.player1
        } else {
            &mut game_state.player2
        };
        player.live_card_zone.remove_at(selected_index);
        if placeable {
            player.success_live_card_zone.add_card(card_id);
        } else {
            log::debug!(
                "[LIVE_SUCCESS_CHOICE] card={} cannot be placed in success zone — waitroom",
                card_id
            );
            player.waitroom.add_card(card_id);
        }
        let remaining = player.live_card_zone.clear();
        let mut moved = Vec::with_capacity(1 + remaining.len());
        moved.push(card_id);
        moved.extend_from_slice(&remaining);
        player.waitroom.add_cards(remaining);
        log::debug!(
            "[LIVE_SUCCESS_CHOICE] player={} card={} success_count={}",
            player_id,
            card_id,
            player.success_live_card_zone.cards.len()
        );
        let success_count = player.success_live_card_zone.cards.len();
        if placeable {
            let seat = if is_p1 { 0 } else { 1 };
            game_state.emit_caused_event(
                seat,
                seat,
                crate::game_state::EventKind::PlacedInSuccess { card: card_id, seat },
            );
        }
        Self::check_victory_condition(game_state);
        // Terminal placement: the game just ended (3rd success), so the
        // determination re-entry that would sweep the other player's
        // live zone never runs (advance_phase returns early once the
        // result is decided) — and the PHP referee sweeps it at judging.
        // Do it here so the terminal state matches: remaining live-zone
        // cards of the non-choosing player go to their waitroom.
        if game_state.game_ended
            || game_state.game_result != crate::game_state::GameResult::Ongoing
        {
            let other = if is_p1 {
                &mut game_state.player2
            } else {
                &mut game_state.player1
            };
            let swept: Vec<i16> = other.live_card_zone.clear().into_iter().collect();
            if !swept.is_empty() {
                log::debug!(
                    "[LIVE_SUCCESS_CHOICE] game ended by player={} — sweeping other live zone {:?} to waitroom",
                    player_id,
                    swept
                );
                other.waitroom.add_cards(swept.iter().copied());
            }
        }
        game_state.push_structured_log(crate::types::LogEntry {
            text: format!(
                "LIVE_SUCCESS_HANDLER player={} card={} success_count={} ended={} result={:?}",
                player_id, card_id, success_count, game_state.game_ended, game_state.game_result
            ),
            turn: game_state.turn_number,
            player_label: "SYSTEM".into(),
            source_card_id: Some(card_id),
            source_card_name: None,
            category: "live_result".into(),
            metadata: None,
        });
        Ok(moved)
    }

    /// Q68/Rule: "cannot_live" discards live cards during performance.
    /// Returns the discarded card ids for `moved_live_card_ids`.
    pub(crate) fn discard_live_on_cannot_live(player: &mut crate::player::Player) -> Vec<i16> {
        let taken = player.live_card_zone.clear();
        player.waitroom.add_cards(taken.iter().copied());
        taken.iter().copied().collect()
    }

    /// A1+A2: member heart+blade layering via stats_pipeline (single source
    /// of truth). One entry per occupied stage slot.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn build_member_contributions(
        player: &crate::player::Player,
        card_db: &CardDatabase,
        blade_modifiers: &HashMap<i16, ModifierEntry>,
        heart_override: &HashMap<i16, (HeartColor, u8)>,
        heart_modifiers: &HashMap<i16, HashMap<HeartColor, ModifierEntry>>,
        heart_color_multiplier: &HashMap<i16, HeartColor>,
        heart_copy: &HashMap<i16, i16>,
        orientation_modifiers: &HashMap<i16, crate::core::game_modifiers::CardOrientation>,
    ) -> Vec<MemberContribution> {
        // Pre-size to the occupancy, not to the slot count. A blank slot
        // (`-1`) pushes nothing, so `with_capacity(3)` would pay an allocation
        // for an empty stage (measured net-worse before); counting the occupied
        // slots first keeps `Vec::new()`'s zero-allocation empty case and turns
        // the 1-2 `grow_one` doubles on a full stage into a single exact alloc.
        let occupied = player.stage.stage.iter().filter(|&&cid| cid != -1).count();
        let mut member_contributions = Vec::with_capacity(occupied);
        for i in 0..3 {
            let cid = player.stage.stage[i];
            if cid == -1 {
                continue;
            }
            let card_opt = card_db.get_card(cid);
            let mut draw_icons = 0u8;
            if let Some(card) = card_opt.as_ref() {
                if let Some(ref sh) = card.special_heart {
                    for (color, count) in &sh.hearts {
                        if *color == HeartColor::Draw {
                            draw_icons += count;
                        }
                    }
                }
            }
            // heart pipeline: base vs bonus via stats_pipeline
            let (base_h, bonus_h) = crate::core::stats_pipeline::member_heart_detail(
                card_db,
                cid,
                heart_override,
                heart_copy,
                heart_color_multiplier,
                heart_modifiers,
            );
            // blade pipeline: effective blade parts
            let printed_blade = card_opt.map(|c| c.blade).unwrap_or(0);
            let entry = blade_modifiers.get(&cid).copied().unwrap_or_default();
            let (base_blades, bonus_blades) =
                crate::core::stats_pipeline::effective_blade_parts(&entry, printed_blade);

            let is_wait = orientation_modifiers
                .get(&cid)
                .map(|o| *o == crate::core::game_modifiers::CardOrientation::Wait)
                .unwrap_or(false);

            member_contributions.push(MemberContribution {
                source_id: cid,
                slot: u8::try_from(i).unwrap(),
                base_hearts: base_h,
                bonus_hearts: bonus_h,
                base_blades,
                bonus_blades,
                base_notes: 0,
                bonus_notes: 0,
                draw_icons,
                ability_heart_bonuses: Vec::new(),
                ability_blade_bonuses: Vec::new(),
                // `Card::card_no` is ALREADY an `ArcStr`, so clone the handle
                // instead of rebuilding it from the borrowed `&str`: `from(&str)`
                // allocates a fresh `Arc<str>` (and copies the number) on every
                // member of every performance. The clone is a refcount bump.
                card_no: card_opt
                    .map(|c| c.card_no.clone())
                    .unwrap_or_default(),
                is_wait,
                transform_delta: [0u8; 8],
            });
            log::debug!(
                "[MEMBER_CONTRIB] cid={} slot={} base_hearts={:?} bonus_hearts={:?} base_blades={} bonus_blades={}",
                cid, i, base_h, bonus_h, base_blades, bonus_blades
            );
        }
        member_contributions
    }

    /// Q32/Rule 8.3.6: empty live zone means no yell and no live card
    /// processing — but member contributions and stage hearts still apply.
    pub(crate) fn empty_live_performance(
        member_contributions: Vec<MemberContribution>,
    ) -> LivePerformanceData {
        let mut total_hearts_arr = EMPTY_H8;
        for mc in &member_contributions {
            for (c, (&base, &bonus)) in mc
                .base_hearts
                .iter()
                .zip(mc.bonus_hearts.iter())
                .enumerate()
            {
                total_hearts_arr[c] += base + bonus;
            }
        }
        let total_blade: u8 = member_contributions
            .iter()
            .filter(|m| !m.is_wait)
            .map(|m| m.base_blades + m.bonus_blades)
            .sum();
        LivePerformanceData {
            yell_count: total_blade,
            note_icons: 0,
            revealed_ids: Vec::new(),
            refreshed_ids: Vec::new(),
            member_contributions,
            yell_cards: Vec::new(),
            total_hearts: total_hearts_arr,
            allocations: Vec::new(),
            heart_sources: Vec::new(),
            blade_sources: Vec::new(),
            draw_effects_occurred: false,
            live_card_ids: vec![],
            moved_live_card_ids: Vec::new(),
        }
    }

}
