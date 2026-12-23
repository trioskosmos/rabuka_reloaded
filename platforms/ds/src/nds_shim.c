#include <nds.h>
#include <dswifi9.h>
#include <filesystem.h>
#include <nds/arm9/console.h>
#include <nds/arm9/video.h>
#include <nds/arm9/background.h>
#include <stdio.h>
#include <stdarg.h>
#include <sys/time.h>

#ifndef REG_TM0DATA
#define REG_TM0DATA  (*(vu16*)0x04000100)
#define REG_TM0CNT   (*(vu16*)0x04000102)
#define TIMER_ENABLE       (1<<7)
#define TIMER_PRESCALER_64 (1<<0)
#endif
#ifndef REG_BG_COLOR
#define REG_BG_COLOR (*(vu16*)0x05000000) // main engine backdrop = BG_PALETTE[0]
#endif

void nds_board_init(void);
void nds_board_clear(int pal);
void nds_sprites_init(void);
void nds_printf(const char* fmt, ...);

// Screen roles mirror the 3DS: the BOARD lives on the bottom (sub/touch)
// screen, text/menus on the top (main) screen. The top screen is a
// Text4bpp tile BG (MODE_0 BG3 — the configuration that has always
// displayed on this port) whose 16px glyphs + coloured icons are
// 2x2-tile blocks streamed into VRAM by display.rs's glyph cache
// (GBA-style). The MODE_5/BG2 bitmap attempts (bgInit, map-base
// flips, direct registers) never displayed text in any variant —
// abandoned; see HANDOFF.md. Palette banks: 0 white, 3 gold
// (cursor), 6 cyan (title), 7 dim — every non-zero entry set to
// the tint (the console font's ink index is undocumented, so all
// entries in the bank carry the tint, the proven old trick);
// bank 8 = fixed 16-colour icon palette (tools/bake_ds_icons16.py).
static PrintConsole textConsole;  // main/top: tile text layer
static PrintConsole boardConsole; // sub/bottom: board tile layer

u16* nds_text_map(void) { return textConsole.fontBgMap; }
int nds_text_font_offset(void) { return textConsole.fontCharOffset; }
void nds_text_upload_tiles(const void* data, int tiles, int base_tile) {
    if (!textConsole.fontBgGfx) return;
    memcpy((u8*)textConsole.fontBgGfx + base_tile * 32, data, (size_t)tiles * 32);
}

// Fixed 16-colour icon palette for bank 8 (RGB555 values;
// mirrored from tools/bake_ds_icons16.py ICON_PALETTE16).
static const u16 DS_ICON_PALETTE16[16] = {
    0x0000,                             // 0 transparent
    0x7FFF,                             // 1 white
    (2) | (2 << 5) | (5 << 10),         // 2 navy bg (16,20,40)
    (31) | (8 << 5) | (8 << 10),        // 3 red
    (31) | (13 << 5) | (22 << 10),      // 4 pink
    (31) | (25 << 5) | (7 << 10),       // 5 gold
    (7) | (27 << 5) | (31 << 10),       // 6 cyan
    (10) | (28 << 5) | (17 << 10),      // 7 green
    (23) | (16 << 5) | (31 << 10),      // 8 purple
    (31) | (18 << 5) | (6 << 10),       // 9 orange
    (21) | (21 << 5) | (22 << 10),      // 10 gray
    (11) | (11 << 5) | (13 << 10),      // 11 dark gray
    (31) | (24 << 5) | (27 << 10),      // 12 light pink
    (21) | (31 << 5) | (14 << 10),      // 13 lime
    (23) | (15 << 5) | (9 << 10),       // 14 brown
    (31) | (30 << 5) | (16 << 10),      // 15 yellow
};



void nds_init(void) {
    videoSetMode(MODE_0_2D);
    videoSetModeSub(MODE_0_2D);
    vramSetBankA(VRAM_A_MAIN_BG);
    vramSetBankC(VRAM_C_SUB_BG);
    irqSet(IRQ_VBLANK, 0);
    irqEnable(IRQ_VBLANK);

    // Bottom board FIRST (sub console + both sprite engines), top
    // console LAST so nothing runs after it to clobber DISPCNT.
    nds_board_init();
    // stdout hook (installed by consoleInit) targets the sub console;
    // Rust normal flow never printfs (nds_print is a nocash no-op),
    // this only keeps a stray printf off the top text layer.
    consoleSelect(&boardConsole);

    // Top tile text layer (the proven pre-bitmap configuration):
    // BG3 Text4bpp via consoleInit, custom tilemap writer in
    // display.rs. Palette normalization: bank0 entry0 = navy
    // backdrop showing through transparent glyph backgrounds;
    // every non-zero entry in banks 0/3/6/7 = the bank tint
    // (the console font's ink index is undocumented).
    consoleInit(&textConsole, 3, BgType_Text4bpp, BgSize_T_256x256, 31, 0, true, true);
    // Gradient ink banks for the cache-rendered 16px glyphs
    // (levels 1/2/3 = 28%/68%/100% of tint; the console font's
    // own 1bpp glyphs only use index 1 and are unused on this
    // layer now — every glyph comes from the cache):
    {
        static const struct { int bank; u16 tint; } inks[4] = {
            {0, 0x7FFF}, // white (body)
            {3, 0x1FDF}, // gold (cursor)
            {6, 0x7CE7}, // cyan (title)
            {7, 0x6318}, // dim gray
        };
        for (int k = 0; k < 4; k++) {
            u16* pal = &BG_PALETTE[inks[k].bank * 16];
            int r = inks[k].tint & 31, g = (inks[k].tint >> 5) & 31, b = (inks[k].tint >> 10) & 31;
            pal[1] = (r * 9 / 32) | ((g * 9 / 32) << 5) | ((b * 9 / 32) << 10);
            pal[2] = (r * 22 / 32) | ((g * 22 / 32) << 5) | ((b * 22 / 32) << 10);
            for (int i = 3; i < 16; i++) pal[i] = inks[k].tint;
        }
        BG_PALETTE[0] = 0x1442; // navy backdrop (bank 0 entry 0)
    }
    // Bank 8 = fixed icon palette (icons16 bake).
    for (int i = 0; i < 16; i++) BG_PALETTE[8 * 16 + i] = DS_ICON_PALETTE16[i];
    // Boot diagnostic (melonDS debug console), AFTER all init.
    nds_printf("rabuka top DISPCNT=%08x BG3CNT=%04x\n", REG_DISPCNT, REG_BG3CNT);
    // Free-running timer 0 for RNG seeding / timing.
    REG_TM0DATA = 0;
    REG_TM0CNT = TIMER_ENABLE | TIMER_PRESCALER_64;
}

unsigned long long nds_get_tick(void) {
    return (unsigned long long)REG_TM0DATA;
}

// ── NO$GBA debugger TTY (shown by melonDS / NO$GBA) ──────────────
// Write a pointer to a null-terminated string; the emulator prints it to its
// debug console. Registers live in the emulator-debug region (0x04FFFAxx).
static volatile void* NO_CASH_STRING_OUT = (void*)0x04FFFA14;

void nds_nocash_log(const char* msg) {
    *((volatile const char**)NO_CASH_STRING_OUT) = msg;
}

// Solid-color the main (top) engine backdrop (panic screen).
void nds_set_backdrop_color(unsigned short color) {
    REG_BG_COLOR = color;
}

// Debug prints go to the emulator debug console only: the top screen
// is a raw bitmap (no console to write to without corrupting it) and
// the sub console is the board tilemap. The panic handler relies on
// this (its message also lands in nocash directly).
void nds_printf(const char* fmt, ...) {
    char buf[256];
    va_list args;
    va_start(args, fmt);
    vsnprintf(buf, sizeof(buf), fmt, args);
    va_end(args);
    nds_nocash_log((const u8*)buf);
}

void nds_print(const char* text) {
    nds_nocash_log((const u8*)text);
}

void nds_print_len(const char* text, int len) {
    fwrite(text, 1, len, stdout);
}

void nds_clear(void) {
    // Panic-screen clear: blank the top tilemap (space tiles) +
    // board tilemap.
    if (textConsole.fontBgMap) {
        u16 blank = (u16)textConsole.fontCharOffset;
        for (int i = 0; i < 32 * 32; i++) textConsole.fontBgMap[i] = blank;
    }
    nds_board_clear(12);
}

// ── Bottom-screen graphical board (tile layer over the console font) ──
// Mirrors the 3DS: the board lives on the bottom (sub/touch) screen, the
// text console (menus) on the top (main) screen. The board is a direct
// tilemap writer over a second PrintConsole's font layer: solid tiles
// are palette-bank tints, glyphs are console font tiles tinted per bank.
// Palette banks 8..15 (SUB palette) are repurposed as solid tints (index
// 1 = the tint; the "solid" tile is all index-1 pixels, a glyph tile in
// bank k renders in tint k). Bank indices are part of the Rust board's
// contract — keep the two in sync (platforms/ds/src/board.rs).
static u16* board_map = 0;
static int board_font_offset = 0;
static int board_solid_tile = 0;

void nds_board_clear(int pal) {
    (void)pal;
    if (!board_map) return;
    // Transparent space tiles (glyph 0 = ' '), NOT navy solids: the
    // fronts layer (8bpp, below) must show through everywhere the text
    // layer has not drawn a glyph/fill. Backdrop navy comes from
    // BG_PALETTE_SUB[0] showing through both transparent layers.
    u16 v = (u16)(board_font_offset | (0 << 12));
    for (int i = 0; i < 32 * 32; i++) board_map[i] = v;
}

void nds_board_init(void) {
    // BlocksDS dual-console pattern (sdk save_data example): sub-engine
    // console on layer 1 (ABOVE the fronts layer 3, so labels/frames draw
    // over card art), mapBase 31, tileBase 0, mainDisplay=false.
    // consoleInit loads font tiles + ANSI palettes and enables the BG.
    consoleInit(&boardConsole, 1, BgType_Text4bpp, BgSize_T_256x256, 31, 0, false, true);
    board_map = boardConsole.fontBgMap;

    // The console loaded its font at fontCharOffset..+numChars; the next
    // tile slot becomes our solid fill tile (all index-1 pixels).
    board_font_offset = boardConsole.fontCharOffset;
    board_solid_tile = boardConsole.fontCharOffset + boardConsole.font.numChars;
    u16* gfx = boardConsole.fontBgGfx;
    for (int i = 0; i < 16; i++) {
        gfx[board_solid_tile * 16 + i] = 0x1111;
    }

    // Palettes: consoleInit already loaded the 16 default ANSI banks into
    // the SUB palette. Repurpose banks 8..15 as solid tints (index0 =
    // black, index1 = tint) and give bank 0 a navy backdrop, white glyphs.
    static const u16 tints[8] = {
        0x5242, // 8  gray       (150,155,160)
        0x1FDF, // 9  gold       (255,200,60)  actionable highlight
        0x7CE7, // 10 cyan       (60,220,255)  member / info
        0x59DF, // 11 pink       (255,110,180) live
        0x1442, // 12 navy fill  (16,20,40)
        0x1C83, // 13 panel fill (30,36,60)
        0x2BF1, // 14 green      (80,255,140) RGB555: R10 G31 B17
        0x211F, // 15 red        (255,70,70)   opponent accent
    };
    for (int b = 0; b < 8; b++) {
        u16* bank = &BG_PALETTE_SUB[(8 + b) * 16];
        bank[0] = 0x0000;
        for (int i = 1; i < 16; i++) bank[i] = tints[b];
    }
    BG_PALETTE_SUB[0] = 0x1442;  // backdrop / glyph cell background: navy
    // White glyphs: the font's on-pixel index is not documented (index 1
    // rendered dark in melonDS), so set every non-zero index white.
    for (int i = 1; i < 16; i++) BG_PALETTE_SUB[i] = 0x7FFF;

    nds_board_clear(12);
    nds_sprites_init();
}

// ── Card fronts as sprites (sub OBJ engine, VRAM_D) ──
// BG 8bpp palette banking proved unreliable in this SDK build
// (hardware read text palettes for bank 1 — measured), so fronts are
// OBJ sprites like GBA's: palette bank 0 at SPRITE_PALETTE_SUB
// (0x05000600, uploaded from cards_fronts.bin; text BG palettes live
// in BG_PALETTE_SUB entries 0..255, no conflict), tiles in VRAM_D
// (128KB bank; oamInit 1D_128 unit = 128B). Fixed slot per position,
// canvases sized for the cards' native aspects (fronts.rs derives
// each display size aspect-preserved into the canvas):
//   stage: 6 x 64x64 (40x56 portrait art centred; waited = rotated)
//   live:  12 x 32x16 (56x40 landscape master fit to a 24x16 mini)
//   hand:  10 x 64x64 (board thumbs + choice-grid art, per-context)
static void* spr_stage[6];
static void* spr_live[12];
static void* spr_hand[10];
// Main-engine top preview sprite (64x64): setup detail panel art on the
// TOP screen (3DS `render_top_menu` queues the card back there). One
// slot, upscaled stage front (fronts.rs ensure_top).
static void* spr_top;

void nds_sprites_init(void) {
    vramSetBankD(VRAM_D_SUB_SPRITE);
    oamInit(&oamSub, SpriteMapping_1D_128, false);
    // Force STANDARD palettes (clear BG/OBJ ext-palette enables): the
    // sprite palette lives at SPRITE_PALETTE_SUB (0x05000600); if the
    // ext bit were set, hardware would read the zero-filled VRAM_I ext
    // palette and every sprite pixel would render black.
    *(vu32*)0x04001000 &= ~(3u << 30);
    for (int i = 0; i < 6; i++) {
        spr_stage[i] = oamAllocateGfx(&oamSub, SpriteSize_64x64, SpriteColorFormat_256Color);
        memset(spr_stage[i], 0, 64 * 64);
    }
    for (int i = 0; i < 12; i++) {
        spr_live[i] = oamAllocateGfx(&oamSub, SpriteSize_32x16, SpriteColorFormat_256Color);
        memset(spr_live[i], 0, 32 * 16);
    }
    for (int i = 0; i < 10; i++) {
        spr_hand[i] = oamAllocateGfx(&oamSub, SpriteSize_64x64, SpriteColorFormat_256Color);
        memset(spr_hand[i], 0, 64 * 64);
    }
    // Main-engine preview sprite in VRAM_B (bank A is the top text BG).
    vramSetBankB(VRAM_B_MAIN_SPRITE);
    oamInit(&oamMain, SpriteMapping_1D_128, false);
    *(vu32*)0x04000000 &= ~(3u << 30); // standard main sprite palette
    spr_top = oamAllocateGfx(&oamMain, SpriteSize_64x64, SpriteColorFormat_256Color);
    memset(spr_top, 0, 64 * 64);
}

unsigned int nds_sprite_addr(int kind, int idx) {
    if (kind == 3) return (unsigned int)spr_top;
    void* p = kind == 0 ? spr_stage[idx] : kind == 1 ? spr_live[idx] : spr_hand[idx];
    return (unsigned int)p;
}

// rot: -1 = no affine, 0 = +90deg CCW, 1 = -90deg (stage kind only,
// affine index = stage slot idx, no other affine users). Used for
// waited-card rotation (3DS rotates waited members 90 degrees).
void nds_sprite_set(int kind, int idx, int x, int y, int hflip, int vflip, int hide, int rot) {
    if (kind == 3) {
        // Main-engine top preview (priority 2: above the BG3 text layer
        // only where the panel leaves it empty — DS UI owns placement).
        oamSet(&oamMain, 0, x, y, 2, 0, SpriteSize_64x64, SpriteColorFormat_256Color,
               spr_top, -1, false, hide != 0, false, false, false);
        return;
    }
    int oam_idx = kind == 0 ? idx : kind == 1 ? 6 + idx : 18 + idx;
    SpriteSize size = kind == 1 ? SpriteSize_32x16 : SpriteSize_64x64;
    void* gfx = kind == 0 ? spr_stage[idx] : kind == 1 ? spr_live[idx] : spr_hand[idx];
    if (rot >= 0 && kind == 0) {
        // Affine path: flips are ignored by rotoscale sprites, hide
        // must be false, sizeDouble gives the rotated sprite room.
        // 0x180 inverse scale shrinks the 64px-wide rotated footprint
        // toward the 40px stage pitch.
        oamRotateScale(&oamSub, idx, rot == 0 ? 16384 : -16384, 0x180, 0x180);
        oamSet(&oamSub, oam_idx, x, y, 2, 0, size, SpriteColorFormat_256Color, gfx, idx,
               true, false, false, false, false);
        return;
    }
    oamSet(&oamSub, oam_idx, x, y, 2, 0, size, SpriteColorFormat_256Color, gfx, -1,
           false, hide != 0, hflip != 0, vflip != 0, false);
}

void nds_oam_update(void) { oamUpdate(&oamSub); oamUpdate(&oamMain); }

void nds_vram_write(unsigned int addr, const void* data, int len) {
    memcpy((void*)addr, data, len);
}


void nds_fronts_upload_pal(const void* data512) {
    // Master palette to the sub sprite palette bank 0 — same address
    // as BG_PALETTE_SUB[256] in the shared palette RAM. Also to the
    // main sprite palette (0x05000200) for the top preview sprite; the
    // top text BG uses only the first 256 BG palette entries.
    memcpy(&BG_PALETTE_SUB[256], data512, 512);
    memcpy((void*)0x05000200, data512, 512);
}

// ── ROM file IO (cards_fronts.bin packed by ndstool -d) ──
// Two paths: NitroFS via stdio where the loader provides argv[0]
// (flashcart/DLDI), else a manual reader over the cartridge mapping at
// 0x08000000 (melonDS does not set argv[0] to the ROM, so nitroFSInit
// fails there — measured 2026-12-14, red stage marker). The manual
// reader parses the NDS header FNT/FAT offsets and scans the FNT for
// the root file entry; our ROM has exactly one packed file.
static int fs_nitro_ok = 0;
static int fs_manual = 0;
static u32 rom_file_off = 0;
static u32 rom_file_len = 0;
static u32 rom_cursor = 0;

int nds_nitrofs_init(const char* path) {
    fs_nitro_ok = nitroFSInit(path) ? 1 : 0;
    return fs_nitro_ok;
}

static u32 rom_rd32(u32 off) {
    return *(vu32*)(0x08000000 + off);
}

// Manual-mode window is set by Rust (fronts.rs parses the NDS header
// FNT/FAT itself via nds_rom_base) — C only stores off/len/cursor.
const u8* nds_rom_base(void) {
    return (const u8*)0x08000000;
}

void nds_rom_set_window(u32 off, u32 len) {
    rom_file_off = off;
    rom_file_len = len;
    rom_cursor = 0;
}

void* nds_fs_open(const char* path) {
    if (fs_nitro_ok) {
        FILE* f = fopen(path, "rb");
        if (f) {
            fs_manual = 0;
            return (void*)f;
        }
    }
    // Manual ROM mode: sentinel handle; Rust sets the window via
    // nds_rom_set_window before reading (fronts.rs ROM header parse).
    fs_manual = 1;
    rom_cursor = 0;
    return (void*)1;
}

// DMA3 read from the cartridge window (bounce-buffered, any offset).
// CPU cart reads return open-bus garbage in melonDS direct boot
// (measured: halfword at A reads back 0xFE08+(A>>1)); DMA reads are the
// manual-fallback path for the fronts loader (fronts.rs manual_window).
static u8 dma_bounce[512];

int nds_rom_dma_read(u32 off, void* buf, int len) {
    if (len <= 0) return 0;
    u8* out = (u8*)buf;
    while (len > 0) {
        u32 addr = 0x08000000 + off;
        u32 aligned = addr & ~3u;
        int skip = (int)(addr - aligned);
        int want = len + skip;
        if (want > (int)sizeof(dma_bounce)) want = sizeof(dma_bounce);
        int words = (want + 3) / 4;
        *(vu32*)0x040000D4 = aligned;                    // DMA3SAD
        *(vu32*)0x040000D8 = (u32)dma_bounce;            // DMADST
        // Single CR write at 0xDC: low16 = word count, high16 = control
        // (enable|32-bit|start-now) — as libnds dmaCopyWords does.
        *(vu32*)0x040000DC = 0x84000000u | (u32)words;
        // Poll until DMA completes (enable bit clears), bounded.
        for (int t = 0; t < 100000; t++) {
            if ((*(vu32*)0x040000DC & 0x80000000u) == 0) break;
        }
        int take = want - skip;
        if (take > len) take = len;
        memcpy(out, dma_bounce + skip, take);
        out += take;
        off += (u32)take;
        len -= take;
    }
    return 1;
}

int nds_fs_read(void* file, void* buf, int len) {
    if (fs_manual) {
        if (len < 0 || rom_cursor >= rom_file_len) return 0;
        u32 avail = rom_file_len - rom_cursor;
        if ((u32)len > avail) len = (int)avail;
        if (!nds_rom_dma_read(rom_file_off + rom_cursor, buf, len)) return 0;
        rom_cursor += (u32)len;
        return len;
    }
    return (int)fread(buf, 1, len, (FILE*)file);
}

int nds_fs_seek(void* file, int off) {
    if (fs_manual) {
        if (off < 0) return -1;
        rom_cursor = (u32)off;
        return 0;
    }
    return fseek((FILE*)file, off, SEEK_SET);
}

void nds_fs_close(void* file) {
    if (!fs_manual) fclose((FILE*)file);
    fs_manual = 0;
}

int nds_board_font_offset(void) { return board_font_offset; }
int nds_board_solid_tile(void) { return board_solid_tile; }

// Upload baked Japanese glyph tiles (8x8 4bpp, 32B each) into the board
// font's VRAM_C char slot at tile JP_TILE_BASE (128) — must match
// JP_TILE_BASE in board.rs. HARDWARE TILE BUDGET: a text BG map entry
// holds a 10-bit tile number, so only tiles 0..1023 are addressable
// (the VRAM slot itself is larger, but tile numbers past it wrap).
// Layout: console font 0..~95, solid tile at ~96, texticon + mini-tick
// tiles in the free gap right after it (runtime base solid+1, see
// board.rs), JP glyphs at 128..128+858. bake_ds_jp_font.py asserts
// the JP count stays within 1024-128.
void nds_board_upload_jp(const void* data, int tiles) {
    if (!boardConsole.fontBgGfx) return;
    memcpy((u8*)boardConsole.fontBgGfx + 128 * 32, data, (size_t)tiles * 32);
}

// Texticon tiles (tools/bake_ds_texticons.py) at an explicit base
// tile (bottom board layer only; the top screen blits bitmap icons).
void nds_board_upload_icons(const void* data, int tiles, int base_tile) {
    if (!boardConsole.fontBgGfx) return;
    memcpy((u8*)boardConsole.fontBgGfx + base_tile * 32, data, (size_t)tiles * 32);
}

// Heap readout for the perf overlay: libnds sbrk grows the heap from
// fake_heap_start toward fake_heap_end (BSS vars set by crt0; the
// __eheap_end linker symbol does NOT match the live break here —
// measured free=0 with it). Returns bytes in use / free; -1 when
// sbrk is unavailable.
extern unsigned int fake_heap_start;
extern unsigned int fake_heap_end;
extern void* sbrk(int incr); // provided by libnds9.a (sbrk.c), not picolibc
int nds_heap_used(void) {
    void* cur = sbrk(0);
    if (!cur || cur == (void*)-1) return -1;
    return (int)((char*)cur - (char*)(unsigned int)fake_heap_start);
}
int nds_heap_free(void) {
    void* cur = sbrk(0);
    if (!cur || cur == (void*)-1) return -1;
    return (int)((char*)(unsigned int)fake_heap_end - (char*)cur);
}
void nds_board_cell(int x, int y, int tile, int pal) {
    if (!board_map || x < 0 || y < 0 || x >= 32 || y >= 32) return;
    board_map[y * 32 + x] = (u16)(tile | (pal << 12));
}

// Bottom tilemap double buffer (board.rs): the board redraws its
// whole tilemap every frame; writing the scanned-out map during
// active display tears (blank rows between the clear pass and the
// redraw pass). Map A is the console map at base 31 (62KB); map B
// is the free 2KB slot at base 30 (60KB) — the screen-base field
// is 5 bits (2KB units, max 31), so B cannot sit at 64KB.
// present() flips BG1's map base in vblank.
u16* nds_board_map(void) { return board_map; }
u16* nds_board_map_b(void) { return board_map ? board_map - 1024 : 0; }
void nds_board_flip(int to_b) {
    bgSetMapBase(boardConsole.bgId, to_b ? 30 : 31);
}

// ── Local multiplayer (dswifi MP) ────────────────────────────────────
// Nintendo MP frames (beacon-hosted, no router) via the prebuilt
// dswifi ARM7 core (sys/arm7/main_core/arm7_dswifi.elf). Packet
// handlers run in IRQ context: they only copy into a static ring
// (no malloc/printf). The Rust transport (link.rs) chunks/reassembles
// over 200-byte MP frames.
#define MP_SLOTS 16
#define MP_SLOT_SIZE 256
static volatile u8 mp_rx_buf[MP_SLOTS][MP_SLOT_SIZE];
static volatile u16 mp_rx_len[MP_SLOTS];
static volatile int mp_rx_head = 0;
static volatile int mp_rx_tail = 0;
static volatile int mp_peer_aid = -1;
static int mp_inited = 0;
static int mp_is_host = 0;

static void mp_rx_push(int base, int len) {
    int h = mp_rx_head;
    int next = (h + 1) % MP_SLOTS;
    if (next == mp_rx_tail) return; // ring full: drop (lockstep resends)
    if (len > MP_SLOT_SIZE) len = MP_SLOT_SIZE;
    if (len < 0) len = 0;
    Wifi_RxRawReadPacket(base, len, (void *)mp_rx_buf[h]);
    mp_rx_len[h] = (u16)len;
    mp_rx_head = next;
}

static void mp_from_host_handler(Wifi_MPPacketType type, int base, int len) {
    if (type == WIFI_MPTYPE_DATA) mp_rx_push(base, len);
}

static void mp_from_client_handler(Wifi_MPPacketType type, int aid, int base, int len) {
    if (type == WIFI_MPTYPE_DATA) {
        mp_peer_aid = aid;
        mp_rx_push(base, len);
    }
}

int nds_mp_init(void) {
    if (!mp_inited) {
        mp_inited = Wifi_InitDefault(WIFI_LOCAL_ONLY) ? 1 : 0;
    }
    return mp_inited;
}

void nds_mp_stop(void) {
    Wifi_IdleMode();
    mp_peer_aid = -1;
    mp_is_host = 0;
    mp_rx_head = 0;
    mp_rx_tail = 0;
}

int nds_mp_host_start(int max_clients, int host_pkt, int client_pkt) {
    if (!nds_mp_init()) return -1;
    mp_is_host = 1;
    if (Wifi_MultiplayerHostMode(max_clients, (size_t)host_pkt, (size_t)client_pkt) != 0)
        return -1;
    Wifi_MultiplayerFromClientSetPacketHandler(mp_from_client_handler);
    return 0;
}

int nds_mp_client_start(int client_pkt) {
    if (!nds_mp_init()) return -1;
    mp_is_host = 0;
    if (Wifi_MultiplayerClientMode((size_t)client_pkt) != 0) return -1;
    Wifi_MultiplayerFromHostSetPacketHandler(mp_from_host_handler);
    return 0;
}

int nds_mp_ready(void) {
    return Wifi_LibraryModeReady() ? 1 : 0;
}

int nds_mp_beacon(void) {
    Wifi_SetChannel(6);
    Wifi_MultiplayerAllowNewClients(1);
    return Wifi_BeaconStart("RABUKA", 0x00405242u);
}

int nds_mp_num_clients(void) {
    return Wifi_MultiplayerGetNumClients();
}

void nds_mp_allow_clients(int allow) {
    Wifi_MultiplayerAllowNewClients(allow != 0);
}

void nds_mp_scan_start(void) {
    Wifi_ScanMode();
}

int nds_mp_scan_count(void) {
    return Wifi_GetNumAP();
}

// Copy scan entry i: ssid (NUL-terminated, truncated to buf_len-1),
// plus the Nintendo beacon fields the client picker filters on.
int nds_mp_scan_info(int i, char *ssid, int ssid_len, unsigned *game_id, int *allows) {
    Wifi_AccessPoint ap;
    if (Wifi_GetAPData(i, &ap) < 0) return -1;
    int n = ap.ssid_len;
    if (n > ssid_len - 1) n = ssid_len - 1;
    if (n < 0) n = 0;
    memcpy(ssid, ap.ssid, (size_t)n);
    ssid[n] = '\0';
    *game_id = (unsigned)ap.nintendo.game_id;
    *allows = ap.nintendo.allows_connections ? 1 : 0;
    return 0;
}

int nds_mp_connect(int i) {
    Wifi_AccessPoint ap;
    if (Wifi_GetAPData(i, &ap) < 0) return -1;
    Wifi_ConnectOpenAP(&ap);
    return 0;
}

// 1 = associated, -1 = cannot connect, 0 = pending.
int nds_mp_assoc(void) {
    int s = (int)Wifi_AssocStatus();
    if (s == (int)ASSOCSTATUS_ASSOCIATED) return 1;
    if (s == (int)ASSOCSTATUS_CANNOTCONNECT) return -1;
    return 0;
}

int nds_mp_peer_aid(void) {
    return mp_peer_aid;
}

int nds_mp_send(const u8 *data, int len) {
    if (mp_is_host) {
        int aid = mp_peer_aid;
        if (aid < 0) {
            Wifi_ConnectedClient clients[1];
            if (Wifi_MultiplayerGetClients(1, clients) > 0)
                aid = clients[0].association_id;
        }
        if (aid < 0) return -1;
        return Wifi_MultiplayerHostToClientDataTxFrame(aid, data, (size_t)len);
    }
    return Wifi_MultiplayerClientToHostDataTxFrame(data, (size_t)len);
}

// Pop one received MP frame; returns byte count or -1 when empty.
int nds_mp_recv(u8 *buf, int buf_len) {
    int t = mp_rx_tail;
    if (t == mp_rx_head) return -1;
    int len = mp_rx_len[t];
    if (len > buf_len) len = buf_len;
    memcpy(buf, (void *)mp_rx_buf[t], (size_t)len);
    mp_rx_tail = (t + 1) % MP_SLOTS;
    return len;
}

int nds_touch_down(void) {
    touchPosition p;
    touchRead(&p);
    return (p.px | p.py) != 0;
}

int nds_touch_xy(int* x, int* y) {
    touchPosition p;
    touchRead(&p);
    *x = p.px;
    *y = p.py;
    return (p.px | p.py) != 0;
}

void nds_wait_vblank(void) {
    swiWaitForVBlank();
}

void nds_scan_keys(void) {
    scanKeys();
}

int nds_keys_held(void) {
    return keysHeld();
}

// The DS ARM9 (arm946e-s) has no exclusive-access atomics; LLVM emits calls to
// these GCC __sync_* builtins. Single-core: plain non-atomic implementations are
// correct here.
unsigned int __sync_fetch_and_add_4(volatile void* ptr, unsigned int val) {
    unsigned int* p = (unsigned int*)ptr;
    unsigned int tmp = *p;
    *p = tmp + val;
    return tmp;
}
unsigned int __sync_fetch_and_sub_4(volatile void* ptr, unsigned int val) {
    unsigned int* p = (unsigned int*)ptr;
    unsigned int tmp = *p;
    *p = tmp - val;
    return tmp;
}
unsigned int __sync_val_compare_and_swap_4(volatile void* ptr, unsigned int expected, unsigned int desired) {
    unsigned int* p = (unsigned int*)ptr;
    unsigned int cur = *p;
    if (cur == expected) {
        *p = desired;
    }
    return cur;
}
unsigned int __sync_lock_test_and_set_4(volatile void* ptr, unsigned int val) {
    unsigned int* p = (unsigned int*)ptr;
    unsigned int tmp = *p;
    *p = val;
    return tmp;
}
// Byte/halfword variants: LLVM emits these for AtomicBool/Atomic<u8> paths
// (e.g. OnceLock inside bytecode decompression). Same single-core logic.
unsigned char __sync_lock_test_and_set_1(volatile void* ptr, unsigned char val) {
    unsigned char* p = (unsigned char*)ptr;
    unsigned char tmp = *p;
    *p = val;
    return tmp;
}
unsigned short __sync_lock_test_and_set_2(volatile void* ptr, unsigned short val) {
    unsigned short* p = (unsigned short*)ptr;
    unsigned short tmp = *p;
    *p = val;
    return tmp;
}
unsigned char __sync_val_compare_and_swap_1(volatile void* ptr, unsigned char expected, unsigned char desired) {
    unsigned char* p = (unsigned char*)ptr;
    unsigned char cur = *p;
    if (cur == expected) {
        *p = desired;
    }
    return cur;
}
unsigned short __sync_val_compare_and_swap_2(volatile void* ptr, unsigned short expected, unsigned short desired) {
    unsigned short* p = (unsigned short*)ptr;
    unsigned short cur = *p;
    if (cur == expected) {
        *p = desired;
    }
    return cur;
}
unsigned char __sync_fetch_and_add_1(volatile void* ptr, unsigned char val) {
    unsigned char* p = (unsigned char*)ptr;
    unsigned char tmp = *p;
    *p = tmp + val;
    return tmp;
}
unsigned short __sync_fetch_and_add_2(volatile void* ptr, unsigned short val) {
    unsigned short* p = (unsigned short*)ptr;
    unsigned short tmp = *p;
    *p = tmp + val;
    return tmp;
}
unsigned char __sync_fetch_and_sub_1(volatile void* ptr, unsigned char val) {
    unsigned char* p = (unsigned char*)ptr;
    unsigned char tmp = *p;
    *p = tmp - val;
    return tmp;
}
unsigned short __sync_fetch_and_sub_2(volatile void* ptr, unsigned short val) {
    unsigned short* p = (unsigned short*)ptr;
    unsigned short tmp = *p;
    *p = tmp - val;
    return tmp;
}
void __sync_synchronize(void) {}

// The DS has no real wall clock. picolibc's time() calls gettimeofday(); stub it.
int gettimeofday(struct timeval* tv, void* tz) {
    (void)tz;
    if (tv) {
        tv->tv_sec = 0;
        tv->tv_usec = 0;
    }
    return 0;
}
