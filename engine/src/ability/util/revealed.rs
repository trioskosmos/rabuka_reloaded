//! Revealed-card pools by seat (E4 split from `util.rs`; re-exported
//! crate-privately from `util`).

use smallvec::SmallVec;
#[cfg(feature = "no_std")]
use alloc::vec::Vec;

/// The revealed cards belonging to one seat, in reveal order.
///
/// Reveals are stored once on the [`GameState`](crate::game_state::GameState) because a single yell can reveal
/// cards for either player; the owner travels beside them in `revealed_card_meta`.
/// `wanted_seat` of `None` means the clause did not scope by player, so every
/// reveal is returned. An index whose owner is unrecorded is **dropped**
/// when scoped (fail-closed): it counts for neither seat rather than
/// leaking into both. Producers record owners via `push_revealed_card`;
/// the `[REVEALED_OWNER_FALLBACK]` trace below names any that slip through.
///
/// This is the single owner-filtering policy for reveals — the condition side
/// (`ConditionContext::revealed_cards_scoped_to`) delegates here rather than
/// keeping a second copy.
pub(crate) fn revealed_cards_for_seat(
    gs: &crate::game_state::GameState,
    wanted_seat: Option<u8>,
) -> Vec<i16> {
    // E11 visibility: an unrecorded owner is DROPPED when scoped
    // (fail-closed since D30). The trace names any that slip through so
    // the next debugging session sees the producer gap instead of
    // inferring it from a short count.
    if wanted_seat.is_some() {
        let unrecorded = gs
            .revealed_cards
            .iter()
            .enumerate()
            .filter(|(index, _)| {
                gs.revealed_card_meta
                    .get(*index)
                    .and_then(|m| m.owner)
                    .is_none()
            })
            .count();
        if unrecorded > 0 {
            log::debug!(
                "[REVEALED_OWNER_FALLBACK] seat={:?}: {} revealed card(s) have no recorded owner and are dropped (fail-closed)",
                wanted_seat,
                unrecorded
            );
        }
    }
    gs.revealed_cards
        .iter()
        .enumerate()
        .filter(|(index, _)| {
            match (
                wanted_seat,
                gs.revealed_card_meta.get(*index).and_then(|m| m.owner),
            ) {
                (Some(want), Some(owner)) => owner == want,
                // Fail-closed (E11 residual closed): an unrecorded owner
                // counts for NEITHER seat when scoped. The old keep made
                // opponent reveals leak into own-seat counts; producers
                // record owners via push_revealed_card (target_player_index
                // now yields None only for genuinely unresolvable masters).
                (Some(_), None) => false,
                _ => true,
            }
        })
        .map(|(_, &card_id)| card_id)
        .collect()
}

/// [`revealed_cards_for_seat`] for an effect's `target` string.
///
/// `self` / `opponent` resolve through the same player lookup the effects use, so
/// a 「エールにより公開された自分のカード」 clause counts the requester's reveals
/// and not the opponent's. An unrecognised target scopes to nobody, matching the
/// condition-side helper.
pub(crate) fn revealed_cards_of(
    gs: &crate::game_state::GameState,
    target: &str,
) -> Vec<i16> {
    // Scoped targets fail CLOSED: an unresolvable "self"/"opponent" scopes
    // to NOBODY (empty), never to the unscoped pool — `None` below the old
    // code meant "unscoped", so a seat-less clause leaked both players'
    // reveals. Explicit seat labels scope to that seat; "both" and
    // unrecognised/unscoped clauses keep the unscoped pool.
    let wanted_seat = match target {
        "self" | "opponent" => match gs.resolve_target_seat(target) {
            Some(seat) => Some(seat),
            None => {
                log::error!(
                    "revealed_cards_of unresolvable target '{}' — scopes to nobody (wrong-player guard)",
                    target
                );
                return Vec::new();
            }
        },
        _ => gs.resolve_target_seat(target),
    };
    revealed_cards_for_seat(gs, wanted_seat)
}

/// Append one snapshot segment, owner-filtered by its parallel owners vec
/// (E9). An index with no recorded owner is dropped when scoped — the
/// same fail-closed policy as [`revealed_cards_for_seat`].
fn extend_owned_segment(
    out: &mut SmallVec<[i16; 12]>,
    cards: &[i16],
    owners: &[Option<u8>],
    wanted_seat: Option<u8>,
) {
    for (index, &card_id) in cards.iter().enumerate() {
        match (wanted_seat, owners.get(index).copied().flatten()) {
            (Some(want), Some(owner)) => {
                if owner == want {
                    out.push(card_id);
                }
            }
            // Unrecorded owner: fail closed (see revealed_cards_for_seat).
            (Some(_), None) => {}
            (None, _) => out.push(card_id),
        }
    }
}

/// The full reveal HISTORY for one seat (E9): initial-yell snapshot +
/// re-yell snapshot + the live pool (owner-filtered through
/// [`revealed_cards_for_seat`]) + that seat's cheer buffer. The snapshot
/// segments are owner-filtered through their parallel owners vecs; an
/// unrecorded owner is dropped when scoped (fail-closed, as in
/// [`revealed_cards_for_seat`]). `None` seat = unscoped: both cheer
/// buffers.
pub(crate) fn revealed_history_for_seat(
    gs: &crate::game_state::GameState,
    wanted_seat: Option<u8>,
) -> SmallVec<[i16; 12]> {
    let mut out: SmallVec<[i16; 12]> = SmallVec::new();
    extend_owned_segment(
        &mut out,
        &gs.initial_yell_revealed_cards,
        &gs.initial_yell_revealed_card_owners,
        wanted_seat,
    );
    extend_owned_segment(
        &mut out,
        &gs.re_yell_revealed_cards,
        &gs.re_yell_revealed_card_owners,
        wanted_seat,
    );
    out.extend(revealed_cards_for_seat(gs, wanted_seat).iter().copied());
    match wanted_seat {
        Some(0) => out.extend(gs.player1_cheer_revealed_cards.iter().copied()),
        Some(1) => out.extend(gs.player2_cheer_revealed_cards.iter().copied()),
        _ => {
            out.extend(gs.player1_cheer_revealed_cards.iter().copied());
            out.extend(gs.player2_cheer_revealed_cards.iter().copied());
        }
    }
    out
}
