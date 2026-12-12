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
/// reveal is returned. An index whose owner is unrecorded is **kept**: fixtures
/// and a few legacy paths fill `revealed_cards` directly, and dropping those
/// cards would silently zero every count instead of failing loudly.
///
/// This is the single owner-filtering policy for reveals — the condition side
/// (`ConditionContext::revealed_cards_scoped_to`) delegates here rather than
/// keeping a second copy.
pub(crate) fn revealed_cards_for_seat(
    gs: &crate::game_state::GameState,
    wanted_seat: Option<u8>,
) -> Vec<i16> {
    gs.revealed_cards
        .iter()
        .enumerate()
        .filter(|(index, _)| {
            match (
                wanted_seat,
                gs.revealed_card_meta.get(*index).and_then(|m| m.owner),
            ) {
                (Some(want), Some(owner)) => owner == want,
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
    let wanted_seat = match target {
        "self" | "opponent" => Some(gs.seat_index_by_id(&gs.resolve_target_player(target).id)),
        _ => None,
    };
    revealed_cards_for_seat(gs, wanted_seat)
}

/// The full reveal HISTORY for one seat (E9): initial-yell snapshot +
/// re-yell snapshot + the live pool (owner-filtered through
/// [`revealed_cards_for_seat`]) + that seat's cheer buffer. The history
/// vectors carry no owner meta (plain id lists), so those segments stay
/// unfiltered — callers with a stricter gate (movement cause player)
/// apply it on top. `None` seat = unscoped: both cheer buffers.
pub(crate) fn revealed_history_for_seat(
    gs: &crate::game_state::GameState,
    wanted_seat: Option<u8>,
) -> SmallVec<[i16; 12]> {
    let mut out: SmallVec<[i16; 12]> = SmallVec::new();
    out.extend(gs.initial_yell_revealed_cards.iter().copied());
    out.extend(gs.re_yell_revealed_cards.iter().copied());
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
