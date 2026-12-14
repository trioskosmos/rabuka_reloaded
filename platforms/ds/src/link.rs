//! DS local-multiplayer transport over dswifi MP frames.
//!
//! The engine lockstep protocol ([`rabuka_engine::game::link`]) moves
//! variable-length packets; dswifi MP frames carry at most
//! `MP_PAYLOAD` user bytes (client RX buffer is 256B total frame), so
//! packets are chunked with a 1-byte flags header (MORE = another chunk
//! follows, START = first chunk of a packet) and reassembled here.
//! START resyncs assembly on every retransmit: a lost chunk corrupts
//! only its own packet copy instead of chaining into the next one
//! (measured failure mode: setup copies lost while the receiver was
//! still in deck-pick screens, where nothing drains the RX ring).
//! The shim (`nds_shim.c`) owns the IRQ-context RX ring; this type
//! only drains it. Both peers run the same build + this transport.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use rabuka_engine::game::platform_ui::LinkTransport;

use crate::ffi;

/// Beacon game ID clients filter scan results on (Nintendo form
/// 0x0040yyyy; "RB" = Rabuka).
pub const GAME_ID: u32 = 0x0040_5242;
/// MP frame payload passed to dswifi mode setup (user bytes/frame).
pub const MP_PAYLOAD: i32 = 200;
/// Data bytes per chunk (payload minus the flags byte).
const FRAME_DATA: usize = 199;
/// Chunk flags byte bit 0: another chunk of this packet follows.
const FLAG_MORE: u8 = 1;
/// Chunk flags byte bit 1: first chunk of a packet (resync assembly).
const FLAG_START: u8 = 2;

/// Pairing handshake tags (transport-level, consumed inside
/// `open_link` before the engine exchange starts; the lockstep loop
/// ignores unknown tags). Mirrors the 3DS flow, where the client
/// sends a hello right after connecting and the host waits to
/// *receive* it — association alone proves nothing about the data
/// path. Both peers run the same build, so tags can't collide with
/// the engine's 0x01..0x07 range.
pub const LINK_HELLO: u8 = 0xF0;
pub const LINK_HELLO_ACK: u8 = 0xF1;

pub struct DsWifiTransport {
    is_host: bool,
    asm: Vec<u8>,
    queue: VecDeque<Vec<u8>>,
    /// Pad state at the previous `poll_cancel` (B rising-edge detect;
    /// the engine's wait spins check it every iteration, so a player
    /// stuck facing a dead/silent peer can abort back to the menus).
    prev_held: u32,
    tx_bytes: u64,
    rx_bytes: u64,
}

impl DsWifiTransport {
    pub fn new(is_host: bool) -> Self {
        DsWifiTransport {
            is_host,
            asm: Vec::new(),
            queue: VecDeque::new(),
            prev_held: 0,
            tx_bytes: 0,
            rx_bytes: 0,
        }
    }

    /// Drain the shim RX ring into complete reassembled packets.
    fn drain(&mut self) {
        let mut buf = [0u8; 256];
        loop {
            let n = unsafe { ffi::nds_mp_recv(buf.as_mut_ptr(), buf.len() as i32) };
            if n < 0 {
                break;
            }
            let frame = &buf[..n as usize];
            if frame.is_empty() {
                continue;
            }
            if frame[0] & FLAG_START != 0 {
                self.asm.clear();
            }
            let more = frame[0] & FLAG_MORE != 0;
            self.asm.extend_from_slice(&frame[1..]);
            if !more {
                self.rx_bytes += self.asm.len() as u64;
                self.queue.push_back(core::mem::take(&mut self.asm));
            }
        }
    }
}

impl LinkTransport for DsWifiTransport {
    fn is_up(&mut self) -> bool {
        if self.is_host {
            let n = unsafe { ffi::nds_mp_num_clients() };
            n >= 1
        } else {
            let s = unsafe { ffi::nds_mp_assoc() };
            s == 1
        }
    }

    fn send_packet(&mut self, packet: &[u8]) -> bool {
        self.tx_bytes += packet.len() as u64;
        let mut off = 0usize;
        loop {
            let remaining = packet.len() - off;
            let take = remaining.min(FRAME_DATA);
            let more = off + take < packet.len();
            let mut frame = Vec::with_capacity(1 + take);
            frame.push(
                (if more { FLAG_MORE } else { 0 }) | (if off == 0 { FLAG_START } else { 0 }),
            );
            frame.extend_from_slice(&packet[off..off + take]);
            if unsafe { ffi::nds_mp_send(frame.as_ptr(), frame.len() as i32) } < 0 {
                return false;
            }
            off += take;
            if !more {
                return true;
            }
        }
    }

    fn recv_packet(&mut self) -> Option<Vec<u8>> {
        self.drain();
        self.queue.pop_front()
    }

    fn traffic(&self) -> (u64, u64) {
        (self.tx_bytes, self.rx_bytes)
    }

    fn poll_cancel(&mut self) -> bool {
        let held = unsafe { ffi::nds_keys_held() } as u32;
        let pressed = held & !self.prev_held;
        self.prev_held = held;
        pressed & rabuka_nitro_shared::keys::KEY_B != 0
    }
}

impl Drop for DsWifiTransport {
    fn drop(&mut self) {
        unsafe { ffi::nds_mp_stop() }
    }
}
