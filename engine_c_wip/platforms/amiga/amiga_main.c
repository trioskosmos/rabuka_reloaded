/* ============================================================================
 * amiga_main.c -- Commodore Amiga 500 (OCS/ECS, Kickstart 1.3 / AROS) frontend
 *                 over the shared console shell (include/console_shell.h).
 *
 * Video:  640x256 Hires, 2 bitplanes (4 colors, 40 KB Chip RAM) via Intuition
 *         OpenScreen, giving crisp 80x32 8x8 ASCII text plotted directly into
 *         the 2 bitplanes with dirty-row diffing.
 * Input:  Amiga Port 2 Joystick (JOY1DAT + CIA-A fire) + Keyboard (IDCMP
 *         RAWKEY on a borderless backdrop window: arrows, Enter/Space, Esc).
 * Data:   Streams cards.bin / abilities_strings.bin / bytecode.bin / gen_data.bin
 *         from current dir (DH0:) via dos.library using rb_load_cdi("").
 * Trace:  WinUAE KPrintF (0xf0ff60) for headless verification.
 * ==========================================================================*/
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#include <exec/types.h>
#include <exec/execbase.h>
#include <exec/memory.h>
#include <dos/dos.h>
#include <graphics/gfxbase.h>
#include <graphics/view.h>
#include <intuition/intuition.h>
#include <intuition/screens.h>
#include <hardware/custom.h>
#include <proto/exec.h>
#include <proto/dos.h>
#include <proto/graphics.h>
#include <proto/intuition.h>

#include "rabuka.h"
#include "match_runner.h"
#include "console_shell.h"
#include "cdi_font8x8.h"
#include "saturn_decks.h"

/* Globals expected by AmigaOS inline protos & gcc8 startup. */
struct ExecBase      *SysBase       = NULL;
struct DosLibrary    *DOSBase       = NULL;
struct GfxBase       *GfxBase       = NULL;
struct IntuitionBase *IntuitionBase = NULL;

/* ── WinUAE debug trace (0xf0ff60 UaeDbgLog) ─────────────────────────────── */
static void amiga_log(const char *msg)
{
    if (!msg) return;
    long (*uae_log)(long mode, const char *s) = (long (*)(long, const char *))0xf0ff60;
    UWORD op = *((volatile UWORD *)uae_log);
    if (op == 0x4eb9 || op == 0xa00e) {
        uae_log(86, msg);
    }
}

/* ── Static engine state (.bss, never on the stack) ──────────────────────── */
static GameState     g;
static RbMatchOption opts[RB_MATCH_MAX_OPTIONS];

/* ── 640x256 Hires 2-bitplane text grid (80 cols x 32 rows, 40 KB Chip) ──── */
#define AMIGA_COLS   80
#define AMIGA_ROWS   32
#define AMIGA_BPR    80  /* 640 pixels / 8 bits = 80 bytes per row */

static struct Screen *s_scr = NULL;
static struct Window *s_win = NULL;
static UBYTE *s_p0 = NULL;
static UBYTE *s_p1 = NULL;

/* 4-color palette: 0=dark navy, 1=white, 2=yellow highlight, 3=cyan accent */
#define COL_TEXT    1
#define COL_HILITE  2
#define COL_ACCENT  3

static char          s_cur_text[AMIGA_ROWS][AMIGA_COLS + 1];
static unsigned char s_cur_col[AMIGA_ROWS];
static unsigned char s_cur_len[AMIGA_ROWS];
static char          s_next_text[AMIGA_ROWS][AMIGA_COLS + 1];
static unsigned char s_next_col[AMIGA_ROWS];
static unsigned char s_next_len[AMIGA_ROWS];
static unsigned char s_dirty_any = 0;

static uint32_t s_frame_ms = 0;
static uint32_t s_key_held = 0;

static void grid_reset(void)
{
    for (int r = 0; r < AMIGA_ROWS; r++) {
        s_cur_text[r][0]  = 0; s_cur_col[r]  = 0xFF; s_cur_len[r]  = 0;
        s_next_text[r][0] = 0; s_next_col[r] = 0xFF; s_next_len[r] = 0;
    }
    s_dirty_any = 0;
}

static void putc_cell(int cx, int cy, unsigned char c, unsigned char col)
{
    if (!s_p0 || !s_p1 || cx < 0 || cx >= AMIGA_COLS || cy < 0 || cy >= AMIGA_ROWS)
        return;
    if (c < 32 || c > 127) c = '?';
    const unsigned char *glyph = cdi_font8x8[c - 32];
    int off = (cy * 8) * AMIGA_BPR + cx;
    unsigned char m0 = (col & 1u) ? 0xFFu : 0x00u;
    unsigned char m1 = (col & 2u) ? 0xFFu : 0x00u;
    for (int y = 0; y < 8; y++) {
        /* cdi_font8x8 is LSB-left; Amiga bitplanes are MSB-left -> reverse bits */
        unsigned char b = glyph[y];
        unsigned char r = 0;
        if (b & 0x01) r |= 0x80;
        if (b & 0x02) r |= 0x40;
        if (b & 0x04) r |= 0x20;
        if (b & 0x08) r |= 0x10;
        if (b & 0x10) r |= 0x08;
        if (b & 0x20) r |= 0x04;
        if (b & 0x40) r |= 0x02;
        if (b & 0x80) r |= 0x01;
        s_p0[off] = (UBYTE)(r & m0);
        s_p1[off] = (UBYTE)(r & m1);
        off += AMIGA_BPR;
    }
}

static void blank_cells(int cx0, int cx1, int cy)
{
    if (!s_p0 || !s_p1 || cx0 >= cx1 || cy < 0 || cy >= AMIGA_ROWS) return;
    int base = (cy * 8) * AMIGA_BPR + cx0;
    int cnt = cx1 - cx0;
    for (int y = 0; y < 8; y++) {
        memset(s_p0 + base, 0, (size_t)cnt);
        memset(s_p1 + base, 0, (size_t)cnt);
        base += AMIGA_BPR;
    }
}

static void flush_display(void)
{
    if (!s_dirty_any) return;
    s_dirty_any = 0;
    for (int r = 0; r < AMIGA_ROWS; r++) {
        int nl = s_next_len[r];
        int ol = s_cur_len[r];
        unsigned char nc = s_next_col[r];
        unsigned char oc = s_cur_col[r];
        if (nl == ol && nc == oc && (nl == 0 || memcmp(s_next_text[r], s_cur_text[r], (size_t)nl) == 0))
            continue;
        for (int i = 0; i < nl; i++) {
            if (i >= ol || nc != oc || s_next_text[r][i] != s_cur_text[r][i])
                putc_cell(i, r, (unsigned char)s_next_text[r][i], nc);
        }
        if (ol > nl) blank_cells(nl, ol, r);
        if (nl > 0) memcpy(s_cur_text[r], s_next_text[r], (size_t)nl);
        s_cur_text[r][nl] = '\0';
        s_cur_col[r] = nc;
        s_cur_len[r] = (unsigned char)nl;
    }
}

static void draw_row(int row, const char *s, unsigned char col)
{
    if (row < 0 || row >= AMIGA_ROWS) return;
    int len = 0;
    if (s) {
        while (s[len] && len < AMIGA_COLS) {
            unsigned char c = (unsigned char)s[len];
            s_next_text[row][len] = (c >= 32 && c <= 126) ? (char)c : '?';
            len++;
        }
    }
    s_next_text[row][len] = '\0';
    s_next_col[row] = col;
    s_next_len[row] = (unsigned char)len;
    s_dirty_any = 1;
}

/* ── Console shell callbacks ─────────────────────────────────────────────── */
static const signed char k_band_row[RB_BAND_COUNT] = {
    1,  /* HEADER */
    3,  /* P1 */
    4,  /* P1_STAGE */
    6,  /* P2 */
    7,  /* P2_STAGE */
    8,  /* SEP1 */
    9,  /* LOG0 */
    10, /* LOG1 */
    11, /* LOG2 */
    12, /* LOG3 */
    13, /* LOG4 */
    14, /* SEP2 */
    15, /* PROMPT */
    17, /* OPT0 */
    18, /* OPT1 */
    19, /* OPT2 */
    20, /* OPT3 */
    21, /* OPT4 */
    22, /* OPT5 */
    24, /* PAGE */
    26, /* MSG */
    29  /* FOOT */
};

static void am_clear(void *ctx)
{
    (void)ctx;
    for (int r = 0; r < AMIGA_ROWS; r++) {
        s_next_text[r][0] = '\0';
        s_next_len[r] = 0;
        s_next_col[r] = 0;
    }
    s_dirty_any = 1;
}

static void am_draw_band(void *ctx, RbConsoleBand band, const char *text, int highlight)
{
    (void)ctx;
    if ((int)band < 0 || (int)band >= RB_BAND_COUNT) return;
    unsigned char col = highlight ? COL_HILITE
                      : (band == RB_BAND_HEADER || band == RB_BAND_PROMPT) ? COL_ACCENT
                      : COL_TEXT;
    draw_row(k_band_row[band], text, col);
}

static void am_draw_menu_row(void *ctx, int row_idx, const char *text, int highlight)
{
    (void)ctx;
    draw_row(3 + row_idx, text, highlight ? COL_HILITE : COL_TEXT);
}

static int am_build_deck(void *ctx, int deck_idx, uint32_t *out, int max)
{
    (void)ctx;
    if (deck_idx < 0 || deck_idx >= SAT_NUM_DECKS) return 0;
    int n = k_sat_deck_sizes[deck_idx];
    if (n > max) n = max;
    const uint16_t *src = k_sat_deck_ids[deck_idx];
    for (int i = 0; i < n; i++) out[i] = (uint32_t)src[i];
    return n;
}

static void drain_idcmp_keys(void)
{
    if (!s_win || !s_win->UserPort) return;
    struct IntuiMessage *im;
    while ((im = (struct IntuiMessage *)GetMsg(s_win->UserPort)) != NULL) {
        if (im->Class == IDCMP_RAWKEY) {
            UWORD code = im->Code;
            int up = (code & 0x80u) != 0;
            UWORD key = code & 0x7Fu;
            uint32_t bit = 0;
            if      (key == 0x4Cu || key == 0x11u) bit = RB_BTN_UP;    /* Up / W */
            else if (key == 0x4Du || key == 0x21u) bit = RB_BTN_DOWN;  /* Down / S */
            else if (key == 0x4Fu || key == 0x20u) bit = RB_BTN_LEFT;  /* Left / A */
            else if (key == 0x4Eu || key == 0x22u) bit = RB_BTN_RIGHT; /* Right / D */
            else if (key == 0x44u || key == 0x40u) bit = RB_BTN_A | RB_BTN_ANY; /* Return / Space */
            else if (key == 0x45u || key == 0x41u) bit = RB_BTN_B;     /* Esc / Backspace */
            else if (key == 0x50u)                 bit = RB_BTN_START; /* F1 */
            if (bit) {
                if (up) s_key_held &= ~bit;
                else    s_key_held |=  bit;
            }
        }
        ReplyMsg((struct Message *)im);
    }
}

static uint32_t am_poll_held(void *ctx)
{
    (void)ctx;
    drain_idcmp_keys();
    uint32_t m = s_key_held;
    /* Amiga Port 2 Joystick (JOY1DAT at 0xDFF00C + CIA-A fire bit 7 at 0xBFE001) */
    UWORD joy = *(volatile UWORD *)0xDFF00C;
    int r = (joy >> 1) & 1;
    int l = (joy >> 9) & 1;
    int d = ((joy >> 1) ^ joy) & 1;
    int u = ((joy >> 9) ^ (joy >> 8)) & 1;
    if (u) m |= RB_BTN_UP;
    if (d) m |= RB_BTN_DOWN;
    if (l) m |= RB_BTN_LEFT;
    if (r) m |= RB_BTN_RIGHT;
    if (!(*(volatile UBYTE *)0xBFE001 & 0x80u)) m |= RB_BTN_A | RB_BTN_ANY;
    return m;
}

static uint32_t am_now_ms(void *ctx)
{
    (void)ctx;
    return s_frame_ms;
}

static void am_yield_frame(void *ctx)
{
    (void)ctx;
    flush_display();
    WaitTOF();
    s_frame_ms += 20; /* 50 Hz PAL tick */
}

static void am_trace(void *ctx, const char *msg)
{
    (void)ctx;
    amiga_log(msg);
}

static int init_video(void)
{
    struct NewScreen ns;
    memset(&ns, 0, sizeof(ns));
    ns.LeftEdge     = 0;
    ns.TopEdge      = 0;
    ns.Width        = 640;
    ns.Height       = 256;
    ns.Depth        = 2; /* 4 colors = 40 KB Chip RAM */
    ns.DetailPen    = 1;
    ns.BlockPen     = 0;
    ns.ViewModes    = HIRES;
    ns.Type         = CUSTOMSCREEN | SCREENQUIET;

    s_scr = OpenScreen(&ns);
    if (!s_scr) return -1;

    SetRGB4(&s_scr->ViewPort, 0, 0x0, 0x1, 0x3); /* dark navy */
    SetRGB4(&s_scr->ViewPort, 1, 0xE, 0xE, 0xE); /* white */
    SetRGB4(&s_scr->ViewPort, 2, 0xF, 0xE, 0x2); /* yellow highlight */
    SetRGB4(&s_scr->ViewPort, 3, 0x4, 0xD, 0xE); /* cyan accent */

    s_p0 = (UBYTE *)s_scr->BitMap.Planes[0];
    s_p1 = (UBYTE *)s_scr->BitMap.Planes[1];
    memset(s_p0, 0, (size_t)(AMIGA_BPR * 256));
    memset(s_p1, 0, (size_t)(AMIGA_BPR * 256));

    struct NewWindow nw;
    memset(&nw, 0, sizeof(nw));
    nw.LeftEdge    = 0;
    nw.TopEdge     = 0;
    nw.Width       = 640;
    nw.Height      = 256;
    nw.DetailPen   = 1;
    nw.BlockPen    = 0;
    nw.IDCMPFlags  = IDCMP_RAWKEY;
    nw.Flags       = WFLG_BACKDROP | WFLG_BORDERLESS | WFLG_ACTIVATE | WFLG_RMBTRAP;
    nw.Screen      = s_scr;
    nw.Type        = CUSTOMSCREEN;

    s_win = OpenWindow(&nw);
    grid_reset();
    return 0;
}

/* Declared in src/core/data.c under CDI_DISC_DATA */
extern int rb_load_cdi(const char *dir);

int main(void)
{
    SysBase       = *(struct ExecBase **)4UL;
    DOSBase       = (struct DosLibrary *)OpenLibrary((CONST_STRPTR)"dos.library", 0);
    GfxBase       = (struct GfxBase *)OpenLibrary((CONST_STRPTR)"graphics.library", 0);
    IntuitionBase = (struct IntuitionBase *)OpenLibrary((CONST_STRPTR)"intuition.library", 0);

    amiga_log("RABUKA AMIGA boot\n");
    if (!DOSBase || !GfxBase || !IntuitionBase) {
        amiga_log("OpenLibrary failed\n");
        return 20;
    }

    if (init_video() != 0) {
        amiga_log("OpenScreen failed\n");
        return 20;
    }

    draw_row(1, "RABUKA RELOADED - AMIGA 500", COL_ACCENT);
    draw_row(3, "Loading card database from disk...", COL_TEXT);
    flush_display();

    int rc = rb_load_cdi("");
    if (rc != 0) {
        amiga_log("rb_load_cdi failed\n");
        draw_row(5, "DATA LOAD FAILED (cards.bin / abilities_strings.bin)", COL_HILITE);
        flush_display();
        for (;;) WaitTOF();
    }
    amiga_log("RABUKA AMIGA load ok\n");

    RbConsolePlatform plat;
    memset(&plat, 0, sizeof(plat));
    plat.title            = "RABUKA AMIGA 500";
    plat.cols             = AMIGA_COLS;
    plat.opt_rows         = RB_CONSOLE_MAX_OPT_ROWS;
    plat.log_rows         = RB_CONSOLE_MAX_LOG_ROWS;
    plat.use_ja_names     = 0;
    plat.enable_mode_menu = 1;
#ifdef AMIGA_AUTOPLAY
    plat.autoplay         = 1;
#else
    plat.autoplay         = 0;
#endif
    plat.ai_burst_steps   = 16;
    plat.clear_on_redraw  = 1;
    plat.num_decks        = SAT_NUM_DECKS;
    plat.first_soak_deck  = 0;
    plat.deck_names       = k_sat_deck_names;
    plat.deck_sizes       = k_sat_deck_sizes;
    plat.build_deck       = am_build_deck;
    plat.clear            = am_clear;
    plat.draw_band        = am_draw_band;
    plat.draw_menu_row    = am_draw_menu_row;
    plat.poll_held        = am_poll_held;
    plat.now_ms           = am_now_ms;
    plat.yield_frame      = am_yield_frame;
    plat.trace            = am_trace;

    rb_console_run(&plat, &g, opts);
    return 0;
}
