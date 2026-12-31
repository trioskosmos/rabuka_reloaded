use crate::game_state::{AbilityTrigger, GameState};
use crate::types::LogEntry;
use crate::HashSet;
use smallvec::SmallVec;
#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};

/// Emit a `trigger_evaluation` structured-log entry for a candidate ability,
/// gated on `ABILITY_DEBUG`. The four scan loops below share this exact shape;
/// only the human-readable `text`, the `trigger` name, the `zone`, and whether
/// the source has a printable name differ. `text` is a closure so the message is
/// only formatted when debug logging is actually on.
fn push_trigger_eval_log(
    structured_log: &mut Vec<LogEntry>,
    turn: u8,
    player_id: &str,
    card_id: i16,
    card_name: Option<&str>,
    trigger: &str,
    zone: &str,
    ability_index: usize,
    ability_text: &str,
    text: impl FnOnce() -> String,
) {
    if !crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed) {
        return;
    }
    GameState::push_structured_log_to(
        structured_log,
        LogEntry {
            text: text(),
            turn,
            player_label: player_id.to_string(),
            source_card_id: Some(card_id),
            source_card_name: card_name.map(|n| n.to_string()),
            category: "trigger_evaluation".to_string(),
            metadata: Some(crate::core::types::LogMetadata::TriggerEvaluation {
                trigger: trigger.to_string(),
                zone: zone.to_string(),
                result: "pending".to_string(),
                ability_index,
                ability_text: ability_text.to_string(),
            }),
        },
    );
}

/// A stage-positioned candidate (`position = Some(area)` — e.g. a 登場 or 移動
/// ability printed 「左サイドエリアに登場した場合のみ発動する」) is eligible only
/// when its printed `activation_position` admits that area; a candidate with no
/// position (`None`, i.e. a live-zone card) is unscoped and always passes.
/// The debut, live-start and live-success scans each ran this same gate inline.
fn activation_position_allows(
    position: Option<crate::zones::MemberArea>,
    ability: &crate::card::Ability,
) -> bool {
    position.is_none_or(|area| {
        crate::zones::check_effect_position(
            ability
                .effect
                .as_ref()
                .and_then(|effect| effect.filter().activation_position.as_deref()),
            area,
        )
    })
}

impl super::TurnEngine {
    /// Queue the 登場 abilities of a member that just debuted.
    ///
    /// `card_id` is the id of the card that ACTUALLY debuted. It is authoritative and takes
    /// precedence over `card_no`: a deck may hold two copies of one print, and matching on
    /// the card NUMBER alone resolves the debut to whichever copy sits in the lowest area
    /// index — so the second copy of a card to debut silently re-ran the first copy's  ability
    /// (and, if that copy was already in wait, its optional self-wait cost found no active
    /// candidate and was never offered to the player at all).
    ///
    /// `card_no` remains as a fallback for callers that only know the print. `None` card_no
    /// is a hard no-op: there is nothing to match on.
    pub(crate) fn trigger_debut_abilities(
        game_state: &mut GameState,
        player_id: &str,
        card_no: &str,
        _cost_paid: u8,
        baton_touch_used: bool,
        card_id: Option<i16>,
    ) {
        #[cfg(not(feature = "no_std"))]
        let _t = crate::timer::Timer::start("trig::debut");
        // (ability_index, card_no, card_id): the index identifies the
        // ability on the card, so the enqueue goes through the
        // by-index entry point instead of formatting a
        // `{card_no}_{full_text}` key per matched ability. The index
        // comes from `trigger_ability_indices`, which is built from
        // `has_trigger(Debut)`, so it is exactly the ability the
        // string key used to re-find by full text (no card in the
        // corpus carries two abilities with the same full text).
        let mut abilities_to_trigger: SmallVec<[(usize, crate::core::types::ArcStr, i16); 4]> = SmallVec::new();

        let card_id_opt = card_id;
        {
            let player = if player_id == game_state.player1.id {
                &game_state.player1
            } else {
                &game_state.player2
            };
            let areas = [
                crate::zones::MemberArea::LeftSide,
                crate::zones::MemberArea::Center,
                crate::zones::MemberArea::RightSide,
            ];
            for area in areas {
                let Some(area_card_id) = player.stage.get_area(area) else {
                    continue;
                };
                // Prefer the exact instance that debuted. Only fall back to the print number
                // when the caller could not name an id — matching on the number alone is
                // ambiguous with duplicate copies (see the doc comment).
                if let Some(debuted) = card_id {
                    if area_card_id != debuted {
                        continue;
                    }
                } else if let Some(card) = game_state.card_database.get_card(area_card_id) {
                    if card.card_no.as_ref() != card_no {
                        continue;
                    }
                } else {
                    continue;
                }
                let Some(card) = game_state.card_database.get_card(area_card_id) else {
                    continue;
                };
                let card_id = area_card_id;
                log::trace!(
                    "[DEBUT_SCAN] player={} source={} ({}, id={}) requested={} by_id={}",
                    player_id,
                    card.name,
                    card.card_no,
                    card_id,
                    card_no,
                    card_id_opt.is_some()
                );
                // The index is built from `has_trigger(Debut)`,
                // so every ability it yields carries the 登場
                // trigger — the per-ability `has_trigger` test
                // this loop used to run is already answered.
                let debut_indices = game_state
                    .card_database
                    .trigger_ability_indices(card_id, crate::triggers::TriggerKind::Debut);
                for &ability_index_u16 in debut_indices {
                    let ability_index = usize::from(ability_index_u16);
                    let Some(ability_ref) = card.abilities.get(ability_index) else {
                        continue;
                    };
                    // Borrow, don't own: the debut scan runs per debut-indexed
                    // ability per debut event, and `resolve()` is an atomic RMW
                    // on a shared cache line for the field reads below.
                    let ability_owned;
                    let ability = crate::resolve_ability!(ability_ref, ability_owned);
                    log::log!(
                        log::Level::Debug,
                        "[TRIGGER_MATCH] player={} source={} ({}, id={}) ability={} trigger=Debut match=true triggers={:?}",
                        player_id, card.name, card.card_no, card_id,
                        ability_index, ability.triggers
                    );
                    if !activation_position_allows(Some(area), &ability) {
                        continue;
                    }
                    if !baton_touch_used
                        && ability
                            .effect
                            .as_ref()
                            .and_then(|effect| effect.condition.as_ref())
                            .is_some_and(|condition| {
                                condition.get_baton_touch_trigger().unwrap_or(false)
                            })
                    {
                        continue;
                    }
                    push_trigger_eval_log(
                        &mut game_state.structured_log,
                        game_state.turn_number,
                        player_id,
                        card_id,
                        Some(card.name.as_ref()),
                        "debut",
                        "stage",
                        ability_index,
                        &ability.full_text,
                        || format!("{} {} [ステージ]: 能力確認 [登場]", player_id, card.name),
                    );
                    abilities_to_trigger.push((
                        ability_index,
                        card.card_no.clone(),
                        card_id,
                    ));
                }
                // No `break` here: the loop is bounded to the three areas, and with a
                // specific `card_id` only the area holding it can match. Breaking on the
                // first match was only ever correct because matching was by print number,
                // where the first match WAS the answer — which is exactly what mis-resolved
                // duplicate copies.
            }
        }

        let moved_snapshot = game_state.recently_moved_cards();
        for (ability_index, card_no, stage_card_id) in abilities_to_trigger {
            game_state.trigger_auto_ability_by_index(
                AbilityTrigger::Debut,
                player_id,
                Some(&*card_no),
                Some(stage_card_id),
                ability_index,
                moved_snapshot.as_ref(),
                None,
            );
        }
    }

    /// Is a `SuppressAbilityTrigger` for `trigger_name` active for this player?
    ///
    /// This answers "the suppression rule is in play", NOT "every candidate is
    /// suppressed". The only printing (Butterfly Wing `PL!SP-pb2-046-L`) scopes
    /// its suppression to ステージにいるメンバー, so the caller skips stage
    /// candidates only — live cards in the same zone keep their own triggers.
    pub fn is_trigger_suppressed(game_state: &GameState, player_id: &str, trigger_name: &str) -> bool {
        let card_database = &game_state.card_database;
        // Fast path: no card in the pool carries a
        // SuppressAbilityTrigger ability, so no board card
        // can either. The lone printing is Butterfly Wing,
        // so most games return before the board walk.
        if card_database.suppress_cards.is_empty() {
            return false;
        }
        let player = if player_id == game_state.player1.id {
            &game_state.player1
        } else {
            &game_state.player2
        };
        player
            .stage
            .stage
            .iter()
            .chain(player.live_card_zone.cards.iter())
            .copied()
            .filter(|&card_id| card_id != -1)
            .filter(|&card_id| card_database.has_suppress_ability(card_id))
            .filter_map(|card_id| card_database.get_card(card_id))
            .any(|card| {
                card.abilities.iter().any(|ability_ref| {
                    // `with_ability`: pure boolean over two field reads.
                    ability_ref.with_ability(|ability| {
                        ability.effect.as_ref().is_some_and(|effect| {
                            effect.action == crate::ability::enums::ActionType::SuppressAbilityTrigger
                                && effect.filter().suppressed_trigger.as_deref() == Some(trigger_name)
                        })
                    })
                })
            })
    }

    pub fn trigger_live_start_abilities(game_state: &mut GameState, player_id: &str) {
        let _trace_guard = crate::core::runtime_flags::trace_direct_scan_enter(
            game_state,
            "scan_live_start",
            Some(player_id),
        );
        let _action_guard = crate::core::runtime_flags::EngineActionGuard::enter();
        // 登場 abilities dated 「相手のライブ開始時」 park a required-heart
        // increase when they resolve. Apply it BEFORE scanning any live-start
        // ability: the 「1枚」 scope must be read from the live zone at this
        // moment (a live card set after the debut is eligible), and any
        // live-start ability that reads a requirement must see the penalty.
        game_state.apply_pending_live_start_heart_mods(player_id);

        if crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed) {
            log::trace!(
                "[LIVE_START_SCAN] player={} phase={:?} turn_phase={:?}",
                player_id,
                game_state.current_phase,
                game_state.current_turn_phase
            );
        }
        // Butterfly Wing prints 「自分のステージにいるメンバーが持つライブ開始時
        // 能力は発動しない」 — only STAGE MEMBERS are suppressed. Never return
        // early here: a live card in the same live zone (e.g. Special Color's
        // live-start set-blade) is outside that scope and must still be scanned.
        let stage_live_start_suppressed =
            Self::is_trigger_suppressed(game_state, player_id, "live_start");
        if stage_live_start_suppressed {
            log::debug!(
                "[LIVE_START_SUPPRESSED] stage members' live_start abilities suppressed for player {}",
                player_id
            );
        }
        let player = if player_id == game_state.player1.id {
            &game_state.player1
        } else {
            &game_state.player2
        };
        if game_state.current_phase == crate::game_state::Phase::FirstAttackerPerformance
            && !player.is_first_attacker
            && player.live_card_zone.cards.is_empty()
        {
            return;
        }

        // (ability_index, card_no, explicit_card_id) — see the
        // debut scan: the index identifies the ability, so the
        // enqueue skips the `{card_no}_{full_text}` format.
        let mut abilities_to_trigger: Vec<(usize, crate::types::ArcStr, Option<i16>)> = Vec::new();
        // Track (card_id, ability_idx) to prevent the same card's ability from
        // firing twice when the card is both a stage member AND a live card.
        let mut seen: HashSet<(i16, usize)> = HashSet::default();

        {
            let player = if player_id == game_state.player1.id {
                &game_state.player1
            } else {
                &game_state.player2
            };
            log::trace!(
                "[LIVE_START_SCAN] player={} live_zone_cards={:?} stage={:?}",
                player_id,
                player.live_card_zone.cards,
                player.stage.stage
            );
            let live_cards = player.live_card_zone.cards.iter().map(|&id| (id, None));
            let stage_cards = player.stage.stage.iter().enumerate().map(|(index, &id)| {
                let area = crate::zones::MemberArea::from_index(index)
                    .unwrap_or(crate::zones::MemberArea::RightSide);
                (id, Some(area))
            });
            for (card_id, position) in live_cards.chain(stage_cards) {
                if stage_live_start_suppressed && position.is_some() {
                    log::debug!(
                        "[LIVE_START_SUPPRESSED] skip stage card={} player={}",
                        card_id,
                        player_id
                    );
                    continue;
                }
                if position.is_none() {
                    log::trace!(
                        "[LIVE_START_SCAN] checking card={} negated={}",
                        card_id,
                        game_state.is_ability_invalidated(card_id, &AbilityTrigger::LiveStart)
                    );
                }
                if (position.is_some() && card_id == -1)
                    || game_state.is_ability_invalidated(card_id, &AbilityTrigger::LiveStart)
                {
                    continue;
                }
                let Some(card) = game_state.card_database.get_card(card_id) else {
                    continue;
                };
                let (zone, zone_label) = if position.is_some() {
                    ("stage", "ステージ")
                } else {
                    ("live_card_zone", "ライブ置場")
                };
                // The index is built from `has_trigger(LiveStart)`,
                // so every ability it yields carries the trigger —
                // the per-ability `has_trigger` test this loop used
                // to run is already answered.
                let live_start_indices = game_state
                    .card_database
                    .trigger_ability_indices(card_id, crate::triggers::TriggerKind::LiveStart);
                for &ability_index_u16 in live_start_indices {
                    let ability_index = usize::from(ability_index_u16);
                    let Some(ability_ref) = card.abilities.get(ability_index) else {
                        continue;
                    };
                    // Borrow, don't own — same reason as the debut scan.
                    let ability_owned;
                    let ability = crate::resolve_ability!(ability_ref, ability_owned);
                    if !activation_position_allows(position, &ability) {
                        continue;
                    }
                    if position.is_none() {
                        log::trace!(
                            "[LIVE_START_SCAN] source={} ({}, id={}) ability={} triggers={:?}",
                            card.name,
                            card.card_no,
                            card_id,
                            ability_index,
                            ability.triggers
                        );
                    }
                    if !seen.insert((card_id, ability_index)) {
                        continue;
                    }
                    // Cross-scan dedupe within this live (see
                    // live_start_fired): a re-scan on arm re-entry must
                    // not enqueue a second copy of the same ability.
                    let fired_key = (card_id, ability_index, game_state.turn_number);
                    if game_state.live_start_fired.contains(&fired_key) {
                        continue;
                    }
                    game_state.live_start_fired.push(fired_key);
                    log::debug!(
                        "[LIVE_START_SCAN_ONCE] card_id={} ability={} turn={} enqueued (dedupe guard)",
                        card_id,
                        ability_index,
                        game_state.turn_number
                    );
                    push_trigger_eval_log(
                        &mut game_state.structured_log,
                        game_state.turn_number,
                        player_id,
                        card_id,
                        Some(card.name.as_ref()),
                        "live_start",
                        zone,
                        ability_index,
                        &ability.full_text,
                        || {
                            format!(
                                "{} {} [{zone_label}]: 能力確認 [ライブ開始時]",
                                player_id, card.name
                            )
                        },
                    );
                    abilities_to_trigger.push((
                        ability_index,
                        card.card_no.clone(),
                        Some(card_id),
                    ));
                }
            }
        }

        log::debug!(
            "[LIVE_START_TRIGGER] player={} matched={} enqueuing",
            player_id,
            abilities_to_trigger.len()
        );
        game_state.push_debug_note_fmt(format_args!(
            "live_start scan {}: {} ability(ies) fired",
            player_id,
            abilities_to_trigger.len()
        ));
        for (ability_index, card_no, explicit_card_id) in abilities_to_trigger {
            log::trace!(
                "[LIVE_START_TRIGGER] enqueue ability={} card_no={}",
                ability_index,
                card_no
            );
            game_state.trigger_auto_ability_by_index_refs(
                AbilityTrigger::LiveStart,
                player_id.into(),
                Some(card_no),
                explicit_card_id,
                ability_index,
                None,
                None,
            );
        }
    }

    pub fn trigger_auto_abilities_for_player(game_state: &mut GameState, player_id: &str) {
        let _trace_guard = crate::core::runtime_flags::trace_direct_scan_enter(
            game_state,
            "scan_auto",
            Some(player_id),
        );
        let _action_guard = crate::core::runtime_flags::EngineActionGuard::enter();
        log::trace!("[AUTO_SCAN] checking stage for player {}", player_id);
        // Delegate to GameState's method, which handles the scan + enqueue
        game_state.trigger_auto_abilities_for_player(player_id);
    }

    pub fn trigger_live_success_abilities(game_state: &mut GameState, player_id: &str) {
        let _trace_guard = crate::core::runtime_flags::trace_direct_scan_enter(
            game_state,
            "scan_live_success",
            Some(player_id),
        );
        let _action_guard = crate::core::runtime_flags::EngineActionGuard::enter();
        // Evaluate constant modify_required_hearts abilities on cards in the
        // success_live_card_zone before checking live success conditions.
        game_state.evaluate_success_zone_constant_abilities();

        // Restore performance-time need_heart_modifiers that were cleared above.
        // This preserves modifications from live_start triggers and other non-constant
        // sources, ensuring should_trigger_live_success uses the correct requirements.
        game_state.restore_performance_need_heart_modifiers();

        // Printed abilities are keyed by index (see the debut
        // scan); gained abilities keep the
        // `{card_no}_gained_{idx}` string key because
        // `enqueue_gained_ability` parses the gained index
        // back out of it.
        let mut printed_to_trigger: Vec<(usize, crate::core::types::ArcStr, i16)> = Vec::new();
        let mut gained_to_trigger: Vec<(String, crate::core::types::ArcStr, i16)> = Vec::new();
        let mut seen: HashSet<(i16, usize)> = HashSet::default();

        // LiveSuccess only triggers when the live card's need_heart is satisfied
        if !game_state.should_trigger_live_success(if player_id == game_state.player1.id {
            &game_state.player1
        } else {
            &game_state.player2
        }) {
            return;
        }

        {
            let player = if player_id == game_state.player1.id {
                &game_state.player1
            } else {
                &game_state.player2
            };
            let stage_cards = [
                crate::zones::MemberArea::LeftSide,
                crate::zones::MemberArea::Center,
                crate::zones::MemberArea::RightSide,
            ]
            .into_iter()
            .enumerate()
            .map(|(index, area)| (player.stage.stage[index], Some(area)));
            let live_cards = player.live_card_zone.cards.iter().map(|&id| (id, None));
            for (card_id, position) in stage_cards.chain(live_cards) {
                if position.is_some()
                    && (card_id == -1
                        || game_state.is_ability_invalidated(card_id, &AbilityTrigger::LiveSuccess))
                {
                    continue;
                }
                let Some(card) = game_state.card_database.get_card(card_id) else {
                    continue;
                };
                // `card_no` is only read by the two `to_trigger`
                // pushes below, and only for cards that actually
                // carry a LiveSuccess ability — the rare case. Most
                // cards answer `trigger_ability_indices` with an
                // empty slice, so the `to_string` stays unevaluated
                // for them (it used to allocate per stage/live card
                // on every scan).
                // `ArcStr` handle: the card's `card_no` is already one, and
                // both consumers (`trigger_auto_ability_by_index` via
                // `as_deref`, `trigger_auto_ability` by value) borrow it.
                let mut card_no: Option<crate::core::types::ArcStr> = None;
                let (zone, zone_label) = if position.is_some() {
                    ("stage", "ステージ")
                } else {
                    ("live_card_zone", "ライブ置場")
                };
                // The index is built from `has_trigger(LiveSuccess)`,
                // so every ability it yields carries the trigger —
                // the per-ability `has_trigger` test this loop used
                // to run is already answered.
                let live_success_indices = game_state
                    .card_database
                    .trigger_ability_indices(card_id, crate::triggers::TriggerKind::LiveSuccess);
                for &ability_index_u16 in live_success_indices {
                    let ability_index = usize::from(ability_index_u16);
                    let Some(ability_ref) = card.abilities.get(ability_index) else {
                        continue;
                    };
                    // `peek()` — every use of `ability` below is a
                    // read (position check, debug text), so the
                    // `Arc::clone` that `resolve()` pays per ability
                    // is pure overhead on the common already-decoded
                    // path; `resolve()` only covers a not-yet-decoded
                    // slot.
                    let owned;
                    let ability = crate::resolve_ability!(ability_ref, owned);
                    if !activation_position_allows(position, ability) {
                        continue;
                    }
                    if !seen.insert((card_id, ability_index)) {
                        continue;
                    }
                    push_trigger_eval_log(
                        &mut game_state.structured_log,
                        game_state.turn_number,
                        player_id,
                        card_id,
                        Some(card.name.as_ref()),
                        "live_success",
                        zone,
                        ability_index,
                        &ability.full_text,
                        || {
                            format!(
                                "{} {} [{zone_label}]: 能力確認 [ライブ成功時]",
                                player_id, card.name
                            )
                        },
                    );
                    let card_no =
                        card_no.get_or_insert_with(|| card.card_no.clone());
                    printed_to_trigger.push((
                        ability_index,
                        card_no.clone(),
                        card_id,
                    ));
                }
                let Some(gained_list) = game_state.gained_card_abilities.get(&card_id) else {
                    continue;
                };
                for (gained_index, ability) in gained_list.iter().enumerate() {
                    if !activation_position_allows(position, ability) {
                        continue;
                    }
                    let ability_index =
                        crate::ability::types::GAINED_ABILITY_INDEX_BASE + gained_index;
                    if !ability.has_trigger(crate::triggers::TriggerKind::LiveSuccess)
                        || !seen.insert((card_id, ability_index))
                    {
                        continue;
                    }
                    push_trigger_eval_log(
                        &mut game_state.structured_log,
                        game_state.turn_number,
                        player_id,
                        card_id,
                        None,
                        "live_success",
                        "success_gained",
                        ability_index,
                        &ability.full_text,
                        || {
                            format!(
                                "{} card#{card_id} [success/獲得]: 能力確認 [ライブ成功時]",
                                player_id
                            )
                        },
                    );
                    let card_no =
                        card_no.get_or_insert_with(|| card.card_no.clone());
                    gained_to_trigger.push((
                        format!("{}_gained_{}", card_no, gained_index),
                        card_no.clone(),
                        card_id,
                    ));
                }
            }
        }

        for (ability_index, card_no, source_card_id) in printed_to_trigger {
            game_state.trigger_auto_ability_by_index(
                AbilityTrigger::LiveSuccess,
                player_id,
                Some(card_no.as_deref()),
                Some(source_card_id),
                ability_index,
                None,
                None,
            );
        }

        for (ability_id, card_no, source_card_id) in gained_to_trigger {
            game_state.trigger_auto_ability(
                ability_id,
                AbilityTrigger::LiveSuccess,
                player_id,
                Some(card_no),
                Some(source_card_id),
                None,
                None,
            );
        }
    }
}
