use crate::core::game_state::GameState;
#[cfg(not(feature = "no_std"))]
use crate::ability::enums::ZoneId;
impl GameState {
    pub fn get_pending_choice(&self) -> Option<&crate::ability::types::Choice> {
        self.pending_loop_protocol
            .as_ref()
            .map(|protocol| &protocol.choice)
            .or_else(|| self.ability_queue.is_waiting_for_choice())
    }

    pub fn has_pending_choice(&self) -> bool {
        self.pending_loop_protocol.is_some() || self.ability_queue.is_waiting_for_choice().is_some()
    }

    pub fn get_pending_choice_player_id(&self) -> Option<crate::core::player::PlayerId> {
        if self.pending_loop_protocol.is_some() {
            // Rule 12.1 protocol: the NON-active seat answers. That seat choice
            // is pinned by permanent_loop_rule_12_1_test; this accessor is the
            // single owner of it, and the JSON layer derives its
            // `choice_player_id` from here rather than repeating the logic.
            let other = if core::ptr::eq(self.active_player(), &self.player1) {
                &self.player2.id
            } else {
                &self.player1.id
            };
            return Some(other.clone());
        }
        // The seat-level auto-ability chooser is parked WITHOUT a queue entry
        // (`QueueState::WaitingForAutoAbilityChoice`, ability/queue.rs), so
        // `current_entry()` is None and there is no entry stamp to read — the
        // accessor used to answer None here even though the prompt has a
        // perfectly good owner. The choice itself names it (`SelectAutoAbility
        // { player_id }`), and the JSON layer injects exactly that owner into
        // `choice_player_id` (`inject_choice_ability_context`'s entry-less
        // arm). Read it back from the same field so the typed accessor agrees
        // with the wire: anything less makes every caller that asks this
        // question — routing checks, tests, the bot's per-viewer view — see a
        // stamp-less prompt the JSON says is stamped.
        if matches!(
            self.ability_queue.get_state(),
            crate::ability::queue::QueueState::WaitingForAutoAbilityChoice { .. }
        ) {
            if let crate::ability::types::Choice::SelectAutoAbility { player_id, .. } =
                self.ability_queue.is_waiting_for_choice()?
            {
                return Some(crate::core::player::PlayerId::from(player_id.clone()));
            }
        }
        let entry = self.ability_queue.current_entry();
        // A REAL entry always carries a stamp: `pause_for_choice` applies the universal
        // default from the entry's own `player_id` before parking the choice
        // (`ability/queue.rs`, "Universal default"). So a `None` here can only be the
        // dummy entry that `pause_for_choice` synthesises when the queue is `Idle` —
        // that one is created with an empty `player_id`, so it is identifiable exactly.
        //
        // Without a stamp here the choice is not merely unlabelled: `web_server.rs`
        // DROPS the whole `pending_choice` object when `choice_player_id` is missing,
        // so in PVP the prompt is hidden from BOTH seats and the game waits for an
        // answer that can never arrive. The owner of a choice raised outside the queue
        // is whoever the game is currently waiting on — the active player.
        match entry {
            Some(e) if e.choice_player_id.is_none() && e.player_id.is_empty() => {
                // The entry is the dummy one. The CHOICE may name its owner
                // itself (a `picker` / absolute `target_player_id`), and that is
                // more specific than "whoever is active" — so return exactly
                // that owner. Returning None here used to be defended as "not
                // overriding the routing decision", but web_server filters on
                // `choice_player_id` alone: None (or "") hides the prompt from
                // BOTH seats, including the one the choice names. Returning the
                // named seat is not an override; it is the same decision
                // written where the wire reads it.
                //
                // Only an ABSOLUTE seat counts. `self` / `opponent` are relative
                // and resolve against the owning entry, so they identify
                // nobody.
                if let Some(c) = self.get_pending_choice() {
                    let absolute = |s: &str| matches!(s, "p1" | "p2" | "player1" | "player2");
                    let named = match c {
                        crate::ability::types::Choice::SelectCard {
                            picker,
                            target_player_id,
                            ..
                        } => picker
                            .as_deref()
                            .filter(|s| absolute(s))
                            .or_else(|| target_player_id.as_deref().filter(|s| absolute(s)))
                            .map(crate::core::player::PlayerId::from),
                        crate::ability::types::Choice::SelectAutoAbility { player_id, .. }
                        | crate::ability::types::Choice::SelectLiveSuccess { player_id, .. } => {
                            Some(crate::core::player::PlayerId::from(player_id.clone()))
                        }
                        _ => None,
                    };
                    if let Some(owner) = named {
                        return Some(owner);
                    }
                }
                Some(self.active_player().id.clone())
            }
            other => other.and_then(|e| {
                e.choice_player_id.clone().or_else(|| {
                    // A real entry always carries a stamp in practice; keep the
                    // entry's own seat as the fallback so the typed accessor and
                    // the JSON wire never disagree about an unstamped one.
                    (!e.player_id.is_empty()).then(|| e.player_id.clone())
                })
            }),
        }
    }

    #[cfg(feature = "serde_support")]
    pub fn get_pending_choice_json(&self) -> Option<serde_json::Value> {
        let choice = self.get_pending_choice()?;
        let mut json = choice.to_frontend_json()?;
        self.inject_choice_ability_context(&mut json);
        Some(json)
    }

    #[cfg(feature = "serde_support")]
    pub fn inject_choice_ability_context(&self, json: &mut serde_json::Value) {
        let entry = self.ability_queue.current_entry();
        let entry_ref = entry.as_ref();
        let existing_title = json
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if let Some(obj) = json.as_object_mut() {
            if let Some(entry) = entry_ref {
                obj.insert(
                    "card_no".into(),
                    serde_json::Value::String(entry.card_no.to_string()),
                );
                obj.insert(
                    "ability_text".into(),
                    serde_json::Value::String(entry.ability.full_text.clone()),
                );
                // Only inject prompt_en/prompt_ja if the Choice-level fields are absent.
                // Choice-level fields are set by to_frontend_json() from description_en/description_ja.
                if !obj.contains_key("prompt_en") {
                    let prompt_en = if entry.choice_effect_text.is_some() {
                        if let Some(ref effect) = entry.ability.effect {
                            crate::ability::describe::describe_effect_en(effect)
                        } else {
                            existing_title.clone()
                        }
                    } else {
                        existing_title.clone()
                    };
                    obj.insert("prompt_en".into(), serde_json::Value::String(prompt_en.clone()));
                }
                // Always derive a Japanese prompt so the UI never silently falls back to
                // English in Japanese mode. Engine is the single source of truth:
                //   1. generic instruction template translator (parameterized prompts)
                //   2. effect-backed Japanese description
                //   3. English prompt (last resort) -- and we WARN so the gap is caught.
                if !obj.contains_key("prompt_ja") {
                    let prompt_en = obj
                        .get("prompt_en")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let prompt_ja = crate::ability::describe::translate_choice_prompt_en_to_ja(&prompt_en)
                        .or_else(|| {
                            if entry.choice_effect_text.as_deref().is_some_and(|t| !t.is_empty()) {
                                entry.ability.effect.as_ref().map(|e| crate::ability::describe::describe_effect_ja(e))
                            } else {
                                None
                            }
                        })
                        .unwrap_or_else(|| prompt_en.clone());
                    if !prompt_en.is_empty() && prompt_ja == prompt_en {
                        log::warn!(
                            "[i18n] choice prompt has no Japanese translation (English shown): {:?}",
                            prompt_en
                        );
                    }
                    obj.insert("prompt_ja".into(), serde_json::Value::String(prompt_ja));
                }
                obj.insert(
                    "trigger_type".into(),
                    serde_json::Value::String(format!("{:?}", entry.trigger_type)),
                );
                if let Some(cid) = entry.card_id {
                    obj.insert(
                        "card_id".into(),
                        serde_json::Value::Number(serde_json::Number::from(cid as i64)),
                    );
                    if let Some(card) = self.card_database.get_card(cid) {
                        obj.insert(
                            "card_name".into(),
                            serde_json::Value::String(card.name.to_string()),
                        );
                    }
                }
                let raw_pid = entry.choice_player_id.as_ref().unwrap_or(&entry.player_id);
                let _ = raw_pid; // owner is written once, from the accessor, below
                // Inject selection_cards for SelectCard choices so the frontend can render options.
                if let Some(crate::ability::types::Choice::SelectCard {
                    ref zone,
                    ref card_type,
                    cost_limit,
                    ref cost_limit_operator,
                    ref target_player_id,
                    ref group,
                    ref characters,
                    ref filtered_indices,
                    ..
                }) = self.ability_queue.is_waiting_for_choice()
                {
                        let target = target_player_id.as_deref().unwrap_or("self");
                        let player = self.try_resolve_target_player(target);
                        let card_ids: Vec<i16> = match ZoneId::from_str(zone) {
                            Some(ZoneId::Hand) => player
                                .map_or_else(Vec::new, |p| p.hand.cards.iter().copied().collect()),
                            Some(ZoneId::Discard) | Some(ZoneId::Waitroom) => player.map_or_else(
                                Vec::new,
                                |p| p.waitroom.cards.iter().copied().collect(),
                            ),
                            Some(ZoneId::Stage) => player.map_or_else(
                                Vec::new,
                                |p| {
                                    p.stage
                                        .stage
                                        .iter()
                                        .copied()
                                        .filter(|&id| id != -1)
                                        .collect()
                                },
                            ),
                            Some(ZoneId::Energy) | Some(ZoneId::EnergyZone) => player.map_or_else(
                                Vec::new,
                                |p| p.energy_zone.cards.iter().copied().collect(),
                            ),
                            Some(ZoneId::LookedAt) => self.looked_at_cards.to_vec(),
                            Some(ZoneId::RevealedCards) => self.revealed_cards.to_vec(),
                            Some(ZoneId::Deck) => player.map_or_else(
                                Vec::new,
                                |p| p.main_deck.cards.iter().copied().collect(),
                            ),
                            Some(ZoneId::SelectedCards) => entry
                                .resolver
                                .as_ref()
                                .map(|r| r.selection.cards.to_vec())
                                .unwrap_or_default(),
                            _ => Vec::new(),
                        };
                        // When filtered_indices is set (look_and_select with greyed-out cards),
                        // include ALL cards in selection_cards -- filtered_indices restricts
                        // selection on the frontend. Otherwise, filter by choice criteria.
                        let filtered: Vec<i16> = if filtered_indices.is_some() {
                            card_ids
                        } else {
                            let card_db = &self.card_database;
                            // Frontend-only filter (execution-side
                            // SelectionFilter re-validates). Unknown
                            // type spellings warn once here instead of
                            // silently passing every candidate (D41);
                            // "card" is a legitimate corpus spelling
                            // (any type) and stays unfiltered.
                            if let Some(ct) = card_type.as_deref() {
                                if !matches!(ct, "member_card" | "live_card" | "energy_card" | "card") {
                                    log::warn!(
                                        "[CHOICE_FRONTEND] unknown card_type '{ct}' — candidates unfiltered by type"
                                    );
                                }
                            }
                            card_ids
                                .into_iter()
                                .filter(|&cid| {
                                    let type_ok = match card_type.as_deref() {
                                        Some("member_card") => card_db
                                            .get_card(cid)
                                            .map(|c| c.is_member())
                                            .unwrap_or(false),
                                        Some("live_card") => card_db
                                            .get_card(cid)
                                            .map(|c| c.is_live())
                                            .unwrap_or(false),
                                        Some("energy_card") => card_db
                                            .get_card(cid)
                                            .map(|c| c.is_energy())
                                            .unwrap_or(false),
                                        None => true,
                                        _ => true,
                                    };
                                    let group_ok = match group.as_ref() {
                                        Some(g) => crate::ability::util::card_matches_group_str(
                                            card_db,
                                            cid,
                                            Some(g),
                                        ),
                                        None => true,
                                    };
                                    let chars_ok = match characters.as_ref() {
                                        Some(chars) => {
                                            crate::ability::util::card_matches_characters(
                                                card_db,
                                                cid,
                                                Some(chars),
                                            )
                                        }
                                        None => true,
                                    };
                                    let cost_ok = if let Some(lim) = cost_limit {
                                        crate::ability::util::card_matches_cost_limit_op(
                                            card_db,
                                            cid,
                                            Some(*lim),
                                            cost_limit_operator.as_deref(),
                                        )
                                    } else {
                                        true
                                    };
                                    type_ok && group_ok && chars_ok && cost_ok
                                })
                                .collect()
                        };
                        let sel: Vec<serde_json::Value> = filtered.iter().map(|&cid| {
                            let card_ref = self.card_database.get_card(cid);
                            let card_type_val = card_ref.map(|c| serde_json::to_value(&c.card_type).unwrap_or_default());
                            serde_json::json!({
                                "id": cid,
                                "card_no": card_ref.map(|c| c.card_no.to_string()).unwrap_or_default(),
                                "name": card_ref.map(|c| c.name.to_string()).unwrap_or_default(),
                                "type": card_type_val.unwrap_or_default()
                            })
                        }).collect();
                        obj.insert("selection_cards".into(), serde_json::Value::Array(sel));
                    }
            } else if let Some(choice) = self.ability_queue.is_waiting_for_choice() {
                // The or-pattern has to bind through a reference, so this
                // cannot collapse into the outer `if let` (clippy asks, the
                // pattern does not type-check against `Option<&Choice>`).
                #[allow(clippy::collapsible_match)]
                if let crate::ability::types::Choice::SelectAutoAbility { ref player_id, .. }
                | crate::ability::types::Choice::SelectLiveSuccess { ref player_id, .. } = choice
                {
                    let _ = player_id; // owner is written once, from the accessor, below
                }
            }

            // One owner for both representations (C51): the typed accessor is
            // the source of truth, so the wire field cannot disagree with it.
            // This is also what gives the Rule 12.1 loop offer a player field
            // at all - `to_frontend_json` has none for its `SelectTarget`.
            if let Some(owner) = self.get_pending_choice_player_id() {
                let normalized = match owner.as_str() {
                    "player1" => "p1",
                    "player2" => "p2",
                    other => other,
                };
                obj.insert(
                    "choice_player_id".into(),
                    serde_json::Value::String(normalized.to_string()),
                );
            }
        }
    }
}
