//! DS local-multiplayer transport over dswifi MP frames.
//!
//! The engine lockstep protocol ([`rabuka_engine::game::link`]) moves
//! variable-length packets; dswifi MP frames carry at most
//! `MP_PAYLOAD` user bytes (client RX buffer is 256B total frame), so
//! packets are chunked with a 1-byte MORE flag and reassembled here.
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
/// Data bytes per chunk (payload minus the MORE flag byte).
const FRAME_DATA: usize = 199;

pub struct DsWifiTransport {
    is_host: bool,
    asm: Vec<u8>,
    queue: VecDeque<Vec<u8>>,
}

impl DsWifiTransport {
    pub fn new(is_host: bool) -> Self {
        DsWifiTransport {
            is_host,
            asm: Vec::new(),
            queue: VecDeque::new(),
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
            let more = frame[0] & 1 != 0;
            self.asm.extend_from_slice(&frame[1..]);
            if !more {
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
        let mut off = 0usize;
        loop {
            let remaining = packet.len() - off;
            let take = remaining.min(FRAME_DATA);
            let more = off + take < packet.len();
            let mut frame = Vec::with_capacity(1 + take);
            frame.push(if more { 1 } else { 0 });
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
}

impl Drop for DsWifiTransport {
    fn drop(&mut self) {
        unsafe { ffi::nds_mp_stop() }
    }
}
