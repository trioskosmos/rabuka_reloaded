//! Utility helpers: comparison operators and card movement/placement
//! (E4 split from `util.rs` along its section headers; re-exported from
//! `util` so paths are unchanged).

use super::{zone_cards, CardDatabase};
use crate::ability::enums::ZoneId;
use crate::core::card::condition::{parse_operator, Operator};
use smallvec::SmallVec;
#[cfg(feature = "no_std")]
use alloc::vec::Vec;

// ============== UTILITY ==============

/// Compare `actual` against `expected` under a card-text comparison operator.
///
/// The canonical operator spellings live in ONE place,
/// `core/card/condition.rs::parse_operator`, so a spelling cannot mean two
/// different things in two subsystems. Only the three spellings that have no
/// `Operator` serde variant are handled here.
///
/// Returns `None` when the operator is not one this engine knows. That is a
/// parser gap rather than a comparison that came out false, and the call sites
/// disagree about what to do about it, so the choice is left to the caller
/// (see `compare_counts` for the fail-closed policy).
pub fn compare_with_operator(operator: &str, actual: u8, expected: u8) -> Option<bool> {
    match operator {
        "!=" => Some(actual != expected),
        "exact" => Some(actual == expected),
        // Corpus existence spelling (ability-filter 「いずれか」 gates):
        // at least `expected` matches. Without this the fail-closed
        // compare_counts policy broke every "any"-gated filter.
        "any" => Some(actual >= expected),
        _ => parse_operator(operator).map(|op| match op {
            Operator::Gte => actual >= expected,
            Operator::Lte => actual <= expected,
            Operator::Gt => actual > expected,
            Operator::Lt => actual < expected,
            Operator::Eq => actual == expected,
        }),
    }
}

/// `compare_with_operator` for counts, defaulting to ">=" when no operator
/// is carried. An UNRECOGNISED operator fails closed (false) with a warn:
/// the old treat-unknown-as-met policy silently unlocked every gate using
/// the misspelled operator (one parser rename became a free pass for a
/// whole class of conditions). Corpus spellings route here only after the
/// `values`-membership shapes (「いずれか」/score-in-set) return earlier in
/// the comparison evaluator, so no live gate depends on the old default.
pub fn compare_counts(operator: Option<&str>, actual: u8, expected: u8) -> bool {
    let op = operator.unwrap_or(">=");
    match compare_with_operator(op, actual, expected) {
        Some(met) => met,
        None => {
            log::warn!(
                "[COMPARE] unknown operator '{op}' (actual={actual} expected={expected}) — failing closed"
            );
            false
        }
    }
}

pub fn remove_card_from_zone(
    player: &mut crate::player::Player,
    card_id: i16,
    zone: &str,
    card_db: &CardDatabase,
) -> (bool, SmallVec<[i16; 4]>, SmallVec<[i16; 4]>) {
    match ZoneId::from_str(zone) {
        Some(ZoneId::Hand) => {
            if let Some(pos) = player.hand.cards.iter().position(|&id| id == card_id) {
                player.hand.remove_at(pos);
                return (true, SmallVec::new(), SmallVec::new());
            }
        }
        Some(ZoneId::Stage) => {
            if let Some(pos) = player.stage.stage.iter().position(|&id| id == card_id) {
                // Rule 10.5.3-10.5.4: the under-cards are
                // recycled to the waitroom / energy deck. This
                // `Player`-only helper has no `GameState` handle,
                // so the movement events for those placements are
                // returned for the `GameState`-aware caller to
                // push via `record_under_card_recycling`.
                let (_removed, member_under, energy_under) =
                    player.remove_member_from_stage_with_recycling(pos, card_db);
                return (true, member_under, energy_under);
            }
        }
        Some(ZoneId::Energy) | Some(ZoneId::EnergyZone) => {
            if let Some(pos) = player
                .energy_zone
                .cards
                .iter()
                .position(|&id| id == card_id)
            {
                let _ = player.energy_zone.remove_at(pos);
                return (true, SmallVec::new(), SmallVec::new());
            }
        }
        Some(ZoneId::Discard) | Some(ZoneId::Waitroom) => {
            if let Some(pos) = player.waitroom.cards.iter().position(|&id| id == card_id) {
                player.waitroom.remove_at(pos);
                return (true, SmallVec::new(), SmallVec::new());
            }
        }
        Some(ZoneId::Deck) => {
            if let Some(pos) = player.main_deck.cards.iter().position(|&id| id == card_id) {
                player.main_deck.remove_at(pos);
                return (true, SmallVec::new(), SmallVec::new());
            }
        }
        Some(ZoneId::LiveCardZone) => {
            if let Some(pos) = player
                .live_card_zone
                .cards
                .iter()
                .position(|&id| id == card_id)
            {
                player.live_card_zone.remove_at(pos);
                return (true, SmallVec::new(), SmallVec::new());
            }
        }
        Some(ZoneId::SuccessLiveZone) => {
            if let Some(pos) = player
                .success_live_card_zone
                .cards
                .iter()
                .position(|&id| id == card_id)
            {
                player.success_live_card_zone.remove_at(pos);
                return (true, SmallVec::new(), SmallVec::new());
            }
        }
        _ => {}
    }
    (false, SmallVec::new(), SmallVec::new())
}

/// Move one card between zones, **always through the checked writer**.
///
/// This used to be `move_card(&mut Player, …)`, which meant it could reach the
/// raw `place_card_in_zone` and therefore bypass `can_place_card_in_zone`. It
/// now takes `&mut GameState` + a player target so every move — single or
/// batch, from every effect and choice handler — goes through
/// `place_card_in_zone_checked`.
///
/// The under-cards (Rule 10.5.3-10.5.4) are recycled during the removal, so
/// they are returned for the caller to record via
/// `record_under_card_recycling` regardless of whether the destination place
/// then succeeds.
pub fn move_card(
    gs: &mut crate::game_state::GameState,
    player_target: &str,
    card_id: i16,
    src_zone: &str,
    dst_zone: &str,
    vacated_stage_area: Option<usize>,
    card_db: &CardDatabase,
) -> (bool, SmallVec<[i16; 4]>, SmallVec<[i16; 4]>) {
    // The removal needs `&mut Player`; the placement needs `&GameState` too,
    // so the two halves are sequenced rather than overlapped.
    //
    // A1: removal seat = resolvable target, else the moving card's located
    // owner. Resolved ONCE, and the placement uses the SAME resolved id: the
    // removal takes the card out of that seat's zone, so a second
    // `locate_card` in the placement would find nothing and the card would be
    // dropped between the two halves.
    let resolved_target: String = if gs.try_resolve_target_player_mut(player_target).is_some() {
        player_target.to_string()
    } else {
        match gs.locate_card(card_id) {
            Some((0, _)) => gs.player1.id.to_string(),
            Some((_, _)) => gs.player2.id.to_string(),
            None => {
                log::error!(
                    "[MOVE] unresolvable target '{player_target}' and card {card_id} unlocated — refusing move (wrong-player guard)"
                );
                return (false, SmallVec::new(), SmallVec::new());
            }
        }
    };
    let (removed, member_under, energy_under) = {
        let Some(player) = gs.try_resolve_target_player_mut(&resolved_target) else {
            return (false, SmallVec::new(), SmallVec::new());
        };
        remove_card_from_zone(player, card_id, src_zone, card_db)
    };
    if removed {
        let placed = place_card_in_zone_checked(
            gs,
            &resolved_target,
            card_id,
            dst_zone,
            vacated_stage_area,
            false,
            1,
        );
        return (placed, member_under, energy_under);
    }
    (false, SmallVec::new(), SmallVec::new())
}

pub fn resolve_indices_to_ids(
    player: &crate::player::Player,
    zone: &str,
    indices: &[usize],
) -> Vec<i16> {
    let cards = zone_cards(player, zone);
    indices
        .iter()
        .filter_map(|&idx| cards.get(idx).copied())
        .collect()
}

/// Batch form of [`move_card`]. Every card in the batch goes through the same
/// checked writer, so a prohibited card is refused (and sent to the waitroom)
/// even when it is one of several cards being moved.
pub fn move_cards(
    gs: &mut crate::game_state::GameState,
    player_target: &str,
    card_ids: &[i16],
    src_zone: &str,
    dst_zone: &str,
    vacated_stage_area: Option<usize>,
    card_db: &CardDatabase,
) -> (usize, SmallVec<[i16; 4]>, SmallVec<[i16; 4]>) {
    let mut count = 0;
    let mut member_under = SmallVec::new();
    let mut energy_under = SmallVec::new();
    for &card_id in card_ids {
        let (moved, mu, eu) = move_card(
            gs,
            player_target,
            card_id,
            src_zone,
            dst_zone,
            vacated_stage_area,
            card_db,
        );
        member_under.extend(mu);
        energy_under.extend(eu);
        if moved {
            count += 1;
            // Physical transfer done: drop any revealed-snapshot entry
            // for this card so a later revealed-source effect cannot
            // copy it a second time (see `purge_revealed_snapshot`).
            gs.purge_revealed_snapshot(card_id);
        }
    }
    (count, member_under, energy_under)
}

/// Card-level half of the success-zone placement rule: does `card_id` print a
/// 常時 「〜に置くことができない」 restriction covering `zone`?
///
/// Needs only the card database, deliberately — a caller that already holds
/// `&mut Player` cannot borrow `&GameState`, but it can always reach the
/// database. Pair it with `GameState::zone_placement_prohibited` (the other
/// half) and feed both to [`placement_allowed`].
///
/// LiveCardZone and SuccessLiveZone are treated as the same place for the
/// purpose of a printed restriction, because the live area is where a card
/// waits to be sent to the success zone.
pub fn card_printed_place_restriction(
    card_db: &CardDatabase,
    card_id: i16,
    zone: &str,
) -> bool {
    let Some(card) = card_db.get_card(card_id) else {
        return false;
    };
    for ar in &card.abilities {
        // Borrow, don't own — read-only trigger/effect field checks.
        let ability_owned;
        let ability = crate::resolve_ability!(ar, ability_owned);
        if !crate::game_state::GameState::ability_matches_trigger(
            &ability,
            &crate::game_state::AbilityTrigger::Constant,
        ) {
            continue;
        }
        let Some(ref effect) = ability.effect else {
            continue;
        };
        let restricted_to = effect.filter().restricted_destination.as_deref().or(effect.destination.map(|d| d.to_str()));
        if effect.action != crate::ability::enums::ActionType::Restriction
            || effect.filter().restriction_type.as_deref() != Some("cannot_place")
        {
            continue;
        }
        let rz = restricted_to.and_then(ZoneId::from_str);
        let cz = ZoneId::from_str(zone);
        if rz == cz
            || rz == Some(ZoneId::LiveCardZone) && cz == Some(ZoneId::SuccessLiveZone)
            || rz == Some(ZoneId::SuccessLiveZone) && cz == Some(ZoneId::LiveCardZone)
        {
            log::debug!(
                "Card {} cannot be placed in {} due to constant ability restriction",
                card.card_no,
                zone
            );
            return true;
        }
    }
    false
}

/// **The rule, in one place.** A card may be written into `destination` only if
/// neither the card itself (printed 常時 restriction) nor the game (runtime
/// prohibition) bars it.
///
/// Only the success live card zone is gated: every other destination in this
/// engine is unrestricted, and the printed clause is about being sent to the
/// success zone in the first place.
fn placement_allowed(
    printed_blocked: bool,
    zone_prohibited: bool,
    destination: &str,
) -> bool {
    if ZoneId::from_str(destination) != Some(ZoneId::SuccessLiveZone) {
        return true;
    }
    !printed_blocked && !zone_prohibited
}

/// Rule 8.4.7 / Q125 / 逃走迷走メビウスループ — **the only way to write a card
/// into a zone from an ability, when you have the `GameState`.**
///
/// A card barred from the success live card zone must not be placed there by
/// ANY route: the printed 常時 restriction on PL!S-bp2-024-L (Q125:
/// 「このカードは成功ライブカード置き場に置くことができない。」) and the turn-long
/// prohibition from 逃走迷走メビウスループ both live in `can_place_card_in_zone`.
/// That predicate was correct from the start; what kept breaking was *call
/// sites that never asked it* — the live-check picker, the replacement prompt,
/// the move pipeline, and every effect that said 「成功ライブカード置き場に置く」.
///
/// So the raw writer below is PRIVATE to this module: a new effect cannot reach
/// it, and therefore cannot skip the check. A refused card goes to the waitroom,
/// which is the engine's existing convention for an unplaceable destination
/// (see the stage-full fallback in `place_card_in_zone`).
pub fn place_card_in_zone_checked(
    gs: &mut crate::game_state::GameState,
    player_target: &str,
    card_id: i16,
    destination: &str,
    vacated_stage_area: Option<usize>,
    is_max: bool,
    count: usize,
) -> bool {
    // Both facts are computed before the `&mut Player` borrow is taken; the
    // verdict itself comes from `placement_allowed`, so this path and the
    // `&mut Player` path below can never disagree.
    let printed_blocked = card_printed_place_restriction(&gs.card_database, card_id, destination);
    let zone_prohibited = gs.zone_placement_prohibited(destination);
    let allowed = placement_allowed(printed_blocked, zone_prohibited, destination);
    // Rule 7.2: only energy cards may enter the Energy Zone. The generic
    // writer used to bypass `EnergyZone::add_card`'s type check entirely.
    let energy_ok = !ZoneId::from_str(destination).is_some_and(|z| z.equivalent(&ZoneId::Energy))
        || gs
            .card_database
            .get_card(card_id)
            .map(|c| c.is_energy())
            .unwrap_or(false);
    // A1: never place into a guessed seat. Fallbacks in order: the
    // resolvable target, then the moving card's located owner (the truth
    // for a move's destination), else refuse WITHOUT placing (the card
    // stays where the caller took it from — conserved, never lost into
    // a scratch player).
    let player = match gs.try_resolve_target_player_mut(player_target) {
        Some(player) => player,
        None => match gs.locate_card(card_id) {
            Some((0, _)) => &mut gs.player1,
            Some((_, _)) => &mut gs.player2,
            None => {
                log::error!(
                    "[PLACE] unresolvable target '{player_target}' and card {card_id} unlocated — refusing placement (wrong-player guard)"
                );
                return false;
            }
        },
    };
    if !allowed {
        log::debug!(
            "[PLACE_BLOCKED] card={} dest={} target={} — cannot_place restriction, card goes to waitroom",
            card_id,
            destination,
            player_target
        );
        player.waitroom.add_card(card_id);
        return false;
    }
    if !energy_ok {
        log::warn!(
            "[PLACE] card={} dest={} target={} — non-energy card refused by Energy Zone (Rule 7.2), card goes to waitroom",
            card_id,
            destination,
            player_target
        );
        player.waitroom.add_card(card_id);
        return false;
    }
    place_card_in_zone(player, card_id, destination, vacated_stage_area, is_max, count)
}

/// Same rule as [`place_card_in_zone_checked`], for callers that already hold a
/// `&mut Player` and therefore cannot hand over the `GameState`.
///
/// The caller supplies the two halves of the rule as it found them:
/// `card_db` for the printed restriction, and `zone_prohibited` (from
/// `GameState::zone_placement_prohibited`, sampled *before* the `&mut Player`
/// borrow) for the runtime one. Both funnel into the same
/// [`placement_allowed`], so this is not a second copy of the rule.
pub fn place_card_in_zone_checked_player(
    player: &mut crate::player::Player,
    card_id: i16,
    destination: &str,
    card_db: &CardDatabase,
    zone_prohibited: bool,
    vacated_stage_area: Option<usize>,
    is_max: bool,
    count: usize,
) -> bool {
    let printed_blocked = card_printed_place_restriction(card_db, card_id, destination);
    if !placement_allowed(printed_blocked, zone_prohibited, destination) {
        log::debug!(
            "[PLACE_BLOCKED] card={} dest={} (player-scope) — cannot_place restriction, card goes to waitroom",
            card_id,
            destination
        );
        player.waitroom.add_card(card_id);
        return false;
    }
    if ZoneId::from_str(destination).is_some_and(|z| z.equivalent(&ZoneId::Energy))
        && !player.energy_zone.can_place_card(card_db, card_id)
    {
        log::warn!(
            "[PLACE] card={} dest={} (player-scope) — non-energy card refused by Energy Zone (Rule 7.2), card goes to waitroom",
            card_id,
            destination
        );
        player.waitroom.add_card(card_id);
        return false;
    }
    place_card_in_zone(player, card_id, destination, vacated_stage_area, is_max, count)
}

/// Place a card in the given destination zone, handling all zone types.
/// Returns true if the card was placed, false if skipped (stage full with max).
///
/// **Private on purpose — the only two callers are the checked writers above.**
///
/// This is the raw zone writer. It knows nothing about placement restrictions,
/// so exposing it is exactly how the Q125 rule got skipped in four places.
/// Reach it through `place_card_in_zone_checked` (you have the `GameState`) or
/// `place_card_in_zone_checked_player` (you already hold a `&mut Player`);
/// both consult `placement_allowed`.
fn place_card_in_zone(
    player: &mut crate::player::Player,
    card_id: i16,
    destination: &str,
    vacated_stage_area: Option<usize>,
    is_max: bool,
    count: usize,
) -> bool {
    match ZoneId::from_str(destination) {
        Some(ZoneId::Hand) => {
            player.hand.add_card(card_id);
            true
        }
        Some(ZoneId::Discard) | Some(ZoneId::Waitroom) => {
            player.waitroom.add_card(card_id);
            true
        }
        Some(ZoneId::Stage) | Some(ZoneId::EmptyArea) => {
            let empty_slots: Vec<usize> = (0..3).filter(|&i| player.stage.stage[i] == -1).collect();
            if is_max && empty_slots.len() < count {
                return false;
            }
            if let Some(pos) = stage_first_empty(&player.stage.stage) {
                player.stage.set_slot(pos, card_id);
                // Rule 9.6.2.1.2.1: Card deployed to stage, track it.
                player.track_deployment(card_id);
            } else {
                // Stage full — return card to discard instead of hand
                player.waitroom.add_card(card_id);
            }
            true
        }
        Some(ZoneId::Deck) | Some(ZoneId::DeckTop) => {
            let idx = vacated_stage_area
                .unwrap_or(0)
                .min(player.main_deck.cards.len());
            player.main_deck.insert_at(idx, card_id);
            true
        }
        Some(ZoneId::DeckBottom) => {
            player.main_deck.add_to_bottom(card_id);
            true
        }
        Some(ZoneId::Energy) | Some(ZoneId::EnergyZone) => {
            player.energy_zone.add_card_wait(card_id);
            true
        }
        Some(ZoneId::EnergyDeck) => {
            player.energy_deck.add_card(card_id);
            true
        }
        Some(ZoneId::LiveCardZone) => {
            player.live_card_zone.add_card(card_id);
            true
        }
        Some(ZoneId::SuccessLiveZone) => {
            player.success_live_card_zone.add_card(card_id);
            true
        }
        Some(ZoneId::SameArea) => {
            log::debug!(
                "[TRACE_SAME_AREA] card={} vacated={:?} stage_before={:?} first_empty={:?}",
                card_id,
                vacated_stage_area,
                player.stage.stage,
                stage_first_empty(&player.stage.stage)
            );
            if let Some(pos) = vacated_stage_area {
                if pos < 3 && player.stage.stage[pos] == -1 {
                    player.stage.set_slot(pos, card_id);
                    player.track_deployment(card_id);
                } else if let Some(ep) = stage_first_empty(&player.stage.stage) {
                    player.stage.set_slot(ep, card_id);
                    player.track_deployment(card_id);
                } else {
                    // Stage full: same convention as the Stage arm —
                    // waitroom, not hand (hand was a silent free draw).
                    player.waitroom.add_card(card_id);
                }
            } else if let Some(ep) = stage_first_empty(&player.stage.stage) {
                player.stage.set_slot(ep, card_id);
                player.track_deployment(card_id);
            } else {
                player.waitroom.add_card(card_id);
            }
            log::debug!("[TRACE_SAME_AREA] stage_after={:?}", player.stage.stage);
            true
        }
        Some(ZoneId::UnderMember) => {
            // Rule 4.5.5: Place card under a member
            // Fallback: prefer center, then left, then right. Warn when the
            // fallback engages: 「このメンバーの下」 without a vacated slot
            // is underspecified, and silently picking the centre member
            // hides a caller that forgot to pass its slot.
            if vacated_stage_area.is_none() {
                log::warn!(
                    "[PLACE_UNDER] no vacated slot for under-member placement of card {card_id} — centre-first fallback"
                );
            }
            let target_idx = if let Some(pos) = vacated_stage_area {
                pos
            } else if player.stage.stage[1] != -1 {
                1
            } else if player.stage.stage[0] != -1 {
                0
            } else if player.stage.stage[2] != -1 {
                2
            } else {
                player.waitroom.add_card(card_id);
                return true;
            };
            let area = pos_to_area(target_idx);
            player.stage.place_under_card(area, card_id);
            true
        }
        _ => {
            if destination.is_empty() {
                // Unspecified destination keeps the waitroom convention.
                player.waitroom.add_card(card_id);
                true
            } else {
                // Unknown destination: previously landed in hand and
                // reported success — a misspelled/pseudo destination
                // silently became a draw. Refuse visibly instead; the
                // card is conserved in the waitroom (blocked-placement
                // convention) and the caller sees `false`.
                log::warn!(
                    "[PLACE_DEST] unknown destination '{destination}' for card {card_id} — refused to waitroom"
                );
                player.waitroom.add_card(card_id);
                false
            }
        }
    }
}

pub fn stage_first_empty(stage: &[i16; 3]) -> Option<usize> {
    if stage[1] == -1 {
        Some(1)
    } else if stage[0] == -1 {
        Some(0)
    } else if stage[2] == -1 {
        Some(2)
    } else {
        None
    }
}

/// Single source of truth for stage slot index → area. Delegates to
/// [`MemberArea::from_index`]; the `RightSide` fallback preserves the
/// historical `_ => RightSide` arm for out-of-range indices.
pub fn pos_to_area(pos: usize) -> crate::zones::MemberArea {
    crate::zones::MemberArea::from_index(pos).unwrap_or(crate::zones::MemberArea::RightSide)
}

