//! English-mode translation data for the DS port.
//!
//! Japanese is the source text and renders as-is; English mode swaps in
//! the 3DS locale bundle's translations so no Japanese leaks into the
//! English UI (and vice versa):
//! - card names: `names_en_gen` (JP -> EN, baked static table),
//! - ability texts: `ability_en.bin` in NitroFS (DSAB format from
//!   `tools/bake_ds_ability_en.py`), binary-searched on disk like the
//!   card fronts so only one entry is resident at a time.

use alloc::string::String;
use alloc::vec::Vec;

use crate::ffi;

type FileHandle = *mut core::ffi::c_void;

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

/// English display name for a JP card name, if the table has one.
pub fn english_name(jp_name: &str) -> Option<&'static str> {
    crate::names_en_gen::NAMES_EN
        .binary_search_by(|(jp, _)| jp.cmp(&jp_name))
        .ok()
        .map(|i| crate::names_en_gen::NAMES_EN[i].1)
}

/// On-demand English ability-text lookup over `ability_en.bin`.
pub struct AbilityEn {
    file: FileHandle,
    count: u32,
    index_off: u32,
}

impl AbilityEn {
    pub fn new(argv0: &str) -> Self {
        let mut cache = AbilityEn {
            file: core::ptr::null_mut(),
            count: 0,
            index_off: 16,
        };
        cache.open(argv0);
        cache
    }

    /// Manual ROM window (same scan as fronts.rs): parse the NDS header
    /// FNT/FAT via DMA reads and set the shim window for `name`.
    fn manual_window(&self, name: &[u8]) -> bool {
        unsafe {
            let mut hdr = [0u8; 12];
            if ffi::nds_rom_dma_read(0x40, hdr.as_mut_ptr(), 12) == 0 {
                return false;
            }
            let u32at = |o: usize| {
                u32::from_le_bytes([
                    hdr[o - 0x40],
                    hdr[o - 0x40 + 1],
                    hdr[o - 0x40 + 2],
                    hdr[o - 0x40 + 3],
                ])
            };
            let (fnt_off, fnt_len, fat_off) = (u32at(0x40), u32at(0x44), u32at(0x48));
            let mut fnt = alloc::vec![0u8; (fnt_len as usize).min(8192)];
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

    fn try_open(&mut self) -> bool {
        let path = b"nitro:/ability_en.bin\0";
        let f = unsafe { ffi::nds_fs_open(path.as_ptr()) };
        if f.is_null() {
            return false;
        }
        self.file = f;
        if f as usize == 1 {
            let _ = self.manual_window(b"ability_en.bin");
        }
        let mut hdr = [0u8; 16];
        if !fs_read_at(f, 0, &mut hdr) || &hdr[0..4] != b"DSAB" {
            self.close();
            return false;
        }
        let u32at = |o: usize| u32::from_le_bytes([hdr[o], hdr[o + 1], hdr[o + 2], hdr[o + 3]]);
        self.count = u32at(4);
        self.index_off = u32at(8);
        true
    }

    fn open(&mut self, argv0: &str) {
        // NitroFS init normally already happened in FrontsCache::open
        // (DsUi constructs the board first); only init here if the
        // first open finds nothing.
        if self.try_open() {
            return;
        }
        unsafe {
            let path = if argv0.is_empty() {
                core::ptr::null()
            } else {
                let mut p = alloc::vec![0u8; argv0.len() + 1];
                p[..argv0.len()].copy_from_slice(argv0.as_bytes());
                alloc::boxed::Box::leak(p.into_boxed_slice()).as_ptr()
            };
            let _ = ffi::nds_nitrofs_init(path);
        }
        let _ = self.try_open();
    }

    fn close(&mut self) {
        if !self.file.is_null() {
            unsafe { ffi::nds_fs_close(self.file) };
            self.file = core::ptr::null_mut();
        }
    }

    pub fn available(&self) -> bool {
        !self.file.is_null() && self.count > 0
    }

    /// English text for one JP ability text, if known. The lookup key
    /// is whitespace-normalized exactly as in the bake (collapse runs
    /// to single spaces, trim), so describe.rs reconstruction drift
    /// still hits the index.
    pub fn english_ability(&self, jp_text: &str) -> Option<String> {
        if !self.available() {
            return None;
        }
        let owned: String = jp_text.split_whitespace().collect::<Vec<_>>().join(" ");
        let want = owned.as_bytes();
        let (mut lo, mut hi) = (0u32, self.count);
        let mut entry = [0u8; 16];
        while lo < hi {
            let mid = (lo + hi) / 2;
            if !fs_read_at(
                self.file,
                (self.index_off + mid * 16) as i32,
                &mut entry,
            ) {
                return None;
            }
            let u32at =
                |o: usize| u32::from_le_bytes([entry[o], entry[o + 1], entry[o + 2], entry[o + 3]]);
            let (key_off, key_len, val_off, val_len) =
                (u32at(0), u32at(4), u32at(8), u32at(12));
            let mut key = alloc::vec![0u8; key_len as usize];
            if !fs_read_at(self.file, key_off as i32, &mut key) {
                return None;
            }
            match want.cmp(key.as_slice()) {
                core::cmp::Ordering::Less => hi = mid,
                core::cmp::Ordering::Greater => lo = mid + 1,
                core::cmp::Ordering::Equal => {
                    let mut blob = alloc::vec![0u8; val_len as usize];
                    if !fs_read_at(self.file, val_off as i32, &mut blob) {
                        return None;
                    }
                    let raw = miniz_oxide::inflate::decompress_to_vec_zlib(&blob).ok()?;
                    return String::from_utf8(raw).ok();
                }
            }
        }
        None
    }
}

impl Drop for AbilityEn {
    fn drop(&mut self) {
        self.close();
    }
}
