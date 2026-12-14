//! DS pad input: libnds `scanKeys`/`keysHeld` feeding the shared edge
//! detector from `rabuka_nitro_shared::keys` (the same detector the 3DS
//! port uses — the raw bit layouts are identical, see the shared crate).

use crate::ffi;
use rabuka_nitro_shared::EdgeKeys;

pub use rabuka_nitro_shared::Button;

pub use rabuka_nitro_shared::keys::KEY_A;

pub struct Input {
    edges: EdgeKeys,
    /// Rising-edge touch tap (bottom-screen px), set on poll while
    /// touching, consumed via `take_tap` by DsUi's touch navigation.
    tap: Option<(i32, i32)>,
    was_touching: bool,
}

impl Input {
    pub fn new() -> Self {
        Input {
            edges: EdgeKeys::new(),
            tap: None,
            was_touching: false,
        }
    }

    pub fn poll(&mut self) {
        unsafe { ffi::nds_scan_keys() }
        let held = unsafe { ffi::nds_keys_held() } as u32;
        self.edges.poll(held);
        // Touch is reported separately (DsUi queues tap-to-row/A from
        // it): record only the rising edge's coordinates.
        let (mut px, mut py) = (0i32, 0i32);
        let touching = unsafe { ffi::nds_touch_xy(&mut px, &mut py) } != 0;
        if touching && !self.was_touching {
            self.tap = Some((px, py));
        }
        self.was_touching = touching;
    }

    /// The pending tap (bottom-screen px), if any; clears it.
    pub fn take_tap(&mut self) -> Option<(i32, i32)> {
        self.tap.take()
    }

    pub fn just_pressed(&self, btn: Button) -> bool {
        self.edges.just_pressed(btn)
    }
}

impl Default for Input {
    fn default() -> Self {
        Self::new()
    }
}
