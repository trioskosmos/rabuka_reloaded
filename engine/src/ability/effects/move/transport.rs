use super::{AbilityResolver, GameState, Player, util};
use crate::core::constants::CountCast;
#[cfg(feature = "no_std")]
use alloc::{string::String, vec::Vec};
use smallvec::SmallVec;

/// Move energy cards from under stage member `stage_idx` to the energy zone
/// in WAIT state. `limit` caps how many energies move (`None` = all, for the
/// 「すべてのエネルギーカード」 shape); a fixed count clause
/// (「エネルギーカード1枚」, PL!N-bp8-001-P) passes `Some(count)` so the
/// surplus stays under its member.
pub(crate) fn drain_under_cards_to_energy_zone(
    gs: &mut GameState,
    target: &str,
    stage_idx: usize,
    limit: Option<usize>,
) -> Vec<i16> {
    let Some(player) = gs.try_resolve_target_player_mut(target) else {
        return Vec::new();
    };
    let under = player.stage.take_under(stage_idx);
    let mut moved = Vec::new();
    let pid = gs.ability_queue.current_entry()
        .map(|e| e.player_id.clone())
        .unwrap_or_else(|| crate::core::player::PlayerId::p1().clone());
    for cid in under {
        let is_energy = gs.card_database.get_card(cid).is_some_and(|c| c.is_energy());
        if is_energy {
            if limit.is_some_and(|cap| moved.len() >= cap) {
                // Count already satisfied: the surplus energy stays under
                // its member instead of being swept along.
                let Some(player) = gs.try_resolve_target_player_mut(target) else {
                    return moved;
                };
                player.stage.push_under(stage_idx, cid);
                continue;
            }
            let Some(player) = gs.try_resolve_target_player_mut(target) else {
                return moved;
            };
            player.energy_zone.add_card_wait(cid);
            gs.set_orientation(cid, "wait");
            moved.push(cid);
            gs.push_movement_event_typed(
                cid,
                crate::core::types::ZoneId::UnderMember,
                crate::core::types::ZoneId::EnergyZone,
                gs.activating_card,
                &pid,
                true,
            );
        } else {
            // Burn!! (PL!N-bp7-029-L) moves only the ENERGY cards under a
            // member (「すべてのエネルギーカード」). A member card stacked
            // under the same member stays with its host (Rule 4.5.5) until
            // the host itself leaves the stage (Rule 10.5.3).
            let Some(player) = gs.try_resolve_target_player_mut(target) else {
                return moved;
            };
            player.stage.push_under(stage_idx, cid);
        }
    }
    gs.recalculate_constants();
    moved
}

/// Remove `card_id` from one of `player`'s movable zones (`hand`, `waitroom`,
/// `stage`, `energy_zone`, `live_card_zone`).
/// Returns `true` if the card was physically removed, `false` if it was not
/// present in any of those zones. The live zone is included because
/// LiveCardZone select-action prompts now peek (cards stay in zone until a
/// downstream move step transfers them via `atomic_take_for_transfer`);
/// without them that transfer was refused as a conservation risk and the
/// move silently never happened (`PL!S-bp6-004-R` topdeck step).
pub(crate) fn remove_card_from_any_zone(
    player: &mut Player,
    last_vacated_stage_area: &mut Option<u8>,
    card_id: i16,
) -> bool {
    if let Some(pos) = player.hand.cards.iter().position(|&id| id == card_id) {
        player.hand.remove_at(pos);
        true
    } else if let Some(pos) = player.waitroom.cards.iter().position(|&id| id == card_id) {
        player.waitroom.remove_at(pos);
        true
    } else if let Some(pos) = player.stage.stage.iter().position(|&id| id == card_id) {
        player.stage.set_slot(pos, -1);
        player.deployed_this_turn.retain(|id| *id != card_id);
        *last_vacated_stage_area = Some(pos.u8_count());
        true
    } else if let Some(pos) = player.energy_zone.cards.iter().position(|&id| id == card_id) {
        let _ = player.energy_zone.remove_at(pos);
        true
    } else if let Some(pos) = player
        .live_card_zone
        .cards
        .iter()
        .position(|&id| id == card_id)
    {
        player.live_card_zone.remove_at(pos);
        true
    } else {
        false
    }
}

/// Atomically take `card_id` from `use_p2`'s movable zones before placement.
///
/// Returns `true` when placement is safe: either the card was physically
/// removed from `player` (`-1 + 1 = 0`), or the card is currently in NO
/// physical zone of either player (transient look-at buffer / synthetic test).
///
/// Returns `false` (refusing placement) when `card_id` was NOT removed from
/// `player` AND still physically exists in some zone (e.g. opponent's waitroom,
/// `success_live_card_zone`, or `main_deck`) — placing it would create a
/// duplicate copy and break card conservation.
pub(crate) fn atomic_take_for_transfer(
    gs: &mut GameState,
    use_p2: bool,
    card_id: i16,
    source_tag: &str,
) -> bool {
    if card_id < 0 {
        return true;
    }
    let mut vacated: Option<u8> = None;
    let removed = {
        let player = if use_p2 {
            &mut gs.player2
        } else {
            &mut gs.player1
        };
        remove_card_from_any_zone(player, &mut vacated, card_id)
    };
    if vacated.is_some() {
        gs.last_vacated_stage_area = vacated;
    }
    if removed {
        // The card has a new home being assigned by the caller; any
        // revealed-cards snapshot entry for it is now stale (see
        // `GameState::purge_revealed_snapshot`).
        gs.purge_revealed_snapshot(card_id);
        return true;
    }
    if let Some((seat, zone)) = gs.locate_card(card_id) {
        log::debug!(
            "[ATOMIC_TRANSFER_REFUSED] source={} cid={} target_p2={} still_in=(seat={}, zone={:?}) — refusing placement to preserve card conservation",
            source_tag,
            card_id,
            use_p2,
            seat,
            zone
        );
        return false;
    }
    true
}

pub(crate) fn matching_waitroom_indices(player: &Player, cards: &[i16]) -> Vec<usize> {
    let mut indices = Vec::new();
    for &cid in cards {
        for (i, &wc) in player.waitroom.cards.iter().enumerate() {
            if wc == cid && !indices.contains(&i) {
                indices.push(i);
            }
        }
    }
    indices
}

/// Take `cid` out of whichever physical zone still holds it.
///
/// Returns `true` if `cid` was physically removed from a zone, or `false` if it
/// was not found in any eligible source zone.
///
/// A revealed card is only a *record* of visibility — the card itself is
/// still somewhere: a yell card in a waitroom, a deck-peeked card in a deck,
/// an ability-revealed card in hand, or a card revealed from the stage, the
/// energy zone, the live zone or the success live zone. The caller
/// (`move_from_revealed`) is about to place it via
/// `place_card_in_zone_checked` (which only inserts, never removes), so it must
/// be removed from its physical zone first to preserve card conservation. The
/// order below is p1 before p2 — first match wins, so a card present on both
/// sides is taken from one, not both (physical ids are unique, so that cannot
/// alias two real cards).
fn remove_one_from_physical_zones(gs: &mut GameState, cid: i16, is_yell_reveal: bool) -> bool {
    if let Some(pos) = gs.player1.waitroom.cards.iter().position(|&c| c == cid) {
        gs.player1.waitroom.remove_at(pos);
        return true;
    }
    if let Some(pos) = gs.player2.waitroom.cards.iter().position(|&c| c == cid) {
        gs.player2.waitroom.remove_at(pos);
        return true;
    }
    if !is_yell_reveal {
        // Yell / ReYell cards were already drawn out of main_deck into
        // resolution_zone (or drained to waitroom), so they are NEVER in
        // main_deck or hand unless a deck refresh already shuffled them back
        // into main_deck — searching main_deck/hand for a yell reveal would
        // either pull a refreshed card illegally or delete an aliased copy.
        if let Some(pos) = gs.player1.main_deck.cards.iter().position(|&c| c == cid) {
            gs.player1.main_deck.remove_at(pos);
            return true;
        }
        if let Some(pos) = gs.player2.main_deck.cards.iter().position(|&c| c == cid) {
            gs.player2.main_deck.remove_at(pos);
            return true;
        }
        if let Some(pos) = gs.player1.hand.cards.iter().position(|&c| c == cid) {
            log::debug!(
                "[REMOVE_FROM_PHYSICAL] cid={} removed from p1.hand before placement",
                cid
            );
            gs.player1.hand.remove_at(pos);
            return true;
        }
        if let Some(pos) = gs.player2.hand.cards.iter().position(|&c| c == cid) {
            log::debug!(
                "[REMOVE_FROM_PHYSICAL] cid={} removed from p2.hand before placement",
                cid
            );
            gs.player2.hand.remove_at(pos);
            return true;
        }
        // The remaining physical zones. A revealed card can sit on stage (a
        // reveal of a staged member), in the energy zone, or in the live /
        // success live zones; leaving it there while placing it again is the
        // exact duplication this function exists to prevent.
        for player_idx in 0..2 {
            if remove_stage_top_card(gs, player_idx, cid) {
                log::debug!(
                    "[REMOVE_FROM_PHYSICAL] cid={} removed from p{} stage before placement",
                    cid,
                    player_idx + 1
                );
                return true;
            }
        }
        if let Some(pos) = gs.player1.energy_zone.cards.iter().position(|&c| c == cid) {
            gs.player1.energy_zone.remove_at(pos);
            return true;
        }
        if let Some(pos) = gs.player2.energy_zone.cards.iter().position(|&c| c == cid) {
            gs.player2.energy_zone.remove_at(pos);
            return true;
        }
        if let Some(pos) = gs.player1.live_card_zone.cards.iter().position(|&c| c == cid) {
            gs.player1.live_card_zone.cards.remove(pos);
            return true;
        }
        if let Some(pos) = gs.player2.live_card_zone.cards.iter().position(|&c| c == cid) {
            gs.player2.live_card_zone.cards.remove(pos);
            return true;
        }
        if let Some(pos) = gs.player1.success_live_card_zone.cards.iter().position(|&c| c == cid) {
            gs.player1.success_live_card_zone.cards.remove(pos);
            return true;
        }
        if let Some(pos) = gs.player2.success_live_card_zone.cards.iter().position(|&c| c == cid) {
            gs.player2.success_live_card_zone.cards.remove(pos);
            return true;
        }
    }
    false
}

/// Remove `cid` from the top of a stage slot, recycling what was underneath by
/// Rule 10.5.3-10.5.4 (member under-cards -> waitroom, energy -> energy deck).
fn remove_stage_top_card(gs: &mut GameState, player_idx: usize, cid: i16) -> bool {
    let db = gs.card_database.clone();
    let player = if player_idx == 0 {
        &mut gs.player1
    } else {
        &mut gs.player2
    };
    let Some(slot) = player.stage.stage.iter().position(|&c| c == cid) else {
        return false;
    };
    player.stage.stage[slot] = -1;
    let area = crate::zones::MemberArea::from_index(slot)
        .unwrap_or(crate::zones::MemberArea::Center);
    let (waitroom, energy) = player.stage.recycle_under_cards(area, &db);
    for c in waitroom {
        player.waitroom.add_card(c);
    }
    for c in energy {
        player.energy_deck.add_card(c);
    }
    true
}

impl AbilityResolver {
    pub fn move_from_revealed(
        &mut self,
        gs: &mut GameState,
        indices: &[usize],
        validate_card: &mut impl FnMut(i16) -> bool,
        dst: &str,
    ) -> Vec<i16> {
        log::debug!(
            "[MOVE_FROM_REVEALED] indices={:?} revealed_before={}",
            indices,
            gs.revealed_cards.len()
        );
        let cards_with_kind: Vec<(i16, bool)> = {
            let (revealed, revealed_meta) = (&mut gs.revealed_cards, &mut gs.revealed_card_meta);
            let mut result = Vec::new();
            let mut removed: Vec<usize> = indices.to_vec();
            removed.sort_by(|a, b| b.cmp(a));
            for &i in &removed {
                if i < revealed.len() {
                    let cid = revealed.remove(i);
                    let is_yell_reveal = if i < revealed_meta.len() {
                        let meta = revealed_meta.remove(i);
                        matches!(
                            meta.reveal_type,
                            crate::game_state::RevealType::Yell
                                | crate::game_state::RevealType::ReYell
                        )
                    } else {
                        // Synthetic tests that push straight into revealed_cards
                        // without meta while yell_occurred is true.
                        gs.yell_occurred
                    };
                    if validate_card(cid) {
                        result.push((cid, is_yell_reveal));
                    }
                }
            }
            result
        };
        // Phase 1: remove ALL selected cards from their physical source zones
        // BEFORE placing any of them, so moving multiple aliased IDs to
        // `waitroom` does not delete an earlier card placed in the same batch.
        for &(cid, is_yell_reveal) in &cards_with_kind {
            remove_one_from_physical_zones(gs, cid, is_yell_reveal);
        }
        // Phase 2: place all selected cards into `dst`.
        // Don't set self.selected_cards here — cards moved from
        // revealed_cards are effect-internal (not user-targeted
        // selections), and would bleed into downstream gain_resource
        // via the "pure sequential select→gain_resource" path.
        // NOTE: no locate-based stale refusal here — card ids alias
        // sibling copies in synthetic fixtures (phases.rs:774), so
        // "found in some zone" cannot distinguish the revealed copy
        // from its siblings. Staleness is prevented at the source by
        // `purge_revealed_snapshot` on every physical transfer.
        // Recipient is the executing ability's owner, not whoever is
        // "active" during this resolution window: LVD autos resolve in
        // the opponent's performance window, and active-player placement
        // handed p1's revealed pick to p2 (arena_failure_g24).
        let tgt = gs
            .ability_queue
            .current_entry()
            .map(|e| e.player_id.clone())
            .unwrap_or_else(|| gs.active_player().id.clone());
        let cards: Vec<i16> = cards_with_kind.iter().map(|&(cid, _)| cid).collect();
        for &cid in &cards {
            util::place_card_in_zone_checked(gs, &tgt, cid, dst, None, false, 1);
        }
        log::debug!(
            "[MOVE_FROM_REVEALED_DONE] moved={:?} revealed_after={}",
            cards,
            gs.revealed_cards.len()
        );
        cards
    }

    /// Move cards from under_member to a destination zone, using flat 3-position indexing.
    pub fn move_from_under_member(
        &mut self,
        gs: &mut GameState,
        indices: &[usize],
        validate_card: &mut impl FnMut(i16) -> bool,
        dst: &str,
        target: &str,
    ) -> Result<Vec<i16>, String> {
        let Some(player) = gs.try_resolve_target_player_mut(target) else {
            return Err(format!(
                "unresolvable target '{target}' — refusing (wrong-player guard)"
            ));
        };
        let mut cards_to_move: Vec<(usize, i16)> = Vec::new();
        for &idx in indices.iter() {
            let mut global_idx = 0;
            let mut found = false;
            for si in 0..3 {
                if idx < global_idx + player.stage.under_cards[si].len() {
                    let card_id = player.stage.under_cards[si][idx - global_idx];
                    if !validate_card(card_id) {
                        return Err(format!(
                            "Card {:?} does not match required type filter for under_member selection",
                            card_id
                        ));
                    }
                    cards_to_move.push((si, card_id));
                    found = true;
                    break;
                }
                global_idx += player.stage.under_cards[si].len();
            }
            if !found {
                return Err(format!("Card at index {} not found in under_member", idx));
            }
        }
        let mut moved_out: Vec<(usize, i16)> = Vec::new();
        for (si, card_id) in &cards_to_move {
            if let Some(pos) = player.stage.under_cards[*si]
                .iter()
                .position(|&c| c == *card_id)
            {
                player.stage.under_cards[*si].remove(pos);
                moved_out.push((*si, *card_id));
            }
        }
        // Record which stage member(s) hosted the moved cards so a following
        // 「そうした場合、そのメンバーは…」 gain step can target THEM specifically
        // (see resolve_gain_resource_targets / last_under_move_host_ids).
        let mut host_ids: SmallVec<[i16; 4]> = SmallVec::new();
        for (si, _) in &moved_out {
            if let Some(&host) = player.stage.stage.get(*si) {
                if host != -1 && !host_ids.contains(&host) {
                    host_ids.push(host);
                }
            }
        }
        log::debug!(
            "[UNDER_MEMBER_MOVE] moved={} hosts={:?} dst={} target={}",
            moved_out.len(),
            host_ids,
            dst,
            target
        );
        // `player`'s borrow of `gs` ends here (last use above); the mods
        // update below re-borrows gs directly.
        // The placements go through the checked writer now that the `&mut
        // Player` borrow has been released — a card barred from the destination
        // (e.g. the success live card zone, Q125) is refused here too.
        for &(_, cid) in &moved_out {
            util::place_card_in_zone_checked(gs, target, cid, dst, None, false, 1);
        }
        for host in host_ids {
            gs.mods.record_under_move_host(host);
        }
        gs.recalculate_constants();
        // Don't save energy card IDs in selected_cards — they would leak
        // into downstream sequential actions (e.g. gain_resource heart targets).
        // moved_cards already tracks these via the caller.
        //
        // Return what ACTUALLY left the under-member stack, not what was
        // requested: a duplicate id (or a second lookup after the first
        // removal) used to be reported as moved while only one copy left.
        Ok(moved_out.into_iter().map(|(_, cid)| cid).collect())
    }
}