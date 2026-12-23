//! Card-front loader + fixed sprite slots.
//!
//! Fronts are baked by `tools/bake_ds_card_art.py` (8bpp tiles, shared
//! master palette, zlib) into one NitroFS file read over cartridge
//! commands (libnds NitroFS; the `NitroFS!` FAT marker is stamped by
//! `tools/patch_nitrofs_magic.py` — devkitPro ndstool does not write
//! it). A manual ROM-window fallback (DMA reads) covers loaders where
//! NitroFS init cannot open the ROM file.
//!
//! Display is via sub-engine sprites (VRAM_D): one fixed slot per
//! board position (6 stage 64x64, 12 live minis 32x16, 10 hand/grid
//! 64x64), reloaded only when the card in that position changes.
//! Sprite palette is bank 0 at SPRITE_PALETTE_SUB (uploaded at open).
//!
//! Masters are baked at the cards' native aspects (member 40x56
//! portrait, live 56x40 landscape — see bake_ds_card_art.py); every
//! display derivation below is an aspect-preserving fit into its
//! slot canvas (nearest-neighbour resample, transparent padding).
//! No cropping, no anamorphic squeeze: the old paths cut the right
//! quarter off hand members, halved live fronts, and stretched the
//! top preview 2x horizontally only.

use alloc::vec::Vec;

use rabuka_nitro_shared::normalize_card_no;

use crate::ffi;

pub const STAGE_SLOTS: usize = 6;
pub const LIVE_SLOTS: usize = 12;
pub const HAND_SLOTS: usize = 10;
/// Top preview sprite (kind 3, main engine 64x64).
pub const TOP_SLOTS: usize = 1;
/// Top preview raw size: 64x64 px 8bpp.
pub const TOP_BYTES: usize = 4096;
/// Stage master geometry: 40x56 px in 5x7 tiles (native portrait 5:7).
pub const STAGE_GW: usize = 5;
pub const STAGE_GH: usize = 7;
/// Stage front raw size: 40x56 px, 5x7 tiles x 64B.
pub const STAGE_BYTES: usize = STAGE_GW * STAGE_GH * 64;
/// Live master geometry: 56x40 px in 7x5 tiles (native landscape 7:5).
pub const LIVE_GW: usize = 7;
pub const LIVE_GH: usize = 5;
/// Live front raw size: 56x40 px, 7x5 tiles x 64B (same 2240B).
pub const LIVE_BYTES: usize = LIVE_GW * LIVE_GH * 64;
/// Board hand slot rect: 24x32 px (3x4 tiles) inside the 64x64
/// hand sprite canvas. Board placement offsets by the centring
/// margin (see board.rs HAND_*).
pub const HAND_RECT_W: usize = 24;
pub const HAND_RECT_H: usize = 32;

type FileHandle = *mut core::ffi::c_void;

pub struct FrontsCache {
    file: FileHandle,
    stage_count: u32,
    stage_index_off: u32,
    live_count: u32,
    live_index_off: u32,
    stage_keys: Vec<Vec<u8>>,
    live_keys: Vec<Vec<u8>>,
    hand_keys: Vec<Vec<u8>>,
    /// Choice-grid derivations share the hand sprite slots (board is
    /// hidden during grids): per-slot key for the grid-sized fit,
    /// so returning to the board hand re-derives its own size.
    /// Writing one context invalidates the other's key (below).
    grid_keys: Vec<Vec<u8>>,
    top_keys: Vec<Vec<u8>>,
    /// Normalized card numbers in the live index (sorted, as baked),
    /// read once at open so hand rendering can pick the landscape
    /// live crop for live cards instead of the portrait stage crop.
    live_names: Vec<Vec<u8>>,
    /// Deferred sprite-tile uploads (kind, VRAM addr, image bytes),
    /// queued by slot_write during active display and flushed in
    /// vblank (`flush_uploads`, from board.present path in ui.rs):
    /// writing sprite tiles mid-scanout tears the sprite being
    /// drawn that frame — a visible flash on every card change.
    pending: Vec<(i32, u32, Vec<u8>)>,
    pending_bytes: usize,
}

fn fs_read_at(file: FileHandle, off: i32, buf: &mut [u8]) -> bool {
    if file.is_null() || buf.is_empty() {
        return false;
    }
    unsafe {
        if ffi::nds_fs_seek(file, off) != 0 {
            return false;
        }
        ffi::nds_fs_read(file, buf.as_mut_ptr(), buf.len() as i32) == buf.len() as i32
    }
}

impl FrontsCache {
    pub fn new(argv0: &str) -> Self {
        let mut cache = FrontsCache {
            file: core::ptr::null_mut(),
            stage_count: 0,
            stage_index_off: 0,
            live_count: 0,
            live_index_off: 0,
            stage_keys: alloc::vec![Vec::new(); STAGE_SLOTS],
            live_keys: alloc::vec![Vec::new(); LIVE_SLOTS],
            hand_keys: alloc::vec![Vec::new(); HAND_SLOTS],
            grid_keys: alloc::vec![Vec::new(); HAND_SLOTS],
            top_keys: alloc::vec![Vec::new(); TOP_SLOTS],
            live_names: Vec::new(),
            pending: Vec::new(),
            pending_bytes: 0,
        };
        cache.open(argv0);
        cache
    }

    /// Manual ROM window: parse the NDS header (FNT@0x40, FAT@0x48),
    /// scan the FNT for `name`, set the shim read window. DMA reads
    /// only — CPU cart-window reads return garbage in melonDS.
    fn manual_window(&mut self, name: &[u8]) -> bool {
        unsafe {
            let mut hdr = [0u8; 12];
            if ffi::nds_rom_dma_read(0x40, hdr.as_mut_ptr(), 12) == 0 {
                return false;
            }
            let u32at = |o: usize| {
                u32::from_le_bytes([hdr[o - 0x40], hdr[o - 0x40 + 1], hdr[o - 0x40 + 2], hdr[o - 0x40 + 3]])
            };
            let (fnt_off, fnt_len, fat_off) = (u32at(0x40), u32at(0x44), u32at(0x48));
            let mut fnt = alloc::vec![0u8; (fnt_len as usize).min(4096)];
            if !fnt.is_empty() {
                let _ = ffi::nds_rom_dma_read(fnt_off, fnt.as_mut_ptr(), fnt.len() as i32);
            }
            let mut found = None;
            if fnt_off != 0 && fnt_len != 0 && fat_off != 0 {
                let mut i = 0usize;
                while i < fnt.len() {
                    if fnt[i] as usize == name.len()
                        && i + 1 + name.len() + 1 < fnt.len()
                        && &fnt[i + 1..i + 1 + name.len()] == name
                    {
                        let lo = fnt[i + 1 + name.len()] as u32;
                        let hi = fnt[i + 2 + name.len()] as u32;
                        found = Some(lo | (hi << 8));
                        break;
                    }
                    i += 1;
                }
            }
            match found {
                Some(fid) => {
                    let mut ent = [0u8; 8];
                    let _ = ffi::nds_rom_dma_read(fat_off + fid * 8, ent.as_mut_ptr(), 8);
                    let off = u32::from_le_bytes([ent[0], ent[1], ent[2], ent[3]]);
                    let len = u32::from_le_bytes([ent[4], ent[5], ent[6], ent[7]]);
                    ffi::nds_rom_set_window(off, len);
                    len > 0
                }
                None => false,
            }
        }
    }

    fn open(&mut self, argv0: &str) {
        unsafe {
            // NitroFS with the loader-provided ROM path (argv[0] on
            // flashcart/DLDI loaders; melonDS may leave it empty, in
            // which case NULL lets libnds try its own fallbacks).
            let path = if argv0.is_empty() {
                core::ptr::null()
            } else {
                let mut p = alloc::vec![0u8; argv0.len() + 1];
                p[..argv0.len()].copy_from_slice(argv0.as_bytes());
                // Leak is intentional: nitroFSInit may retain the pointer.
                alloc::boxed::Box::leak(p.into_boxed_slice()).as_ptr()
            };
            let _ = ffi::nds_nitrofs_init(path);
            let path = b"nitro:/cards_fronts.bin\0";
            let f = ffi::nds_fs_open(path.as_ptr());
            if f.is_null() {
                return;
            }
            self.file = f;
            if f as usize == 1 {
                let _ = self.manual_window(b"cards_fronts.bin");
            }
            let mut hdr = [0u8; 32];
            // DSF2: 40-byte index entries with a 31-byte name field. DSF1
            // (23-byte names) truncated the 25-byte card numbers, so it is
            // rejected rather than misread.
            if !fs_read_at(f, 0, &mut hdr) || &hdr[0..4] != b"DSF2" {
                self.close();
                return;
            }
            let u32at = |o: usize| u32::from_le_bytes([hdr[o], hdr[o + 1], hdr[o + 2], hdr[o + 3]]);
            self.stage_count = u32at(4);
            self.stage_index_off = u32at(8);
            self.live_count = u32at(16);
            self.live_index_off = u32at(20);
            // Palette: 512 B at offset 32 (see bake script header layout).
            let mut pal = [0u8; 512];
            if fs_read_at(f, 32, &mut pal) {
                ffi::nds_fronts_upload_pal(pal.as_ptr());
            }
            // Live-index names (sorted as baked) for is_live_card.
            let mut entry = [0u8; 40];
            for i in 0..self.live_count {
                if !fs_read_at(f, (self.live_index_off + i * 40) as i32, &mut entry) {
                    break;
                }
                let nlen = entry[0] as usize;
                if nlen == 0 || nlen > 31 {
                    continue;
                }
                self.live_names.push(entry[1..1 + nlen].to_vec());
            }
        }
    }

    fn close(&mut self) {
        if !self.file.is_null() {
            unsafe { ffi::nds_fs_close(self.file) };
            self.file = core::ptr::null_mut();
        }
    }

    pub fn available(&self) -> bool {
        !self.file.is_null()
    }

    /// Binary-search the on-disk index for `norm`. Returns (off, len).
    fn lookup(&self, count: u32, index_off: u32, norm: &[u8]) -> Option<(u32, u32)> {
        let (mut lo, mut hi) = (0u32, count);
        let mut entry = [0u8; 40];
        while lo < hi {
            let mid = (lo + hi) / 2;
            if !fs_read_at(self.file, (index_off + mid * 40) as i32, &mut entry) {
                return None;
            }
            let nlen = entry[0] as usize;
            if nlen > 31 {
                lo = mid + 1;
                continue;
            }
            let name = &entry[1..1 + nlen];
            match norm.cmp(name) {
                core::cmp::Ordering::Less => hi = mid,
                core::cmp::Ordering::Greater => lo = mid + 1,
                core::cmp::Ordering::Equal => {
                    let off = u32::from_le_bytes([entry[32], entry[33], entry[34], entry[35]]);
                    let len = u32::from_le_bytes([entry[36], entry[37], entry[38], entry[39]]);
                    return Some((off, len));
                }
            }
        }
        None
    }

    /// Read + inflate one front. `expect` is the decompressed size.
    fn fetch_raw(&mut self, live: bool, norm: &[u8], expect: usize) -> Option<Vec<u8>> {
        let (count, index_off) = if live {
            (self.live_count, self.live_index_off)
        } else {
            (self.stage_count, self.stage_index_off)
        };
        let (off, len) = self.lookup(count, index_off, norm)?;
        let mut blob = alloc::vec![0u8; len as usize];
        if !fs_read_at(self.file, off as i32, &mut blob) {
            return None;
        }
        let raw = miniz_oxide::inflate::decompress_to_vec_zlib(&blob).ok()?;
        if raw.len() != expect {
            return None;
        }
        Some(raw)
    }

    /// Queue a sprite-tile upload for the next vblank flush (see
    /// `pending`). Spills immediately past 32KB queued so a
    /// first-board frame (every slot changing at once) cannot grow
    /// the heap without bound.
    fn slot_write(&mut self, kind: i32, idx: usize, data: &[u8]) {
        let addr = unsafe { ffi::nds_sprite_addr(kind, idx as i32) };
        if addr == 0 {
            return;
        }
        self.pending_bytes += data.len();
        self.pending.push((kind, addr, data.to_vec()));
        if self.pending_bytes > 32 * 1024 {
            self.flush_uploads();
        }
    }

    /// Write all queued sprite tiles to VRAM. Call in vblank
    /// (board.flush_uploads from ui.rs swap/wait paths, after the
    /// wait and the map flip, before the OAM push).
    pub fn flush_uploads(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let pending = core::mem::take(&mut self.pending);
        self.pending_bytes = 0;
        for (kind, addr, data) in &pending {
            if *kind == 2 {
                // Hand slots: stage the copy through a stack buffer.
                // Direct heap->VRAM memcpy was observed to corrupt
                // most bytes (VRAM readback averages ~1/4 of the
                // source, sprites display as left-edge strips),
                // while stack-sourced writes land intact (measured
                // via melonDS screenshots + VRAM sums). Stage/live
                // slots keep the direct path (they display correctly).
                let mut buf = [0u8; 1024];
                for (i, chunk) in data.chunks(1024).enumerate() {
                    buf[..chunk.len()].copy_from_slice(chunk);
                    unsafe {
                        ffi::nds_vram_write(
                            addr + (i * 1024) as u32,
                            buf.as_ptr(),
                            chunk.len() as i32,
                        );
                    }
                }
            } else {
                unsafe { ffi::nds_vram_write(*addr, data.as_ptr(), data.len() as i32) };
            }
        }
    }

    /// Stage slot (kind 0): the 40x56 portrait master centred in the
    /// 64x64 sprite canvas (12px side / 4px top transparent margins).
    pub fn ensure_stage(&mut self, idx: usize, card_no: &str) -> bool {
        self.ensure_stage_rot(idx, card_no, 0)
    }

    /// Stage slot with waited rotation applied in software
    /// (rot: 0 upright, 1 = 90° CCW, 2 = 90° CW). The HW affine path
    /// (shim rot) was measured in melonDS to render unrotated —
    /// rotation params in the shared OAM shadow buffer do not
    /// survive to oamUpdate — so the art is rotated here instead:
    /// unpack 40x56, rotate to 56x40 (NO squeeze — the old code
    /// downscaled 48->32 and distorted), centred in the 64x64 canvas.
    /// Art is canvas-centred in both orientations, so the board
    /// places the sprite at one origin for upright/flipped/rotated.
    pub fn ensure_stage_rot(&mut self, idx: usize, card_no: &str, rot: u8) -> bool {
        let norm = normalize_card_no(card_no);
        let mut key = norm.clone().into_bytes();
        key.push(rot);
        if self.stage_keys[idx].as_slice() == key.as_slice() {
            return true;
        }
        if !self.available() {
            return false;
        }
        match self.master_px(norm.as_bytes(), false) {
            Some((px, w, h)) => {
                let (px, w, h) = if rot == 0 {
                    (px, w, h)
                } else {
                    rotate_px(&px, w, h, rot == 2)
                };
                let img = pack_canvas(&px, w, h, 8, 8, (64 - w) / 2, (64 - h) / 2);
                self.slot_write(0, idx, &img);
                self.stage_keys[idx] = key;
                true
            }
            None => false,
        }
    }

    /// Fetch + unpack a card's master front (stage portrait for
    /// members, landscape for live cards) as row-major palette
    /// indices with its pixel size.
    fn master_px(&mut self, norm: &[u8], live: bool) -> Option<(Vec<u8>, usize, usize)> {
        let (gw, gh, expect) = if live {
            (LIVE_GW, LIVE_GH, LIVE_BYTES)
        } else {
            (STAGE_GW, STAGE_GH, STAGE_BYTES)
        };
        let raw = self.fetch_raw(live, norm, expect)?;
        Some((unpack_tiles(&raw, gw, gh), gw * 8, gh * 8))
    }

    /// Aspect-preserved fit of a master into a dw×dh rect, packed
    /// centred into a cw×ch-tile sprite canvas. Returns the
    /// tile-packed canvas (zero = transparent padding).
    fn fit_canvas(
        &mut self,
        norm: &[u8],
        cw: usize,
        ch: usize,
        dw: usize,
        dh: usize,
    ) -> Option<Vec<u8>> {
        let live = self.is_live_card(norm);
        let (px, w, h) = self.master_px(norm, live)?;
        let (fit, fw, fh) = fit_px(&px, w, h, dw, dh);
        let ox = (cw * 8 - dw) / 2 + (dw - fw) / 2;
        let oy = (ch * 8 - dh) / 2 + (dh - fh) / 2;
        Some(pack_canvas(&fit, fw, fh, cw, ch, ox, oy))
    }

    /// True when `norm` is a live card (present in the live index,
    /// which the bake now populates with live-type cards only).
    pub fn is_live_card(&self, norm: &[u8]) -> bool {
        self.live_names
            .binary_search_by(|n| n.as_slice().cmp(norm))
            .is_ok()
    }

    /// Hand slot (kind 2, board): the FULL card fit-preserved into
    /// its 24x32 slot rect (member 23x32, live 24x17 centred), packed
    /// centred in the 64x64 sprite canvas. The board places the
    /// sprite origin at slot_px − ((64−24)/2, (64−32)/2) so the rect
    /// lands exactly on the slot. (The old code showed only the top
    /// 32x32 crop of members and squeezed lives 48→32 wide.)
    pub fn ensure_hand(&mut self, idx: usize, card_no: &str) -> bool {
        let norm = normalize_card_no(card_no);
        if self.hand_keys[idx].as_slice() == norm.as_bytes() {
            // Cache hit: upload-on-change only (like stage/live).
            // The old per-frame re-upload (1KB stack-staged chunks
            // x10 slots every frame) wrote sprite tiles during
            // active scanout — visible hand flicker — to work
            // around "decay" that traced back to the is_live
            // misclassification era, not VRAM itself.
            return true;
        }
        if !self.available() {
            return false;
        }
        match self.fit_canvas(norm.as_bytes(), 8, 8, HAND_RECT_W, HAND_RECT_H) {
            Some(img) => {
                self.slot_write(2, idx, &img);
                self.hand_keys[idx] = norm.into_bytes();
                self.grid_keys[idx].clear();
                true
            }
            None => false,
        }
    }

    /// Choice-grid slot (kind 2, grid contexts): the full card
    /// fit-preserved into the cell rect (cell_w×cell_h px, e.g.
    /// 40x48), centred in the 64x64 canvas. The caller places the
    /// sprite at cell_origin + ((cell_w−64)/2, (cell_h−64)/2).
    /// Live cards stay landscape in the portrait cell (honest aspect,
    /// letterboxed) rather than being rotated/squeezed to fill it.
    pub fn ensure_grid(
        &mut self,
        idx: usize,
        card_no: &str,
        cell_w: usize,
        cell_h: usize,
    ) -> bool {
        let norm = normalize_card_no(card_no);
        let dw = cell_w.min(64);
        let dh = cell_h.min(64);
        let mut key = norm.clone().into_bytes();
        key.push(b'g');
        key.push(dw as u8);
        key.push(dh as u8);
        if self.grid_keys[idx].as_slice() == key.as_slice() {
            return true;
        }
        if !self.available() {
            return false;
        }
        match self.fit_canvas(norm.as_bytes(), 8, 8, dw, dh) {
            Some(img) => {
                self.slot_write(2, idx, &img);
                self.grid_keys[idx] = key;
                self.hand_keys[idx].clear();
                true
            }
            None => false,
        }
    }

    /// Top preview slot (kind 3, main engine): the card's master fit
    /// aspect-preserved into the 64x64 sprite (member 46x64, live
    /// 64x46 — the old code stretched x-only 2x and fattened faces).
    pub fn ensure_top(&mut self, card_no: &str) -> bool {
        let norm = normalize_card_no(card_no);
        if self.top_keys[0].as_slice() == norm.as_bytes() {
            return true;
        }
        if !self.available() {
            return false;
        }
        match self.fit_canvas(norm.as_bytes(), 8, 8, 64, 64) {
            Some(img) => {
                self.slot_write(3, 0, &img);
                self.top_keys[0] = norm.into_bytes();
                true
            }
            None => false,
        }
    }

    /// Live mini slot (kind 1): the FULL 56x40 landscape master fit
    /// to a 24x16 mini (22x16 art) centred in the 32x16 sprite
    /// canvas. The old code showed only the left half of the front.
    pub fn ensure_live(&mut self, idx: usize, card_no: &str) -> bool {
        let norm = normalize_card_no(card_no);
        if self.live_keys[idx].as_slice() == norm.as_bytes() {
            return true;
        }
        if !self.available() {
            return false;
        }
        match self.fit_canvas(norm.as_bytes(), 4, 2, LIVE_RECT_W, LIVE_RECT_H) {
            Some(crop) => {
                self.slot_write(1, idx, &crop);
                self.live_keys[idx] = norm.into_bytes();
                true
            }
            None => false,
        }
    }
}

/// Board live-mini rect: 24x16 px (3x2 tiles) in the 32x16 sprite.
pub const LIVE_RECT_W: usize = 24;
pub const LIVE_RECT_H: usize = 16;

/// Unpack a tile-major 8bpp front (gw×gh 8px tiles) to row-major
/// palette indices (gw*8 × gh*8).
fn unpack_tiles(raw: &[u8], gw: usize, gh: usize) -> Vec<u8> {
    let (w, h) = (gw * 8, gh * 8);
    let mut px = alloc::vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let tile = (y / 8) * gw + x / 8;
            px[y * w + x] = raw[tile * 64 + (y % 8) * 8 + (x % 8)];
        }
    }
    px
}

/// Pack row-major pixels into a tile-major cw×ch-tile canvas at
/// offset (ox, oy), clipped to the canvas. Pixels outside the placed
/// rect stay 0 (transparent).
fn pack_canvas(
    px: &[u8],
    sw: usize,
    sh: usize,
    cw: usize,
    ch: usize,
    ox: usize,
    oy: usize,
) -> Vec<u8> {
    let mut out = alloc::vec![0u8; cw * ch * 64];
    for y in 0..sh {
        let cy = oy + y;
        if cy >= ch * 8 {
            break;
        }
        for x in 0..sw {
            let cx = ox + x;
            if cx >= cw * 8 {
                break;
            }
            let tile = (cy / 8) * cw + cx / 8;
            out[tile * 64 + (cy % 8) * 8 + (cx % 8)] = px[y * sw + x];
        }
    }
    out
}

/// Aspect-preserving nearest-neighbour fit of src (sw×sh) into a
/// dw×dh rect. Returns the fitted pixels and their size (≤ rect).
fn fit_px(src: &[u8], sw: usize, sh: usize, dw: usize, dh: usize) -> (Vec<u8>, usize, usize) {
    // Limiting dimension in integer math (no float on ARM946):
    // width-limited iff dw/sh_denom... scale=min(dw/sw, dh/sh):
    // width limits when dw*sh <= dh*sw.
    let (ow, oh) = if dw * sh <= dh * sw {
        (dw, ((sh * dw) + sw / 2) / sw)
    } else {
        ((((sw * dh) + sh / 2) / sh), dh)
    };
    let ow = ow.clamp(1, dw.max(1));
    let oh = oh.clamp(1, dh.max(1));
    let mut out = alloc::vec![0u8; ow * oh];
    for y in 0..oh {
        let sy = (y * sh / oh).min(sh - 1);
        for x in 0..ow {
            let sx = (x * sw / ow).min(sw - 1);
            out[y * ow + x] = src[sy * sw + sx];
        }
    }
    (out, ow, oh)
}

/// Rotate row-major pixels 90° (cw=true: art top points right).
/// Returns (pixels, new_w, new_h) = (sh, sw) dims swapped.
fn rotate_px(src: &[u8], sw: usize, sh: usize, cw: bool) -> (Vec<u8>, usize, usize) {
    let (nw, nh) = (sh, sw);
    let mut out = alloc::vec![0u8; nw * nh];
    for y in 0..nh {
        for x in 0..nw {
            let (sx, sy) = if cw {
                (y, sh - 1 - x)
            } else {
                (sw - 1 - y, x)
            };
            out[y * nw + x] = src[sy * sw + sx];
        }
    }
    (out, nw, nh)
}

impl Drop for FrontsCache {
    fn drop(&mut self) {
        self.close();
    }
}
