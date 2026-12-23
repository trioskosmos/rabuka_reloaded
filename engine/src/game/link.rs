//! Deterministic-lockstep link multiplayer (the 3DS design, ported down).
//!
//! Both consoles build IDENTICAL states (same seed + same decks through
//! [`crate::game::match_runner::build_match_state`]), then only chosen
//! actions cross the wire — like VsAi where the "AI" is a human on the
//! second console. Message tags and the action layout mirror
//! `platforms/3ds/src/uds.rs` so a future GBA<->3DS game stays
//! wire-compatible.
//!
//! Setup exchange reuses the SRAM deck image ([`crate::game::sav`]): each
//! side sends its own deck entry, both sides build P1+P2 from the pair,
//! and the host's seed wins. The entry doubles as the future link packet
//! exactly as documented there.
//!
//! Two simplifications, both documented:
//! - RPS picks cross the wire sequentially (P1 picks, P2 picks knowing
//!   it). Same information flow as local 2-player on one screen; a
//!   simultaneous blind exchange can replace it later without touching
//!   the loop.
//! - Header-only rows (mulligan/live-card headers) are not pickable over
//!   the link: their wire tag collides with `RockChoice` (both 0), so
//!   both sides filter them from the pick list AND the match lookup.
//!
//! `no_std`-safe (`alloc` only).

#[cfg(feature = "no_std")]
use alloc::string::String;
#[cfg(feature = "no_std")]
use alloc::vec::Vec;
#[cfg(not(feature = "no_std"))]
use std::string::String;
#[cfg(not(feature = "no_std"))]
use std::vec::Vec;

use crate::card::Card;
use crate::core::constants::CountCast;
use crate::game::game_setup::{self, Action, ActionParameters, ActionType};
use crate::game::match_runner::build_match_state;
use crate::game::menu::{select_action, show_result};
use crate::game::platform_ui::PlatformUi;
use crate::game::sav::SavDeck;
use crate::game_state::{GameResult, GameState, Phase};

/// Setup exchange: seed + one deck entry.
pub const MSG_SETUP: u8 = 0x01;
/// One picked action ([`LinkAction`] payload).
pub const MSG_ACTION: u8 = 0x02;
/// Keepalive (accepted, never required on a wired link).
pub const MSG_PING: u8 = 0x03;
/// Opponent is leaving; abort the match.
pub const MSG_QUIT: u8 = 0x04;
/// Receiver got the action; sender stops waiting. Mirrors the 3DS ack that
/// exists because UDS is unreliable — cheap insurance on a cable too.
pub const MSG_ACK: u8 = 0x07;
/// Receiver got the peer's setup packet; sender may stop resending its
/// own. The exchange completes only when BOTH the peer setup and this
/// ack have arrived, so neither side can enter the match while the peer
/// is still waiting for a setup copy that was lost (the 3DS hello/setup
/// handshake's guarantee, generalized). Lockstep keeps acking late
/// setup retransmits (see `poll_inbound`) until the straggler joins.
pub const MSG_SETUP_ACK: u8 = 0x05;

/// Byte transport. The GBA implements this over SIO multiplayer mode;
/// tests use a loopback pair.
pub trait LinkTransport {
    /// Link still alive?
    fn is_up(&mut self) -> bool;
    /// Queue one packet for the peer.
    fn send_packet(&mut self, packet: &[u8]) -> bool;
    /// One complete inbound packet, if any.
    fn recv_packet(&mut self) -> Option<Vec<u8>>;
    /// Local abort request (B button on GBA). Checked every wait-spin so
    /// a dead peer returns to the menu promptly instead of only tripping
    /// the spin budget. Default off (loopback tests never abort).
    fn poll_cancel(&mut self) -> bool {
        false
    }
    /// Cumulative (sent, received) payload bytes on this transport,
    /// for perf readouts. Default: uncounted.
    fn traffic(&self) -> (u64, u64) {
        (0, 0)
    }
}

/// A picked action on the wire. Layout is the 3DS `ActionSync` format
/// verbatim: tag(u16 LE) + card_id flag + card_id(i16) + index count +
/// indices(u16) + area(u8) + baton(u8) + ability flag + ability(u16) +
/// seq(u32). `card_index` is deliberately absent (write-only compat field
/// the executor never reads); the receiver recovers the executable row
/// with [`find_local_action`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkAction {
    pub tag: u16,
    pub card_id: Option<i16>,
    pub card_indices: Vec<usize>,
    /// 0 = none, 1 = left, 2 = center, 3 = right.
    pub stage_area: u8,
    pub use_baton_touch: bool,
    pub ability_index: Option<u16>,
    pub seq: u32,
}

fn action_stage_tag(params: Option<&ActionParameters>) -> u8 {
    params
        .and_then(|p| {
            p.stage_area_index
                .and_then(|index| match index {
                    0 => Some(1),
                    1 => Some(2),
                    2 => Some(3),
                    _ => None,
                })
                .or(match p.stage_area.as_deref() {
                    Some("left") => Some(1),
                    Some("center") => Some(2),
                    Some("right") => Some(3),
                    _ => None,
                })
        })
        .unwrap_or(0)
}

impl LinkAction {
    /// Encode the sender's pick. The leading byte is [`MSG_ACTION`].
    pub fn from_action(a: &Action, seq: u32) -> Self {
        let params = a.parameters.as_ref();
        LinkAction {
            tag: a.action_type.to_tag(),
            card_id: params.and_then(|p| p.card_id),
            card_indices: params
                .and_then(|p| p.card_indices.as_ref().map(|v| v.to_vec()))
                .unwrap_or_default(),
            stage_area: action_stage_tag(params),
            use_baton_touch: params.and_then(|p| p.use_baton_touch).unwrap_or(false),
            ability_index: params.and_then(|p| p.ability_index).map(|i| i.u16_count()),
            seq,
        }
    }

    /// Serialize with the [`MSG_ACTION`] tag byte first.
    pub fn encode(&self) -> Vec<u8> {
        let mut v: Vec<u8> = Vec::with_capacity(32 + self.card_indices.len() * 2);
        v.push(MSG_ACTION);
        v.extend_from_slice(&self.tag.to_le_bytes());
        match self.card_id {
            Some(id) => {
                v.push(1);
                v.extend_from_slice(&id.to_le_bytes());
            }
            None => v.push(0),
        }
    v.push(self.card_indices.len().u8_count());
    for idx in &self.card_indices {
        v.extend_from_slice(&idx.u16_count().to_le_bytes());
    }
        v.push(self.stage_area);
        v.push(u8::from(self.use_baton_touch));
        match self.ability_index {
            Some(ai) => {
                v.push(1);
                v.extend_from_slice(&ai.to_le_bytes());
            }
            None => v.push(0),
        }
        v.extend_from_slice(&self.seq.to_le_bytes());
        v
    }

    /// Parse one [`MSG_ACTION`] packet. `None` on tag/length mismatch.
    pub fn decode(data: &[u8]) -> Option<Self> {
        if data.len() < 2 || data[0] != MSG_ACTION {
            return None;
        }
        let mut off = 1;
        let tag = u16::from_le_bytes(data.get(off..off + 2)?.try_into().ok()?);
        off += 2;
        let has_card_id = *data.get(off)? != 0;
        off += 1;
        let card_id = if has_card_id {
            let id = i16::from_le_bytes(data.get(off..off + 2)?.try_into().ok()?);
            off += 2;
            Some(id)
        } else {
            None
        };
        let idx_len = *data.get(off)? as usize;
        off += 1;
        let mut card_indices: Vec<usize> = Vec::with_capacity(idx_len);
        for _ in 0..idx_len {
            card_indices.push(u16::from_le_bytes(data.get(off..off + 2)?.try_into().ok()?) as usize);
            off += 2;
        }
        let stage_area = *data.get(off)?;
        off += 1;
        let use_baton_touch = *data.get(off)? != 0;
        off += 1;
        let has_abi = *data.get(off)? != 0;
        off += 1;
        let ability_index = if has_abi {
            Some(u16::from_le_bytes(data.get(off..off + 2)?.try_into().ok()?))
        } else {
            None
        };
        if has_abi {
            off += 2;
        }
        // `seq` is optional on the wire (older/partial packets read as 0).
        let seq = data
            .get(off..off + 4)
            .and_then(|s| s.try_into().ok())
            .map(u32::from_le_bytes)
            .unwrap_or(0);
        Some(LinkAction {
            tag,
            card_id,
            card_indices,
            stage_area,
            use_baton_touch,
            ability_index,
            seq,
        })
    }
}

/// Rows that may cross the link. Header-only rows share wire tag 0 with
/// `RockChoice`, so both sides filter them from the pick list and the
/// match lookup below.
fn link_pickable(a: &Action) -> bool {
    !matches!(
        a.action_type,
        ActionType::MulliganHeader | ActionType::LiveCardHeader
    )
}

/// Find the locally-generated action matching a received link action.
/// Both sides generate identical lists (the lockstep invariant), so the
/// (tag, card_id, indices, area, baton, ability) key recovers the row.
pub fn find_local_action(acts: &[Action], link: &LinkAction) -> Option<usize> {
    let want_area = |a: &Action| -> u8 {
        action_stage_tag(a.parameters.as_ref())
    };
    acts.iter().position(|a| {
        link_pickable(a)
            && a.action_type.to_tag() == link.tag
            && a.action_type == ActionType::from_tag(link.tag)
            && a.parameters.as_ref().and_then(|p| p.card_id) == link.card_id
            && a.parameters
                .as_ref()
                .and_then(|p| p.card_indices.as_deref())
                .unwrap_or_default()
                == link.card_indices.as_slice()
            && want_area(a) == link.stage_area
            && a.parameters.as_ref().and_then(|p| p.use_baton_touch).unwrap_or(false)
                == link.use_baton_touch
            && a.parameters.as_ref().and_then(|p| p.ability_index).map(|i| i.u16_count())
                == link.ability_index
    })
}

/// Setup packet: [`MSG_SETUP`] + seed(u64 LE) + one [`SavDeck`] image.
/// The image is self-delimiting and self-validating through the sav codec.
///
/// `None` when the deck cannot be encoded (the sav codec rejects oversize
/// names/card numbers/counts loudly). Returning a seed-only packet used to
/// hide that: the peer's [`decode_setup`] then rejected it and both setup loops
/// retried forever with no message.
pub fn encode_setup(seed: u64, deck: &SavDeck) -> Option<Vec<u8>> {
    let mut image = match crate::game::sav::encode_sav(core::slice::from_ref(deck)) {
        Ok(image) => image,
        Err(err) => {
            log::error!("[LINK] cannot encode the deck image for setup: {:?}", err);
            return None;
        }
    };
    let mut v: Vec<u8> = Vec::with_capacity(9 + image.len());
    v.push(MSG_SETUP);
    v.extend_from_slice(&seed.to_le_bytes());
    v.append(&mut image);
    Some(v)
}

/// Parse a setup packet into `(seed, deck)`. Rejects anything that is not
/// exactly one valid deck.
pub fn decode_setup(data: &[u8]) -> Option<(u64, SavDeck)> {
    if data.len() < 1 + 8 || data[0] != MSG_SETUP {
        return None;
    }
    let seed = u64::from_le_bytes(data[1..9].try_into().ok()?);
    let mut decks = crate::game::sav::decode_sav(&data[9..]).ok()?;
    if decks.len() != 1 {
        return None;
    }
    Some((seed, decks.pop().unwrap_or(SavDeck {
        name: String::new(),
        cards: Vec::new(),
    })))
}

/// Setup-exchange acknowledgement (payload-less; see [`MSG_SETUP_ACK`]).
pub fn setup_ack_packet() -> Vec<u8> {
    let mut v = Vec::with_capacity(1);
    v.push(MSG_SETUP_ACK);
    v
}

/// Acknowledgement for `seq`.
fn ack_packet(seq: u32) -> Vec<u8> {
    let mut v: Vec<u8> = Vec::with_capacity(5);
    v.push(MSG_ACK);
    v.extend_from_slice(&seq.to_le_bytes());
    v
}

enum Inbound {
    None,
    Action(LinkAction),
    Ack(u32),
    Quit,
}

/// Drain one inbound packet: ack every valid action (so a lost ack never
/// stalls the sender), accept it only when its seq is new (retransmits
/// are re-acked and ignored). Acks surface to the caller for matching.
fn poll_inbound<T: LinkTransport + ?Sized>(link: &mut T, peer_seq: &mut u32) -> Inbound {
    let pkt = match link.recv_packet() {
        Some(p) => p,
        None => return Inbound::None,
    };
    match pkt.first() {
        Some(&MSG_ACTION) => match LinkAction::decode(&pkt) {
            Some(la) => {
                link.send_packet(&ack_packet(la.seq));
                if la.seq != *peer_seq {
                    *peer_seq = la.seq;
                    Inbound::Action(la)
                } else {
                    log::debug!("[LINK] dup action seq={} ignored", la.seq);
                    Inbound::None
                }
            }
            None => Inbound::None,
        },
        Some(&MSG_ACK) if pkt.len() >= 5 => {
            Inbound::Ack(u32::from_le_bytes(pkt[1..5].try_into().unwrap_or([0; 4])))
        }
        // A peer still in the setup exchange resends its setup until it
        // sees our ack; if we already entered lockstep (our ack copies
        // were lost), keep acking so it can join instead of waiting
        // forever on a setup we will never resend.
        Some(&MSG_SETUP) => {
            link.send_packet(&setup_ack_packet());
            Inbound::None
        }
        Some(&MSG_QUIT) => Inbound::Quit,
        _ => Inbound::None,
    }
}

/// Spin budget for one reliable exchange (~30 s at 60 fps). Only trips on
/// a dead link — normal packets cross in frames.
const SPIN_BUDGET: usize = 60 * 30;

/// Send one action packet; spin until its ack (resending each second).
/// Inbound actions met along the way are acked and stashed for the next
/// receive — without this, simultaneous picks (RPS opener) deadlock, with
/// both sides waiting for an ack neither will send. Returns false when
/// the peer quits, the link dies, or budget exhausts.
fn send_reliable<U: PlatformUi, T: LinkTransport + ?Sized>(
    ui: &mut U,
    link: &mut T,
    payload: &[u8],
    seq: u32,
    peer_seq: &mut u32,
    stashed: &mut Option<LinkAction>,
    gs: &GameState,
) -> bool {
    if !link.send_packet(payload) {
        return false;
    }
    let mut spins = 0usize;
    loop {
        if !link.is_up() {
            return false;
        }
        if link.poll_cancel() {
            // Best-effort quit so the peer aborts promptly too.
            link.send_packet(&[MSG_QUIT]);
            return false;
        }
        // Drain everything waiting: acks complete this send, actions get
        // stashed, quits abort.
        loop {
            match poll_inbound(link, peer_seq) {
                Inbound::Action(la) => {
                    // Only one stash slot is needed: strictly after the
                    // RPS opener, sends and receives alternate, so at most
                    // one concurrent pick can be in flight.
                    if stashed.is_none() {
                        *stashed = Some(la);
                    }
                }
                Inbound::Ack(s) if s == seq => return true,
                Inbound::Quit => return false,
                _ => break,
            }
        }
        if spins % 30 == 0 {
            ui.render_board(gs);
            ui.show_waiting_for_peer();
            let (tx, rx) = link.traffic();
            ui.set_link_traffic(tx, rx);
        }
        spins += 1;
        if spins.is_multiple_of(60) && !link.send_packet(payload) {
            return false;
        }
        if spins >= SPIN_BUDGET {
            log::debug!("[LINK] ack timeout seq={}", seq);
            return false;
        }
        ui.wait_vblank();
    }
}

enum RecvOutcome {
    Action(LinkAction),
    Quit,
    Down,
}

/// Spin until the peer's next action arrives, consuming the stash first
/// (a pick that arrived while we were sending). Every valid receipt is
/// acked on the way so the sender never stalls on a lost ack.
fn recv_action<U: PlatformUi, T: LinkTransport + ?Sized>(
    ui: &mut U,
    link: &mut T,
    peer_seq: &mut u32,
    stashed: &mut Option<LinkAction>,
    gs: &GameState,
) -> RecvOutcome {
    if let Some(la) = stashed.take() {
        return RecvOutcome::Action(la);
    }
    let mut spins = 0usize;
    loop {
        if !link.is_up() {
            return RecvOutcome::Down;
        }
        if link.poll_cancel() {
            link.send_packet(&[MSG_QUIT]);
            return RecvOutcome::Quit;
        }
        #[allow(clippy::never_loop)]
        loop {
            match poll_inbound(link, peer_seq) {
                Inbound::Action(la) => return RecvOutcome::Action(la),
                Inbound::Quit => return RecvOutcome::Quit,
                _ => break,
            }
        }
        if spins % 30 == 0 {
            ui.render_board(gs);
            ui.show_waiting_for_peer();
            let (tx, rx) = link.traffic();
            ui.set_link_traffic(tx, rx);
        }
        spins += 1;
        if spins >= SPIN_BUDGET {
            log::debug!("[LINK] action timeout");
            return RecvOutcome::Down;
        }
        ui.wait_vblank();
    }
}

/// Run a full link match. `local` is 0 on the P1 console, 1 on P2.
/// Routing reuses the engine contract: [`GameState::can_player_act`] picks
/// whose decision each step is, so turns and pending choices take the same
/// branch — local decisions are picked on the shared menu, sent, and
/// executed; remote ones arrive, match the local list, and execute.
///
/// Returns once a terminal `GameResult` is reached (or the link drops,
/// mirroring `run_match`'s break-on-abort contract).
pub struct LinkMatchReport {
    pub result: GameResult,
    pub final_state: GameState,
}

/// Run a full link match. `local` is 0 on the P1 console, 1 on P2.
/// Routing reuses the engine contract: [`GameState::can_player_act`] picks
/// whose decision each step is, so turns and pending choices take the same
/// branch — local decisions are picked on the shared menu, sent, and
/// executed; remote ones arrive, match the local list, and execute.
///
/// The final state travels with the report so tests can prove lockstep
/// (identical digests on both sides) without playing a full match.
pub fn run_link_match<U: PlatformUi, T: LinkTransport + ?Sized>(
    ui: &mut U,
    link: &mut T,
    local: u8,
    p1_cards: &[&str],
    p2_cards: &[&str],
    all_cards: Vec<Card>,
) -> LinkMatchReport {
    let gs: GameState = build_match_state(p1_cards, p2_cards, all_cards);
    run_link_match_prebuilt(ui, link, local, gs)
}

pub fn run_link_match_prebuilt<U: PlatformUi, T: LinkTransport + ?Sized>(
    ui: &mut U,
    link: &mut T,
    local: u8,
    mut gs: GameState,
) -> LinkMatchReport {
    let mut my_seq: u32 = 0;
    let mut peer_seq: u32 = u32::MAX;
    // A peer pick that arrives while we are sending (only the RPS opener
    // sends both ways at once). Consumed by the next receive.
    let mut stashed: Option<LinkAction> = None;

    loop {
        crate::turn::TurnEngine::check_victory_condition(&mut gs);
        if gs.game_result != GameResult::Ongoing {
            show_result(ui, &gs);
            break;
        }
        game_setup::settle_auto(&mut gs);
        if gs.game_result != GameResult::Ongoing {
            show_result(ui, &gs);
            break;
        }
        if gs.is_loop_detected() {
            log::debug!("[LINK-BREAK] local={} reason=loop_detected phase={:?} rlog={}", local, gs.current_phase, gs.rule_log.len());
            show_result(ui, &gs);
            break;
        }

        let acts = game_setup::generate_possible_actions(&gs);
        if acts.is_empty() {
            crate::turn::TurnEngine::advance_phase(&mut gs);
            gs.reset_loop_detection();
            continue;
        }
        // Header-only rows never cross the wire (tag collision, see above);
        // both sides filter identically, so sub-indices stay aligned.
        let pickable: Vec<usize> = acts
            .iter()
            .enumerate()
            .filter(|(_, a)| link_pickable(a))
            .map(|(i, _)| i)
            .collect();
        if pickable.is_empty() {
            crate::turn::TurnEngine::advance_phase(&mut gs);
            gs.reset_loop_detection();
            continue;
        }

        if gs.can_player_act(local as i32) {
            let sub_acts: Vec<Action> =
                pickable.iter().map(|&i| acts[i].clone()).collect();
            let idx = pickable[select_action(ui, &gs, &sub_acts)];
            let la = LinkAction::from_action(&acts[idx], my_seq);
            log::debug!(
                "[LINK-PICK] local={} phase={:?} turn={} tag={} seq={} p1={:?} p2={:?} rlog={}",
                local, gs.current_phase, gs.turn_number, la.tag, my_seq,
                gs.player1_rps_choice, gs.player2_rps_choice, gs.rule_log.len()
            );
            my_seq = my_seq.wrapping_add(1);
            if !send_reliable(ui, link, &la.encode(), la.seq, &mut peer_seq, &mut stashed, &gs) {
                log::debug!("[LINK-BREAK] local={} reason=send_failed tag={} seq={} phase={:?} rlog={}", local, la.tag, la.seq, gs.current_phase, gs.rule_log.len());
                break;
            }
            // RPS picks execute positionally (1st -> P1) unless the PVP
            // session stamps the picker: a P2 console executing its own
            // pick first would otherwise record it as P1's and re-pick
            // forever. Other phases route absolutely and ignore the stamp.
            if gs.current_phase == Phase::RockPaperScissors {
                gs.pending_rps_player_id = Some(local);
            }
            let _ = game_setup::execute_action(&mut gs, &acts[idx]);
        } else {
            match recv_action(ui, link, &mut peer_seq, &mut stashed, &gs) {
                RecvOutcome::Action(la) => match find_local_action(&acts, &la) {
                    Some(i) => {
                        log::debug!(
                            "[LINK-RECV] local={} phase={:?} tag={} p1={:?} p2={:?} rlog={}",
                            local, gs.current_phase, la.tag,
                            gs.player1_rps_choice, gs.player2_rps_choice, gs.rule_log.len()
                        );
                        if gs.current_phase == Phase::RockPaperScissors {
                            gs.pending_rps_player_id = Some(1 - local);
                        }
                        let _ = game_setup::execute_action(&mut gs, &acts[i]);
                    }
                    None => {
                        log::debug!("[LINK-BREAK] local={} reason=no_match tag={}", local, la.tag);
                        break;
                    }
                },
                RecvOutcome::Quit | RecvOutcome::Down => {
                    log::debug!("[LINK-BREAK] local={} reason=link_down phase={:?} rlog={}", local, gs.current_phase, gs.rule_log.len());
                    break;
                }
            }
        }
        gs.reset_loop_detection();
        game_setup::settle_auto(&mut gs);
    }

    LinkMatchReport {
        result: gs.game_result.clone(),
        final_state: gs,
    }
}
