//! Button masks and edge detection, shared by DS and 3DS.
//!
//! The DS (BlocksDS libnds `keysHeld()`) and the 3DS (libctru HID
//! `keysHeld()`) use the SAME bit layout for every button both machines
//! have — a deliberate compatibility choice by Nintendo's SDKs. Verified
//! against the installed headers:
//!
//! - BlocksDS `libs/libnds/include/nds/input.h`: KEY_A=BIT(0) … KEY_Y=BIT(11)
//! - devkitPro `libctru/include/3ds/services/hid.h`: KEY_A=BIT(0) … KEY_Y=BIT(11)
//!
//! So one mask set and one edge detector serve both ports; a port's input
//! code only has to produce a raw held-mask per frame (libnds `scanKeys` +
//! `keysHeld`, or the 3DS shim's `_3ds_keys_held`). Touch is the exception
//! (DS BIT(12), 3DS BIT(20)) and stays platform-side, as do the 3DS-only
//! ZL/ZR and circle-pad bits, which the 3DS shim folds into the d-pad bits
//! before this code ever sees them.

/// Raw held-mask bits (identical on DS libnds and 3DS libctru HID).
pub const KEY_A: u32 = 1 << 0;
pub const KEY_B: u32 = 1 << 1;
pub const KEY_SELECT: u32 = 1 << 2;
pub const KEY_START: u32 = 1 << 3;
pub const KEY_RIGHT: u32 = 1 << 4;
pub const KEY_LEFT: u32 = 1 << 5;
pub const KEY_UP: u32 = 1 << 6;
pub const KEY_DOWN: u32 = 1 << 7;
pub const KEY_R: u32 = 1 << 8;
pub const KEY_L: u32 = 1 << 9;
pub const KEY_X: u32 = 1 << 10;
pub const KEY_Y: u32 = 1 << 11;

/// The buttons both machines have, named for the engine's `PlatformUi`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    A,
    B,
    Start,
    Select,
    Up,
    Down,
    Left,
    Right,
    L,
    R,
    X,
    Y,
}

impl Button {
    /// The raw-mask bit for this button.
    pub const fn mask(self) -> u32 {
        match self {
            Button::A => KEY_A,
            Button::B => KEY_B,
            Button::Start => KEY_START,
            Button::Select => KEY_SELECT,
            Button::Up => KEY_UP,
            Button::Down => KEY_DOWN,
            Button::Left => KEY_LEFT,
            Button::Right => KEY_RIGHT,
            Button::L => KEY_L,
            Button::R => KEY_R,
            Button::X => KEY_X,
            Button::Y => KEY_Y,
        }
    }
}

/// Previous/current held masks with just-pressed edge detection — the
/// one piece of input logic both ports used to copy per-platform.
#[derive(Debug, Clone, Copy, Default)]
pub struct EdgeKeys {
    prev: u32,
    curr: u32,
}

impl EdgeKeys {
    pub const fn new() -> Self {
        EdgeKeys { prev: 0, curr: 0 }
    }

    /// Advance one frame with a freshly-read raw held mask.
    pub fn poll(&mut self, held_mask: u32) {
        self.prev = self.curr;
        self.curr = held_mask;
    }

    /// True only on the frame the button went down.
    pub fn just_pressed(&self, btn: Button) -> bool {
        let m = btn.mask();
        self.curr & m != 0 && self.prev & m == 0
    }

    /// True while the button is held.
    pub fn held(&self, btn: Button) -> bool {
        self.curr & btn.mask() != 0
    }

    /// The current raw held mask.
    pub fn curr(&self) -> u32 {
        self.curr
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_match_libnds_and_libctru_layout() {
        // nds/input.h and 3ds/services/hid.h, verified at write time.
        assert_eq!(Button::A.mask(), 1 << 0);
        assert_eq!(Button::B.mask(), 1 << 1);
        assert_eq!(Button::Select.mask(), 1 << 2);
        assert_eq!(Button::Start.mask(), 1 << 3);
        assert_eq!(Button::Right.mask(), 1 << 4);
        assert_eq!(Button::Left.mask(), 1 << 5);
        assert_eq!(Button::Up.mask(), 1 << 6);
        assert_eq!(Button::Down.mask(), 1 << 7);
        assert_eq!(Button::R.mask(), 1 << 8);
        assert_eq!(Button::L.mask(), 1 << 9);
        assert_eq!(Button::X.mask(), 1 << 10);
        assert_eq!(Button::Y.mask(), 1 << 11);
    }

    #[test]
    fn just_pressed_is_edge_triggered() {
        let mut k = EdgeKeys::new();
        k.poll(Button::A.mask());
        assert!(k.just_pressed(Button::A));
        assert!(k.held(Button::A));
        // Held across frames does not re-trigger.
        k.poll(Button::A.mask());
        assert!(!k.just_pressed(Button::A));
        assert!(k.held(Button::A));
        // Release then press again triggers again.
        k.poll(0);
        assert!(!k.just_pressed(Button::A));
        k.poll(Button::A.mask() | Button::L.mask());
        assert!(k.just_pressed(Button::A));
        assert!(k.just_pressed(Button::L));
        assert!(!k.just_pressed(Button::B));
    }
}
