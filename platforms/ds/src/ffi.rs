//! FFI declarations for the BlocksDS C shim (`nds_shim.c`, linked by
//! `build.rs`). One file, every extern — the Rust side never declares
//! shim symbols anywhere else.

extern "C" {
    pub fn nds_init();
    pub fn nds_printf(fmt: *const u8, ...);
    pub fn nds_print(text: *const u8);
    pub fn nds_print_len(text: *const u8, len: i32);
    pub fn nds_clear();
    pub fn nds_wait_vblank();
    pub fn nds_scan_keys();
    pub fn nds_keys_held() -> i32;
    pub fn nds_get_tick() -> u64;
    pub fn nds_nocash_log(text: *const u8);
    pub fn nds_set_backdrop_color(color: u16);
    pub fn malloc(size: usize) -> *mut u8;
    pub fn free(ptr: *mut u8);
    pub fn realloc(ptr: *mut u8, size: usize) -> *mut u8;

    // Bottom-screen graphical board (see nds_shim.c "Bottom-screen
    // graphical board" and board.rs for the palette-bank contract).
    // (nds_board_init/nds_sprites_init are C-internal only, called from
    // nds_init/nds_board_init — deliberately not declared here.)
    pub fn nds_board_clear(pal: i32);
    pub fn nds_board_cell(x: i32, y: i32, tile: i32, pal: i32);
    /// Bottom tilemap double buffer (board.rs present()): map A
    /// (console map, base 31) + map B (base 30) + vblank flip.
    pub fn nds_board_map() -> *mut u16;
    pub fn nds_board_map_b() -> *mut u16;
    pub fn nds_board_flip(to_b: i32);
    pub fn nds_board_font_offset() -> i32;
    pub fn nds_board_solid_tile() -> i32;
    pub fn nds_board_upload_jp(data: *const u8, tiles: i32);
    pub fn nds_board_upload_icons(data: *const u8, tiles: i32, base_tile: i32);
    /// Top-screen tile text layer (display.rs glyph cache): BG3
    /// tilemap + font offset + tile uploads at an explicit base.
    pub fn nds_text_map() -> *mut u16;
    pub fn nds_text_font_offset() -> i32;
    pub fn nds_text_upload_tiles(data: *const u8, tiles: i32, base_tile: i32);
    pub fn nds_heap_used() -> i32;
    pub fn nds_heap_free() -> i32;
    pub fn nds_text_upload_jp(data: *const u8, tiles: i32);
    pub fn nds_touch_down() -> i32;
    // Local multiplayer (dswifi MP) — see nds_shim.c "Local multiplayer".
    pub fn nds_mp_init() -> i32;
    pub fn nds_mp_stop();
    pub fn nds_mp_host_start(max_clients: i32, host_pkt: i32, client_pkt: i32) -> i32;
    pub fn nds_mp_client_start(client_pkt: i32) -> i32;
    pub fn nds_mp_ready() -> i32;
    pub fn nds_mp_beacon() -> i32;
    pub fn nds_mp_num_clients() -> i32;
    pub fn nds_mp_allow_clients(allow: i32);
    pub fn nds_mp_scan_start();
    pub fn nds_mp_scan_count() -> i32;
    pub fn nds_mp_scan_info(i: i32, ssid: *mut u8, ssid_len: i32, game_id: *mut u32, allows: *mut i32) -> i32;
    pub fn nds_mp_connect(i: i32) -> i32;
    pub fn nds_mp_assoc() -> i32;
    pub fn nds_mp_peer_aid() -> i32;
    pub fn nds_mp_send(data: *const u8, len: i32) -> i32;
    pub fn nds_mp_recv(buf: *mut u8, buf_len: i32) -> i32;
    /// Touch point (256x192 bottom-screen px); returns 1 while touching.
    pub fn nds_touch_xy(x: *mut i32, y: *mut i32) -> i32;

    // Card fronts as sprites (sub OBJ, VRAM_D) + NitroFS IO.
    // kind: 0=stage (32x64), 1=live mini (32x16), 2=hand (32x32).
    pub fn nds_sprite_addr(kind: i32, idx: i32) -> u32;
    pub fn nds_sprite_set(kind: i32, idx: i32, x: i32, y: i32, hflip: i32, vflip: i32, hide: i32, rot: i32);
    pub fn nds_oam_update();
    pub fn nds_vram_write(addr: u32, data: *const u8, len: i32);
    pub fn nds_fronts_upload_pal(data: *const u8);
    pub fn nds_nitrofs_init(path: *const u8) -> i32;
    pub fn nds_rom_base() -> *const u8;
    pub fn nds_rom_set_window(off: u32, len: u32);
    pub fn nds_rom_dma_read(off: u32, buf: *mut u8, len: i32) -> i32;
    pub fn nds_fs_open(path: *const u8) -> *mut core::ffi::c_void;
    pub fn nds_fs_read(file: *mut core::ffi::c_void, buf: *mut u8, len: i32) -> i32;
    pub fn nds_fs_seek(file: *mut core::ffi::c_void, off: i32) -> i32;
    pub fn nds_fs_close(file: *mut core::ffi::c_void);
}
