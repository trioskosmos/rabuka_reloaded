//! Target resolution for `execute_gain_resource`.
//!
//! Split out of `resource/mod.rs` as a cohesive phase: everything here turns
//! one `GainResourceRequest` into the blade/heart recipient lists that
//! `execute_gain_resource` then applies.

use super::*;
use crate::ability::effects::target::{position_limited_targets, same_name_targets};

impl AbilityResolver {
    /// Resolve which stage members receive the resource and in what amount.
    /// Extracted verbatim from `execute_gain_resource` — see the audit doc
    /// (docs/CODE_AUDIT_2026-08-23.md, C1).
    /// E6 extraction: the baton-touch arriver snapshot for gain targets.
    /// When the activating member was the REPLACED one (condition location
    /// discard/waitroom), the printed target is the ARRIVING member only.
    fn baton_arriver_for(
        effect: &AbilityEffect,
        gs: &GameState,
    ) -> SmallVec<[i16; 8]> {
        // 「このターンにバトンタッチして登場した…」 rides on
        // `baton_touch_trigger`, not on a condition: every member that arrived
        // by baton touch this turn is a candidate (turn-scoped, cleared at the
        // rollover). The field used to be decoded and dropped - Bouken's heart
        // option then targeted an arbitrary Aqours member.
        if effect.filter().baton_touch_trigger.unwrap_or(false) {
            return gs
                .baton_touch_arrivals
                .iter()
                .map(|(arr, _)| *arr)
                .collect();
        }
        match effect.condition.as_deref() {
            Some(cond) if cond.get_movement() == Some("baton_touch") => {
                let loc = cond
                    .get_location()
                    .or_else(|| cond.get_trigger_event().and_then(|t| t.location.as_deref()))
                    .unwrap_or("");
                let self_replaced =
                    matches!(ZoneId::from_str(loc), Some(ZoneId::Discard | ZoneId::Waitroom));
                let arriving = gs.baton_touch_arriving_card_id;
                log::debug!(
                    "[BATON_ARRIVER] loc={} self_replaced={} arriving={:?}",
                    loc,
                    self_replaced,
                    arriving
                );
                let mut only: SmallVec<[i16; 8]> = SmallVec::new();
                if self_replaced {
                    if let Some(id) = arriving {
                        only.push(id);
                    }
                }
                only
            }
            _ => SmallVec::new(),
        }
    }

    /// E6 extraction: stage members eligible under a CURRENT-blade filter
    /// (snapshot before the mutable player borrow; `matches` only handles
    /// printed/original blade values).
    fn current_blade_eligible_snapshot(
        gs: &GameState,
        target: &str,
        filter: &crate::ability::util::CardFilter<'_>,
    ) -> SmallVec<[i16; 8]> {
        if filter.has_current_blade_filter() {
            let stage_ids: Vec<i16> = {
                let Some(p) = gs.try_resolve_target_player(target) else {
                    return SmallVec::new();
                };
                util::zone_cards(p, ZoneId::Stage.to_str()).to_vec()
            };
            util::filter_current_blade(
                stage_ids,
                gs,
                filter.current_blade_limit,
                filter.current_blade_operator,
            )
            .into()
        } else {
            SmallVec::new()
        }
    }

    /// E6 extraction: a raw selection stops being a valid RECIPIENT set once
    /// an earlier step MOVED those cards out of every grantable zone.
    fn selection_targets_still_valid(
        gs: &GameState,
        target: &str,
        selected_for_current: &[i16],
        moved_cards: &[i16],
    ) -> bool {
        let Some(player) = gs.try_resolve_target_player(target) else {
            return false;
        };
        let stage_ids: Vec<i16> = player
            .stage
            .stage
            .iter()
            .copied()
            .filter(|&cid| cid != -1)
            .collect();
        let still_grantable = |cid: i16| {
            stage_ids.contains(&cid)
                || player.live_card_zone.cards.contains(&cid)
                || player.success_live_card_zone.cards.contains(&cid)
        };
        !selected_for_current.is_empty()
            && !selected_for_current.iter().any(|&cid| {
                moved_cards.contains(&cid) && !still_grantable(cid)
            })
    }

    /// E6 extraction: blade recipient resolution for gain_resource.
    /// `all_candidates` is consumed (one arm truncates/moves it).
    fn resolve_blade_targets(
        &self,
        effect: &AbilityEffect,
        tc: Option<u8>,
        selected_for_current: &[i16],
        selection_is_count_source: bool,
        selection_targets_are_valid_recipients: bool,
        mut all_candidates: SmallVec<[i16; 8]>,
    ) -> SmallVec<[i16; 8]> {
        if effect.filter().target_from_selection.unwrap_or(false) {
            selected_for_current.iter().copied().collect()
        } else if let Some(tgt_count) = tc {
            // This effect's own target choice just collected its
            // recipients (per-unit saved effects keep target_count):
            // the after-save suffix IS the recipient set, never
            // the preceding discard selection.
            let after_save =
                selected_after_save(selected_for_current, self.selection.count_at_save);
            if self.selection.count_at_save.is_some()
                && !after_save.is_empty()
                && selection_targets_are_valid_recipients
            {
                after_save
                    .iter()
                    .take(tgt_count as usize)
                    .copied()
                    .collect()
            } else if !selected_for_current.is_empty() && all_candidates.is_empty() {
                // Pure-selection shapes with no filter-matched candidates:
                // inherit the preceding step's selection.
                selected_for_current
                    .iter()
                    .take(tgt_count as usize)
                    .copied()
                    .collect()
            } else {
                // The effect's own filter (card_type/group/location)
                // describes fresh targets — a preceding step's selection
                // must NOT leak into them (「そうした場合」 chains where
                // step 1's choice would otherwise hijack step 2).
                all_candidates.truncate(tgt_count as usize);
                all_candidates
            }
        } else if !selected_for_current.is_empty()
            && effect.filter().distinct.as_deref().copied().is_none()
            && !selection_is_count_source
            && selection_targets_are_valid_recipients
        {
            // Same reasoning as `use_raw` above: when the selection only supplies
            // the COUNT, the recipients are resolved from the effect's own
            // position/group filters (PL!S-cl1-010-CL).
            selected_for_current.iter().copied().collect()
        } else {
            all_candidates
        }
    }

    /// E6 extraction: heart-target finishing filters (position limit,
    /// energy-under membership, current-blade eligibility, heart-colour
    /// possession), applied in the original order.
    fn finish_heart_targets(
        player: &crate::player::Player,
        effect: &AbilityEffect,
        card_db: &crate::card::CardDatabase,
        per_unit_type_str: Option<&str>,
        effect_position: Option<&str>,
        current_blade_eligible: &[i16],
        has_current_blade_filter: bool,
        mut heart_targets: Vec<i16>,
    ) -> Vec<i16> {
        heart_targets =
            position_limited_targets(player, effect_position, &heart_targets).to_vec();
        // 「エネルギーカードが下にある…メンバー1人につき、選んだハートを1つ得る」
        // (PL!N-bp8-007-P): recipients are the SAME members the printed unit
        // counts.
        if matches!(
            per_unit_type_str,
            Some("member_with_energy_under") | Some("energy_under_member")
        ) {
            heart_targets.retain(|cid| {
                player
                    .stage
                    .stage
                    .iter()
                    .position(|&id| id == *cid)
                    .is_some_and(|slot| {
                        player.stage.under_cards.get(slot).is_some_and(|under| {
                            under
                                .iter()
                                .any(|&u| card_db.get_card(u).is_some_and(|c| c.is_energy()))
                        })
                    })
            });
            log::debug!("[HEART_TARGET] energy-under recipients={:?}", heart_targets);
        }
        // "ブレードをNつ以上持つ" (no 元々) — heart targets resolved via a
        // SEPARATE matching_ids_filtered call get the same post-filter.
        if has_current_blade_filter {
            heart_targets.retain(|cid| current_blade_eligible.contains(cid));
        }
        // Heart-colour possession filter when the effect specifies it.
        if effect.filter().filter_targets_by_heart_colors.unwrap_or(false)
            && !effect.filter().heart_colors.as_slice().is_empty()
        {
            heart_targets.retain(|&id| {
                if effect.filter().require_all_heart_colors.unwrap_or(false) {
                    util::card_matches_all_heart_colors(card_db, id, effect.filter().heart_colors.as_slice())
                } else {
                    util::card_matches_heart_colors(card_db, id, effect.filter().heart_colors.as_slice())
                }
            });
        }
        heart_targets
    }

    /// E6 extraction: the `use_raw` shortcut predicate — the selection IS
    /// the target set. The long-form rationale lives at the call site in
    /// `resolve_gain_resource_targets`.
    fn use_raw_selection(
        effect: &AbilityEffect,
        all_selected: &[i16],
        has_selection_filter: bool,
        selection_is_count_source: bool,
        selection_targets_are_valid_recipients: bool,
    ) -> bool {
        !all_selected.is_empty()
            && !has_selection_filter
            && effect.filter().distinct.as_deref().copied().is_none()
            && !selection_is_count_source
            && selection_targets_are_valid_recipients
    }

    /// E6 extraction: candidate finishing shared by blade/heart resolution —
    /// current-blade eligibility, baton-arriver override, position limit,
    /// timing-condition retain, and same-name filter, in the original order.
    #[allow(clippy::too_many_arguments)]
    fn finish_gain_candidates(
        &self,
        player: &crate::player::Player,
        effect: &AbilityEffect,
        card_db: &crate::card::CardDatabase,
        filter: &util::CardFilter<'_>,
        current_blade_eligible: &[i16],
        baton_arriver: SmallVec<[i16; 8]>,
        effect_position: Option<&str>,
        appeared_ids: &HashSet<i16>,
        mut all_candidates: SmallVec<[i16; 8]>,
    ) -> SmallVec<[i16; 8]> {
        // "ブレードをNつ以上持つ" (no 元々) — restrict to the snapshot of
        // current-blade-eligible stage members computed before the borrow.
        if filter.has_current_blade_filter() {
            all_candidates.retain(|cid| current_blade_eligible.contains(cid));
        }

        if effect.filter().baton_touch_trigger.unwrap_or(false) {
            // Field-based baton filter: INTERSECT with the other filters (an
            // Aqours heart still must not land on a non-Aqours arrival), and
            // an empty arrival set correctly leaves no candidate at all.
            all_candidates.retain(|cid| baton_arriver.contains(cid));
        } else if !baton_arriver.is_empty() {
            log::debug!(
                "[BATON_ARRIVER] overriding {} stage candidate(s) with {:?}",
                all_candidates.len(),
                baton_arriver
            );
            all_candidates = baton_arriver;
        }
        // Filter by position if the effect specifies one (e.g. "center"). Read
        // once and applied to both the blade and the heart target list, so the
        // constraint cannot hold for one and be skipped for the other.
        all_candidates = position_limited_targets(player, effect_position, &all_candidates)
            .into();
        // Issue 6: Filter by timing_condition (e.g. "appeared_this_turn")
        log::debug!(
            "[APP_IDS] appeared_ids={:?} all_candidates before={:?}",
            appeared_ids,
            all_candidates
        );
        if effect.filter().timing_condition.as_deref().is_some() {
            all_candidates.retain(|cid| appeared_ids.contains(cid));
            log::debug!("[APP_IDS] all_candidates after={:?}", all_candidates);
        }
        // same_name: filter candidates to only members whose name matches
        // the card(s) moved as cost (self.moved_cards).
        if effect.filter().same_name.unwrap_or(false) {
            log::debug!(
                "[SAME_NAME] before={} candidates={}",
                self.selection.moved_cards.len(),
                all_candidates.len()
            );
            all_candidates = same_name_targets(&card_db, &self.selection.moved_cards, &all_candidates).into();
            log::debug!("[SAME_NAME] after={}", all_candidates.len());
        }
        all_candidates
    }

    /// E6 extraction: the heart-target resolution chain of
    /// `resolve_gain_resource_targets` (under-move hosts / selection
    /// shortcuts / matching-ids fallback), followed by the shared
    /// `finish_heart_targets` finishing filters.
    #[allow(clippy::too_many_arguments)]
    fn resolve_heart_targets(
        &self,
        player: &crate::player::Player,
        effect: &AbilityEffect,
        card_db: &crate::card::CardDatabase,
        filter: &util::CardFilter<'_>,
        kind: ResourceKind,
        use_raw: bool,
        selection_is_count_source: bool,
        selection_targets_are_valid_recipients: bool,
        selected_for_current: &[i16],
        all_selected: &[i16],
        activating_card_id: Option<i16>,
        under_move_hosts: &[i16],
        is_self_target: bool,
        is_all: bool,
        tc: Option<u8>,
        dn: Option<crate::card::DistinctType>,
        exclude: Option<&[i16]>,
        appeared_ids: &HashSet<i16>,
        per_unit_type_str: Option<&str>,
        effect_position: Option<&str>,
        current_blade_eligible: &[i16],
        has_current_blade_filter: bool,
        baton_arriver: &[i16],
    ) -> Vec<i16> {
        let heart_targets: Vec<i16> = if !under_move_hosts.is_empty() {
            under_move_hosts.to_vec()
        } else if effect.filter().target_from_selection.unwrap_or(false) {
            // Explicitly target only the cards selected by the preceding
            // sequential action (e.g. a change_state that activated a member).
            log::debug!(
                "[TARGET_FROM_SEL] heart: selected_cards={:?} selected_for_current={:?} all_selected={:?}",
                self.selection.cards, selected_for_current, all_selected
            );
            selected_for_current.to_vec()
        } else if use_raw && !selected_for_current.is_empty() && effect.filter().distinct.as_deref().copied().is_none() {
            if effect.filter().multiple_targets.unwrap_or(false) {
                let mut targets = selected_for_current.to_vec();
                if let Some(aid) = activating_card_id {
                    if !targets.contains(&aid) {
                        targets.push(aid);
                    }
                }
                targets
            } else {
                selected_for_current.to_vec()
            }
        } else if use_raw {
            all_selected.to_vec()
        } else if kind == ResourceKind::Heart {
            let mut h = if !selection_is_count_source
                && !selected_for_current.is_empty()
                && effect.filter().distinct.as_deref().copied().is_none()
                && selection_targets_are_valid_recipients
            {
                selected_for_current.to_vec()
            } else if !selected_for_current.is_empty()
                && effect.filter().target_count.is_none()
                && effect.filter().distinct.as_deref().copied().is_some()
            {
                // Saved action from distinct choice: target only the
                // NEWLY selected cards (after the pre-choice save point).
                selected_after_save(selected_for_current, self.selection.count_at_save)
            } else if effect.filter().card_type.as_ref().is_none()
                && effect.filter().group_names.as_deref().is_none()
                && effect.filter().characters.as_deref().is_none()
                && effect.filter().target_count.is_none()
                && effect.filter().distinct.as_deref().copied().is_none()
                && !is_all
            {
                // No targeting info: default to activating card only.
                // Prevents heart from leaking to all stage members when
                // no card_type/group/characters/target_count filter is set.
                activating_card_id.map_or(vec![], |id| vec![id])
            } else {
                util::matching_ids_filtered(
                    util::zone_cards(player, ZoneId::Stage.to_str()),
                    &card_db,
                    &filter,
                    true,
                    if is_self_target { None } else { tc },
                    dn,
                    exclude,
                )
                .to_vec()
            };
            if effect.filter().timing_condition.as_deref().is_some() {
                h.retain(|cid| appeared_ids.contains(cid));
            }
            // same_name: filter heart_targets to same-name members
            if effect.filter().same_name.unwrap_or(false) {
                h = same_name_targets(&card_db, &self.selection.moved_cards, &h);
            }
            h
        } else {
            vec![]
        };
        let mut heart_targets = heart_targets;
        if effect.filter().baton_touch_trigger.unwrap_or(false) {
            // Same field-based baton filter as the blade candidates: the heart
            // goes to a member that ARRIVED by baton touch this turn.
            heart_targets.retain(|cid| baton_arriver.contains(cid));
        }
        Self::finish_heart_targets(
            player,
            effect,
            &card_db,
            per_unit_type_str,
            effect_position,
            current_blade_eligible,
            has_current_blade_filter,
            heart_targets,
        )
    }

    /// E6 extraction: gain-resolution preparation — filter construction
    /// (with the caller's exclude-name list), the multiplier count, and the
    /// pre-borrow snapshots (current-blade eligibility, under-move hosts,
    /// selection-recipient validity). Returns
    /// (filter, final_count, current_blade_eligible, under_move_hosts,
    /// selection_targets_are_valid_recipients).
    fn prepare_gain_resolution<'x>(
        &mut self,
        gs: &mut GameState,
        effect: &'x AbilityEffect,
        req: &GainResourceRequest<'_>,
        exclude_names: &'x Vec<String>,
    ) -> (
        util::CardFilter<'x>,
        u8,
        SmallVec<[i16; 8]>,
        SmallVec<[i16; 4]>,
        bool,
    ) {
        let mut filter = effect.filter_subset();
        filter.exclude_self = req.exclude_self_id;
        // Resolved by the shared helper so `exclude_by_name_source` values this
        // path does not special-case ("activating_card", from
        // 「このメンバーと名前の異なる」) are still honoured rather than dropped.
        if !exclude_names.is_empty() {
            filter.exclude_names = Some(exclude_names);
        }

        let final_count = self.calculate_gain_multiplier(
            gs,
            effect,
            &GainMultiplierRequest {
                per_unit: req.per_unit,
                base_count: req.count,
                per_unit_type_str: req.per_unit_type_str,
                target: req.target,
                recently_moved: req.recently_moved,
                entry_snapshot: req.entry_snapshot,
                last_energy: req.last_energy,
                last_discard_count: req.last_discard_count,
                this_ability_moved: req.this_ability_moved,
                orientation_modifiers: req.orientation_modifiers,
                filter: &filter,
            },
        );

        // "ブレードをNつ以上持つ" (no 元々) — CURRENT blade total filter
        // (base or set + modifiers). Snapshot the eligible stage members
        // BEFORE the mutable `player` borrow (matches() only handles
        // printed/original blade values).
        let current_blade_eligible: SmallVec<[i16; 8]> =
            Self::current_blade_eligible_snapshot(gs, req.target, &filter);

        // 「そうした場合、そのメンバーは…」 (e.g. PL!N-bp3-025-L Awakening
        // Promise): a per-unit gain that follows an under_member→energy_deck
        // move targets THE HOST MEMBER(S) of the moved energy — never the
        // whole stage card_type-filter match set. Snapshot before the mutable
        // `player` borrow below.
        let under_move_hosts: SmallVec<[i16; 4]> = if req.kind == ResourceKind::Heart
            && req.per_unit
            && req.per_unit_type_str == Some("energy_deck")
        {
            gs.mods.last_under_move_host_ids.clone()
        } else {
            SmallVec::new()
        };
        if !under_move_hosts.is_empty() {
            log::debug!(
                "[UNDER_MOVE_HOSTS] targeting members {:?} for per-unit heart gain",
                under_move_hosts
            );
        }

        // A raw selection stops being a valid RECIPIENT set once an earlier
        // step has actually MOVED those cards out of every grantable zone.
        // That happened in PL!N-bp8-004-P 朝香果林: the revealed member was
        // topdecked, yet the following bare 「そのハートを1つ得る」 still
        // handed the heart to that deck card instead of the activating member.
        // A plain select (三船栞子's live-card pick) removes its card into
        // selection limbo but never records it in `moved_cards`, so it stays
        // a legitimate recipient here.
        let selection_targets_are_valid_recipients = Self::selection_targets_still_valid(
            gs,
            req.target,
            req.selected_for_current,
            &self.selection.moved_cards,
        );
        log::debug!(
            "[SELECTION_TARGETS] selected={:?} valid_recipients={}",
            req.selected_for_current,
            selection_targets_are_valid_recipients
        );

        (
            filter,
            final_count,
            current_blade_eligible,
            under_move_hosts,
            selection_targets_are_valid_recipients,
        )
    }

    pub(super) fn resolve_gain_resource_targets(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
        req: &GainResourceRequest<'_>,
    ) -> GainTargets {
        // Unpacked by value so the body below reads exactly as it did when
        // these were 26 positional parameters. The struct is the documentation.
        let GainResourceRequest {
            kind,
            resource,
            per_unit_type_str,
            target,
            is_all,
            is_self_target,
            card_type_filter,
            group_filter,
            activating_card_id,
            all_selected,
            selected_for_current,
            appeared_ids,
            preceding_moved,
            single_fixed_heart,
            // Read inside prepare_gain_resolution via `req` itself.
            count: _,
            per_unit: _,
            this_ability_moved: _,
            exclude_self_id: _,
            last_energy: _,
            last_discard_count: _,
            recently_moved: _,
            entry_snapshot: _,
            orientation_modifiers: _,
        } = req.clone();
        let card_db = self.card_db();
        // 「そのバトンタッチで登場したメンバーは…を得る」 (PL!-PR-025-PR, PL!S-PR-047-PR,
        // PL!HS-PR-040-PR): the activating member is the REPLACED one — her condition
        // carries trigger_event.location=discard — so the printed target is the member
        // that ARRIVED in that baton touch, never every member standing on stage.
        let baton_arriver: SmallVec<[i16; 8]> = Self::baton_arriver_for(effect, gs);
        // Resolved by the shared helper so `exclude_by_name_source` values this
        // path does not special-case ("activating_card", from
        // 「このメンバーと名前の異なる」) are still honoured rather than dropped.
        let exclude_names: Vec<String> = util::resolve_excluded_names_with_selection(
            gs,
            effect,
            preceding_moved.as_deref().unwrap_or(&[]),
            &selected_for_current,
        );
        let (
            filter,
            final_count,
            current_blade_eligible,
            under_move_hosts,
            selection_targets_are_valid_recipients,
        ) = self.prepare_gain_resolution(gs, effect, req, &exclude_names);

        let Some(player) = gs.try_resolve_target_player_mut(target) else {
            return GainTargets {
                blade_targets: SmallVec::new(),
                heart_targets: Vec::new(),
                heart_color_str: single_fixed_heart
                    .clone()
                    .or_else(|| effect.filter().heart_color.as_deref().map(|s| s.to_string()))
                    .or_else(|| effect.filter().heart_colors.as_slice().first().map(|s| s.to_string())),
                final_count,
            };
        };

        let has_selection_filter =
            effect.filter().target_count.is_some() || effect.filter().distinct.as_deref().copied().is_some();
        // When a distinct choice was saved (target_count cleared), exclude
        // only cards selected BEFORE the choice, not the card selected BY it.
        let saved_exclude: Option<SmallVec<[i16; 8]>> = if effect.filter().target_count.is_none()
            && effect.filter().distinct.as_deref().copied().is_some()
            && !all_selected.is_empty()
        {
            let before = selected_before_save(all_selected, self.selection.count_at_save);
            (!before.is_empty()).then(|| before.into())
        } else {
            None
        };
        let exclude: Option<&[i16]> = if let Some(ref saved) = saved_exclude {
            Some(saved.as_slice())
        } else if has_selection_filter && !all_selected.is_empty() {
            Some(all_selected)
        } else {
            None
        };
        let tc = effect.filter().target_count;
        let dn = effect.filter().distinct.as_deref().copied();

        let has_characters = effect.filter().characters.as_deref().is_some_and(|c| !c.is_empty());
        let has_blade_filter =
            card_type_filter.is_some() || group_filter.is_some() || has_characters;
        // When has_selection_filter is set (target_count/distinct), don't blindly
        // use all_selected — apply the filter with exclusion to find the right targets.
        // Only use all_selected directly for pure sequential select→gain_resource.
        // When distinct is set, the saved action must filter by exclude to
        // prevent cards selected in previous steps from also getting the resource.
        // `use_raw` is the "select X, then give X the resource" shortcut: the
        // selection IS the target set. It must not apply when the selection is only
        // the COUNT source — PL!S-cl1-010-CL selects LIVE cards from the 控え室 (to
        // count 「1枚につき」) and grants to the 『Aqours』 member at CENTRE, so
        // taking the selection as targets handed the blades to the moved live.
        //
        // 「これにより…置いたカードN枚につき」 ALWAYS makes the selection the count
        // source and never the recipient: the cards are in a different zone by the
        // time the grant resolves. The `position` qualifier this used to carry was
        // too narrow — PL!S-cl1-013-CL (「自分のステージにいる『Aqours』のメンバー
        // 1人は…」) names no area, so the predicate was false, `use_raw`/the heart
        // selection branch took the 6 moved 控え室 members as recipients and the
        // hearts landed on cards in the wrong zone. Same defect on
        // PL!S-bp7-007-P and LL-bp6-001-R＋. A selection-backed grant with no
        // per-unit count source keeps the shortcut (its own position-scoped cards
        // are the targets, e.g. the Syncrise constant-blade card).
        let selection_is_count_source =
            effect.filter().per_unit_source.as_deref() == Some("previous_moved_cards");
        let use_raw = Self::use_raw_selection(
            effect,
            all_selected,
            has_selection_filter,
            selection_is_count_source,
            selection_targets_are_valid_recipients,
        );
        let mut all_candidates: SmallVec<[i16; 8]> = if use_raw {
            all_selected.iter().copied().collect()
        } else if has_blade_filter || is_all {
            util::matching_ids_filtered(
                util::zone_cards(player, ZoneId::Stage.to_str()),
                &card_db,
                &filter,
                true,
                None, // don't truncate yet — we may need a player choice
                if kind == ResourceKind::Blade { dn } else { None },
                exclude,
            )
            .into()
        } else {
            SmallVec::new()
        };

        // Filter by position if the effect specifies one (e.g. "center"). Read
        // once and applied to both the blade and the heart target list, so the
        // constraint cannot hold for one and be skipped for the other.
        let effect_position: Option<String> =
            effect.filter().position.as_deref().and_then(|p| p.get_position().map(str::to_string));
        all_candidates = self.finish_gain_candidates(
            player,
            effect,
            &card_db,
            &filter,
            &current_blade_eligible,
            baton_arriver.clone(),
            effect_position.as_deref(),
            appeared_ids,
            all_candidates,
        );
        // If target_count is set and more candidates than needed,
        // create a choice for the player (unless already selected via previous choice).
        log::debug!("[GAIN_RESOURCE] res={} is_all={} has_filter={} tc={:?} dn={:?} all_cand={} selected={}",
            resource, is_all, has_blade_filter, tc, dn, all_candidates.len(), self.selection.cards.len());
        log::debug!(
            "[GAIN_RESOURCE] blade_targets computation starts ({} candidates)",
            all_candidates.len()
        );
        let blade_targets: SmallVec<[i16; 8]> = self.resolve_blade_targets(
            effect,
            tc,
            &selected_for_current,
            selection_is_count_source,
            selection_targets_are_valid_recipients,
            all_candidates,
        );

        let heart_color_inner = single_fixed_heart
            .clone()
            .or_else(|| effect.filter().heart_color.as_deref().map(|s| s.to_string()))
            .or_else(|| effect.filter().heart_colors.as_slice().first().map(|s| s.to_string()));
        let heart_targets = self.resolve_heart_targets(
            player,
            effect,
            &card_db,
            &filter,
            kind,
            use_raw,
            selection_is_count_source,
            selection_targets_are_valid_recipients,
            selected_for_current,
            all_selected,
            activating_card_id,
            &under_move_hosts,
            is_self_target,
            is_all,
            tc,
            dn,
            exclude,
            appeared_ids,
            per_unit_type_str,
            effect_position.as_deref(),
            &current_blade_eligible,
            filter.has_current_blade_filter(),
            &baton_arriver,
        );

        GainTargets {
            blade_targets,
            heart_targets,
            heart_color_str: heart_color_inner,
            final_count,
        }
    }
}
