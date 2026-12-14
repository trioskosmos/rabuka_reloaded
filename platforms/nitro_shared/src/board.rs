//! Board snapshot: everything a renderer needs to draw one frame, derived
//! from `GameState` in exactly one place.
//!
//! This is the shared form of the logic the GBA board
//! (`platforms/gba/src/board.rs`) and the 3DS graphical flow each carry
//! privately: which player is "me", stage/live/live-set slot contents,
//! waited/hidden flags, actionable highlighting, and the pile counts.
//! Renderers (DS tile board now, 3DS flows later) consume the snapshot
//! and never re-derive zone semantics, so the hidden-live rule and the
//! active-player flip cannot drift between ports.
//!
//! Cursor/focus state is deliberately NOT here: it is input handling,
//! each port's own (GBA board cursor, 3DS touch/board navigation). The
//! snapshot is the passive picture both screens show.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use rabuka_engine::core::constants::{EMPTY_SLOT, STAGE_SIZE};
use rabuka_engine::game_state::{GameState, Phase};
use rabuka_engine::player::Player;

/// Live-set cards stay face-down until the performance phase — presence
/// visible, identity hidden (the 3DS `live_hidden` rule; scored success
/// cards are public and always shown). Mirrors
/// `platforms/gba/src/board.rs::live_set_hidden`.
pub fn live_set_hidden(phase: &Phase) -> bool {
    !matches!(
        phase,
        Phase::FirstAttackerPerformance
            | Phase::SecondAttackerPerformance
            | Phase::LiveVictoryDetermination
    )
}

/// One drawable card slot.
#[derive(Clone, Copy, Debug, Default)]
pub struct NitroSlot<'a> {
    /// Card number, or None for an empty slot.
    pub card_no: Option<&'a str>,
    /// Referenced by a currently available action (highlight gold).
    pub actionable: bool,
    /// Card is in wait state (tapped).
    pub waited: bool,
    /// Face-down (identity hidden, presence visible).
    pub hidden: bool,
}

impl<'a> NitroSlot<'a> {
    fn empty() -> Self {
        NitroSlot {
            card_no: None,
            actionable: false,
            waited: false,
            hidden: false,
        }
    }
}

/// Pile counts for one player, for info lines.
#[derive(Clone, Copy, Debug, Default)]
pub struct NitroCounts {
    pub hand: usize,
    pub main_deck: usize,
    pub energy_deck: usize,
    pub waitroom: usize,
    /// Scored success live cards (the score proxy both boards show).
    pub success: usize,
    /// Active energy cards (prefix of the energy zone).
    pub energy_active: usize,
    /// Total energy cards (active + waited).
    pub energy_total: usize,
    /// Total blade on stage (3DS header `BL:` line).
    pub total_blades: u32,
}

fn counts(gs: &GameState, p: &Player) -> NitroCounts {
    NitroCounts {
        hand: p.hand.cards.len(),
        main_deck: p.main_deck.cards.len(),
        energy_deck: p.energy_deck.cards.len(),
        waitroom: p.waitroom.cards.len(),
        success: p.success_live_card_zone.cards.len(),
        energy_active: p.energy_zone.active_count() as usize,
        energy_total: p.energy_zone.cards.len(),
        total_blades: p.stage.total_blades(
            &gs.card_database,
            &gs.mods.blade_modifiers,
            &gs.mods.orientation_modifiers,
            false,
        ) as u32,
    }
}

/// One board frame as plain data. Card numbers borrow from the game
/// state's database; build, render, drop (never stored across frames).
pub struct NitroBoard<'a> {
    /// "T3 MAIN P1>" style header.
    pub header: String,
    pub me: NitroCounts,
    pub you: NitroCounts,
    /// Stage slots, left to right (opponent on top row of the picture).
    pub you_stage: [NitroSlot<'a>; 3],
    pub me_stage: [NitroSlot<'a>; 3],
    /// Scored success lives (public).
    pub you_live: [NitroSlot<'a>; 3],
    pub me_live: [NitroSlot<'a>; 3],
    /// Live cards set for the performance (face-down until then).
    pub you_live_set: [NitroSlot<'a>; 3],
    pub me_live_set: [NitroSlot<'a>; 3],
    /// All hand cards of the active player, in hand order. Renderers
    /// draw the window starting at `hand_offset` (the first
    /// `HAND_VISIBLE` of them) — see `snapshot` for the offset rule.
    pub hand: Vec<NitroSlot<'a>>,
    /// Start index of the default visible window into `hand`: around
    /// the first actionable hand card, so a playable card is never
    /// windowed off-screen; 0 when nothing is actionable.
    pub hand_offset: usize,
    /// True when the hand extends past one visible window.
    pub hand_more: bool,
}

/// Hand cards shown by a passive board picture. DS draws 10 mini-boxes
/// of 3 tiles on a 32-tile screen; wider ports window further.
pub const HAND_VISIBLE: usize = 10;

fn slot_of<'g>(
    gs: &'g GameState,
    cid: i16,
    hidden: bool,
    actionable: &[String],
) -> NitroSlot<'g> {
    if cid == EMPTY_SLOT {
        return NitroSlot::empty();
    }
    let card_no = gs.card_database.get_card(cid).map(|c| c.card_no.as_ref());
    NitroSlot {
        actionable: card_no
            .map(|cn| actionable.iter().any(|a| a.as_str() == cn))
            .unwrap_or(false),
        waited: gs.mods.get_orientation_modifier(cid).as_deref() == Some("wait"),
        card_no,
        hidden,
    }
}

/// Build the snapshot for `gs`. `actionable` is the deduped card-number
/// list from `PlatformUi::set_actionable_cards` (may be empty).
pub fn snapshot<'g>(gs: &'g GameState, actionable: &[String]) -> NitroBoard<'g> {
    snapshot_paged(gs, actionable, None)
}

/// As [`snapshot`], with an optional hand-window offset override
/// (manual hand paging; clamped to the last full window).
pub fn snapshot_paged<'g>(
    gs: &'g GameState,
    actionable: &[String],
    hand_offset_override: Option<usize>,
) -> NitroBoard<'g> {
    let me = gs.active_player();
    let you = if me.id == gs.player1.id {
        &gs.player2
    } else {
        &gs.player1
    };
    let hidden = live_set_hidden(&gs.current_phase);

    let mut you_stage = [NitroSlot::empty(); 3];
    let mut me_stage = [NitroSlot::empty(); 3];
    for i in 0..STAGE_SIZE.min(3) {
        you_stage[i] = slot_of(gs, you.stage.stage[i], false, actionable);
        me_stage[i] = slot_of(gs, me.stage.stage[i], false, actionable);
    }

    let zone3 = |cards: &[i16], hidden: bool, out: &mut [NitroSlot<'g>; 3]| {
        for i in 0..3 {
            match cards.get(i) {
                Some(&cid) => out[i] = slot_of(gs, cid, hidden, actionable),
                None => out[i] = NitroSlot::empty(),
            }
        }
    };
    let (mut you_live, mut me_live) = ([NitroSlot::empty(); 3], [NitroSlot::empty(); 3]);
    let (mut you_set, mut me_set) = ([NitroSlot::empty(); 3], [NitroSlot::empty(); 3]);
    zone3(&you.success_live_card_zone.cards, false, &mut you_live);
    zone3(&me.success_live_card_zone.cards, false, &mut me_live);
    zone3(&you.live_card_zone.cards, hidden, &mut you_set);
    zone3(&me.live_card_zone.cards, hidden, &mut me_set);

    let hand_total = me.hand.cards.len();
    let hand: Vec<NitroSlot<'g>> = me
        .hand
        .cards
        .iter()
        .map(|&cid| slot_of(gs, cid, false, actionable))
        .collect();
    // Default window: start two before the first actionable hand card
    // (clamped to the last full window), so the card the player is
    // about to be offered is on screen; hidden when nothing is. A
    // paging override (manual hand browsing) wins over the default.
    let hand_offset = hand_offset_override
        .unwrap_or_else(|| {
            hand.iter()
                .position(|s| s.actionable)
                .map(|idx| idx.saturating_sub(2))
                .unwrap_or(0)
        })
        .min(hand_total.saturating_sub(HAND_VISIBLE));

    NitroBoard {
        header: format!(
            "T{} {} {}",
            gs.turn_number,
            gs.current_phase,
            if me.id == gs.player1.id { "P1>" } else { "P2>" }
        ),
        me: counts(gs, me),
        you: counts(gs, you),
        you_stage,
        me_stage,
        you_live,
        me_live,
        you_live_set: you_set,
        me_live_set: me_set,
        hand,
        hand_offset,
        hand_more: hand_total > HAND_VISIBLE,
    }
}

#[cfg(test)]
mod tests {
    use super::live_set_hidden;
    use rabuka_engine::game_state::Phase;

    #[test]
    fn live_set_hidden_until_performance() {
        assert!(live_set_hidden(&Phase::Main));
        assert!(live_set_hidden(&Phase::LiveCardSetFirstAttacker));
        assert!(!live_set_hidden(&Phase::FirstAttackerPerformance));
        assert!(!live_set_hidden(&Phase::SecondAttackerPerformance));
        assert!(!live_set_hidden(&Phase::LiveVictoryDetermination));
    }
}
