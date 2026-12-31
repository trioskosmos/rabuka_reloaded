use super::{AbilityEffect, AbilityResolver, CardDatabase, Choice, ExecutionContext, GameState, MoveSourceContext, Player, ZoneId, util};
#[cfg(feature = "no_std")]
use alloc::{string::{String, ToString}, vec::Vec};

impl AbilityResolver {
    pub(crate) fn prompt_card_selection(
        &mut self,
        zone: &str,
        count: usize,
        can_skip: bool,
        effect: &AbilityEffect,
        filter: &util::CardFilter,
        filtered_indices: Option<Vec<usize>>,
    ) {
        log::debug!(target: "rabuka_engine::ability::move_cards",
            "[SELECTION_PROMPT] zone={} count={} can_skip={} prop={:?} neg={:?} filtered={:?} excl_chars={:?}",
            zone, count, can_skip, filter.card_property, filter.negation, filtered_indices, filter.exclude_characters
        );
        let zone_display = crate::ability::describe::zone_label(Some(zone));
        let zone_display_ja = crate::ability::describe::zone_label_ja(Some(zone));
        let description = if effect.filter().any_number.unwrap_or(false) {
            format!("Select any number of {} from {}", util::card_plural(count), zone_display)
        } else {
            format!("Select {} {} from {}", count, util::card_plural(count), zone_display)
        };
        let description_ja = if effect.filter().any_number.unwrap_or(false) {
            format!("{}から任意枚選択", zone_display_ja)
        } else {
            format!("{}から{}枚選択", zone_display_ja, count)
        };
        self.awaiting.choice = Some(
            Choice::select_cards(zone, count, description, can_skip)
                .description_ja(Some(description_ja))
                .card_type(filter.card_type.map(|s| s.to_string()))
                .cost_limit(filter.cost_limit, effect.filter().cost_limit_operator.map(|s| s.to_string()))
                .cost_total(filter.cost_total, effect.filter().cost_total_operator.map(|s| s.to_string()))
                .group(filter.group.map(|s| s.to_string()))
                .characters(filter.characters.map(|v| v.to_vec()))
                .target_player_id(Some(
                    effect.filter().action_by .as_ref() .map(|s| -> &str { s }).map(|ab| {
                        if ab == "opponent" { "opponent".to_string() } else { "self".to_string() }
                    }).unwrap_or_else(|| "self".to_string()),
                ))
                .filtered_indices(filtered_indices)
                .destination(effect.destination.map(|s| s.to_string()))
                .discard_remaining(effect.filter().discard_remaining)
                .build(),
        );
        self.in_flight.execution_context = ExecutionContext::SingleEffect { effect_index: 0 };
    }

    #[allow(clippy::too_many_arguments)]
pub(crate) fn take_cards_from_standard_zone(
        &mut self,
        player: &mut Player,
        card_db: &CardDatabase,
        zone_name: &str,
        filter: &util::CardFilter,
        count: usize,
        is_all: bool,
        behavior: util::InsufficientBehavior,
        can_skip: bool,
        effect: &AbilityEffect,
        activating_card_id: Option<i16>,
        reference_effective_costs: Option<&[(i16, u8)]>,
    ) -> Result<Option<Vec<i16>>, String> {
        // `zone_cards` borrows the zone's card slice directly.
        // The old `zone_card_ids` cloned it into an owned `Vec`
        // ("avoids borrow issues") that nothing here needed: every
        // read (`len`, `matching_indices`, `resolve_selection`)
        // ends before the first `&mut player` use
        // (`zone_remove_at_indices`), so NLL releases the borrow.
        // One allocation per standard-zone move source, gone.
        let cards = util::zone_cards(player, zone_name);
        log::debug!(target: "rabuka_engine::ability::move_cards",
            "[TAKE_SOURCE] owner={} zone={} available={} count={} all={} can_skip={} self_only={}",
            player.id, zone_name, cards.len(), count, is_all, can_skip, effect.is_self_target()
        );
        log::trace!(target: "rabuka_engine::ability::move_cards", "[TAKE_SOURCE_CARDS] ids={:?}", cards);
        let filtered_indices = util::matching_indices(&cards, card_db, filter, false);
        // 「名前の異なる…3枚」on a PROMPTED move (PL!S-pb2-026-N's
        // waitroom cost): dedupe the candidate set by printed name,
        // mirroring the hand-cost path, so a same-name pair can never
        // be offered — post-pick validation alone would let the pair
        // through once a prompt exists.
        let filtered_indices = if util::distinct_should_dedupe(effect.filter().distinct.as_deref().copied()) {
            let deduped = util::dedupe_by_normalized_name(&filtered_indices, |&i| cards[i], card_db);
            log::debug!(
                "[TAKE_SOURCE] distinct dedupe {} -> {} candidates",
                filtered_indices.len(),
                deduped.len()
            );
            deduped
        } else {
            filtered_indices
        };
        // Q351: `cost_reference: previous_moved_card` steps price
        // candidates at their LIVE cost, under the effect's own operator
        // ("=" for Miracreation's 「同じコスト」; "<" for the retrieve-a-
        // cheaper-member shape, where equality would filter out every
        // legal candidate). The resolved limit is the
        // referenced card's printed cost (the ruling treats the returned
        // member as its printed 20), but a hand candidate counts at its
        // effective cost — 姫芽 at 18 with another Miracula staged must
        // not be offered as a 20-cost deploy. Recompute the candidate set
        // from a cost-blind clone of the filter and keep exactly the
        // effective-cost matches; the prompt likewise carries no printed
        // cost limit, so resume-time validation cannot re-admit a
        // printed-only match.
        if let Some(effective_costs) = reference_effective_costs {
            if let Some(limit) = filter.cost_limit {
                let mut cost_blind = filter.clone();
                cost_blind.cost_limit = None;
                cost_blind.cost_operator = None;
                cost_blind.cost_limit_min = None;
                cost_blind.cost_limit_max = None;
                cost_blind.cost_values = None;
                let operator = effect.filter().cost_limit_operator
                    .map(|op| op.as_str())
                    .unwrap_or("=");
                let mut effective_indices: Vec<usize> =
                    util::matching_indices(&cards, card_db, &cost_blind, false)
                        .into_iter()
                        .filter(|&i| {
                            effective_costs
                                .iter()
                                .find(|(cid, _)| *cid == cards[i])
                                .map(|(_, eff)| *eff)
                                .is_some_and(|eff| {
                                    util::compare_with_operator(operator, eff, limit)
                                        .unwrap_or(eff <= limit)
                                })
                        })
                        .collect();
                if util::distinct_should_dedupe(effect.filter().distinct.as_deref().copied()) {
                    effective_indices = util::dedupe_by_normalized_name(
                        &effective_indices,
                        |&i| cards[i],
                        card_db,
                    );
                }
                log::debug!(
                    "[Q351] cost_reference equality: limit={} effective_candidates={:?} (printed candidates were {:?})",
                    limit,
                    effective_indices,
                    filtered_indices
                );
                if effective_indices.is_empty() {
                    return Ok(Some(Vec::new()));
                }
                // Mirror the generic path's insufficient/is_all shapes
                // (corpus cost_reference steps are all count-1 today, but
                // the branch must not demand `count` picks from fewer
                // candidates, nor prompt for an all-take).
                if is_all {
                    return Ok(Some(util::zone_remove_at_indices(
                        player,
                        zone_name,
                        &effective_indices,
                    )));
                }
                if effective_indices.len() < count {
                    if can_skip {
                        let available = effective_indices.len();
                        self.prompt_card_selection(
                            zone_name,
                            available,
                            can_skip,
                            effect,
                            &cost_blind,
                            Some(effective_indices),
                        );
                        return Ok(None);
                    }
                    return Ok(Some(Vec::new()));
                }
                if effective_indices.len() == count && !is_all && !can_skip {
                    return Ok(Some(util::zone_remove_at_indices(
                        player,
                        zone_name,
                        &effective_indices,
                    )));
                }
                self.prompt_card_selection(
                    zone_name,
                    count,
                    can_skip,
                    effect,
                    &cost_blind,
                    Some(effective_indices),
                );
                return Ok(None);
            }
        }
        let prompt_count = match util::resolve_selection(
            &cards, card_db, activating_card_id, count, is_all, filter,
            effect.is_self_target(), behavior, false,
        )? {
            // `can_skip` means the printed text says 「〜してもよい」: the skip
            // must be OFFERED even when the move takes everything (`is_all`) -
            // otherwise an optional all-move could only be taken, never
            // declined (PL!HS-bp6-031-L emptied the whole waitroom onto the
            // deck bottom with no prompt). Only the non-skippable all-take
            // resolves immediately.
            util::SelectionOutcome::Exact(indices) if can_skip && !indices.is_empty() => {
                indices.len()
            }
            util::SelectionOutcome::Exact(indices) => {
                return Ok(Some(util::zone_remove_at_indices(player, zone_name, &indices)));
            }
            util::SelectionOutcome::Prompt => count,
            util::SelectionOutcome::Skip if can_skip && !filtered_indices.is_empty() => filtered_indices.len(),
            util::SelectionOutcome::Skip => return Ok(Some(vec![])),
        };
        self.prompt_card_selection(zone_name, prompt_count, can_skip, effect, filter, Some(filtered_indices));
        Ok(None)
    }

    pub(crate) fn optional_gate_source(zone: ZoneId) -> bool {
        matches!(zone, ZoneId::Deck | ZoneId::DeckTop | ZoneId::DeckBottom | ZoneId::EnergyDeck)
            || zone.equivalent(&ZoneId::Energy)
    }

    fn ask_optional_move_gate(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
        source_zone: ZoneId,
        description_en: &str,
        description_ja: &str,
    ) -> bool {
        if !effect.optional.unwrap_or(false) || !Self::optional_gate_source(source_zone) {
            return false;
        }
        let decided = gs.ability_queue.current_entry()
            .and_then(|e| e.conditional_choice.as_ref()).is_some();
        if decided {
            return false;
        }
        let gate_target = effect.target.as_deref().unwrap_or("self");
        let Some(player) = gs.try_resolve_target_player(gate_target) else {
            return false;
        };
        let available = match source_zone {
            ZoneId::EnergyDeck => player.energy_deck.cards.len(),
            ZoneId::Deck | ZoneId::DeckTop | ZoneId::DeckBottom => player.main_deck.cards.len(),
            z if z.equivalent(&ZoneId::Energy) => player.energy_zone.cards.len(),
            _ => usize::MAX,
        };
        if available == 0 {
            log::debug!(target: "rabuka_engine::ability::move_cards",
                "[OPTIONAL_GATE] source {:?} has no cards for {} -> skipping pay/skip gate",
                source_zone, description_en
            );
            return false;
        }
        self.emit_pay_skip_gate(
            gs,
            Some(crate::ability::types::ChoiceRoute::PayOptionalCost),
            description_en.to_string(),
            description_ja.to_string(),
            true,
            Some(vec!["No".to_string(), "Yes".to_string()]),
        );
        true
    }

    pub(crate) fn gate_optional_source(
        &mut self,
        gs: &mut GameState,
        c: &MoveSourceContext,
        source_zone: ZoneId,
    ) -> bool {
        let (description_en, description_ja) = match source_zone {
            ZoneId::Deck => ("Place top card of deck to waiting room?", "山札の上を控え室に置きますか？"),
            ZoneId::DeckBottom => ("Place bottom card of deck to waiting room?", "山札の下を控え室に置きますか？"),
            ZoneId::EnergyDeck => ("Place energy card(s) from the energy deck?", "エネルギーデッキからエネルギーを置きますか？"),
            z if z.equivalent(&ZoneId::Energy) => ("Move an energy card from the energy zone to the energy deck?", "エネルギー置き場のエネルギーをエネルギーデッキに置きますか？"),
            _ => return false,
        };
        self.ask_optional_move_gate(gs, c.effect, source_zone, description_en, description_ja)
    }
}