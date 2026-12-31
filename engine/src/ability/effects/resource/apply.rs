//! Canonical `execute_gain_resource` orchestration and resource application.
//!
//! Split out of `resource/mod.rs`: this phase turns the target lists from
//! `targets.rs` into actual blade/heart grants plus logging and effect-data
//! return. Printed special cases live in `special_cases.rs`.

use super::*;

impl AbilityResolver {
    pub fn execute_gain_resource(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        if crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed) {
            log::debug!("[GR_ENTER] resource={:?} count={:?} target_count={:?} source={:?} card_type={:?} target={:?} exclude_self={:?} target_from_sel={:?}",
                effect.filter().resource.as_deref(), effect.count, effect.filter().target_count, effect.source.map(|z| z.as_str()), effect.filter().card_type.as_ref(), effect.target.as_deref(), effect.filter().exclude_self, effect.filter().target_from_selection);
        }
        // heart_colors_from_selected_card: gain 1 heart of each color
        // that the previously-selected card in the sequential has (base_heart).
        if effect.filter().resource.as_deref() == Some("heart")
            && effect.filter().heart_colors_from_selected_card
                .unwrap_or(false)
        {
            return self.gain_heart_colors_from_selected_card(gs, effect);
        }

        if effect.filter().resource.as_deref() == Some("heart")
            && effect.filter().heart_type.as_deref() == Some("all")
        {
            return self.gain_heart_all_type(gs, effect);
        }

        if self.handle_distinct_discarded_heart_colors(gs, effect)? {
            return Ok(());
        }
        let resource = effect.filter().resource.as_deref().unwrap_or("");
        // Normalize once — card data spells resources in EN or JA; ad-hoc
        // string matching scattered through this function is how the two
        // spellings drift apart.
        let kind = ResourceKind::from_str(&resource);
        let count = effect.filter().resource_icon_count
            .unwrap_or(effect.count_or(1));
        let target = effect.target_name();
        let duration = effect.filter().duration.as_deref();
        let is_temporary = util::is_temporary_duration(duration);
        let card_type_filter = effect.filter().card_type.as_ref().map(|s| s.as_card_str());
        let group_filter = effect.group_name();
        let per_unit_type_str = effect.filter().per_unit_type.as_deref();
        let heart_selection = effect.filter().heart_selection.unwrap_or(false);
        let per_unit = effect.filter().per_unit.unwrap_or(false);
        let sign_binding = effect.filter().sign.as_deref();
        let sign = sign_binding;
        let activating_card_id = gs.activating_card;
        let card_db = self.card_db();
        let is_self_target = effect.is_self_target();
        let last_discard_count = gs.mods.last_cost_discard_count;
        let is_all = Self::gain_is_all_targets(effect, is_self_target);

        if resource == "surplus_heart" {
            return self.execute_gain_surplus_heart(
                gs,
                effect,
                &target,
                is_temporary,
                duration,
                sign,
                is_all,
            );
        }

        // If a preceding select action already set the heart color in
        // conditional_choice, use it directly — skip any heart_colors prompt.
        // This handles both per_unit and non-per_unit gain_resource that
        // follow a select in a sequential effect.
        let single_fixed_heart = match self.resolve_single_fixed_heart(
            gs, effect, resource, count, per_unit, kind, heart_selection,
        )? {
            Some(fixed) => fixed,
            None => return Ok(()),
        };

        let (all_selected, selected_for_current) =
            self.selected_for_current(effect, &card_db);

        let (recently_moved, entry_snapshot, this_ability_moved, preceding_moved) =
            self.moved_pools(gs);

        let exclude_self_id = if effect.filter().exclude_self.unwrap_or(false) {
            gs.activating_card
        } else {
            None
        };

        let activating_is_member = activating_card_id
            .and_then(|cid| card_db.get_card(cid))
            .map_or(false, |c| c.is_member());
        let choice_created = self.try_create_target_selection_choice(
            gs,
            effect,
            kind,
            &resource,
            count,
            &target,
            is_self_target,
            activating_is_member,
            per_unit,
            exclude_self_id,
            &preceding_moved,
            all_selected.as_slice(),
            &selected_for_current,
        )?;
        if choice_created {
            return Ok(());
        }

        let orientation_modifiers = gs.mods.orientation_modifiers.clone();
        let last_energy = gs.mods.last_cost_energy_count;
        // Fail-closed: refuse here so an unresolvable target cannot reach
        // resolve_gain_resource_targets' empty-target fallback grants
        // (apply_blade_resource / apply_heart_resource) in this caller.
        if gs.try_resolve_target_player(target).is_none() {
            return Err(format!(
                "unresolvable target '{target}' — refusing (wrong-player guard)"
            ));
        }
        let appeared_ids = Self::precompute_appeared_ids(gs, effect, &target);
        let GainTargets {
            blade_targets,
            mut heart_targets,
            heart_color_str,
            final_count,
        } = self.resolve_gain_resource_targets(
            gs,
            effect,
            &GainResourceRequest {
                kind,
                resource: resource,
                count,
                per_unit,
                per_unit_type_str,
                this_ability_moved: &this_ability_moved,
                target: target,
                is_all,
                is_self_target,
                card_type_filter: card_type_filter,
                group_filter: group_filter,
                activating_card_id,
                exclude_self_id,
                all_selected: &all_selected,
                selected_for_current: &selected_for_current,
                appeared_ids: &appeared_ids,
                last_energy,
                last_discard_count,
                recently_moved: &recently_moved,
                entry_snapshot: &entry_snapshot,
                preceding_moved: &preceding_moved,
                orientation_modifiers: &orientation_modifiers,
                single_fixed_heart: single_fixed_heart.clone(),
            },
        );

        self.store_gain_selected_targets(effect, kind, &blade_targets, &heart_targets);

        let mut effect_data: Option<crate::core::types::EffectData> = None;
        let is_negative = sign == Some("negative");
        let blades_to_add = if is_negative {
            -i16::from(final_count)
        } else {
            i16::from(final_count)
        };
        let heart_to_add = if is_negative {
            -i16::from(final_count)
        } else {
            i16::from(final_count)
        };
        let heart_distribution = Self::heart_distribution_for(
            effect,
            &resource,
            heart_selection,
            final_count,
            &heart_color_str,
        );

        if is_self_target {
            if let Some(result) = Self::try_apply_self_target_gain(
                gs,
                effect,
                kind,
                &target,
                activating_card_id,
                blades_to_add,
                &heart_distribution,
                is_negative,
                is_temporary,
                duration,
                &resource,
                final_count,
            ) {
                return result;
            }
        }

        let blade_targets_save = blade_targets.clone();
        if let Some(ed) = self.apply_blade_resource(
            gs,
            effect,
            kind,
            &blade_targets,
            activating_card_id,
            &all_selected,
            ResourceFlags::for_blade(is_all, is_temporary),
            final_count,
            blades_to_add,
        ) {
            effect_data = Some(ed);
        }

        self.filter_same_group_heart_targets(gs, effect, &mut heart_targets);

        if let Some(ed) = self.apply_heart_resource(
            gs,
            effect,
            kind,
            heart_targets,
            activating_card_id,
            ResourceFlags {
                self_target: is_self_target,
                all: is_all,
                temporary: is_temporary,
                negative: is_negative,
            },
            &heart_distribution,
            &heart_color_str,
            heart_to_add,
            final_count,
        ) {
            effect_data = Some(ed);
        }

        // Store effect_data for blade cleanup.
        if is_temporary && effect_data.is_none() && kind == ResourceKind::Blade {
            let items: Vec<crate::core::types::CardEffectItem> = blade_targets_save
                .iter()
                .map(|&cid| crate::core::types::CardEffectItem {
                    card_id: cid,
                    amount: final_count as i16,
                    color: None,
                })
                .collect();
            effect_data = Some(crate::core::types::EffectData::MultiCard { items });
        }

        self.finish_gain_resource_log(
            gs,
            effect,
            kind,
            &resource,
            duration,
            &target,
            final_count,
            is_temporary,
            effect_data,
        );
        Ok(())
    }

    /// Apply heart modifiers to the resolved targets. Returns the effect data
    /// to register for temporary-effect cleanup, if any. Extracted verbatim
    /// from `execute_gain_resource` — see docs/CODE_AUDIT_2026-08-23.md (C1).
    #[allow(clippy::too_many_arguments)]
    fn apply_heart_resource(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
        kind: ResourceKind,
        heart_targets: Vec<i16>,
        activating_card_id: Option<i16>,
        flags: ResourceFlags,
        heart_distribution: &[(crate::card::HeartColor, u8)],
        heart_color_str: &Option<String>,
        heart_to_add: i16,
        final_count: u8,
    ) -> Option<crate::core::types::EffectData> {
        let ResourceFlags {
            self_target: is_self_target,
            all: is_all,
            temporary: is_temporary,
            negative: is_negative,
        } = flags;
        if kind != ResourceKind::Heart {
            return None;
        }
        let mut effect_data: Option<crate::core::types::EffectData> = None;
        if heart_targets.is_empty() {
            if let Some(card_id) =
                Self::implicit_heart_target(gs, effect, is_self_target, activating_card_id)
            {
                self.apply_heart_to_card(
                    gs,
                    card_id,
                    heart_distribution,
                    is_negative,
                    is_temporary,
                    &mut effect_data,
                    heart_color_str,
                    heart_to_add,
                    &effect.text,
                );
            }
        } else if is_self_target
            || Self::is_broadly_self(effect, is_self_target, activating_card_id)
        {
            if let Some(card_id) = activating_card_id {
                self.apply_heart_to_card(
                    gs,
                    card_id,
                    heart_distribution,
                    is_negative,
                    is_temporary,
                    &mut effect_data,
                    heart_color_str,
                    heart_to_add,
                    &effect.text,
                );
            }
        } else {
            let targets: Vec<i16> =
                if is_all || effect.filter().multiple_targets.unwrap_or(false) {
                    heart_targets.clone()
                } else {
                    heart_targets
                        .into_iter()
                        .take(final_count as usize)
                        .collect()
                };
            log::debug!(
                "[HEART_APPLY] targets={:?} is_all={} final_count={}",
                targets,
                is_all,
                final_count
            );
            for &card_id in &targets {
                log::debug!(
                    "[HEART_APPLY] adding heart04 to card_id={}, activating={:?}",
                    card_id,
                    gs.activating_card
                );
                for &(color, _) in heart_distribution {
                    log::debug!(
                        "[HEART_APPLY]   color={:?} current_mod={}",
                        color,
                        gs.mods.get_heart_modifier(card_id, color)
                    );
                }
                Self::grant_heart_distribution(gs, &effect.text, card_id, heart_distribution, is_negative);
            }
            // Build effect_data for heart cleanup on expiry
            if is_temporary && effect_data.is_none() && !targets.is_empty() {
                let items = if heart_distribution.len() > 1 {
                    heart_effect_items(&targets, heart_distribution, is_negative)
                } else {
                    let color_name = heart_color_str.as_deref().unwrap_or("heart01");
                    single_color_heart_items(&targets, heart_to_add, color_name)
                };
                effect_data = Some(crate::core::types::EffectData::MultiCard { items });
            }
        }
        effect_data
    }

    /// Apply blade modifiers to the resolved targets. Returns the effect data
    /// to register for temporary-effect cleanup, if any. Extracted verbatim
    /// from `execute_gain_resource` — see docs/CODE_AUDIT_2026-08-23.md (C1).
    #[allow(clippy::too_many_arguments)]
    fn apply_blade_resource(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
        kind: ResourceKind,
        blade_targets: &SmallVec<[i16; 8]>,
        activating_card_id: Option<i16>,
        all_selected: &[i16],
        flags: ResourceFlags,
        final_count: u8,
        blades_to_add: i16,
    ) -> Option<crate::core::types::EffectData> {
        let ResourceFlags {
            all: is_all,
            temporary: is_temporary,
            ..
        } = flags;
        if kind != ResourceKind::Blade {
            return None;
        }
        let mut effect_data: Option<crate::core::types::EffectData> = None;
        if blade_targets.is_empty() {
            if is_all
                && effect.filter().group_names.as_deref().is_none()
                && effect.filter().card_type.as_ref().is_none()
                && effect.filter().characters.as_deref().is_none()
                && effect.filter().timing_condition.as_deref().is_none()
                && effect.filter().position.as_deref().is_none()
            {
                let stage_ids: Vec<i16> = {
                    let Some(player) = gs.try_resolve_target_player(effect.target_name())
                    else {
                        return None;
                    };
                    player
                        .stage
                        .stage
                        .iter()
                        .copied()
                        .filter(|&id| id != -1)
                        .collect()
                };
                for card_id in stage_ids {
                    Self::grant_blade(gs, effect, card_id, blades_to_add);
                }
                if is_temporary {
                    effect_data = Some(crate::core::types::EffectData::AllCards {
                        amount: blades_to_add,
                    });
                }
            } else if effect.filter().position.as_deref().is_some() {
                // Position-based target: apply to the stage member at that position
                if let Some(pos_info) = effect.filter().position.as_deref().as_ref() {
                    if let Some(p) = pos_info.get_position() {
                        if let Some(stage_idx) = util::stage_position_index(p) {
                            let Some(player) =
                                gs.try_resolve_target_player_mut(effect.target_name())
                            else {
                                return None;
                            };
                            let card_id = player.stage.stage[stage_idx];
                            if card_id != -1 {
                                Self::grant_blade(gs, effect, card_id, blades_to_add);
                                if is_temporary {
                                    effect_data = Some(Self::make_card_effect_data(
                                        card_id,
                                        blades_to_add,
                                        None,
                                    ));
                                }
                            }
                        }
                    }
                }
            } else if effect.filter().target_count.is_none()
                // Fallback-to-self is for plain "this member gains N" shapes.
                // exclude_self effects (「ほかのメンバーは…」) must NEVER land
                // on the activating card when no other member qualifies.
                && !effect.filter().exclude_self.unwrap_or(false)
            {
                log::debug!(
                    "[BLADE_SELF_FALLBACK] activating_card_id={:?} blades_to_add={} text={}",
                    activating_card_id,
                    blades_to_add,
                    effect.text
                );
                if let Some(card_id) = activating_card_id {
                    Self::grant_blade(gs, effect, card_id, blades_to_add);
                    if is_temporary {
                        effect_data =
                            Some(Self::make_card_effect_data(card_id, blades_to_add, None));
                    }
                }
            }
        } else if !all_selected.is_empty() && effect.source.map(|z| z.as_str()).is_none() {
            // Pure sequential select→gain_resource: apply to ALL selected cards with full count
            for &card_id in blade_targets.iter() {
                Self::grant_blade(gs, effect, card_id, blades_to_add);
            }
        } else {
            let targets: Vec<i16> = if is_all {
                blade_targets.iter().copied().collect()
            } else {
                blade_targets
                    .iter()
                    .take(final_count as usize)
                    .copied()
                    .collect()
            };
            if crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed) {
                log::debug!(
                    "[BLADE_APPLY] targets={:?} is_all={} final_count={} blades_to_add={}",
                    targets,
                    is_all,
                    final_count,
                    blades_to_add
                );
            }
            for &card_id in &targets {
                Self::grant_blade(gs, effect, card_id, blades_to_add);
            }
        }
        effect_data
    }
}
