//! Constant activation-cost derivation (常時 cost modifiers, baton
//! discounts, and yell-source overrides).
//!
//! Split out of `modifiers.rs`: one derivation pass with typed ID attribution,
//! separate from the additive/stat accumulation phases.

use super::*;

impl GameState {
    /// G8: set each player's yell source from 常時 yell_source_modifier live cards
    /// (e.g. 恋になりたいAQUARIUM "デッキの上から行う代わりにデッキの下から行う").
    /// A live card in the live/success zone whose custom effect is
    /// custom{yell_source_modifier, yell_source:deck_bottom} sets yell_from_bottom.
    pub(super) fn refresh_yell_sources(&mut self) {
        let db = self.card_database.clone();
        for player in [&mut self.player1, &mut self.player2] {
            // OR the timed flag in rather than assigning the constant scan's
            // result: a live-scoped `modify_yell_source` (PL!S-cl1-007-CL) lives
            // in `timed_yell_from_bottom` and must survive a recalculation.
            player.yell_from_bottom = player.timed_yell_from_bottom
                || player
                    .live_card_zone
                    .cards
                    .iter()
                    .chain(player.success_live_card_zone.cards.iter())
                    .copied()
                    .any(|cid| {
                        // Dense flag first: a card with no 常時 ability cannot
                        // carry a constant yell-source modifier, so skip the
                        // per-ability walk. `None` keeps the old walk.
                        if db.constant_ability_flag(cid) == Some(false) {
                            return false;
                        }
                        let Some(card) = db.get_card(cid) else { return false };
                        card.abilities.iter().any(|ar| {
                            // `with_ability`: a pure boolean over two field reads,
                            // so the closure form needs no caller-declared storage
                            // and pays no `Arc::clone`.
                            ar.with_ability(|ability| {
                                ability.triggers.as_ref().is_some_and(|trigger| {
                                    trigger.contains(crate::triggers::CONSTANT)
                                }) && ability.effect.as_ref().is_some_and(|effect| {
                                    effect.action
                                        == crate::ability::enums::ActionType::ModifyYellSource
                                        && effect.filter().yell_source.as_deref() == Some("deck_bottom")
                                })
                            })
                        })
                    });
        }
    }

    pub fn recalculate_constant_cost_modifiers(&mut self) {
        let stage_ids = self.collect_constant_stage_effect_ids();
        let hand_ids = self.collect_constant_hand_effect_ids();
        self.recalculate_constant_cost_modifiers_with_ids(&stage_ids, &hand_ids);
    }

    pub(super) fn recalculate_constant_cost_modifiers_with_ids(
        &mut self,
        stage_ids: &[(i16, usize)],
        hand_ids: &[(i16, usize)],
    ) {
                        // Plain `HashMap::default()`, deliberately. Ping-ponging these two maps through
        // scratch buffers (reusing last call's `expected` as this call's scratch, and
        // recycling the displaced `old_*` maps) measured at +0.7% — noise — because the
        // maps are EMPTY on almost every call: `HashMap::default()` does not allocate
        // until first push, and a board rarely has a cost-modifying 常時. The phase's
        // 1.52 us is per-ability work in the loop below, not memory.
        let mut expected: HashMap<i16, i16> = HashMap::default();
        let mut expected_set: HashMap<i16, i16> = HashMap::default();
        // Baton-touch-only discount grants (Q326). Kept apart from `expected`
        // because the bonus changes the DISCOUNT VALUE, not the member's cost —
        // folding it into the shared additive cost made `effective_cost` report
        // cost+1 to every 「コストN以下」 / 「コストがそれぞれ異なる」 condition.
        let mut expected_baton: HashMap<i16, crate::core::game_modifiers::BatonDiscountGrant> =
            HashMap::default();
        // Per-source attribution for the committed cost bonuses.
        let mut cost_sources: Vec<crate::core::game_modifiers::BonusSource> = Vec::new();
        // Whether `cid` is in this player's stage, hand or energy zone.
        //
        // This used to be a `HashSet<i16>` built per `recalculate_constants`
        // call and consulted once per ability. Those zones hold about 22 ids
        // between them, so the set cost two heap allocations and ~44 hashes to
        // answer one question a linear scan answers in ~44 comparisons and no
        // allocation — and this function runs a couple of times per action.
        fn owns(p: &crate::player::Player, id: i16) -> bool {
            p.stage.stage.contains(&id)
                || p.hand.cards.contains(&id)
                || p.energy_zone.cards.contains(&id)
        }
        /// 「このカードをプレイする際…」 / 「このカードのプレイに際し…」 — the cost change
        /// belongs to the ACT of playing, not to the card's constant state.
        /// The predicate lives in `ability::util` because the pre-play payment
        /// step in `turn/phases.rs` has to agree with this pass exactly: what is
        /// excluded here is precisely what that step must charge for.
        fn is_play_time_cost(effect: &crate::card::AbilityEffect) -> bool {
            crate::ability::util::is_play_time_cost(effect)
        }
        {
            // Chain stage and hand ability IDs, look up each effect, filter to ModifyCost
            let all_ids = stage_ids.iter().chain(hand_ids.iter());
            for &(cid, ability_idx) in all_ids {
                let Some(cost_ability) = self.resolve_constant_ability(cid, ability_idx) else {
                    continue;
                };
                let Some(ref effect) = cost_ability.effect else {
                    continue;
                };
                // Q326 — 南ことり `PL!-bp8-003-R＋` (常時) grants every μ's member
                // 「ウェイト状態のこのメンバーが『μ's』のメンバーとバトンタッチする
                //   ときに減る値は、このメンバーのコストに1足した値に等しくなる」.
                // The parser encodes the GRANTED text as a `play_baton_touch`
                // `gained_effect` on this `gain_ability`. A baton touch prices the
                // arriver as `played_cost - stage_play_cost(source)`, and
                // `stage_play_cost` reads the source's additive cost modifier —
                // so a WAITED μ's member with this grant carries +1, making her
                // discount her printed cost + 1 (ことり 4 → 5, per the ruling).
                if effect.action == crate::ability::enums::ActionType::GainAbility {
                    if let Some(gained) = effect.filter().gained_effect.as_deref() {
                        // X15: typed baton_discount_bonus replaces the
                        // former 「コストに1足した」 text sniff — the parser
                        // emits the field on play_baton_touch gained
                        // effects (corpus-verified on PL!-bp8-003).
                        if gained.action == crate::ability::enums::ActionType::PlayBatonTouch {
                            if let Some(bonus_u8) = gained.filter().baton_discount_bonus {
                            let bonus = i16::from(bonus_u8);
                            let owner = if owns(&self.player1, cid) {
                                Some(&self.player1)
                            } else if owns(&self.player2, cid) {
                                Some(&self.player2)
                            } else {
                                None
                            };
                            if let Some(owner) = owner {
                                let groups = gained.filter().group_names.as_deref().cloned().unwrap_or_default();
                                for &mid in &owner.stage.stage {
                                    if mid == -1
                                        || self.mods.get_orientation_modifier(mid) != Some("wait")
                                    {
                                        continue;
                                    }
                                    if !groups.iter().any(|g| {
                                        crate::ability::util::card_matches_group_str(
                                            &self.card_database,
                                            mid,
                                            Some(g),
                                        )
                                    }) {
                                        continue;
                                    }
                                    expected_baton.insert(
                                        mid,
                                        crate::core::game_modifiers::BatonDiscountGrant {
                                            bonus,
                                            groups: groups.clone(),
                                        },
                                    );
                                    log::debug!(
                                        "[Q326] waited baton source {} gets +{} DISCOUNT \
                                         (groups={:?}; cost is unchanged)",
                                        mid,
                                        bonus,
                                        groups
                                    );
                                }
                            }
                            continue;
                            }
                        }
                    }
                }
                // A 常時 `sequential` may carry a `modify_cost` LEG: PL!-bp8-009-P
                // 矢澤にこ prints 「…1枚につき、このメンバーのコストを＋２し、heart01
                // ブレードを得る」 as sequential[modify_cost, sequential[gains]]. The
                // pass below used to look only at the ROOT action, skipped the whole
                // ability, and the printed +2 never appeared. Collect cost leaves so
                // both the flat and the sequential shape run the same rules.
                let mut cost_leaves: Vec<(
                    &crate::card::AbilityEffect,
                    Option<&crate::card::AbilityEffect>,
                )> = Vec::new();
                if effect.action == crate::ability::enums::ActionType::ModifyCost {
                    cost_leaves.push((effect, None));
                } else if effect.action == crate::ability::enums::ActionType::Sequential {
                    if let Some(actions) = effect.actions() {
                        let mut leaves = Vec::new();
                        collect_constant_sequential_leaves(actions, None, &mut leaves);
                        cost_leaves.extend(
                            leaves
                                .into_iter()
                                .filter(|(leaf, _)| {
                                    leaf.action == crate::ability::enums::ActionType::ModifyCost
                                }),
                        );
                    }
                }
                if cost_leaves.is_empty() {
                    continue;
                }
                for (effect, wrapper) in cost_leaves {
                // Play-time costs (reductions and alternate set-costs) are
                // resolved by phases.rs's pre-play hook; they are not passive
                // constants. The parser stamps `play_time_cost` on them.
                if is_play_time_cost(effect) {
                    continue;
                }
                // Resolve each card's OWNER so condition evaluators ("自分の..." /
                // comparison_target: opponent) judge from the right player's
                // perspective. A shared context would evaluate every copy as if
                // it belonged to player1, wrongly applying a mirror-match ability
                // to both sides when only the side with more energy should qualify.
                let owner_in_p1 = owns(&self.player1, cid);
                let owner_in_p2 = owns(&self.player2, cid);
                let self_player = if owner_in_p1 {
                    Some(&self.player1)
                } else if owner_in_p2 {
                    Some(&self.player2)
                } else {
                    None
                };
                // Owner-zone gate for self-referential text: 「手札にあるこの
                // メンバーカードのコストは２減る」 (source `hand`) only modifies
                // the card while it is in hand — a staged copy must not carry
                // the −2 into its displayed/baton-replace cost — and symmetric
                // 「ステージにいるこのメンバーのコストを＋１する」 (source `stage`,
                // Q155 国木田花丸) applies only to the staged copy, never to an
                // identical card sitting in hand. `None` source = unconditional
                // (or the target zone is stated by the condition), no gate.
                if effect.filter().self_target == Some(true) {
                    let owner_zone_ok = match effect.source.map(|z| z.as_str()) {
                        None => true,
                        Some("hand") => self_player.is_some_and(|p| p.hand.cards.contains(&cid)),
                        Some("stage") => self_player.is_some_and(|p| p.stage.stage.contains(&cid)),
                        Some(_) => true,
                    };
                    if !owner_zone_ok {
                        continue;
                    }
                }
                // Aura-shaped discounts (Chika's 「能力を持たないメンバー
                // カードを…登場させるためのコストは1減る」) are re-derived at
                // payment by `calculate_play_cost_reduction` (§2 stage scan,
                // eligibility-checked there) and must NOT also land in the
                // constant map: the map keys on the ability OWNER, so the
                // discount is written onto the aura source (Chika carrying
                // −1) while payment already prices it — and routing it to
                // the targets instead would double-count at payment.
                // Aura discounts belong to the payment path only; the
                // constant map carries self-costs. Skip them here.
                if effect.filter().ability_filter.is_some() {
                    continue;
                }
                let mut ctx =
                    crate::ability::condition::ConditionContext::new_with_self(self, self_player);
                ctx.skip_phase_gate = true;
                let cond_met = effect
                    .condition
                    .as_ref()
                    .is_none_or(|c| ctx.evaluate_condition(c));
                if cond_met {
                    // `i16`: a cost modifier, the same width `ModifierEntry`
                    // stores. The per-unit branch below multiplies by a unit
                    // COUNT, and that product is clamped here rather than
                    // wrapping.
                    let mut value = i16::from(effect.filter().value.unwrap_or(0));

                    // Handle per_unit cost reduction (e.g. "1 per other card in hand").
                    // A sequential leaf may INHERIT the per-unit clause from its
                    // enclosing wrapper rather than declaring it itself.
                    let per_unit_src = if effect.filter().per_unit.unwrap_or(false) {
                        Some(effect)
                    } else {
                        wrapper.filter(|w| w.filter().per_unit.unwrap_or(false))
                    };
                    if let Some(pu) = per_unit_src {
                        // A1/A2: seat from the SOURCE card's owner (computed
                        // above for the gate ctx), never from ambient
                        // master state — this pass runs after the recalc
                        // loop restored `activating_card`, so the old
                        // `resolve_target_player` defaulted every P2
                        // constant's per-unit count to P1's zones (and
                        // P1's to P1 by luck). Unresolvable ⇒ skip leaf.
                        let pu_target = pu.target_name();
                        let pu_player = match (pu_target, owner_in_p1, owner_in_p2) {
                            ("opponent", true, _) => Some(&self.player2),
                            ("opponent", _, true) => Some(&self.player1),
                            ("self", true, _) => Some(&self.player1),
                            ("self", _, true) => Some(&self.player2),
                            _ => self.try_resolve_target_player(pu_target),
                        };
                        let Some(player) = pu_player else {
                            log::error!(
                                "[COST_MOD] unresolvable per-unit target '{pu_target}' for cid={cid} — skipping cost leaf (wrong-player guard)"
                            );
                            continue;
                        };
                        // per_unit_location overrides the counting zone when the
                        // parser determines the per-unit count targets a different
                        // zone than the effect's location (e.g. count stage members
                        // while the cost modifier itself applies to hand cards).
                        let per_unit_loc = pu.filter().per_unit_location.as_deref();
                        let loc2 = pu.filter().location.as_deref();
                        let count_zone = per_unit_loc.or(loc2).unwrap_or(ZoneId::Hand.to_str());
                        let count = if pu.filter().per_unit_aggregate.as_deref().as_deref()
                            == Some("distinct_cost")
                        {
                            // 「コストの異なるメンバーカード1枚につき」 — distinct
                            // effective costs, host-scoped under-member stack.
                            crate::ability::util::distinct_cost_units(
                                pu,
                                player,
                                &self.card_database,
                                &self.mods,
                                cid,
                            )
                        } else if count_zone == "stage" && pu.filter().group_names.as_deref().is_some() {
                            let group_name = pu.group_name();
                            let card_db = &self.card_database;
                            let matches = player
                                .stage
                                .stage
                                .iter()
                                .copied()
                                .filter(|&id| id != -1)
                                .filter(|&id| {
                                    crate::ability::util::card_matches_group_str(
                                        card_db, id, group_name,
                                    )
                                })
                                .count();
                            matches.u8_count()
                        } else if ZoneId::from_str(count_zone) == Some(ZoneId::UnderMember) {
                            // UnderMember is a 2D structure that zone_cards cannot
                            // represent — flatten every stage slot's under-cards,
                            // honoring the group filter (e.g. pb2-006 桜小路きな子:
                            // 「下にある『Liella!』のメンバーカード1枚につき」).
                            let card_db = &self.card_database;
                            let group_name = pu.group_name();
                            let matches = player
                                .stage
                                .under_cards
                                .iter()
                                .flatten()
                                .copied()
                                .filter(|&id| match group_name {
                                    Some(g) => crate::ability::util::card_matches_group_str(
                                        card_db, id, Some(g),
                                    ),
                                    None => true,
                                })
                                .count();
                            log::debug!(
                                "[COST_MOD_PER_UNIT] under_member group={group_name:?} count={matches}"
                            );
                            matches.u8_count()
                        } else {
                            crate::ability::util::zone_cards(player, count_zone)
                                .len()
                                .u8_count()
                        };
                        let per_unit_count = pu.filter().per_unit_count.unwrap_or(1);
                        let exclude_self = pu.filter().exclude_self.unwrap_or(false);
                        let effective = if exclude_self {
                            count.saturating_sub(1)
                        } else {
                            count
                        };
                        // Saturating: a per-unit cost modifier is a count
                        // product, and a large count should clamp rather than
                        // wrap into a small (or negative) cost.
                        value = value.saturating_mul((effective / per_unit_count) as i16);
                        log::debug!("[COST_MOD] cid={} zone={} count={} eff={} per_unit_cnt={} val={} exclude={}",
                            cid, count_zone, count, effective, per_unit_count, value, exclude_self);
                    }
                    log::debug!(
                        "[COST_MOD] cid={} op={:?} val={}",
                        cid,
                        effect.filter().operation .map(|op| op.as_str()),
                        value
                    );

                    let op = effect.operation_typed_or(crate::card::Operation::Add);
                    // One (apply, signed display value, kind) triple per op;
                    // the BonusSource push below is shared (display-only
                    // attribution, read solely by game/display.rs). Unknown
                    // ops warn + skip instead of the old silent `_ => {}`.
                    let (signed_value, source_kind): (i16, &str) = match op {
                        crate::card::Operation::Add => {
                            add_constant_i16(&mut expected, cid, value);
                            (value, "cost")
                        }
                        crate::card::Operation::Subtract => {
                            add_constant_i16(
                                &mut expected,
                                cid,
                                crate::constants::saturate_i16(-i32::from(value)),
                            );
                            (value.saturating_neg(), "cost")
                        }
                        crate::card::Operation::Set => {
                            expected_set.insert(cid, value);
                            (value, "cost_set")
                        }
                        other => {
                            log::warn!(
                                "[COST_MOD] unknown operation '{}' for cid={cid} — skipping",
                                other.as_str()
                            );
                            continue;
                        }
                    };
                    if crate::core::runtime_flags::action_display_enabled() {
                        cost_sources.push(crate::core::game_modifiers::BonusSource::new(
                            cid,
                            ui_text(&effect.text),
                            cid,
                            signed_value,
                            None,
                            ui_kind(source_kind),
                        ));
                    }
                }
                } // for (effect, wrapper) in cost_leaves
            }
        }

        let old_bonuses = core::mem::take(&mut self.mods.constant_cost_bonuses);
        let old_sets = core::mem::take(&mut self.mods.constant_cost_set_bonuses);
        if old_bonuses != expected {
            for (cid, old) in &old_bonuses {
                self.mods.remove_cost_modifier(*cid, *old);
            }
            for (&cid, &new_val) in &expected {
                self.mods.apply_stat_modifier(
                    crate::core::game_modifiers::StatChannel::Cost,
                    cid,
                    crate::core::game_modifiers::Modifier::Add(new_val),
                );
            }
        }
        if old_sets != expected_set {
            for cid in old_sets.keys() {
                self.mods.remove_cost_modifier_set(*cid);
            }
            for (&cid, &new_val) in &expected_set {
                self.mods.apply_stat_modifier(
                    crate::core::game_modifiers::StatChannel::Cost,
                    cid,
                    crate::core::game_modifiers::Modifier::Set(new_val),
                );
            }
        }
        self.mods.constant_cost_bonuses = expected;
        self.mods.constant_cost_set_bonuses = expected_set;
        self.mods.constant_baton_discount_grants = expected_baton;
        self.mods.constant_cost_sources = cost_sources;
    }
}
