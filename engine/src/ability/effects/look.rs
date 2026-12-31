use crate::core::constants::CountCast;
use super::super::enums::ZoneId;
use super::super::resolver::AbilityResolver;
use super::super::types::{Choice, ChoiceRoute, ExecutionContext, LookAndSelectStep};
use super::super::util;
use crate::ability::queue::ConditionalChoice;
use crate::card::{AbilityEffect, AbilityFilter};
use crate::game_state::GameState;
use crate::HashMap;
#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};

impl AbilityResolver {
    /// Indices into `looked_at` matching the select action: non-empty
    /// `options` override the filter (OR across options, type override
    /// ignored there); otherwise the action's own filter applies —
    /// conjuncted with `type_override` (the or-card-types winner) when
    /// present — or everything when unfiltered and no override.
    /// THE shared matching computation for every looked-at selection
    /// prompt (X13): `offer_looked_at_selection` passes `None`,
    /// `execute_select_cards` passes its or-card-type winner.
    /// Collapses the two copy-pasted filter blocks (empty-options and
    /// missing-options took the identical path).
    fn looked_at_matching_indices(
        looked_at: &[i16],
        card_db: &crate::card::CardDatabase,
        select_action: &AbilityEffect,
        type_override: Option<&str>,
    ) -> Vec<usize> {
        // Compute which looked-at card indices match the filter.
        // Keep ALL cards in looked_at_cards — non-matching ones appear
        // greyed out in the choice. filtered_indices restricts selection.
        if let Some(opts) = &select_action.filter().options.as_deref() {
            if !opts.is_empty() {
                return looked_at
                    .iter()
                    .enumerate()
                    .filter(|&(_, &card_id)| {
                        opts.iter().any(|opt| {
                            let f = super::util::CardFilter::from_effect(opt);
                            f.matches(card_db, card_id, false)
                        })
                    })
                    .map(|(i, _)| i)
                    .collect();
            }
        }
        let filter = super::util::CardFilter::from_effect(select_action);
        if !filter.has_filter() && type_override.is_none() {
            return (0..looked_at.len()).collect();
        }
        looked_at
            .iter()
            .enumerate()
            .filter(|&(_, &card_id)| {
                type_override
                    .is_none_or(|ct| util::card_matches_type(card_db, card_id, Some(ct)))
                    && filter.matches(card_db, card_id, false)
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// Resolve the remainder destination for a zero-match
    /// look-and-select pool: an explicit `remainder_destination`
    /// wins, then `discard_remaining` (waitroom), then deck top.
    /// `parent` is the enclosing look_and_select effect, consulted
    /// only when the select action itself carries no field (legacy
    /// effects that put them on the parent). Every real card that
    /// can reach a zero-match branch says 「残りを控え室に置く」
    /// (`discard_remaining`), but a filter card that instead
    /// returns the rest to the deck must not silently dump them
    /// into the waitroom.
    fn resolve_remainder_destination(
        select_action: &AbilityEffect,
        parent: Option<&AbilityEffect>,
    ) -> (String, bool) {
        let remainder_dest = select_action.filter().remainder_destination.as_deref()
            .or_else(|| parent.and_then(|p| p.filter().remainder_destination.as_deref()))
            .map(str::to_string);
        let discard_remaining = select_action.filter().discard_remaining
            .or_else(|| parent.and_then(|p| p.filter().discard_remaining))
            .unwrap_or(true);
        let dest_zone = if let Some(ref rd) = remainder_dest {
            rd.clone()
        } else if discard_remaining {
            ZoneId::Discard.to_str().to_string()
        } else {
            ZoneId::DeckTop.to_str().to_string()
        };
        (dest_zone, discard_remaining)
    }

    /// Place the looked-at pool into `dest_zone` and record the
    /// movement so each_time watchers (e.g. Hazuki Ren ab#1,
    /// PL!SP-bp5-005-R＋) see the placement. A bare
    /// `waitroom.add_card` records no movement event, which is
    /// why the pool must go through `place_card_in_zone` +
    /// `finalize_card_movement` — the same pair the normal
    /// selection path (move/handlers.rs) uses.
    fn place_and_record_looked_at_pool(
        &mut self,
        gs: &mut GameState,
        dest_zone: &str,
        discard_remaining: bool,
        player_target: &str,
    ) {
        let cards = core::mem::take(&mut gs.looked_at_cards);
        for &card_id in &cards {
            util::place_card_in_zone_checked(gs, player_target, card_id, dest_zone, None, false, 1);
        }
        if discard_remaining {
            let source = self
                .carried
                .looked_at_origin
                .clone()
                .unwrap_or_else(|| ZoneId::DeckTop.to_str().to_string());
            self.finalize_card_movement(gs, &cards, dest_zone, &source, &None, None);
        }
    }

    /// No looked-at card matched: route the whole pool to the effect's
    /// remainder destination and queue the followup action, if any.
    /// Always handles the answer (caller returns early).
    fn discard_unmatched_looked_at(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
        select_action: &AbilityEffect,
    ) {
        let (dest_zone, discard_remaining) =
            Self::resolve_remainder_destination(select_action, Some(effect));
        log::warn!(
            "[look] no matching cards among {} looked-at; sending all to {} (effect: {})",
            gs.looked_at_cards.len(),
            dest_zone,
            effect.text
        );
        let player_target = effect.target_name();
        self.place_and_record_looked_at_pool(
            gs,
            &dest_zone,
            discard_remaining,
            player_target,
        );
        if let Some(followup) = effect.followup_action() {
            let mut existing = gs.ability_queue.take_pending_actions();
            existing.push(followup.as_ref().clone());
            gs.ability_queue.set_pending_actions(existing);
        }
    }

    /// Offer the looked-at selection choice (or discard-and-continue when
    /// nothing matches). Extracted from `execute_look_and_select`.
    fn offer_looked_at_selection(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
        select_action: &AbilityEffect,
    ) -> Result<(), String> {
        let any_number = select_action.filter().any_number.unwrap_or(false);
        log::debug!(
            "[LOOK_SELECT] offer per_unit={:?} has_look_action={} select_count={:?} any_number={}",
            effect.filter().per_unit,
            effect.look_action().is_some(),
            select_action.count,
            any_number
        );
        // NOTE: per-unit LookAndSelect scales the LOOK count only
        // (resolve_look_count, Q362); the take count is never scaled
        // here or in the sequential pipeline. This direct path only
        // runs with empty normalized steps.
        let count = select_action.count.unwrap_or(1);
        let optional = select_action.optional.unwrap_or(false);
        // Fresh pool, fresh cap: the cumulative "how many has this look already
        // taken" counter starts at zero here, because the re-prompts that follow
        // are built elsewhere (move/mod.rs) and would otherwise inherit the
        // previous look's tally.
        self.carried.looked_at_taken = 0;
        self.carried.looked_at_taken_series.clear();

        let card_db = &gs.card_database;
        let total_count = gs.looked_at_cards.len();

        let matching_indices =
            Self::looked_at_matching_indices(&gs.looked_at_cards, card_db, select_action, None);

        let matching_count = matching_indices.len();
        if matching_count == 0 {
            self.discard_unmatched_looked_at(gs, effect, select_action);
            return Ok(());
        }
        let is_max = select_action.max.unwrap_or(false);
        let max_select = if any_number {
            matching_count
        } else {
            core::cmp::min(count as usize, matching_count)
        };

        let description = if any_number {
            format!(
                "Select any number of {} from the {} looked-at {} (or skip)",
                util::card_plural(total_count),
                total_count,
                util::card_plural(total_count)
            )
        } else if is_max || optional {
            format!(
                "Select up to {} {} from the {} looked-at {} (or skip)",
                max_select,
                util::card_plural(max_select as usize),
                total_count,
                util::card_plural(total_count)
            )
        } else {
            format!(
                "Select {} {} from the {} looked-at {}",
                max_select,
                util::card_plural(max_select as usize),
                total_count,
                util::card_plural(total_count)
            )
        };

        let desc_ja = if any_number {
            format!(
                "確認した{}枚のカードから好きな枚数を選択（スキップ可）",
                total_count
            )
        } else if is_max || optional {
            format!(
                "確認した{}枚のカードから最大{}枚を選択（スキップ可）",
                total_count, max_select
            )
        } else {
            format!(
                "確認した{}枚のカードから{}枚を選択",
                total_count, max_select
            )
        };
        let choice = Choice::select_cards(
            ZoneId::LookedAt.to_str(),
            max_select,
            description.clone(),
            optional || is_max || any_number,
        )
        .description_ja(Some(desc_ja))
        .card_type(select_action.filter().card_type.as_ref().map(|s| s.to_string()))
        .cost_limit(
            select_action.filter().cost_limit,
            select_action.filter().cost_limit_operator
                .map(|s| s.to_string()),
        )
        .group(
            select_action.filter().group_names.as_deref()
                .as_ref()
                .and_then(|v| v.first().cloned()),
        )
        .characters(select_action.filter().characters.as_deref().cloned())
        .filtered_indices(Some(matching_indices))
        .build();
        self.awaiting.choice = Some(choice);
        self.in_flight.execution_context = ExecutionContext::LookAndSelect {
            step: LookAndSelectStep::Select {
                count: max_select,
                max_per_group: select_action.filter().per_group_count,
            },
        };

        Ok(())
    }

    pub fn execute_look_and_select(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        self.owner.executing = Some(effect.clone());

        if let Some(ref look_action) = effect.look_action() {
            self.execute_effect(gs, look_action)?;
        }

        if let Some(ref select_action) = effect.select_action() {
            return self.offer_looked_at_selection(gs, effect, select_action);
        }
        Ok(())
    }
    /// Revealable card count for a source zone (hand / looked-at / deck).
    fn reveal_available(
        player: &crate::player::Player,
        looked_at_len: usize,
        source: &str,
    ) -> usize {
        // Support player selection for reveal: when count allows choice, prompt instead of auto-revealing all
        match ZoneId::from_str(source) {
            Some(ZoneId::Hand) => player.hand.cards.len(),
            Some(ZoneId::LookedAt) => looked_at_len,
            Some(ZoneId::Deck) | Some(ZoneId::DeckTop) => player.main_deck.cards.len(),
            _ => 0,
        }
    }

    /// Offer the reveal-count choice. Reads the current effect for
    /// cost/group/character/picker metadata, then parks the prompt.
    /// Always handles the answer (caller returns early).
    fn offer_reveal_choice(
        &mut self,
        source: &str,
        target: &str,
        card_type: Option<&str>,
        blind: bool,
        choices_count: usize,
        allow_skip: bool,
    ) {
        let desc_en = format!(
            "Select {} to reveal from {}",
            util::card_plural(choices_count),
            crate::ability::describe::zone_label(Some(source))
        );
        let desc_ja = format!(
            "{}から公開するカードを選択",
            crate::ability::describe::zone_label_ja(Some(source))
        );
        let cost_limit = self
            .owner.executing
            .as_ref()
            .and_then(|e| e.filter().cost_limit);
        let cost_limit_operator = self
            .owner.executing
            .as_ref()
            .and_then(|e| e.filter().cost_limit_operator)
            .map(|s| s.to_string());
        let group = self
            .owner.executing
            .as_ref()
            .and_then(|e| e.filter().group_names.as_deref())
            .and_then(|v| v.first().cloned());
        let characters = self
            .owner.executing
            .as_ref()
            .and_then(|e| e.filter().characters.as_deref().cloned());
        let picker = self
            .owner.executing
            .as_ref()
            .and_then(|e| e.filter().picker .as_ref() .map(|s| -> &str { s }))
            .map(|s| s.to_string());
        self.awaiting.choice = Some(
            Choice::select_cards(source.to_string(), choices_count, desc_en, allow_skip)
                .description_ja(Some(desc_ja))
                .card_type(card_type.map(|s| s.to_string()))
                .cost_limit(cost_limit, cost_limit_operator)
                .group(group)
                .characters(characters)
                .target_player_id(Some(target.to_string()))
                .blind(blind)
                .is_reveal(true)
                .picker(picker)
                .build(),
        );
        self.in_flight.execution_context = ExecutionContext::SingleEffect { effect_index: 0 };
    }

    #[allow(clippy::too_many_arguments)]
pub fn execute_reveal(
        &mut self,
        gs: &mut GameState,
        source: &str,
        count: u8,
        target: &str,
        card_type: Option<&str>,
        heart_colors: &[String],
        blind: bool,
    ) -> Result<(), String> {
        let require_all_heart_colors = self
            .owner.executing
            .as_ref()
            .and_then(|e| e.filter().require_all_heart_colors)
            .unwrap_or(false);
        let card_db = gs.card_database.clone();
        let any_number = self
            .owner.executing
            .as_ref()
            .is_some_and(|e| e.filter().any_number.unwrap_or(false));
        let looked_at_len = gs.looked_at_cards.len();
        let player = gs.try_resolve_target_player(target).ok_or_else(|| format!("unresolvable target '{target}' — refusing (wrong-player guard)"))?;

        let available = Self::reveal_available(player, looked_at_len, source);

        log::debug!(
            "DEBUG: execute_reveal - source: {}, available: {}, count: {}, any_number: {}",
            source,
            available,
            count,
            any_number
        );

        if (ZoneId::from_str(source) == Some(ZoneId::Hand)
            || ZoneId::from_str(source) == Some(ZoneId::LookedAt))
            && available > 0
        {
            let current_effect = self.owner.executing.as_ref();
            let is_max = current_effect.is_some_and(|e| e.max.unwrap_or(false));
            let is_optional = current_effect.is_some_and(|e| e.optional.unwrap_or(false));

            log::debug!("DEBUG: is_max: {}, is_optional: {}", is_max, is_optional);

            // Create choice if max=true (up to X cards) or optional, or if count < available
            if is_max || is_optional || count == 0 || count < available.u8_count() {
                let choices_count = if any_number {
                    available
                } else {
                    count as usize
                };
                let allow_skip = any_number || is_optional || is_max;

                log::debug!(
                    "DEBUG: Creating choice - choices_count: {}, allow_skip: {}",
                    choices_count,
                    allow_skip
                );

                self.offer_reveal_choice(
                    source,
                    target,
                    card_type,
                    blind,
                    choices_count,
                    allow_skip,
                );
                return Ok(());
            } else {
                log::debug!("DEBUG: Not creating choice - conditions not met");
            }
        } else {
            log::debug!("DEBUG: Not creating choice - source not supported or no available cards");
        }

        let card_ids: Vec<i16> = {
            match ZoneId::from_str(source) {
                Some(ZoneId::Hand) => player.hand.cards.iter().copied().collect(),
                Some(ZoneId::Deck) | Some(ZoneId::DeckTop) => {
                    let take_count = count.min(player.main_deck.cards.len().u8_count()) as usize;
                    // Peek only — don't drain from deck here. The card stays
                    // in the deck until the conditional move_cards consumes it.
                    // If the condition fails, the card remains on top of the
                    // deck (the parenthetical "nothing happens" behavior).
                    player.main_deck.cards[..take_count].to_vec()
                }
                Some(ZoneId::LookedAt) => Self::filter_select_candidates(
                    &gs.looked_at_cards,
                    &card_db,
                    card_type,
                    heart_colors,
                    require_all_heart_colors,
                ),
                _ => vec![],
            }
        };

        log::debug!(
            "[REVEAL_PUSH] source={} ids={:?} revealed_before={} looked_before={}",
            source,
            card_ids,
            gs.revealed_cards.len(),
            gs.looked_at_cards.len()
        );
        let reveal_src = gs.current_ability_source_card_id();
        let owner = util::target_player_index(target, gs.ability_master_id());
        // Before pushing a fresh deck reveal, drop any stale `RevealType::Ability`
        // entries left behind by a DIFFERENT earlier ability (e.g. Umi's opponent
        // hand reveal before Maki's deck-top reveal-and-sweep). Keep reveals from
        // the SAME ability (reveal-until loops) and all Yell/ReYell entries.
        if matches!(source, "deck_top" | "deck" | "deck_bottom") && !gs.revealed_cards.is_empty() {
            let mut pruned = 0usize;
            let mut i = gs.revealed_cards.len();
            while i > 0 {
                i -= 1;
                let stale = gs.revealed_card_meta.get(i).is_some_and(|m| {
                    matches!(m.reveal_type, crate::game_state::RevealType::Ability)
                        && m.source != reveal_src
                });
                if stale {
                    gs.revealed_cards.remove(i);
                    if i < gs.revealed_card_meta.len() {
                        gs.revealed_card_meta.remove(i);
                    }
                    pruned += 1;
                }
            }
            if pruned > 0 {
                log::debug!(
                    "[REVEAL_PRUNE_STALE] source={} reveal_src={:?} pruned={} remaining={}",
                    source,
                    reveal_src,
                    pruned,
                    gs.revealed_cards.len()
                );
            }
        }
        for card_id in &card_ids {
            gs.push_revealed_card(
                *card_id,
                reveal_src,
                false,
                owner,
                crate::game_state::RevealType::Ability,
            );
        }

        log::debug!(
            "[REVEAL_PUSH_DONE] revealed_after={}",
            gs.revealed_cards.len()
        );
        if !card_ids.is_empty() {
            let names: Vec<String> = card_ids
                .iter()
                .filter_map(|id| card_db.get_card(*id))
                .map(|c| c.name.to_string())
                .collect();
            let turn = gs.turn_number;
            let master = gs.ability_master_id();
            let player_label = super::util::try_target_player_label(target, master).unwrap_or("?");
            gs.push_rule_log_fmt(format_args!(
                "[Turn {}] {} [[log_reveal_zone:source={}]] » {}",
                turn,
                player_label,
                source,
                names.join(", ")
            ));
        }

        Ok(())
    }
    /// Zone pool for a select-from-zone effect. Read-only over the player
    /// plus the looked-at / revealed / already-selected pools.
    /// (`execute_select` resolves the player immutably for this step, so
    /// all inputs borrow shared.)
    fn collect_select_candidates(
        player: &crate::player::Player,
        looked_at: &[i16],
        revealed: &[i16],
        selected: &[i16],
        source: &str,
        count: usize,
        whole_deck: bool,
    ) -> Vec<i16> {
        match ZoneId::from_str(source) {
            Some(ZoneId::Hand) => player.hand.cards.iter().copied().collect(),
            // Deck selects normally offer only the top `count` cards
            // (look-style). A DISTINCT name choice (idx591: 「名前を1つ
            // 選ぶ」) scans the WHOLE deck and dedupes by name below —
            // the corpus's only deck-source select is that shape.
            Some(ZoneId::Deck) => {
                if whole_deck {
                    player.main_deck.cards.iter().copied().collect()
                } else {
                    player.main_deck.cards.iter().take(count).copied().collect()
                }
            }
            Some(ZoneId::Discard) | Some(ZoneId::Waitroom) => {
                player.waitroom.cards.iter().copied().collect()
            }
            Some(ZoneId::Stage) => player
                .stage
                .stage
                .iter()
                .filter(|&&id| id != -1)
                .copied()
                .collect(),
            Some(ZoneId::LookedAt) => looked_at.to_vec(),
            Some(ZoneId::LiveCardZone) => player.live_card_zone.cards.iter().copied().collect(),
            Some(ZoneId::SelectedCards) => selected.to_vec(),
            Some(ZoneId::RevealedCards) => revealed.to_vec(),
            _ => vec![],
        }
    }

    /// Type + heart-color filter over select candidates. Shared by
    /// `execute_select` (filter from the effect) and the `execute_reveal`
    /// looked-at path (filter from explicit parameters).
    fn filter_select_candidates(
        card_ids: &[i16],
        card_db: &crate::card::CardDatabase,
        card_type: Option<&str>,
        heart_colors: &[String],
        require_all_heart_colors: bool,
    ) -> Vec<i16> {
        card_ids
            .iter()
            .filter(|&&card_id| {
                super::util::card_matches_type(card_db, card_id, card_type) && {
                    if heart_colors.is_empty() {
                        true
                    } else if require_all_heart_colors {
                        super::util::card_matches_all_heart_colors(card_db, card_id, heart_colors)
                    } else {
                        super::util::card_matches_heart_colors(card_db, card_id, heart_colors)
                    }
                }
            })
            .copied()
            .collect()
    }

    /// Clamp the select count against the pool. Returns `None` when there
    /// is nothing to offer (caller returns early): zero count, empty pool,
    /// or a distinct shortfall (Q118 — lets conditional sequentials detect
    /// the failure instead of offering an impossible choice).
    fn clamp_select_count(pool_len: usize, count: u8, distinct: bool) -> Option<u8> {
        if count == 0 || pool_len == 0 {
            return None;
        }
        // Q118: If distinct filter reduced available cards below the required count,
        // bail out so conditional sequential effects can detect the failure.
        // Only applies when distinct constraint is active — regular selects
        // (e.g. "pick up to N" where N > available) should still proceed.
        if distinct && pool_len < count as usize {
            return None;
        }
        Some(count.min(pool_len.u8_count()))
    }

    /// Index mapping for the select prompt: stage positions map back to
    /// stage slots; distinct-filtered or discard-narrowed pools map back to
    /// the source pool; otherwise the prompt addresses the pool directly.
    fn select_filtered_indices(
        gs: &mut GameState,
        source: &str,
        target: &str,
        card_ids: &[i16],
        distinct: bool,
    ) -> Option<Vec<usize>> {
        if ZoneId::from_str(source) == Some(ZoneId::Stage) {
            let looked = gs.looked_at_cards.clone();
            let stage = gs.try_resolve_target_player_mut(target)?.stage.stage;
            Some(
                looked
                    .iter()
                    .filter_map(|&id| stage.iter().position(|&sid| sid == id))
                    .collect(),
            )
        } else if distinct
            || (gs.looked_at_cards.len() < card_ids.len()
                && ZoneId::from_str(source) == Some(ZoneId::Discard))
        {
            let looked = gs.looked_at_cards.clone();
            // C9: skip ids absent from the pool (the Stage branch above
            // and the ability-filtered remap below both filter_map) —
            // `unwrap_or(0)` offered card_ids[0] under an unknown
            // looked card's identity and left the real card unofferable.
            Some(
                looked
                    .iter()
                    .filter_map(|&id| card_ids.iter().position(|&cid| cid == id))
                    .collect(),
            )
        } else {
            None
        }
    }

    /// Build the select-cards prompt for `execute_select`.
    fn build_select_choice(
        source: &str,
        count: u8,
        optional: bool,
        effect: &AbilityEffect,
        filtered_indices: Option<Vec<usize>>,
        target: &str,
    ) -> Choice {
        let desc_en = format!(
            "Select {} {} from {}",
            count,
            util::card_plural(count as usize),
            crate::ability::describe::zone_label(Some(source))
        );
        let desc_ja = format!(
            "{}から{}枚のカードを選択",
            crate::ability::describe::zone_label_ja(Some(source)),
            count
        );
        Choice::select_cards(source.to_string(), count as usize, desc_en, optional)
            .description_ja(Some(desc_ja))
            .card_type(effect.filter().card_type.as_ref().map(|s| s.to_string()))
            .cost_limit(
                effect.filter().cost_limit,
                effect.filter().cost_limit_operator.map(|s| s.to_string()),
            )
            // ONLY when the print names one group. With an OR-list
            // (「『Sunny Passion』のメンバーカードか…『Liella!』の…」) the
            // pool is already narrowed by the full CardFilter, and carrying
            // just the first group made the action generator reject a card
            // that qualified through the second clause.
            .group(effect.filter().group_names.as_deref().as_ref().and_then(|v| {
                if v.len() == 1 {
                    v.first().cloned()
                } else {
                    None
                }
            }))
            .characters(effect.filter().characters.as_deref().cloned())
            .filtered_indices(filtered_indices)
            .target_player_id(Some(target.to_string()))
            .is_select_action(true)
            .build()
    }

    pub fn execute_select(
        &mut self,
        gs: &mut GameState,
        source: &str,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        log::debug!(
            "[SELECT_ENTER] source={} revealed_len={} looked_len={}",
            source,
            gs.revealed_cards.len(),
            gs.looked_at_cards.len()
        );
        // Handle or_card_types (type choice, e.g. Honoka: pick live_card or member_card)
        let chosen_card_type: Option<String> = if let Some(result) = self.handle_or_card_types(gs, effect) {
            if result == "offered" {
                return Ok(());
            }
            Some(result)
        } else {
            None
        };

        let ct_binding = effect.filter().card_type.as_ref();
        let card_type = chosen_card_type
            .as_deref()
            .or(ct_binding.map(|ct| ct.as_card_str()));
        let count = effect
            .count
            .or_else(|| {
                effect.filter().dynamic_count.as_deref()
                    .as_ref()
                    .and_then(|dc| self.resolve_dynamic_count(gs, dc).into())
            })
            .unwrap_or(1);
        // 「N枚まで選ぶ」 is "up to N" — and rule 1.3.5 makes 0 a legal choice for any
        // stated number, so a `max` select must always offer the skip. Without the
        // `max` term, PL!S-cl1-012-CL's 「…を1枚まで選び」 forced the player to take a
        // card; every other max-select path (look.rs's own look-and-select, the
        // change_state max path) already treats `max` as skippable.
        let optional = effect.optional.unwrap_or(false) || effect.max.unwrap_or(false);
        let card_db = gs.card_database.clone();
        let target = effect.target_name().to_string();
        let player = gs.try_resolve_target_player(&target).ok_or_else(|| format!("unresolvable target '{target}' — refusing (wrong-player guard)"))?;

        let card_ids: Vec<i16> = Self::collect_select_candidates(
            player,
            &gs.looked_at_cards,
            &gs.revealed_cards,
            &self.selection.cards,
            source,
            count as usize,
            effect.filter().distinct.as_deref().copied().is_some(),
        );

        let filtered: Vec<i16> = Self::filter_select_candidates(
            &card_ids,
            &card_db,
            card_type,
            effect.filter().heart_colors.as_slice(),
            effect.filter().require_all_heart_colors.unwrap_or(false),
        );

        if let Some(distinct) = effect.filter().distinct.as_deref().copied() {
            let distinct_filter = super::util::filter_from_parts_full(
                None,
                None,
                None,
                None,
                None,
                None,
                Some(distinct),
                None,
                None,
                None,
                None,
            );
            let distinct_indices =
                super::util::filter_distinct(&filtered, &card_db, &distinct_filter, false);
            gs.looked_at_cards = distinct_indices.iter().map(|&i| filtered[i]).collect();
        } else {
            gs.looked_at_cards = filtered.into();
        }

        // Apply CardFilter::from_effect for all remaining filters
        let filter = super::util::CardFilter::from_effect(effect);
        gs.looked_at_cards
            .retain(|id| filter.matches(&card_db, *id, false));

        // Effect-level 「…能力を持たない」 (e.g. 黒澤ダイヤ ab#0: pick an Aqours
        // live WITHOUT a ライブ開始時 ability). CardFilter does not carry
        // `ability_filter`, so filter the candidate pool here; otherwise the
        // first live in the zone is offered whatever ability it prints.
        let mut ability_filtered = false;
        if let Some(af) = effect.filter().ability_filter {
            ability_filtered = true;
            let excluded = effect.filter().ability_filter_triggers.as_deref();
            let has_triggered_ability = |cid: i16| {
                card_db.get_card(cid).is_some_and(|c| {
                    c.abilities.iter().any(|ar| {
                        ar.with_ability(|ability| {
                            ability.triggers.as_ref().is_some_and(|t| {
                                excluded
                                    .as_ref()
                                    .is_some_and(|ets| ets.iter().any(|et| t.starts_with(&et[..])))
                            })
                        })
                    })
                })
            };
            log::debug!(
                "[SELECT_ABILITY_FILTER] filter={:?} triggers={:?} before={:?}",
                af,
                excluded,
                gs.looked_at_cards
            );
            gs.looked_at_cards.retain(|cid| match af {
                AbilityFilter::NoAbilityType => !has_triggered_ability(*cid),
                AbilityFilter::HasAbilityType => has_triggered_ability(*cid),
                AbilityFilter::NoAbility => card_db
                    .get_card(*cid)
                    .is_none_or(|c| c.abilities.is_empty()),
                AbilityFilter::HasAbility => card_db
                    .get_card(*cid)
                    .is_some_and(|c| !c.abilities.is_empty()),
            });
            log::debug!(
                "[SELECT_ABILITY_FILTER] after={:?}",
                gs.looked_at_cards
            );
        }

        if effect.filter().exclude_selected.unwrap_or(false) && !self.selection.cards.is_empty() {
            gs.looked_at_cards
                .retain(|id| !self.selection.cards.contains(id));
        }
        if effect.filter().exclude_self.unwrap_or(false) {
            if let Some(activating_id) = gs.activating_card {
                gs.looked_at_cards.retain(|id| *id != activating_id);
            }
        }

        // 「成功ライブカード置き場にある…の各ライブカードにつき、…そのカードと同じカード名を
        // 持つ…」 — the candidate pool is restricted to cards whose NAME matches a
        // 『Aqours』 live sitting in the success zone, and that zone is also the
        // per-unit gate: no unit means no retrieval at all. The names are dynamic, so
        // the parser only sets the flag (`same_name_from_success_zone`).
        if effect.same_name_from_success_zone
            .unwrap_or(false)
        {
            let groups_owned: Vec<String> = effect.filter().group_names.as_deref()
                .map(|g| g.to_vec())
                .unwrap_or_default();
            let unit_names: Vec<crate::core::types::ArcStr> = {
                let p = gs.try_resolve_target_player(&target).ok_or_else(|| format!("unresolvable target '{target}' — refusing (wrong-player guard)"))?;
                p.success_live_card_zone
                    .cards
                    .iter()
                    .copied()
                    .filter(|&cid| {
                        card_db.get_card(cid).is_some_and(|c| {
                            c.is_live()
                                && (groups_owned.is_empty()
                                    || groups_owned.iter().any(|g| {
                                        crate::ability::util::card_matches_group_str(
                                            &card_db,
                                            cid,
                                            Some(g),
                                        )
                                    }))
                        })
                    })
                    .filter_map(|cid| card_db.get_card(cid).map(|c| c.name_key.clone()))
                    .collect()
            };
            log::debug!(
                "[SAME_NAME] success-zone units={:?} pool_before={:?}",
                unit_names,
                gs.looked_at_cards
            );
            if unit_names.is_empty() {
                // Zero units: nothing to retrieve for. Clearing the pool makes
                // `clamp_select_count` return None, so no prompt is issued.
                gs.looked_at_cards.clear();
                return Ok(());
            }
            gs.looked_at_cards.retain(|cid| {
                card_db
                    .get_card(*cid)
                    .is_some_and(|c| unit_names.iter().any(|n| *n == c.name_key))
            });
            log::debug!("[SAME_NAME] pool_after={:?}", gs.looked_at_cards);
        }

        // Q359: a deck distinct-by-card-name select is a NAME choice
        // (「名前を1つ選ぶ」, idx591 family): expand the pool to
        // constituent granularity so a multi-name card is offered once
        // per group-owned constituent name — never as its composite —
        // and dedupe BY CONSTITUENT (first instance represents it). The
        // answer handler records which constituent was picked from the
        // entry's occurrence among duplicate positions.
        if ZoneId::from_str(source) == Some(ZoneId::Deck)
            && effect.filter().distinct.as_deref().copied() == Some(crate::card::DistinctType::CardName)
        {
            let groups: Vec<String> = effect.filter().group_names.as_deref()
                .map(|v| v.to_vec())
                .unwrap_or_default();
            let expanded =
                util::expand_constituent_candidates(&card_db, &gs.looked_at_cards, &groups);
            log::debug!(
                "[Q359] name-choice pool expansion {:?} -> {:?} groups={:?}",
                gs.looked_at_cards,
                expanded,
                groups
            );
            gs.looked_at_cards = expanded.into();
        }

        let Some(count) = Self::clamp_select_count(
            gs.looked_at_cards.len(),
            count,
            effect.filter().distinct.as_deref().copied().is_some(),
        ) else {
            return Ok(());
        };
        let mut filtered_indices =
            Self::select_filtered_indices(gs, source, &target, &card_ids, effect.filter().distinct.as_deref().copied().is_some());
        // For zone sources (live card zone, etc.) the choice is otherwise
        // unfiltered and lists every card in the zone. Translate the ability-
        // filtered look pool back into indices of the original candidates so
        // the player cannot pick a card the print excludes.
        if ability_filtered {
            filtered_indices = Some(
                gs.looked_at_cards
                    .iter()
                    .filter_map(|id| card_ids.iter().position(|cid| cid == id))
                    .collect(),
            );
        }
        self.awaiting.choice = Some(Self::build_select_choice(
            source,
            count,
            optional,
            effect,
            filtered_indices,
            &target,
        ));
        self.awaiting.stage_select_intent =
            Some(crate::ability::types::StageSelectIntent::CollectTargets);
        self.in_flight.execution_context = ExecutionContext::SingleEffect { effect_index: 0 };
        Ok(())
    }
    /// Select cards from `gs.looked_at_cards` matching this effect's filter
    /// (card_type, characters, heart_colors, cost_limit, group_names, etc.).
    /// Sets `pending_choice` so the caller yields and waits for a choice result.
    /// This is the real implementation replacing the earlier stub — extracted
    /// from the select-phase logic inside `execute_look_and_select` so it can
    /// be used as an independent sequential step.
    pub fn execute_select_cards(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        self.owner.executing = Some(effect.clone());

        let any_number = effect.filter().any_number.unwrap_or(false);
        let count = effect.count.unwrap_or(1) as usize;
        let optional = effect.optional.unwrap_or(false);
        let src = effect.source.map(|z| z.as_str()).unwrap_or("");

        // If source is revealed_cards, handle differently — no look_and_select pipeline
        if src == "revealed_cards" {
            let card_db = &gs.card_database;
            let filter = util::CardFilter::from_effect(effect);
            // Q300 — do NOT filter `revealed_cards` in place. That destroyed every
            // non-matching revealed card, so a later 「公開した残りのカードを控え室に
            // 置く」 leg found an empty buffer and left them on the deck top. The
            // looked_at path above already does this correctly: compute the
            // matching indices and hand them to the Choice as `filtered_indices`.
            let matching_indices: Option<Vec<usize>> = if filter.has_filter() {
                Some(util::matching_indices(&gs.revealed_cards, card_db, &filter, false))
            } else {
                None
            };
            let available = matching_indices
                .as_ref()
                .map_or(gs.revealed_cards.len(), |v| v.len());
            let max_select = if optional || any_number {
                available
            } else {
                count.min(available)
            };
            let choice = Choice::select_cards(
                ZoneId::RevealedCards.to_str(),
                max_select,
                format!("Select {} from revealed cards", util::card_plural(max_select)),
                optional || any_number || available == 0,
            )
            .description_ja(Some("公開されたカードからカードを選択".to_string()))
            .card_type(effect.filter().card_type.as_ref().map(|s| s.to_string()))
            .cost_limit(
                effect.filter().cost_limit,
                effect.filter().cost_limit_operator.map(|s| s.to_string()),
            )
            .group(
                effect.filter().group_names.as_deref()
                    .as_ref()
                    .and_then(|v| v.first().cloned()),
            )
            .characters(effect.filter().characters.as_deref().cloned())
            .destination(effect.destination.map(|s| s.to_string()))
            .filtered_indices(matching_indices)
            .build();
            self.awaiting.choice = Some(choice);
            return Ok(());
        }

        // Handle or_card_types (type choice) — same as execute_select.
        let chosen_card_type: Option<String> = if let Some(result) = self.handle_or_card_types(gs, effect) {
            if result == "offered" {
                // Save a copy of this effect so it re-executes after the choice.
                let mut remaining = gs.ability_queue.take_pending_actions();
                remaining.push(effect.clone());
                gs.ability_queue.set_pending_actions(remaining);
                return Ok(());
            }
            Some(result)
        } else {
            None
        };

        // Override card_type with player's choice from or_card_types.
        let override_card_type: Option<String> = chosen_card_type.map(|s| s.to_string());

        let card_db = &gs.card_database;
        let total_count = gs.looked_at_cards.len();

        // Compute matching indices without removing cards from looked_at_cards
        // (shared computation, X13 — or-card-type winner conjuncted in
        // the filter path exactly as the inline blocks did).
        let oct = override_card_type.as_deref();
        let matching_indices: Vec<usize> =
            Self::looked_at_matching_indices(&gs.looked_at_cards, card_db, effect, oct);

        let matching_count = matching_indices.len();
        if matching_count == 0 {
            // Zero matches: route the whole pool to the effect's
            // remainder destination and record the movement so
            // each_time watchers (e.g. Hazuki Ren ab#1) see the
            // placement. This is the live zero-match branch —
            // `look_and_select` is expanded into [look_at,
            // select_cards] by `normalized_sequential_steps`, so
            // the select step lands here, not in
            // `discard_unmatched_looked_at`.
            let (dest_zone, discard_remaining) =
                Self::resolve_remainder_destination(effect, None);
            log::warn!(
                "[look] no matching cards among {} looked-at; sending all to {} (effect: {})",
                gs.looked_at_cards.len(),
                dest_zone,
                effect.text
            );
            let player_target = effect.target_name();
            self.place_and_record_looked_at_pool(
                gs,
                &dest_zone,
                discard_remaining,
                player_target,
            );
            return Ok(());
        }
        let is_max = effect.max.unwrap_or(false);
        let max_select = if any_number {
            matching_count
        } else {
            core::cmp::min(count, matching_count)
        };

        let description = if any_number {
            format!(
                "Select any number of cards from the {} looked-at cards (or skip)",
                total_count
            )
        } else if is_max || optional {
            format!(
                "Select up to {} {} from the {} looked-at {} (or skip)",
                max_select,
                util::card_plural(max_select as usize),
                total_count,
                util::card_plural(total_count)
            )
        } else {
            format!(
                "Select {} {} from the {} looked-at {}",
                max_select,
                util::card_plural(max_select as usize),
                total_count,
                util::card_plural(total_count)
            )
        };

        let desc_ja = if any_number {
            format!(
                "確認した{}枚のカードから好きな枚数を選択（スキップ可）",
                total_count
            )
        } else if is_max || optional {
            format!(
                "確認した{}枚のカードから最大{}枚を選択（スキップ可）",
                total_count, max_select
            )
        } else {
            format!(
                "確認した{}枚のカードから{}枚を選択",
                total_count, max_select
            )
        };
        let choice = Choice::select_cards(
            ZoneId::LookedAt.to_str(),
            max_select,
            description.clone(),
            optional || is_max || any_number,
        )
        .description_ja(Some(desc_ja))
        .card_type(
            override_card_type
                .clone()
                .or_else(|| effect.filter().card_type.as_ref().map(|s| s.to_string())),
        )
        .cost_limit(
            effect.filter().cost_limit,
            effect.filter().cost_limit_operator.map(|s| s.to_string()),
        )
        .group(
            // Only a single-group print: with an OR-list the pool
            // (`matching_indices`) already carries the full filter, and
            // keeping just the first group rejects cards that qualify
            // through the second clause.
            effect.filter().group_names.as_deref().as_ref().and_then(|v| {
                if v.len() == 1 {
                    v.first().cloned()
                } else {
                    None
                }
            }),
        )
        .characters(effect.filter().characters.as_deref().cloned())
        .filtered_indices(Some(matching_indices))
        .build();
        self.awaiting.choice = Some(choice);
        self.in_flight.execution_context = ExecutionContext::LookAndSelect {
            step: LookAndSelectStep::Select {
                count: max_select,
                max_per_group: effect.filter().per_group_count,
            },
        };
        if crate::core::runtime_flags::logging_enabled() {
            let pp = self.player_prefix(gs);
            let act_name = gs
                .activating_card
                .map(|c| self.card_name(c))
                .unwrap_or_default();
            gs.push_rule_log_fmt(format_args!("{} {}: カード選択 {}枚", pp, act_name, count));
        }
        Ok(())
    }

    /// Handle or_card_types choice (e.g. Honoka: pick live_card or member_card).
    /// Returns Some(choice_string) if a choice was offered, None otherwise.
    /// The caller should check the return value and return Ok(()) if Some.
    fn handle_or_card_types(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Option<String> {
        let or_types = effect.filter().or_card_types.as_deref()?;
        if or_types.is_empty() {
            return None;
        }
        let entry = gs.ability_queue.current_entry();
        let maybe_cc = entry.and_then(|e| {
            match &e.conditional_choice {
                Some(ConditionalChoice::Str(s)) => Some(s.clone()),
                Some(ConditionalChoice::Strings(v)) => v.first().cloned(),
                _ => None,
            }
        });
        if let Some(ref cc) = maybe_cc {
            if or_types.contains(cc) {
                return Some(cc.clone());
            }
            return None;
        }
        let desc_parts: Vec<String> = or_types
            .iter()
            .map(|t| {
                let base = match t.as_str() {
                    "live_card" => "Live card".to_string(),
                    "member_card" => "Member card".to_string(),
                    "energy_card" => "Energy card".to_string(),
                    _ => t.clone(),
                };
                match (
                    effect.filter().cost_limit,
                    effect.filter().cost_limit_operator.as_deref(),
                ) {
                    (Some(l), Some("<=")) => format!("{} with cost {} or less", base, l),
                    (Some(l), Some(">=")) => format!("{} with cost {} or more", base, l),
                    (Some(l), _) => format!("{} with cost {}", base, l),
                    _ => base,
                }
            })
            .collect();
        self.capture_choice_owner();
        self.awaiting.choice = Some(Choice::SelectTarget {
            target: "choice_string".to_string(),
            description: format!("Choose: {}", desc_parts.join(", or ")),
            description_en: Some(format!("Choose: {}", desc_parts.join(", or "))),
            description_ja: Some(format!("選択: {}", desc_parts.join(", または "))),
            allow_skip: false,
            options: Some(desc_parts.clone()),
        });
        self.in_flight.execution_context = ExecutionContext::SingleEffect { effect_index: 0 };
        if let Some(e) = gs.ability_queue.current_entry_mut() {
            e.conditional_choice = Some(ConditionalChoice::Strings(or_types.to_vec()));
            e.choice_card_no = Some(ChoiceRoute::ChoiceString);
        }
        // Preserve the parent effect so or_card_types can be accessed after sub-effects overwrite current_effect
        self.owner.parent = Some(effect.clone());
        Some("offered".to_string())
    }

    /// Look count: dynamic count, then per-unit multiplication.
    fn resolve_look_count(&mut self, gs: &mut GameState, effect: &AbilityEffect) -> u8 {
        let base_count: u8 = if let Some(dc) = effect.filter().dynamic_count.as_deref() {
            self.resolve_dynamic_count(gs, dc)
        } else {
            effect.count_or(1)
        };
        if !effect.filter().per_unit.unwrap_or(false) {
            return base_count;
        }
        let Some(player) = gs.try_resolve_target_player(effect.target_name()) else {
            return 0;
        };
        let mut filter = util::CardFilter::from_effect(effect);
        // 「ほかの…」 excludes the activating member. `CardFilter::from_effect`
        // has no game state and leaves `exclude_self` None by design, so the
        // caller resolves it here; without this the per-unit tally counted the
        // activating member itself (Yoshiko PB2-015 looked at 2N+2 instead of
        // 2N).
        if effect.filter().exclude_self.unwrap_or(false) {
            filter = filter.exclude_self_opt(gs.activating_card);
        }
        let per_mult = util::resolve_per_unit_count(
            true,
            effect.filter().per_unit_type.as_deref(),
            player,
            &gs.card_database,
            &filter,
            effect.filter().heart_colors.as_slice(),
            None,
            &crate::HashMap::default(),
            // Host for 「ほかの…」 exclude_self stage counts.
            gs.activating_card,
        );
        base_count * per_mult
    }

    /// Optional look cost: offer the pay/skip gate. Returns true when
    /// offered (caller returns early).
    fn maybe_offer_look_cost_gate(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
        count: u8,
    ) -> bool {
        if !effect.optional.unwrap_or(false) {
            return false;
        }
        self.emit_pay_skip_gate(
            gs,
            Some(ChoiceRoute::OptionalCost),
            format!("Look at {} {} (optional cost)?", count, util::card_plural(count as usize)),
            format!("{}枚確認（オプションコスト）？", count),
            true,
            None,
        );
        true
    }

    /// Fetch the looked-at pool for a source zone. Deck arms drain;
    /// everything else peeks (filtered later by the select step).
    fn fetch_look_pool(
        player: &mut crate::player::Player,
        source: &str,
        count: usize,
        fetch_all: bool,
    ) -> Vec<i16> {
        let take_cards = |cards: &[i16]| -> Vec<i16> {
            if fetch_all {
                cards.to_vec()
            } else {
                cards.iter().take(count).copied().collect()
            }
        };
        match ZoneId::from_str(source) {
            Some(ZoneId::Deck) | Some(ZoneId::DeckTop) => {
                player.main_deck.draw_multiple(count)
            }
            Some(ZoneId::DeckBottom) => {
                // "自分のデッキの下からN枚見る" — take (and REMOVE) the bottom N
                // cards of the deck. The bottom-most card is the last index.
                let n = player.main_deck.cards.len();
                let start = n.saturating_sub(count);
                player.main_deck.drain_from(start)
            }
            Some(ZoneId::Stage) => {
                let sc: Vec<i16> = player
                    .stage
                    .stage
                    .iter()
                    .filter(|&&id| id != -1)
                    .copied()
                    .collect();
                take_cards(&sc)
            }
            _ => take_cards(util::zone_cards(player, source)),
        }
    }

    pub fn execute_look_at(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        let count = self.resolve_look_count(gs, effect);
        let target = effect.target_name();
        let source = effect.source_or(ZoneId::Deck.to_str());
        if self.maybe_offer_look_cost_gate(gs, effect, count) {
            return Ok(());
        }
        // Rule 10.2.2.2 / Q85: If deck has fewer cards than needed, take
        // what's available (Q85 multi-step: draw → refresh → draw remaining).
        let look_from_deck = matches!(
            ZoneId::from_str(source),
            Some(ZoneId::Deck | ZoneId::DeckTop | ZoneId::DeckBottom)
        );
        if look_from_deck {
            let deck_count = gs.try_resolve_target_player(target).ok_or_else(|| format!("unresolvable target '{target}' — refusing (wrong-player guard)"))?.main_deck.cards.len();
            if deck_count.u8_count() < count {
                return self.look_at_with_refresh(gs, effect, count, target, source);
            }
        }
        let player = gs.try_resolve_target_player_mut(target).ok_or_else(|| format!("unresolvable target '{target}' — refusing (wrong-player guard)"))?;

        let fetch_all = effect.filter().all.unwrap_or(false);
        let cards: Vec<i16> = Self::fetch_look_pool(player, source, count as usize, fetch_all);

        gs.looked_at_cards = cards.into();
        // Remember where the pool came from: a DECLINED optional move must
        // return the cards here (rule 5.7 — 見る only informs).
        self.carried.looked_at_origin = Some(source.to_string());
        if crate::core::runtime_flags::logging_enabled() {
            let pp = self.player_prefix(gs);
            let act_name = gs
                .activating_card
                .map(|c| self.card_name(c))
                .unwrap_or_default();
            gs.push_rule_log_fmt(format_args!("{} {}: 確認 {}枚", pp, act_name, count));
        }
        Ok(())
    }

    // Q85 / Rule 10.2.2.2: Look at N from deck with < N cards available.
    fn look_at_with_refresh(
        &mut self,
        gs: &mut GameState,
        _effect: &AbilityEffect,
        count: u8,
        target: &str,
        source: &str,
    ) -> Result<(), String> {
        let count = count as usize;
        let first = {
            let player = gs.try_resolve_target_player_mut(target).ok_or_else(|| format!("unresolvable target '{target}' — refusing (wrong-player guard)"))?;
            let take = player.main_deck.cards.len();
            if take > 0 {
                player.main_deck.draw_multiple(take)
            } else {
                Vec::new()
            }
        };
        let mut looked = first;
        if looked.len() < count {
            {
                let card_db = gs.card_database.clone();
                let player = gs.try_resolve_target_player_mut(target).ok_or_else(|| format!("unresolvable target '{target}' — refusing (wrong-player guard)"))?;
                if player.main_deck.cards.is_empty() && !player.waitroom.cards.is_empty() {
                    player.refresh(&card_db);
                }
            }
            let remaining = count - looked.len();
            let player = gs.try_resolve_target_player_mut(target).ok_or_else(|| format!("unresolvable target '{target}' — refusing (wrong-player guard)"))?;
            if !player.main_deck.cards.is_empty() {
                let more = core::cmp::min(remaining, player.main_deck.cards.len());
                looked.extend(player.main_deck.draw_multiple(more));
            }
        }
        gs.looked_at_cards = looked.into();
        self.carried.looked_at_origin = Some(source.to_string());
        Ok(())
    }

    pub fn execute_reveal_per_group(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        let source = effect.source_or(ZoneId::Hand.to_str());
        let count = effect.count_or(1);
        let target = effect.target_name();
        let card_db = gs.card_database.clone();
        let card_ids: Vec<i16> = {
            let player = gs.try_resolve_target_player(target).ok_or_else(|| format!("unresolvable target '{target}' — refusing (wrong-player guard)"))?;
            match ZoneId::from_str(source) {
                Some(ZoneId::Hand) => player.hand.cards.iter().copied().collect(),
                Some(ZoneId::Deck) => player
                    .main_deck
                    .cards
                    .iter()
                    .take(count as usize)
                    .copied()
                    .collect(),
                Some(ZoneId::Discard) | Some(ZoneId::Waitroom) => {
                    player.waitroom.cards.iter().copied().collect()
                }
                Some(ZoneId::LookedAt) => gs.looked_at_cards.to_vec(),
                // NOTE: intentionally NOT shared with collect_select_candidates:
                // other zones (stage/live/...) must yield nothing here.
                _ => vec![],
            }
        };

        let mut by_group: HashMap<String, Vec<i16>> = HashMap::default();
        for &card_id in &card_ids {
            let group_name = card_db
                .get_card(card_id)
                .map(|c| c.group.to_string())
                .unwrap_or_default();
            by_group.entry(group_name).or_default().push(card_id);
        }

        let pg_source = gs.current_ability_source_card_id();
        let pg_owner = util::target_player_index(target, gs.ability_master_id());
        // Groups in a fixed order. `by_group` is a `HashMap`, so iterating
        // `.values()` revealed the groups in a different order every process,
        // and `gs.revealed_cards` is the source list for the `SelectCard` choice
        // that offers the revealed cards — so the AI resolving that choice by
        // `rand_range` was picking a different card run to run, off the same
        // seed. The set revealed was always the same; the ORDER is what the
        // engine was accidentally randomising.
        let mut groups: Vec<&String> = by_group.keys().collect();
        groups.sort();
        for group_name in groups {
            for &card_id in &by_group[group_name] {
                gs.push_revealed_card(
                    card_id,
                    pg_source,
                    false,
                    pg_owner,
                    crate::game_state::RevealType::Ability,
                );
            }
        }

        if !card_ids.is_empty() {
            let turn = gs.turn_number;
            let master = gs.ability_master_id();
            let player_label = super::util::try_target_player_label(target, master).unwrap_or("?");
            gs.push_rule_log_fmt(format_args!(
                "[Turn {}] {} [[log_reveal_group:n={},source=zone_{}]]",
                turn,
                player_label,
                card_ids.len(),
                source
            ));
        }

        Ok(())
    }
    /// Push a drawn card into the revealed pool and test termination.
    /// Returns true when matched (caller breaks). Shared by the fresh-draw
    /// and post-refresh paths below, which were copy-pasted.
    #[allow(clippy::too_many_arguments)]
fn reveal_until_check<F>(
        gs: &mut GameState,
        card_db: &crate::card::CardDatabase,
        cid: i16,
        ru_source: Option<i16>,
        ru_owner: Option<u8>,
        termination_check: &F,
        all_revealed: &mut Vec<i16>,
        matched_idx: &mut Option<usize>,
    ) -> bool
    where
        F: Fn(&crate::card::CardDatabase, i16) -> bool,
    {
        all_revealed.push(cid);
        gs.push_revealed_card(
            cid,
            ru_source,
            false,
            ru_owner,
            crate::game_state::RevealType::Ability,
        );
        if termination_check(card_db, cid) {
            *matched_idx = Some(all_revealed.len() - 1);
            return true;
        }
        false
    }

    /// Draw from deck until `termination_check` passes, refreshing from waitroom if deck empties.
    fn reveal_until<F>(
        &mut self,
        gs: &mut GameState,
        target: &str,
        termination_check: F,
    ) -> (Vec<i16>, Option<usize>)
    where
        F: Fn(&crate::card::CardDatabase, i16) -> bool,
    {
        let card_db = gs.card_database.clone();
        let mut all_revealed = Vec::new();
        let mut matched_idx = None;
        let ru_source = gs.current_ability_source_card_id();
        let ru_owner = util::target_player_index(target, gs.ability_master_id());

        loop {
            let card_id = {
                let Some(player) = gs.try_resolve_target_player_mut(target) else {
                    return (Vec::new(), None);
                };
                player.main_deck.draw()
            };
            match card_id {
                Some(cid) => {
                    if Self::reveal_until_check(
                        gs,
                        &card_db,
                        cid,
                        ru_source,
                        ru_owner,
                        &termination_check,
                        &mut all_revealed,
                        &mut matched_idx,
                    ) {
                        break;
                    }
                }
                None => {
                    let Some(player) = gs.try_resolve_target_player_mut(target) else {
                        return (Vec::new(), None);
                    };
                    if player.waitroom.cards.is_empty() {
                        break;
                    }
                    // The ONE refresh (rule 10.2.2.1): it routes waitroom
                    // ENERGY to the energy deck (10.5.4), shuffles into the
                    // main deck, and flags the refresh so its event and the
                    // waitroom-placement watchers fire. The hand-rolled copy
                    // that used to live here did none of that.
                    player.refresh(&card_db);
                    if let Some(cid) = player.main_deck.draw() {
                        if Self::reveal_until_check(
                            gs,
                            &card_db,
                            cid,
                            ru_source,
                            ru_owner,
                            &termination_check,
                            &mut all_revealed,
                            &mut matched_idx,
                        ) {
                            break;
                        }
                    } else {
                        break;
                    }
                }
            }
        }

        if !all_revealed.is_empty() {
            let turn = gs.turn_number;
            let master = gs.ability_master_id();
            let player_label = super::util::try_target_player_label(target, master).unwrap_or("?");
            let found = matched_idx.is_some();
            let names: Vec<String> = all_revealed
                .iter()
                .filter_map(|id| card_db.get_card(*id))
                .map(|c| c.name.to_string())
                .collect();
            gs.push_rule_log_fmt(format_args!(
                "[Turn {}] {} [[log_reveal_deck_until:found={}]]: {}",
                turn,
                player_label,
                found,
                names.join(", ")
            ));
        }

        (all_revealed, matched_idx)
    }

    pub fn execute_reveal_until_live_card(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        let target = effect.target_name();
        let (all_revealed, _) = self.reveal_until(gs, target, |card_db, cid| {
            card_db.get_card(cid).map(|c| c.is_live()).unwrap_or(false)
        });
        gs.looked_at_cards = all_revealed.into();
        Ok(())
    }

    pub fn execute_reveal_until_target(
        &mut self,
        gs: &mut GameState,
        target: &str,
        card_type: Option<&str>,
        cost_limit: Option<u8>,
        cost_limit_operator: Option<&str>,
    ) -> Result<(), String> {
        let card_type_owned = card_type.map(|s| s.to_string());
        let cost_limit_owned = cost_limit;
        let cost_op_owned = cost_limit_operator.map(|s| s.to_string());
        // cost_limit only applies when the selected card_type is member_card
        // (ability text: "live_card or member_card with cost >= 10")
        let apply_cost =
            cost_limit_owned.is_some() && card_type_owned.as_deref() == Some("member_card");
        let (mut all_revealed, matched_idx) = self.reveal_until(gs, target, move |card_db, cid| {
            if !super::util::card_matches_type(card_db, cid, card_type_owned.as_deref()) {
                return false;
            }
            if apply_cost {
                if let Some(lim) = cost_limit_owned {
                    if !super::util::card_matches_cost_limit_op(
                        card_db,
                        cid,
                        Some(lim),
                        cost_op_owned.as_deref(),
                    ) {
                        return false;
                    }
                }
            }
            true
        });

        if let Some(idx) = matched_idx {
            let matched = all_revealed.remove(idx);
            gs.looked_at_cards = core::iter::once(matched).chain(all_revealed).collect();
        } else {
            gs.looked_at_cards.clear();
        }
        Ok(())
    }

    pub(crate) fn execute_reveal_until_chosen_card(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        // Get the chosen card type from the effect or from the current ability queue entry
        let chosen_card_type = gs
            .ability_queue
            .current_entry()
            .and_then(|e| match &e.conditional_choice {
                Some(ConditionalChoice::Str(s)) => Some(s.clone()),
                _ => None,
            })
            .or_else(|| effect.filter().card_type.as_ref().map(|s| s.to_string()));

        if let Some(card_type) = chosen_card_type {
            // Carry the effect's own cost bound through. This passed `None, None`,
            // so a clause that advertises `cost_limit` / `cost_limit_operator` on
            // the effect had them dropped on the floor: the reveal accepted a card
            // of any cost, and the printed bound 「…コスト10以下の…」 did nothing.
            // `execute_reveal_until_target` only applies the bound when the chosen
            // type is a member card, which matches how the print reads
            // (「ライブカードまたはコストが10以上のメンバーカードから…」).
            //
            // No card in the corpus uses `reveal_until_chosen_card`, so this corrects
            // the handler rather than current output.
            let filter = effect.filter_subset();
            // Use the existing reveal_until_target functionality
            self.owner.executing = Some(effect.clone());
            self.execute_reveal_until_target(
                gs,
                effect.target_name(),
                Some(&card_type),
                filter.cost_limit,
                filter.cost_operator,
            )?;

            // After reveal, we need to move the chosen card to hand and others to discard
            // The looked_at_cards should contain: [chosen_card, other_revealed_cards...]
            if !gs.looked_at_cards.is_empty() {
                let chosen_card = gs.looked_at_cards[0];
                let other_cards = gs.looked_at_cards[1..].to_vec();

                // Move chosen card to hand
                let player = gs.try_resolve_target_player_mut(effect.target_name()).ok_or_else(|| format!("unresolvable target '{}' — refusing (wrong-player guard)", effect.target_name()))?;
                player.hand.add_card(chosen_card);

                // Move other cards to discard
                player.waitroom.add_cards(other_cards);

                // Clear looked_at_cards
                gs.looked_at_cards.clear();
            }
        } else if let Some(or_types) = effect.filter().or_card_types.as_deref() {
            // No card type chosen yet — create the type choice prompt.
            let desc = format!("Choose: {}", or_types.join(", or "));
            self.awaiting.choice = Some(Choice::SelectTarget {
                target: "choice_string".to_string(),
                description: desc,
                description_en: Some(format!("Choose: {}", or_types.join(", or "))),
                description_ja: Some(format!("選択: {}", or_types.join(", or "))),
                allow_skip: false,
                options: Some(
                    or_types
                        .iter()
                        .map(|t| {
                            let label = match t.as_str() {
                                "live_card" => {
                                    if effect.filter().cost_limit.is_some() {
                                        format!(
                                            "Live card (cost {}{})",
                                            effect.filter().cost_limit_operator
                                                .as_deref()
                                                .unwrap_or(">="),
                                            effect.filter().cost_limit.unwrap()
                                        )
                                    } else {
                                        "Live card".to_string()
                                    }
                                }
                                "member_card" => {
                                    format!(
                                        "Member card (cost {} {})",
                                        effect.filter().cost_limit_operator.as_deref().unwrap_or(">="),
                                        effect.filter().cost_limit.unwrap_or(0)
                                    )
                                }
                                _ => t.clone(),
                            };
                            label
                        })
                        .collect(),
                ),
            });
            self.in_flight.execution_context = ExecutionContext::SingleEffect { effect_index: 0 };
            // Store the or_card_types so the choice handler can look them up
            if let Some(entry) = gs.ability_queue.current_entry_mut() {
                entry.conditional_choice = Some(ConditionalChoice::Strings(or_types.to_vec()));
            }
        } else {
            // If no card type was chosen and no available types, just clear any looked_at_cards
            gs.looked_at_cards.clear();
        }

        Ok(())
    }

    pub(crate) fn execute_reveal_effect(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        if effect.filter().multiple_targets.unwrap_or(false)
            && ZoneId::from_str(effect.source.map(|z| z.as_str()).unwrap_or("")) == Some(ZoneId::DeckTop)
        {
            if effect.optional.unwrap_or(false) {
                self.emit_pay_skip_gate(
                    gs,
                    Some(ChoiceRoute::OptionalCost),
                    "Reveal cards from deck (optional cost)?".to_string(),
                    "山札からカードを公開（オプションコスト）？".to_string(),
                    true,
                    None,
                );
                return Ok(());
            }
            let chosen = gs
                .ability_queue
                .current_entry()
                .and_then(|e| match &e.conditional_choice {
                    Some(ConditionalChoice::Str(s)) => Some(s.clone()),
                    _ => None,
                })
                .or_else(|| effect.filter().card_type.as_ref().map(|s| s.to_string()));
            // cost_limit and operator come from the reveal effect itself if set,
            // or from the conditional_choice JSON if stored there by select.
            let cl = effect.filter().cost_limit;
            let co_binding = effect.filter().cost_limit_operator;
            let co = co_binding.as_deref();
            self.owner.executing = Some(effect.clone());
            return self.execute_reveal_until_target(
                gs,
                effect.target_name(),
                chosen.as_deref(),
                cl,
                co,
            );
        }
        self.owner.executing = Some(effect.clone());
        let mut count = effect.count_or(1);
        if effect.filter().per_unit.unwrap_or(false) {
            // 「…メンバー1人につき、1枚公開する」 (PL!-bp3-022-L): the reveal
            // count scales with the per-unit tally, exactly like the look
            // count (`resolve_look_count`). This is the only per-unit reveal in
            // the corpus, and it used to reveal the printed 1 card regardless
            // of the stage. `target: both` sums the two seats; any other
            // target reads the resolved seat.
            let filter = crate::ability::util::CardFilter::from_effect(effect);
            // The action's seat is where the reveal READS from; the per-unit
            // count may span both seats (`count_target`, e.g. 「自分と相手の
            // ステージにいるメンバー1人につき」).
            let scope = effect.filter().count_target.as_deref().unwrap_or_else(|| effect.target_name());
            let mut mult = 0u8;
            if scope == "both" {
                for seat in [&gs.player1, &gs.player2] {
                    mult = mult.saturating_add(crate::ability::util::resolve_per_unit_count(
                        true,
                        effect.filter().per_unit_type.as_deref(),
                        seat,
                        &gs.card_database,
                        &filter,
                        effect.filter().heart_colors.as_slice(),
                        None,
                        &crate::HashMap::default(),
                        gs.activating_card,
                    ));
                }
            } else if let Some(seat) = gs.try_resolve_target_player(scope) {
                mult = crate::ability::util::resolve_per_unit_count(
                    true,
                    effect.filter().per_unit_type.as_deref(),
                    seat,
                    &gs.card_database,
                    &filter,
                    effect.filter().heart_colors.as_slice(),
                    None,
                    &crate::HashMap::default(),
                    gs.activating_card,
                );
            }
            count = count.saturating_mul(mult);
        }
        self.execute_reveal(
            gs,
            effect.source_or(ZoneId::Hand.to_str()),
            count,
            effect.target_name(),
            effect.filter().card_type.as_ref().map(|ct| ct.as_card_str()),
            effect.filter().heart_colors.as_slice(),
            effect.filter().blind.unwrap_or(false),
        )?;

        // NOTE: "これによりライブカードを公開した場合スコア+1" patterns are parsed
        // as conditional_on_result (result_condition on revealed_cards +
        // followup modify_score) and resolved by execute_conditional_on_result.
        // The old hardcoded reveal→score heuristic here was removed: it fired
        // even when the card text had no such follow-up.

        Ok(())
    }
}