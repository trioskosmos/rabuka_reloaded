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
//! board position (6 stage 32x64, 12 live minis 32x16, 10 hand 32x32),
//! reloaded only when the card in that position changes. Sprite
//! palette is bank 0 at SPRITE_PALETTE_SUB (uploaded at open).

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
/// Stage front raw size: 32x48 px, 4x6 tiles x 64B.
pub const STAGE_BYTES: usize = 1536;
/// Live front raw size: 48x16 px, 6x2 tiles x 64B.
pub const LIVE_BYTES: usize = 768;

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
    top_keys: Vec<Vec<u8>>,
    /// Normalized card numbers in the live index (sorted, as baked),
    /// read once at open so hand rendering can pick the landscape
    /// live crop for live cards instead of the portrait stage crop.
    live_names: Vec<Vec<u8>>,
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
            top_keys: alloc::vec![Vec::new(); TOP_SLOTS],
            live_names: Vec::new(),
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
            if !fs_read_at(f, 0, &mut hdr) || &hdr[0..4] != b"DSF1" {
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
            let mut entry = [0u8; 32];
            for i in 0..self.live_count {
                if !fs_read_at(f, (self.live_index_off + i * 32) as i32, &mut entry) {
                    break;
                }
                let nlen = entry[0] as usize;
                if nlen == 0 || nlen > 23 {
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
        let mut entry = [0u8; 32];
        while lo < hi {
            let mid = (lo + hi) / 2;
            if !fs_read_at(self.file, (index_off + mid * 32) as i32, &mut entry) {
                return None;
            }
            let nlen = entry[0] as usize;
            if nlen > 23 {
                lo = mid + 1;
                continue;
            }
            let name = &entry[1..1 + nlen];
            match norm.cmp(name) {
                core::cmp::Ordering::Less => hi = mid,
                core::cmp::Ordering::Greater => lo = mid + 1,
                core::cmp::Ordering::Equal => {
                    let off = u32::from_le_bytes([entry[24], entry[25], entry[26], entry[27]]);
                    let len = u32::from_le_bytes([entry[28], entry[29], entry[30], entry[31]]);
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

    fn slot_write(&mut self, kind: i32, idx: usize, data: &[u8]) {
        let addr = unsafe { ffi::nds_sprite_addr(kind, idx as i32) };
        if addr != 0 {
            unsafe { ffi::nds_vram_write(addr, data.as_ptr(), data.len() as i32) };
        }
    }

    /// Stage slot (kind 0): full 32x48 front into the 32x64 sprite.
    pub fn ensure_stage(&mut self, idx: usize, card_no: &str) -> bool {
        let norm = normalize_card_no(card_no);
        if self.stage_keys[idx].as_slice() == norm.as_bytes() {
            return true;
        }
        if !self.available() {
            return false;
        }
        match self.fetch_raw(false, norm.as_bytes(), STAGE_BYTES) {
            Some(raw) => {
                self.slot_write(0, idx, &raw);
                self.stage_keys[idx] = norm.into_bytes();
                true
            }
            None => false,
        }
    }

    /// True when `norm` is a live card (present in the live index).
    pub fn is_live_card(&self, norm: &[u8]) -> bool {
        self.live_names
            .binary_search_by(|n| n.as_slice().cmp(norm))
            .is_ok()
    }

    /// Hand slot (kind 2): FULL 32x32 sprite. Member art is the stage
    /// front's top 32x32; live art is the 48x16 live front squeezed
    /// 48->32 wide (pixel-sampled) and centered vertically — the old
    /// 24px left-crop cut the right quarter of members and half of
    /// live cards, with a transparent column showing dotted junk.
    /// Hand sprites sit on a 24px pitch, so at 32px they fan-overlap
    /// the next slot by 8px, like a real hand fan.
    pub fn ensure_hand(&mut self, idx: usize, card_no: &str) -> bool {
        let norm = normalize_card_no(card_no);
        if self.hand_keys[idx].as_slice() == norm.as_bytes() {
            return true;
        }
        if !self.available() {
            return false;
        }
        if self.is_live_card(norm.as_bytes()) {
            return match self.fetch_raw(true, norm.as_bytes(), LIVE_BYTES) {
                Some(raw) => {
                    // Squeeze 48x16 -> 32x16 (sample src x = dx*3/2),
                    // centered vertically in the 32x32 sprite (rows 8..24).
                    let mut crop = alloc::vec![0u8; 1024];
                    for dy in 0..16usize {
                        for dx in 0..32usize {
                            let sx = dx * 3 / 2;
                            let s_tile = (dy / 8) * 6 + sx / 8;
                            let s_byte = raw[s_tile * 64 + (dy % 8) * 8 + (sx % 8) / 2];
                            let px_idx = (s_byte >> ((sx % 2) * 4)) & 0xF;
                            if px_idx == 0 {
                                continue;
                            }
                            let oy = dy + 8;
                            let d_tile = (oy / 8) * 4 + dx / 8;
                            crop[d_tile * 64 + (oy % 8) * 8 + (dx % 8) / 2] |=
                                px_idx << ((dx % 2) * 4);
                        }
                    }
                    self.slot_write(2, idx, &crop);
                    self.hand_keys[idx] = norm.into_bytes();
                    true
                }
                None => false,
            };
        }
        match self.fetch_raw(false, norm.as_bytes(), STAGE_BYTES) {
            Some(raw) => {
                // Full-width top 32x32 (first 16 tiles of the 4x6 front).
                self.slot_write(2, idx, &raw[..1024]);
                self.hand_keys[idx] = norm.into_bytes();
                true
            }
            None => false,
        }
    }

    /// Top preview slot (kind 3, main engine): stage front upscaled
    /// 2x into the 64x64 sprite, vertically centered (source 32x48 ->
    /// 64x96 would overflow, so source y is mapped into the middle
    /// 48 rows and x is doubled). Index 0 stays transparent.
    pub fn ensure_top(&mut self, card_no: &str) -> bool {
        let norm = normalize_card_no(card_no);
        if self.top_keys[0].as_slice() == norm.as_bytes() {
            return true;
        }
        if !self.available() {
            return false;
        }
        match self.fetch_raw(false, norm.as_bytes(), STAGE_BYTES) {
            Some(raw) => {
                let mut up = alloc::vec![0u8; TOP_BYTES];
                // Source: 4x6 tiles (32x48), tile-major, 64B per tile.
                // Dest: 8x8 tiles (64x64), tile-major, 64B per tile.
                for oy in 8..56 {
                    let sy = oy - 8;
                    for ox in 0..64 {
                        let sx = ox / 2;
                        let s_tile = (sy / 8) * 4 + (sx / 8);
                        let s_pix = raw[s_tile * 64 + (sy % 8) * 8 + (sx % 8)];
                        let d_tile = (oy / 8) * 8 + (ox / 8);
                        up[d_tile * 64 + (oy % 8) * 8 + (ox % 8)] = s_pix;
                    }
                }
                self.slot_write(3, 0, &up);
                self.top_keys[0] = norm.into_bytes();
                true
            }
            None => false,
        }
    }

    /// Live mini slot (kind 1): 3x2-tile crop (left half) of the live
    /// front, written with the SPRITE's stride (4 tiles/row, 512B):
    /// a 3-stride buffer in a 4-wide sprite scrambles row 2.
    pub fn ensure_live(&mut self, idx: usize, card_no: &str) -> bool {
        let norm = normalize_card_no(card_no);
        if self.live_keys[idx].as_slice() == norm.as_bytes() {
            return true;
        }
        if !self.available() {
            return false;
        }
        match self.fetch_raw(true, norm.as_bytes(), LIVE_BYTES) {
            Some(raw) => {
                let mut crop = alloc::vec![0u8; 512];
                for ty in 0..2 {
                    for tx in 0..3 {
                        let s = (ty * 6 + tx) * 64;
                        let d = (ty * 4 + tx) * 64;
                        crop[d..d + 64].copy_from_slice(&raw[s..s + 64]);
                    }
                }
                self.slot_write(1, idx, &crop);
                self.live_keys[idx] = norm.into_bytes();
                true
            }
            None => false,
        }
    }
}

impl Drop for FrontsCache {
    fn drop(&mut self) {
        self.close();
    }
}
