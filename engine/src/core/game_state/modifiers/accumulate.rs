//! Constant-ability accumulation pass split out of `modifiers.rs`.
//!
//! Pure code motion: these `impl GameState` methods are the accumulation half
//! of `recalculate_constants`. They run with `activating_card` set by the caller,
//! which stays responsible for save/restore around both halves.

use super::*;

impl GameState {
    /// E3 extraction: the accumulation half of the `recalculate_constants`
    /// entry loop (the gate half is `constant_entry_gate_met`). Runs with
    /// `activating_card` set by the caller, which stays responsible for
    /// save/restore around both halves. Brace-matched verbatim move.
    pub(super) fn accumulate_constant_entry(
        &mut self,
        acc: &mut ConstantAccum,
        card_id: i16,
        effect: &crate::card::AbilityEffect,
        card_db: &crate::card::CardDatabase,
        cond_met: bool,
    ) {
            // Record jyouji status for this card (lazily capture
            // name/owner only now that the condition passed).
            // Skipped under `headless` — display-only summary data.
            #[cfg(not(feature = "headless"))]
            if crate::core::runtime_flags::logging_enabled() {
                let status_card_name = card_db
                    .get_card(card_id)
                    .map(|c| c.name.to_string())
                    .unwrap_or_default();
                let status_owner = if self.card_owner_seat(card_id) == Some(0) {
                    self.player1.id.clone()
                } else {
                    self.player2.id.clone()
                };
                acc.jyouji_statuses.push(crate::types::ConstantAbilityStatus {
                    card_id,
                    card_name: status_card_name.clone(),
                    owner: status_owner.to_string(),
                    zone: "stage".to_string(),
                    ability_text: ui_text(&effect.text),
                    all_conditions_met: cond_met,
                    conditions: vec![crate::types::ConditionResult {
                        text: "条件".to_string(),
                        passed: cond_met,
                    }],
                });
            }
            // A `delayed` (「次のターン」) restriction belongs to the
            // runtime arm in effects/restriction.rs — log that this
            // 常時 pass deliberately did NOT accumulate it.
            if matches!(effect.action, crate::ability::enums::ActionType::Restriction)
                && effect.filter().delayed.unwrap_or(false)
            {
                log::debug!(
                    "[CONSTANT_SKIP] delayed restriction rt={:?} — runtime arm owns it",
                    effect.filter().restriction_type.as_deref()
                );
            }
            match effect.action {
                crate::ability::enums::ActionType::GainResource => {
                    self.accumulate_gain_resource_constant(acc, card_id, effect);
                }
                crate::ability::enums::ActionType::ModifyScore => {
                    self.accumulate_modify_score_constant(acc, card_id, effect);
                }
                // `delayed` restrictions (「次のターン」) are transient: the
                // runtime arm in effects/restriction.rs stores them
                // (delayed_prohibition_effects / mods.delayed_cannot_active).
                // Accumulating them here — the 常時 pass — would turn a
                // one-turn flag into a standing prohibition
                // (constant_cannot_activate_members / exp_prohibition).
                // Today's 常時-only collector means no corpus card reaches
                // this arm delayed; the guard keeps a future
                // constant+delayed shape honest (falls to `_ => {}`).
                crate::ability::enums::ActionType::Restriction
                    if !effect.filter().delayed.unwrap_or(false) =>
                {
                    self.accumulate_restriction_constant(acc, card_id, effect);
                }
                // ── gain_ability ──────────────────────────────────
                // This produces a persistent effect that shows on the
                // card via bonus_triggers texticon (in game_state_to_display).
                // The trigger type (常時 → jyouji.png, ライブ成功時 → live_success.png)
                // is read from ability_gain_trigger and rendered on the card.
                //
                // Texticon display for this action:
                //   - All-heart case: bonus_heart "all" → icon_all.png badge
                //   - ModifyScore via gained_effect: bonus_score → icon_score.png badge
                //     PLUS bonus_triggers → trigger texticon (e.g. jyouji.png)
                //   - ConditionalAlternative: deferred, no immediate texticon
                //   - Legacy text parse: bonus_score → icon_score.png badge
                //     PLUS bonus_triggers → trigger texticon
                crate::ability::enums::ActionType::GainAbility => {
                    self.accumulate_gain_ability_constant(acc, card_id, effect);
                }
                crate::ability::enums::ActionType::GainAbilityFromSource => {
                    self.accumulate_gain_ability_from_source_constant(effect);
                }
                crate::ability::enums::ActionType::ModifyRequiredHeartsGlobal => {
                    self.accumulate_modify_required_hearts_global_constant(acc, card_id, effect);
                }
                crate::ability::enums::ActionType::ModifyRequiredHearts => {
                    self.accumulate_modify_required_hearts_constant(acc, card_id, effect);
                }
                crate::ability::enums::ActionType::Sequential => {
                    self.accumulate_sequential_constant(acc, card_id, effect);
                }
                crate::ability::enums::ActionType::SetBladeCount => {
                    self.accumulate_set_blade_count_constant(acc, card_id, effect);
                }
                _ => {}
            }
    }

    /// E3 per-arm split: the `SetBladeCount` arm of `accumulate_constant_entry`.
    ///
    /// 「…がいるかぎり、このメンバーがブレードの数はNつになる」
    /// (PL!HS-PR-044-PR): a 常時 set-to-N for THIS member. Written to the
    /// absolute `set` channel (`exp_blade_set` → `ModifierEntry.set`), so
    /// expiry clears the override itself rather than subtracting an additive
    /// delta; additive blade bonuses still stack on top of the override.
    fn accumulate_set_blade_count_constant(
        &mut self,
        acc: &mut ConstantAccum,
        card_id: i16,
        effect: &crate::card::AbilityEffect,
    ) {
        let value: i16 = i16::from(effect.filter().value.unwrap_or(effect.count_or(0)));
        let printed: i16 = self
            .card_database
            .get_card(card_id)
            .map(|c| i16::from(c.blade))
            .unwrap_or(0);
        let delta = value.saturating_sub(printed);
        log::debug!(
            "[CONSTANT_SET_BLADE] card={} printed={} set_to={} delta={}",
            card_id,
            printed,
            value,
            delta
        );
        acc.exp_blade_set.insert(card_id, value);
        acc.exp_blade_sources.push(|| crate::core::game_modifiers::BonusSource::new(
            card_id,
            ui_text(&effect.text),
            card_id,
            delta,
            None,
            ui_kind("blade"),
        ));
    }

    fn accumulate_modify_score_constant(
        &mut self,
        acc: &mut ConstantAccum,
        card_id: i16,
        effect: &crate::card::AbilityEffect,
    ) {
        // `i16` throughout: the value is a modifier, and
        // it feeds the same i16 accumulators as every
        // other constant score delta. It was widened to
        // i32 here and narrowed again three lines down.
        let sv = i16::from(effect.filter().value.unwrap_or(0));
        // The reference bonus is NOT a live-score
        // source — it only re-prices what other
        // effects read, so keep it out of the
        // breakdown's score lines.
        if sv != 0 && effect.target.as_deref() != Some("success_zone_score_ref") {
            self.mods.constant_score_sources.push((
                card_id,
                ui_text(&effect.text),
                sv,
            ));
        }
        // target="live_total" (parser-emitted for
        // 「ライブの合計スコアを＋１する」) modifies the
        // player's live TOTAL — route it into the same
        // per-player accumulator used by gained 常時
        // score abilities. Keying it under the member's
        // card_id could never match a live card and
        // silently no-op'd.
        if effect.target.as_deref() == Some("live_total") {
            let belongs_to_p1 = self.card_owner_seat(card_id) == Some(0);
            if belongs_to_p1 {
                acc.p1_constant_score_bonus = acc.p1_constant_score_bonus.saturating_add(sv);
            } else {
                acc.p2_constant_score_bonus = acc.p2_constant_score_bonus.saturating_add(sv);
            }
        } else if effect.target.as_deref() == Some("success_zone_score_ref") {
            // ver.1.09 / PL!-bp8-013-N: +2 whenever this
            // player's card effects reference their
            // success-zone live-card score total. Consumed
            // by count_for_player_target's success-zone
            // score branch (card_count.rs), NOT added to
            // the live total itself.
            let belongs_to_p1 = self.card_owner_seat(card_id) == Some(0);
            if belongs_to_p1 {
                acc.p1_success_zone_score_ref_bonus =
                    acc.p1_success_zone_score_ref_bonus.saturating_add(sv);
            } else {
                acc.p2_success_zone_score_ref_bonus =
                    acc.p2_success_zone_score_ref_bonus.saturating_add(sv);
            }
        } else {
            add_constant_i16(&mut acc.exp_score, card_id, sv);
        }
    }

    /// E3 per-arm split: the `GainAbilityFromSource` arm of
    /// `accumulate_constant_entry`, verbatim.
    fn accumulate_gain_ability_from_source_constant(
        &mut self,
        effect: &crate::card::AbilityEffect,
    ) {
        let mut resolver = crate::ability::resolver::AbilityResolver::new(
            self.card_database.clone(),
            self.activating_card,
        );
        // A3: never discard a constant-accumulation failure silently.
        if let Err(e) = resolver.execute_gain_ability_from_source(self, effect) {
            log::warn!(
                "[CONSTANT_GAIN_SOURCE] execute_gain_ability_from_source failed: {}",
                e
            );
        }
    }

    /// E3 per-arm split: the `ModifyRequiredHeartsGlobal` arm of
    /// `accumulate_constant_entry`, verbatim.
    fn accumulate_modify_required_hearts_global_constant(
        &mut self,
        acc: &mut ConstantAccum,
        card_id: i16,
        effect: &crate::card::AbilityEffect,
    ) {
        let target_name = effect.target_name();
        // Fail closed (A1/A2): the pre-A1 code defaulted an unresolvable
        // target to player1 and an unknown op to "increase" — a P2-owned
        // constant could raise P1's required hearts. `activating_card`
        // is the constant's source here, so "self" resolves via its
        // located owner; anything unresolvable warns + skips.
        let Some(target_player) = self.try_resolve_target_player(target_name) else {
            log::warn!(
                "[REQ_HEARTS_CONST_GLOBAL] unresolvable target '{target_name}' — skipping (card={})",
                card_id
            );
            return;
        };
        let value = i16::from(effect.value_or_count(1));
        let op = effect.operation_typed_or(crate::card::Operation::Increase);
        // `saturating_neg` so a "decrease" of a value
        // that cannot be negated in i16 clamps rather
        // than wrapping into a positive delta.
        let delta = match op {
            crate::card::Operation::Increase => value,
            crate::card::Operation::Decrease => value.saturating_neg(),
            // Fail closed, mirroring the member arm below (D41): other
            // variants previously fell into `_ => value` — an increase.
            other => {
                log::warn!(
                    "[REQ_HEARTS_CONST_GLOBAL] unknown operation '{}' — skipping (card={})",
                    other.as_str(),
                    effect.text
                );
                return;
            }
        };
        let heart_colors = effect.filter().heart_colors.as_slice();
        let colors = heart_colors.iter().map(String::as_str).chain(
            heart_colors
                .is_empty()
                .then_some(crate::ability::util::HEART_ALL_KEY),
        );
        let host_id = card_id;
        for card_id in &target_player.live_card_zone.cards {
            for color in colors.clone() {
                acc.exp_global_need_heart.push((
                    *card_id,
                    color.to_string(),
                    delta,
                ));
                acc.exp_global_nh_sources.push(|| crate::core::game_modifiers::BonusSource::new(
                    host_id,
                    ui_text(&effect.text),
                    *card_id,
                    delta,
                    Some(color.to_string()),
                    ui_kind("need_heart"),
                ));
            }
        }
    }

    /// E3 per-arm split: the `GainAbility` arm of `accumulate_constant_entry`,
    /// verbatim (dedented; the flush-left `==` continuation normalized).
    fn accumulate_gain_ability_constant(
        &mut self,
        acc: &mut ConstantAccum,
        card_id: i16,
        effect: &crate::card::AbilityEffect,
    ) {
        if effect.filter().ability_gain.as_deref() == Some("{{icon_all.png|ハート}}") {
            // All-heart: store as single "all" entry (HeartColor::All)
            let slot = acc
                .exp_heart
                .entry(card_id)
                .or_default()
                .entry("all".to_string())
                .or_insert(0);
            *slot = slot.saturating_add(1);
            acc.exp_heart_sources.push(|| crate::core::game_modifiers::BonusSource::new(
                card_id,
                ui_text(&effect.text),
                card_id,
                1,
                Some("all".to_string()),
                ui_kind("gained_ability"),
            ));
        } else if let Some(gain_text) = effect.filter().ability_gain.as_deref() {
            // Determine which player this card belongs to
            let belongs_to_p1 = self.card_owner_seat(card_id) == Some(0);
            let bonus_target = if belongs_to_p1 {
                &mut acc.p1_constant_score_bonus
            } else {
                &mut acc.p2_constant_score_bonus
            };

            let texts = acc.expected_gained_texts.entry(card_id).or_default();
            if !texts.iter().any(|text| text == gain_text) {
                texts.push(ui_text(gain_text));
            }

            // Use gained_effect if available (structured data from parser)
            if let Some(gained) = effect.filter().gained_effect.as_deref() {
                let action = gained.action;
                if action == crate::ability::enums::ActionType::ModifyScore {
                    let val = i16::from(gained.filter().value.unwrap_or(0));
                    *bonus_target = bonus_target.saturating_add(val);
                    if val != 0 {
                        self.mods.constant_score_sources.push((
                            card_id,
                            ui_text(gain_text),
                            val,
                        ));
                    }
                } else if action
                    == crate::ability::enums::ActionType::ConditionalAlternative
                {
                    // Conditional gained effects (e.g. live_success score
                    // based on revealed card count) can't be evaluated at
                    // constant evaluation time.  Store them for later
                    // evaluation during execute_live_victory_determination.
                    acc.exp_delayed_gained_effects
                        .push((card_id, gained.clone()));
                } else {
                    // Fail loudly: a constant gained effect whose action this
                    // pass does not model would otherwise vanish silently
                    // (the text registration above still happens, so the
                    // clause LOOKS granted while doing nothing). Permanent
                    // diagnostic — a future card shape must land here first.
                    log::warn!(
                        "[GAIN_ABILITY_CONST] unhandled gained_effect action {:?} (card={}) — constant pass ignores it",
                        action,
                        card_id
                    );
                }
            } else if effect.filter().copy_ability_from_cost_card != Some(true) {
                // A gained score ability must arrive with its parser-decoded
                // `gained_effect`; only the copy-from-cost-card intent legitimately
                // has none here. No printed-text fallback: the parser owns
                // interpretation of `ability_gain`.
                log::warn!(
                    "[GAIN_ABILITY_CONST] ability_gain without gained_effect (card={})",
                    card_id
                );
            }
        }
    }

    /// E3 per-arm split: the `ModifyRequiredHearts` arm of
    /// `accumulate_constant_entry`, verbatim.
    fn accumulate_modify_required_hearts_constant(
        &mut self,
        acc: &mut ConstantAccum,
        card_id: i16,
        effect: &crate::card::AbilityEffect,
    ) {
        // A 常時 `modify_required_hearts` on a STAGE card
        // (as opposed to `...Global`, and as opposed to the
        // success-zone path in `apply_success_zone_effect`)
        // had no arm here at all, so the effect never ran.
        // PL!-bp8-001-P prints 「常時 …自分のライブカード置き
        // 場にあるすべての元々のスコアが4以下の『μ's』のライ
        // ブカードの必要ハートをheart0減らす」 — a live-zone
        // reduction driven from a member on stage.
        //
        // The gate (「成功ライブカード置き場のスコアの合計が
        // 6以上であるかぎり」) is already applied by
        // `constant_entry_gate_met` before we get here, so this
        // arm only has to apply the target filters.
        let target_name = effect.target_name();
        // Fail closed (A1): see the Global arm above — never evaluate a
        // required-hearts constant against a guessed seat.
        let Some(target_player) = self.try_resolve_target_player(target_name) else {
            log::warn!(
                "[REQ_HEARTS_CONST] unresolvable target '{target_name}' — skipping (card={})",
                card_id
            );
            return;
        };
        let value = i16::from(effect.value_or_count(1));
        let op = effect.operation_typed_or(crate::card::Operation::Decrease);
        let delta = match op {
            crate::card::Operation::Increase => value,
            crate::card::Operation::Decrease => value.saturating_neg(),
            // Fail closed (D41): `set` and other variants previously
            // fell into `_ => value` — an increase. A 常時 `set` has no
            // constant-accumulator field, so skip with a warn (cf. the
            // live-start `set` handling in effects/required_hearts.rs).
            other => {
                log::warn!(
                    "[REQ_HEARTS_CONST] unknown operation '{}' — skipping (card={})",
                    other.as_str(),
                    effect.text
                );
                return;
            }
        };
        let heart_colors = effect.filter().heart_colors.as_slice();
        let colors: Vec<String> = heart_colors
            .iter()
            .map(|s| s.to_string())
            .chain(
                heart_colors
                    .is_empty()
                    .then(|| crate::ability::util::HEART_ALL_KEY.to_string()),
            )
            .collect();
        // 「元々のスコアが4以下」 — a bound on the card's
        // PRINTED score. `OriginalScoreFilter` treats a
        // missing threshold as "accept", so an unparsed
        // bound silently widens the target set.
        let orig_enabled = effect.filter().original_value.unwrap_or(false);
        let orig_count = effect.filter().original_count;
        let orig_op = effect.filter().original_operator;
        let group_name = effect.filter().group_names.as_deref();
        let db = self.card_database.clone();
        let candidates: Vec<i16> = target_player.live_card_zone.cards.to_vec();
        for live_id in candidates {
            if let Some(groups) = group_name.as_ref() {
                if !groups.iter().any(|g| {
                    crate::ability::util::card_matches_group_str(&db, live_id, Some(g))
                }) {
                    continue;
                }
            }
            if orig_enabled {
                let passes = match (
                    db.get_card(live_id).and_then(|c| c.score),
                    orig_count,
                    orig_op.as_deref(),
                ) {
                    (Some(score), Some(thr), Some(op)) => {
                        // Fail-closed operator policy (`compare_counts`):
                        // an unknown spelling warns + rejects instead of
                        // the pre-D41 `unwrap_or(true)` accepting it.
                        crate::ability::util::compare_counts(Some(op), score, thr)
                    }
                    // No printed score, or a bound the
                    // parser did not complete: accept, the
                    // same rule `OriginalScoreFilter` uses.
                    _ => true,
                };
                if !passes {
                    continue;
                }
            }
            for color in &colors {
                acc.exp_constant_need_heart.push((
                    live_id,
                    color.clone(),
                    delta,
                ));
                acc.exp_constant_nh_sources.push(|| crate::core::game_modifiers::BonusSource::new(
                    card_id,
                    ui_text(&effect.text),
                    live_id,
                    delta,
                    Some(color.clone()),
                    ui_kind("need_heart"),
                ));
            }
        }
    }

    /// E3 per-arm split: the `Sequential` arm of `accumulate_constant_entry`,
    /// verbatim.
    fn accumulate_sequential_constant(
        &mut self,
        acc: &mut ConstantAccum,
        card_id: i16,
        effect: &crate::card::AbilityEffect,
    ) {
        if let Some(actions) = effect.actions() {
            // A nested condition needs its own context: the one
            // inside `constant_entry_gate_met` is gone by the time
            // the accumulation half runs. Same construction as that
            // helper — `skip_phase_gate` for the same reason.
            // Both stages checked (D41, same fix as the gate helper above).
            let self_player = self
                .card_owner_seat(card_id)
                .map(|seat| self.seat_player(seat));
            let mut ctx =
                crate::ability::condition::ConditionContext::new_with_self(self, self_player);
            ctx.skip_phase_gate = true;

            // Walk the tree to its LEAVES. PL!-bp8-009-P
            // 矢澤にこ nests the 「heart01 ブレード」 pair in a
            // SECOND sequential whose per-unit multiplier lives
            // on the WRAPPER, not on the gain_resource leaves;
            // the old loop looked only one level deep and saw
            // another `sequential` where a gain should be, so
            // the whole 常時 aura was dead (0 / 0 / 0).
            let mut leaves: Vec<(
                &crate::card::AbilityEffect,
                Option<&crate::card::AbilityEffect>,
            )> = Vec::new();
            collect_constant_sequential_leaves(actions, None, &mut leaves);

            for (sub, wrapper) in leaves {
                let sub_cond = sub
                    .condition
                    .as_ref()
                    .is_none_or(|c| ctx.evaluate_condition(c));
                if !sub_cond {
                    continue;
                }
                if sub.action != crate::ability::enums::ActionType::GainResource {
                    continue;
                }
                // Own per-unit clause wins; otherwise inherit
                // the nearest sequential wrapper's.
                let per_unit = if sub.filter().per_unit.unwrap_or(false) {
                    Some(sub)
                } else {
                    wrapper.filter(|w| w.filter().per_unit.unwrap_or(false))
                };
                match sub.filter().resource.as_deref().unwrap_or("") {
                    "blade" => {
                        let base = sub.filter().resource_icon_count
                            .unwrap_or(sub.count.unwrap_or(1));
                        let n = constant_sequential_units(self, card_id, per_unit, base);
                        add_constant_i16(&mut acc.exp_blade, card_id, n);
                        acc.exp_blade_sources.push(|| crate::core::game_modifiers::BonusSource::new(
                            card_id,
                            ui_text(&effect.text),
                            card_id,
                            n,
                            None,
                            ui_kind("blade"),
                        ));
                    }
                    "heart" => {
                        let n = constant_sequential_units(
                            self,
                            card_id,
                            per_unit,
                            sub.count.unwrap_or(1),
                        );
                        // 「ハチ」 (heart_type all) carries NO heart_colors, so the
                        // per-colour loop below ran zero times and the whole heart
                        // half of a constant sequential was silently dropped
                        // (PL!N-bp1-012-P: blade×2 landed, all-heart×2 did not).
                        // Same key the standalone GainResource arm uses.
                        if crate::ability::util::is_all_heart_type(sub) {
                            let slot = acc
                                .exp_heart
                                .entry(card_id)
                                .or_default()
                                .entry(crate::ability::util::HEART_ALL_KEY.to_string())
                                .or_insert(0);
                            *slot = slot.saturating_add(n);
                            acc.exp_heart_sources.push(
                                || crate::core::game_modifiers::BonusSource::new(
                                    card_id,
                                    ui_text(&effect.text),
                                    card_id,
                                    n,
                                    Some(crate::ability::util::HEART_ALL_KEY.to_string()),
                                    ui_kind("heart"),
                                ),
                            );
                            continue;
                        }
                        let hc_list = sub.filter().heart_colors.as_slice();
                        // Split the count evenly across the
                        // named colours. `i32` for the
                        // division only: a colour list
                        // can be long enough that the
                        // quotient must not itself be
                        // the thing that saturates.
                        let per_color = crate::constants::saturate_i16(
                            n.i32_count() / hc_list.len().max(1).i32_count(),
                        );
                        for hc in hc_list {
                            let slot = acc
                                .exp_heart
                                .entry(card_id)
                                .or_default()
                                .entry(hc.clone())
                                .or_insert(0);
                            *slot = slot.saturating_add(per_color);
                            acc.exp_heart_sources.push(|| crate::core::game_modifiers::BonusSource::new(
                                card_id,
                                ui_text(&effect.text),
                                card_id,
                                per_color,
                                Some(hc.clone()),
                                ui_kind("heart"),
                            ));
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// E3 per-arm split: the `GainResource` arm of `accumulate_constant_entry`,
    /// verbatim (dedented; two misindented comment/`}` lines normalized).
    fn accumulate_gain_resource_constant(
        &mut self,
        acc: &mut ConstantAccum,
        card_id: i16,
        effect: &crate::card::AbilityEffect,
    ) {
        match effect.filter().resource.as_deref().unwrap_or("") {
            "blade" => {
                // `i16` end to end. This used to be
                // computed as an i32 — including a
                // `units * base` product — only to be
                // narrowed by a `try_from(..).unwrap()`
                // a few lines later, which would have
                // panicked rather than clamped on a
                // count a card could legally produce.
                let n: i16 = if let Some(dc) = effect.filter().dynamic_count.as_deref() {
                    i16::from(self.resolve_dynamic_count(dc, &[], &[], 0, Some(card_id)))
                } else if effect.filter().per_unit.unwrap_or(false) {
                    // Per-unit constants count units on a stage.
                    // `target: "opponent"` (相手のステージにいる…)
                    // counts the OPPOSING player's stage; anything
                    // else defaults to the host's own side.
                    let host_cost = self.constant_host_cost(card_id);
                    let player =
                        self.constant_per_unit_player(card_id, effect.target.as_deref());
                    let units = crate::ability::util::constant_per_unit_units(
                        effect,
                        player,
                        &self.card_database,
                        &self.mods.orientation_modifiers,
                        &self.mods,
                        card_id,
                        host_cost,
                    );
                    let base = if effect.max.unwrap_or(false) {
                        1u8
                    } else {
                        effect.filter().resource_icon_count
                            .unwrap_or(effect.count.unwrap_or(1))
                    };
                    units.saturating_mul(i16::from(base))
                } else {
                    i16::from(
                        effect.filter().resource_icon_count
                            .unwrap_or(effect.count.unwrap_or(1)),
                    )
                };
                // "失う" (lose) is represented as sign:negative.
                // Apply the sign so the modifier is negative.
                let sign_mult: i16 = if matches!(
                    effect.filter().sign.as_deref(),
                    Some("negative") | Some("-")
                ) {
                    -1
                } else {
                    1
                };
                // `saturating_mul`: a per-unit count
                // large enough to overflow should clamp,
                // not panic the way the `try_from`
                // this replaces did.
                let delta = n.saturating_mul(sign_mult);
                // Determine blade grant targets:
                //   - position "front" (正面のエリア): opponent's
                //     mirrored slot (your left faces opp right, etc.)
                //   - all_any (自分のステージにいる...): all matching
                //     members on the ability card's side
                //   - otherwise: the activating card itself
                let is_front = effect.filter().position.as_deref()
                    .as_ref()
                    .and_then(|p| p.get_position())
                    == Some("front");
                if is_front {
                    for tid in self.constant_front_targets(card_id, effect) {
                        add_constant_i16(&mut acc.exp_blade, tid, delta);
                        acc.exp_blade_sources.push(|| crate::core::game_modifiers::BonusSource::new(
                            card_id,
                            ui_text(&effect.text),
                            tid,
                            delta,
                            None,
                            ui_kind("blade"),
                        ));
                    }
                } else if effect.filter().all.unwrap_or(false) {
                    // Grant to ALL matching stage members on the
                    // ability card's side. Optionally restricted to
                    // members that have a member card underneath
                    // (requires_under_card, e.g. 渡辺曜 ab#1).
                    let player = if self.card_owner_seat(card_id) == Some(0) {
                        &self.player1
                    } else {
                        &self.player2
                    };
                    let filter = effect.filter_subset();
                    let need_under =
                        effect.filter().requires_under_card.unwrap_or(false);
                    for (slot, &mid) in player.stage.stage.iter().enumerate() {
                        if mid == -1
                            || !filter.matches(&self.card_database, mid, true)
                        {
                            continue;
                        }
                        if need_under {
                            let has_member_under = player.stage.under_cards[slot]
                                .iter()
                                .any(|&u| {
                                    self.card_database
                                        .get_card(u)
                                        .is_some_and(|c| c.is_member())
                                });
                            if !has_member_under {
                                continue;
                            }
                        }
                        add_constant_i16(&mut acc.exp_blade, mid, delta);
                        acc.exp_blade_sources.push(|| crate::core::game_modifiers::BonusSource::new(
                            card_id,
                            ui_text(&effect.text),
                            mid,
                            delta,
                            None,
                            ui_kind("blade"),
                        ));
                    }
                } else {
                    add_constant_i16(&mut acc.exp_blade, card_id, delta);
                    acc.exp_blade_sources.push(|| crate::core::game_modifiers::BonusSource::new(
                        card_id,
                        ui_text(&effect.text),
                        card_id,
                        delta,
                        None,
                        ui_kind("blade"),
                    ));
                }
            }
            "heart" => {
                let n: i16 = if let Some(dc) = effect.filter().dynamic_count.as_deref() {
                    // Unified dynamic_count resolution (dynamic_count.rs).
                    // The constant path has no resolver step context, so
                    // pass empty moved/selected and 0 draw count.
                    i16::from(self.resolve_dynamic_count(dc, &[], &[], 0, Some(card_id)))
                } else if effect.filter().per_unit.unwrap_or(false) {
                    // Same target=opponent resolution as the
                    // blade path above.
                    let host_cost = self.constant_host_cost(card_id);
                    let player =
                        self.constant_per_unit_player(card_id, effect.target.as_deref());
                    crate::ability::util::constant_per_unit_units(
                        effect,
                        player,
                        &self.card_database,
                        &self.mods.orientation_modifiers,
                        &self.mods,
                        card_id,
                        host_cost,
                    )
                } else {
                    i16::from(effect.count.unwrap_or(1))
                };
                // Recipients: the source card, the front-mirrored slot, or ALL
                // matching members of the target seat. The blade arm above has
                // always done this; the heart arm wrote only `card_id`, so
                // 「自分のステージにいるすべての『虹ヶ咲』のメンバーと相手の
                // ステージにいるすべてのメンバーは heart02 を得る」
                // (PL!N-bp8-005-P ab#1) granted the heart to the source alone.
                let is_front = effect.filter().position.as_deref()
                    .as_ref()
                    .and_then(|p| p.get_position())
                    == Some("front");
                let recipients: Vec<i16> = if is_front {
                    self.constant_front_targets(card_id, effect)
                } else if effect.filter().all.unwrap_or(false) {
                    let target = effect.target_name();
                    if target == "both" {
                        // 「自分のステージにいるすべての『虹ヶ咲』のメンバーと相手の
                        // ステージにいるすべてのメンバー」 (PL!N-bp8-005-P): the group
                        // filter qualifies the OWNER's half; the opponent's half is
                        // every member. The parse is ONE node with target both +
                        // group, and `both` collapses to self, so the split is made
                        // here (same collapse note as `get_count_for_condition`).
                        let owner_is_p1 = self.card_owner_seat(card_id) == Some(0);
                        let (own, opp) = if owner_is_p1 {
                            (&self.player1, &self.player2)
                        } else {
                            (&self.player2, &self.player1)
                        };
                        let filter = effect.filter_subset();
                        let mut out: Vec<i16> = own
                            .stage
                            .stage
                            .iter()
                            .filter(|&&mid| {
                                mid != -1
                                    && filter.matches(&self.card_database, mid, true)
                            })
                            .copied()
                            .collect();
                        out.extend(opp.stage.stage.iter().filter(|&&m| m != -1).copied());
                        out
                    } else {
                        match self.try_resolve_target_player(target) {
                            Some(player) => {
                                let filter = effect.filter_subset();
                                player
                                    .stage
                                    .stage
                                    .iter()
                                    .filter(|&&mid| {
                                        mid != -1
                                            && filter.matches(
                                                &self.card_database,
                                                mid,
                                                true,
                                            )
                                    })
                                    .copied()
                                    .collect()
                            }
                            None => vec![card_id],
                        }
                    }
                } else {
                    vec![card_id]
                };
                for recipient in recipients {
                    if crate::ability::util::is_all_heart_type(effect) {
                        let slot = acc.exp_heart
                            .entry(recipient)
                            .or_default()
                            .entry(crate::ability::util::HEART_ALL_KEY.to_string())
                            .or_insert(0);
                        *slot = slot.saturating_add(n);
                        acc.exp_heart_sources.push(
                            || crate::core::game_modifiers::BonusSource::new(
                                card_id,
                                ui_text(&effect.text),
                                recipient,
                                n,
                                Some(crate::ability::util::HEART_ALL_KEY.to_string()),
                                ui_kind("heart"),
                            ),
                        );
                    } else {
                        let hc_list = effect.filter().heart_colors.as_slice();
                        let per_entry = n / hc_list.len().max(1) as i16;
                        for hc in hc_list {
                            let slot = acc.exp_heart
                                .entry(recipient)
                                .or_default()
                                .entry(hc.clone())
                                .or_insert(0);
                            *slot = slot.saturating_add(per_entry);
                            acc.exp_heart_sources.push(
                                || crate::core::game_modifiers::BonusSource::new(
                                    card_id,
                                    ui_text(&effect.text),
                                    recipient,
                                    per_entry,
                                    Some(hc.clone()),
                                    ui_kind("heart"),
                                ),
                            );
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// E3 per-arm split: the `Restriction` guard-arm of
    /// `accumulate_constant_entry`, verbatim.
    fn accumulate_restriction_constant(
        &mut self,
        acc: &mut ConstantAccum,
        card_id: i16,
        effect: &crate::card::AbilityEffect,
    ) {
        if let Some(rt) = effect.filter().restriction_type.as_deref() {
            let card_name = self
                .card_database
                .get_card(card_id)
                .map(|c| c.name.to_string())
                .unwrap_or_default();
            // Do NOT push `cannot_activate` to prohibition_effects:
            // the auto-activation blocking is already handled by
            // constant_cannot_activate_members in phases.rs. Pushing
            // to prohibition_effects would incorrectly block manual
            // ability activation via is_action_prohibited.
            // `block_start_abilities` (PL!HS-bp8-007-P) is a
            // LIVE, per-card, cost-bounded 起動 lock — its
            // condition is re-evaluated whenever an activation
            // is offered/executed (ability/util.rs). Parking it
            // as a standing const_restriction would either be a
            // no-op or, if a generic prohibition check ever
            // matched it, ban every ability in the game.
            if rt != "cannot_activate" && rt != "block_start_abilities" {
                acc.exp_prohibition.push(
                    crate::core::types::Prohibition::ConstRestriction {
                        kind: rt.to_string(),
                        card_id,
                        card_name,
                    },
                );
            }
            let tgt_opt = effect.target.as_deref();
            let tgt = tgt_opt.unwrap_or("self");
            if rt == "cannot_activate_by_effect" {
                if let Some(resolved) =
                    self.try_resolve_target_player(tgt).map(|p| p.id.to_string())
                {
                    if !self.cannot_activate_members.contains(&resolved) {
                        self.cannot_activate_members.push(resolved);
                    }
                }
            } else if rt == "cannot_activate" {
                if tgt == "self" {
                    // Per-card: only block this specific member
                    self.constant_cannot_activate_members
                        .push(card_id.to_string());
                } else {
                    // Player-level: block all members of the target player
                    if let Some(resolved) =
                        self.try_resolve_target_player(tgt).map(|p| p.id.to_string())
                    {
                        self.constant_cannot_activate_members.push(resolved);
                    }
                }
            }
            if rt == "cannot_live" {
                if let Some(resolved) =
                    self.try_resolve_target_player(tgt).map(|p| p.id.clone())
                {
                    if !self.cannot_live_players.contains(&resolved) {
                        self.cannot_live_players.push(resolved);
                    }
                }
            }
            // ver.1.09 / PL!HS-bp8-008-P 桂城 泉:
            // 「常時 自分のステージに「セラス 柳田 リリエン
            // フェルト」がいるかぎり、このメンバーは、相手の
            // カードの効果によってはウェイトしない。」
            //
            // A 常時 never reaches `effects/restriction.rs`
            // (that is the triggered path), so this used to
            // stop at the `exp_prohibition` string above and
            // the printed protection did NOTHING: no wait
            // check ever parsed a
            // `const_restriction:cannot_wait_by_effect,…`
            // entry. Register the protected members here
            // instead, into the pass-owned buffer that
            // `is_wait_immune` also reads.
            if rt == "cannot_wait_by_effect" {
                let owner_is_p1 =
                    self.card_owner_seat(card_id) == Some(0);
                let owner_id = if owner_is_p1 {
                    self.player1.id.to_string()
                } else {
                    self.player2.id.to_string()
                };
                // 「このメンバーは」 protects only the card
                // that prints it. A NARROWING filter
                // (group / cost / blade / named character)
                // means the text protects a SET of stage
                // members instead — the same shape the
                // triggered arm in effects/restriction.rs
                // implements. `card_type: member_card` on
                // its own narrows nothing, so it must not
                // count as a filter here.
                let narrowing =
                    effect.filter().group_names.as_deref().is_some_and(|g| !g.is_empty())
                        || effect.filter().cost_limit.is_some()
                        || effect.filter().blade_limit.is_some()
                        || effect.filter().characters.as_deref().is_some();
                let protected: Vec<i16> = if narrowing {
                    let stage = if owner_is_p1 {
                        &self.player1.stage.stage
                    } else {
                        &self.player2.stage.stage
                    };
                    let ids: Vec<i16> = stage
                        .iter()
                        .copied()
                        .filter(|&c| c != -1)
                        .collect();
                    let filter = effect.filter_subset();
                    crate::ability::util::matching_ids_filtered(
                        &ids,
                        &self.card_database,
                        &filter,
                        true,
                        None,
                        None,
                        None,
                    )
                } else {
                    vec![card_id]
                };
                for cid in protected {
                    if !acc
                        .constant_wait_immune
                        .iter()
                        .any(|(m, _)| *m == cid)
                    {
                        acc.constant_wait_immune
                            .push((cid, owner_id.clone()));
                    }
                }
            }
            // PL!HS-bp8-005 (ver.1.09): 「このカードをプレイできない」
            // gated by a live condition (e.g. no DOLLCHESTRA on
            // stage). The gate is re-evaluated at play time, so
            // only the card id is parked here.
            if rt == "cannot_play" {
                self.constant_cannot_play_members.push(card_id);
            }
        }
    }
}
