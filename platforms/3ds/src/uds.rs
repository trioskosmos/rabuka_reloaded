// UDS local wireless multiplayer for 3DS Rabuka Reloaded.
//
// WHY UDS (ad-hoc) and not infrastructure WiFi / internet?
// - UDS is the ONLY native 3DS-to-3DS wireless API. No router, no internet, no
//   port forwarding, no server. Works anywhere two 3DSes are near each other.
// - Nintendo Network (official online) shut down 2024; not available to homebrew.
// - Infrastructure mode (BSD sockets via libctru) IS possible for 3DS <-> PC,
//   but requires same WiFi network + PC companion app. That's a separate
//   transport layer, not a replacement for UDS. See net.rs for the protocol
//   which is transport-agnostic (only ~20 bytes/action).
//
// Protocol (transport-agnostic; works over UDS, UDP, TCP, WebSocket, Tailscale):
//   Host creates a network, client connects.
//   Both consoles build IDENTICAL GameStates (same seed + deck template IDs),
//   then run the same deterministic engine. The ONLY gameplay traffic is each
//   player's chosen action (~20 bytes) — like vs-AI mode where the "AI" is a
//   human on the second 3DS (or PC). Automatic phases settle identically on both.
//
// Message types (u8 tag + payload):
//   0x01 = SyncSetup  — host sends deck order (seed + card IDs) to client
//   0x02 = SyncAction — a player sends their chosen action to the opponent
//   0x03 = SyncPing   — keepalive / turn acknowledgment
//   0x04 = SyncQuit   — player is leaving
//   0x07 = SyncActionAck — receiver acknowledges processing an action, so the
//                          sender stops retransmitting it (UDS is unreliable;
    //                          other transports may not need this)

// C shim FFI — all UDS calls go through ctru_shim.c
use crate::ffi::{_3ds_uds_init, _3ds_uds_exit, _3ds_uds_send, _3ds_uds_recv, _3ds_uds_is_connected, _3ds_uds_scan_networks, _3ds_uds_connect_network};

pub const MSG_SYNC_SETUP: u8 = 0x01;
pub const MSG_SYNC_ACTION: u8 = 0x02;
pub const MSG_SYNC_PING: u8 = 0x03;
pub const MSG_SYNC_QUIT: u8 = 0x04;
pub const MSG_SYNC_ACTION_ACK: u8 = 0x07;

/// Build an MSG_SYNC_ACTION_ACK packet acknowledging a processed action.
/// The sender stops retransmitting its action once it receives this. Since both
/// consoles run the same deterministic engine, receiving the ACK is enough —
/// the receiver executed the identical action on its identical copy.
pub fn action_ack(action_seq: u32) -> Vec<u8> {
    let mut v = Vec::with_capacity(5);
    v.push(MSG_SYNC_ACTION_ACK);
    v.extend_from_slice(&action_seq.to_le_bytes());
    v
}

/// Parse an MSG_SYNC_ACTION_ACK packet, returning the acknowledged action_seq.
pub fn parse_action_ack(data: &[u8]) -> Option<u32> {
    if data.len() < 5 || data[0] != MSG_SYNC_ACTION_ACK {
        return None;
    }
    Some(u32::from_le_bytes(data[1..5].try_into().ok()?))
}

/// Initialize UDS as host or client. Returns Ok(()) on success.
pub fn uds_init(is_host: bool) -> Result<(), i32> {
    let rc = unsafe { _3ds_uds_init(is_host) };
    if rc == 0 {
        Ok(())
    } else {
        Err(rc)
    }
}

/// Shut down UDS.
pub fn uds_exit() {
    unsafe { _3ds_uds_exit() };
}

/// Send raw bytes over UDS. Returns bytes sent or error.
pub fn uds_send(data: &[u8]) -> Result<usize, i32> {
    let rc = unsafe { _3ds_uds_send(data.as_ptr(), data.len() as u32) };
    if rc >= 0 {
        Ok(rc as usize)
    } else {
        Err(rc)
    }
}

/// Receive raw bytes from UDS (non-blocking). Returns bytes received or error.
pub fn uds_recv(buf: &mut [u8]) -> Result<usize, i32> {
    let mut out_len: u32 = 0;
    let rc = unsafe { _3ds_uds_recv(buf.as_mut_ptr(), buf.len() as u32, &mut out_len) };
    if rc >= 0 {
        Ok(out_len as usize)
    } else {
        Err(rc)
    }
}

/// Check if UDS is connected.
pub fn uds_is_connected() -> bool {
    unsafe { _3ds_uds_is_connected() }
}

/// Scan for available host networks. Returns list of node_ids.
pub fn uds_scan_networks() -> Vec<u16> {
    let mut ids = [0u16; 8];
    let count = unsafe { _3ds_uds_scan_networks(ids.as_mut_ptr(), 8) };
    ids[..count as usize].to_vec()
}

/// Connect to a specific host network by node_id.
pub fn uds_connect_network(node_id: u16) -> Result<(), i32> {
    let rc = unsafe { _3ds_uds_connect_network(node_id) };
    if rc == 0 {
        Ok(())
    } else {
        Err(rc)
    }
}

// --- High-level message helpers ---

/// Deck sync payload: seed (u64) + template IDs (u16 each) for both players' decks.
/// Template IDs are deterministic (same on both machines from load_or_create).
/// Client calls create_copy for each template_id to get matching instance IDs.
pub struct DeckSync {
    pub seed: u64,
    pub p1_main_templates: Vec<u16>,
    pub p1_energy_templates: Vec<u16>,
    pub p2_main_templates: Vec<u16>,
    pub p2_energy_templates: Vec<u16>,
}

impl DeckSync {
    /// Serialize to bytes: tag(1) + seed(8) + lens(4×u16) + template_ids(×u16)
    pub fn to_bytes(&self) -> Vec<u8> {
        let total = self.p1_main_templates.len()
            + self.p1_energy_templates.len()
            + self.p2_main_templates.len()
            + self.p2_energy_templates.len();
        let mut v = Vec::with_capacity(1 + 8 + 8 + total * 2);
        v.push(MSG_SYNC_SETUP);
        v.extend_from_slice(&self.seed.to_le_bytes());
        v.extend_from_slice(&(self.p1_main_templates.len() as u16).to_le_bytes());
        v.extend_from_slice(&(self.p1_energy_templates.len() as u16).to_le_bytes());
        v.extend_from_slice(&(self.p2_main_templates.len() as u16).to_le_bytes());
        v.extend_from_slice(&(self.p2_energy_templates.len() as u16).to_le_bytes());
        for id in &self.p1_main_templates {
            v.extend_from_slice(&id.to_le_bytes());
        }
        for id in &self.p1_energy_templates {
            v.extend_from_slice(&id.to_le_bytes());
        }
        for id in &self.p2_main_templates {
            v.extend_from_slice(&id.to_le_bytes());
        }
        for id in &self.p2_energy_templates {
            v.extend_from_slice(&id.to_le_bytes());
        }
        v
    }

    pub fn from_bytes(data: &[u8]) -> Option<Self> {
        if data.len() < 1 + 8 + 8 {
            return None;
        }
        let mut off = 1;
        let seed = u64::from_le_bytes(data[off..off + 8].try_into().ok()?);
        off += 8;
        let len1m = u16::from_le_bytes(data[off..off + 2].try_into().ok()?) as usize;
        off += 2;
        let len1e = u16::from_le_bytes(data[off..off + 2].try_into().ok()?) as usize;
        off += 2;
        let len2m = u16::from_le_bytes(data[off..off + 2].try_into().ok()?) as usize;
        off += 2;
        let len2e = u16::from_le_bytes(data[off..off + 2].try_into().ok()?) as usize;
        off += 2;
        let total = len1m + len1e + len2m + len2e;
        if data.len() < off + total * 2 {
            return None;
        }
        let read_u16s = |data: &[u8], off: &mut usize, count: usize| -> Option<Vec<u16>> {
            let mut v = Vec::with_capacity(count);
            for _ in 0..count {
                v.push(u16::from_le_bytes(data[*off..*off + 2].try_into().ok()?));
                *off += 2;
            }
            Some(v)
        };
        let p1_main_templates = read_u16s(data, &mut off, len1m)?;
        let p1_energy_templates = read_u16s(data, &mut off, len1e)?;
        let p2_main_templates = read_u16s(data, &mut off, len2m)?;
        let p2_energy_templates = read_u16s(data, &mut off, len2e)?;
        Some(DeckSync {
            seed,
            p1_main_templates,
            p1_energy_templates,
            p2_main_templates,
            p2_energy_templates,
        })
    }
}

/// Action sync payload: action_type tag + parameters.
/// We serialize the action as a compact binary message.
/// `action_seq` is a monotonically increasing per-sender counter used to dedup
/// retransmitted packets (UDS is unreliable). `player_id` (0=P1, 1=P2) lets the
/// receiving console route player-scoped actions (e.g. RPS choices) to the
/// right slot — both consoles run the same engine, so the receiver executes the
/// received action identically.
pub struct ActionSync {
    pub action_tag: u16, // ActionType discriminant
    pub card_id: Option<i16>,
    pub card_indices: Vec<usize>,
    pub stage_area: u8, // 0=none, 1=Left, 2=Center, 3=Right
    /// Tri-state, load-bearing for sync: `Some(true)` explicit baton,
    /// `Some(false)` explicit non-baton (full cost), `None` auto
    /// (baton iff occupied, discounted). Collapsing false/None to one
    /// bool made the receiver recompute a baton discount the actor
    /// never took — a real desync (Ayumu left-play, 2026-12-14).
    pub use_baton_touch: Option<bool>,
    pub ability_index: Option<u16>,
    pub action_seq: u32,
    pub player_id: u8,
}

impl ActionSync {
    pub fn to_bytes(&self) -> Vec<u8> {
        let idx_len = self.card_indices.len();
        let mut v = Vec::with_capacity(1 + 1 + 2 + 2 + 1 + idx_len * 2 + 1 + 1 + 2 + 4);
        v.push(MSG_SYNC_ACTION);
        v.push(self.player_id);
        v.extend_from_slice(&self.action_tag.to_le_bytes());
        match self.card_id {
            Some(id) => {
                v.push(1);
                v.extend_from_slice(&id.to_le_bytes());
            }
            None => v.push(0),
        }
        v.push(idx_len as u8);
        for idx in &self.card_indices {
            v.extend_from_slice(&(*idx as u16).to_le_bytes());
        }
        v.push(self.stage_area);
        // Tri-state byte: 0=None (auto), 1=Some(false), 2=Some(true).
        // Both peers run the same build, so no legacy decoding needed.
        v.push(match self.use_baton_touch {
            None => 0,
            Some(false) => 1,
            Some(true) => 2,
        });
        match self.ability_index {
            Some(ai) => {
                v.push(1);
                v.extend_from_slice(&ai.to_le_bytes());
            }
            None => v.push(0),
        }
        v.extend_from_slice(&self.action_seq.to_le_bytes());
        v
    }

    pub fn from_bytes(data: &[u8]) -> Option<Self> {
        if data.len() < 2 || data[0] != MSG_SYNC_ACTION {
            return None;
        }
        let player_id = data[1];
        let mut off = 2;
        // Bounds-checked cursor: UDS is an unreliable transport and this
        // function's contract is "malformed packet -> None". Only the final
        // field used to be guarded, so a packet cut before the optional fields
        // panicked with an index out of bounds.
        let take_u8 = |data: &[u8], off: &mut usize| -> Option<u8> {
            let b = *data.get(*off)?;
            *off += 1;
            Some(b)
        };
        let take_u16 = |data: &[u8], off: &mut usize| -> Option<u16> {
            let s = data.get(*off..*off + 2)?;
            *off += 2;
            Some(u16::from_le_bytes(s.try_into().ok()?))
        };
        let action_tag = take_u16(data, &mut off)?;
        let has_card_id = take_u8(data, &mut off)?;
        let card_id = if has_card_id == 1 {
            Some(take_u16(data, &mut off)? as i16)
        } else {
            None
        };
        let idx_len = take_u8(data, &mut off)? as usize;
        let mut card_indices = Vec::with_capacity(idx_len);
        for _ in 0..idx_len {
            card_indices.push(take_u16(data, &mut off)? as usize);
        }
        let stage_area = take_u8(data, &mut off)?;
        let use_baton_touch = match take_u8(data, &mut off)? {
            0 => None,
            1 => Some(false),
            _ => Some(true),
        };
        let has_abi = take_u8(data, &mut off)?;
        let ability_index = if has_abi == 1 {
            Some(take_u16(data, &mut off)?)
        } else {
            None
        };
        let action_seq = data
            .get(off..off + 4)
            .and_then(|s| s.try_into().ok())
            .map(u32::from_le_bytes)
            .unwrap_or(0);
        Some(ActionSync {
            action_tag,
            card_id,
            card_indices,
            stage_area,
            use_baton_touch,
            ability_index,
            action_seq,
            player_id,
        })
    }
}
