/*
** Subsetted UTF-8 text renderer for the Sega Saturn VDP2 (NBG0).
**
** Jo Engine's built-in jo_printf() font only covers ASCII and halfwidth
** katakana (0xA1..0xDF); Japanese card names and ability text (kanji,
** fullwidth kana) came out as '?'. This module renders the same subsetted
** glyph set as the 3DS (platforms/3ds/scripts/build_font.py) and GBA
** (tools/bake_font_tiles.py) ports, from the shared whitelist
** tools/font/used_chars.py, baked into cd/FONT.BIN by build_saturn_font.py.
**
** VDP2 layout (bank B0 / bank B1):
**   - NBG0 cell patterns: VRAM 0x40000 (bank B0, 4096 x 8x8 4bpp cells,
**     128 KB). PNCN0 is set to 0xC008 = 1WORD | 12BIT | supplementary 2
**     (cell base 0x40000 >> 17 = 2), so 12-bit character numbers 0..4095
**     index our cells directly.
**   - NBG0 map: VRAM 0x76000 (bank B1; 64x64 cells, 1 word/cell,
**     palette<<12 | char). The visible 320x224 screen is the top-left 40x28
**     cells.
**   - VRAM cycle patterns: Jo Engine configures NBG0's character reads in
**     bank B1 (where its own 0x60000 printf font lives) and leaves bank B0
**     entirely NONE/CPU (CYCB0L=0xFFFF). With our cells in B0 the VDP2 would
**     never fetch a single glyph, giving a black screen. We split the NBG0
**     accesses the same way jo_vdp2_update_cycle_patterns() does for a map in
**     B1 and cells in B0: CYCB0L=0x4444 (B0 T0-T3 = NBG0 character reads) and
**     CYCB1L=0x0FFF (B1 T0 = NBG0 pattern-name read, T1-T3 = NONE).
**   - Palette 0..7 color 1 is the printf glyph color (white), color 0 is
**     transparent; our cell nibbles are 0 or 1, matching Jo Engine's own
**     printf font. Other palettes give red/green/etc. for highlighting.
**
** Each glyph is 1x1 cells for ASCII (8x8) or 2x2 cells for everything else
** (16x16), so a 40-column line holds 20 fullwidth Japanese characters.
*/

#include <jo/jo.h>
#include <stddef.h>
#include <string.h>

#include "saturn_font.h"
#include "saturn_font_gen.h"

#define SAT_MAP_OFFSET  (0x76000)
#define SAT_CELL_BASE   (0x40000)
#define SAT_PNCN0_VALUE (0xC008) /* 1WORD | 12BIT | (0x40000>>17)<<2 */
#define SAT_MAP_COLS    64
#define SAT_MAP_ROWS    64
#define SAT_MAP_CELLS   (SAT_MAP_COLS * SAT_MAP_ROWS)
#define SAT_COLS        40
#define SAT_ROWS        28

static volatile unsigned short *s_map =
    (volatile unsigned short *)(JO_VDP2_VRAM + SAT_MAP_OFFSET);
static volatile unsigned int *s_cells =
    (volatile unsigned int *)(JO_VDP2_VRAM + SAT_CELL_BASE);

/* Shadow of the cells we write, so redrawing a changed line only touches the
   map words that actually differ (VDP2 map writes during VBLANK are cheap but
   not free). */
static unsigned short s_shadow[SAT_MAP_CELLS];

static int s_space_cell = 0;
static int s_question_cell = 0;

/* Binary search the sorted generated glyph table. */
static const SatGlyph *find_glyph(unsigned int cp)
{
    int lo = 0;
    int hi = (int)(sizeof(sat_font_glyphs) / sizeof(sat_font_glyphs[0])) - 1;

    while (lo <= hi)
    {
        int mid = (lo + hi) >> 1;
        unsigned int c = sat_font_glyphs[mid].cp;
        if (c == cp)
            return &sat_font_glyphs[mid];
        if (c < cp)
            lo = mid + 1;
        else
            hi = mid - 1;
    }
    return 0;
}

static void map_set(int x, int y, unsigned short value)
{
    int off;

    if (x < 0 || x >= SAT_MAP_COLS || y < 0 || y >= SAT_MAP_ROWS)
        return;
    off = x + SAT_MAP_COLS * y;
    if (s_shadow[off] == value)
        return;
    s_shadow[off] = value;
    s_map[off] = value;
}

void sat_font_clear(void)
{
    int y, x;
    unsigned short blank = (unsigned short)s_space_cell;

    for (y = 0; y < SAT_ROWS; ++y)
        for (x = 0; x < SAT_COLS; ++x)
            map_set(x, y, blank);
}

int sat_font_load(void)
{
    int len = 0;
    unsigned char *data;
    const unsigned int *src;
    unsigned int i;
    const SatGlyph *g;

    data = (unsigned char *)jo_fs_read_file("FONT.BIN", &len);
    if (data == JO_NULL || len < SAT_FONT_DATA_SIZE)
    {
        if (data != JO_NULL)
            jo_free(data);
        return 0;
    }

    /* Upload 4bpp cell patterns into VRAM bank B0 (130 KB). VRAM is
       memory-mapped; writing 32-bit words matches Jo Engine's own font
       loader (jo_vdp2_write_printf_font). */
    src = (const unsigned int *)(const void *)data;
    for (i = 0; i < (unsigned int)(SAT_FONT_DATA_SIZE / 4); ++i)
        s_cells[i] = src[i];
    jo_free(data);

    /* Jo Engine's jo_init_nbg0_printf() configured NBG0 for its own printf
       font at 0x60000 (bank B1): PNCN0=0xC00C, CYCB1L=0x0444 (pattern-name
       read + character reads in B1), CYCB0L=0xFFFF (B0 unused). All of those
       live in __jo_vdp2_shadow and are dirty at init; the first VBLANK's
       jo_vdp2_commit() writes them to hardware. Run one frame first so the
       init shadow and printf palette colors are committed, then override the
       hardware registers directly for our bank-B0 cell layout:
         PNCN0  = 0xC008  -> 12-bit character numbers index cells at 0x40000
         CYCB0L = 0x4444  -> B0 T0-T3 = NBG0 character pattern reads
         CYCB1L = 0x0FFF  -> B1 T0    = NBG0 pattern-name read, T1-T3 = NONE
       (exactly the split jo_vdp2_update_cycle_patterns() computes for a map
       in B1 and cells in B0). Our code never calls any screen-setup function
       afterward, so the dirty bits stay clear and these values stick. */
    jo_core_run_frame();
    JO_VDP2_PNCN0 = SAT_PNCN0_VALUE;
    JO_VDP2_CYCB0L = 0x4444;
    JO_VDP2_CYCB1L = 0x0FFF;

    g = find_glyph(' ');
    s_space_cell = g ? g->cell : 0;
    g = find_glyph('?');
    s_question_cell = g ? g->cell : 0;

    memset(s_shadow, 0xFF, sizeof(s_shadow));
    {
        int y, x;
        unsigned short blank = (unsigned short)s_space_cell;
        for (y = 0; y < SAT_MAP_ROWS; ++y)
            for (x = 0; x < SAT_MAP_COLS; ++x)
                map_set(x, y, blank);
    }
    return 1;
}

/* Decode one UTF-8 codepoint; returns bytes consumed (0 on invalid byte). */
static int utf8_next(const unsigned char *p, unsigned int *cp)
{
    unsigned char b = p[0];

    if (b < 0x80) { *cp = b; return 1; }
    if ((b & 0xE0) == 0xC0 && (p[1] & 0xC0) == 0x80)
    {
        *cp = ((unsigned int)(b & 0x1F) << 6) | (p[1] & 0x3F);
        return 2;
    }
    if ((b & 0xF0) == 0xE0 && (p[1] & 0xC0) == 0x80 && (p[2] & 0xC0) == 0x80)
    {
        *cp = ((unsigned int)(b & 0x0F) << 12) |
              ((unsigned int)(p[1] & 0x3F) << 6) | (p[2] & 0x3F);
        return 3;
    }
    if ((b & 0xF8) == 0xF0 && (p[1] & 0xC0) == 0x80 &&
        (p[2] & 0xC0) == 0x80 && (p[3] & 0xC0) == 0x80)
    {
        *cp = ((unsigned int)(b & 0x07) << 18) |
              ((unsigned int)(p[1] & 0x3F) << 12) |
              ((unsigned int)(p[2] & 0x3F) << 6) | (p[3] & 0x3F);
        return 4;
    }
    return 0;
}

static const SatGlyph *glyph_for(unsigned int cp)
{
    const SatGlyph *g = find_glyph(cp);
    return g ? g : find_glyph('?');
}

int sat_font_width(const char *utf8)
{
    const unsigned char *p = (const unsigned char *)utf8;
    int w = 0;

    if (!p)
        return 0;
    while (*p && w < SAT_COLS)
    {
        unsigned int cp;
        int n = utf8_next(p, &cp);
        const SatGlyph *g;
        if (n <= 0) { p++; continue; }
        g = glyph_for(cp);
        w += g ? g->cols : 1;
        if (w > SAT_COLS)
            w = SAT_COLS;
        p += n;
    }
    return w;
}

/* Render one UTF-8 line into a band starting at cell_row. The band occupies
   `rows` cell rows (1 = 8 px for ASCII-only, 2 = 16 px for mixed Japanese).
   In a two-row band, ASCII uses the 8x16 halfwidth glyphs so English and
   Japanese share the same 16 px height and baseline. A one-row band never
   writes past cell_row, so it cannot clobber the row beneath it. */
void sat_font_row(int cell_row, const char *utf8, int palette, int rows)
{
    const unsigned char *p = (const unsigned char *)utf8;
    unsigned short pal = (unsigned short)((palette & 7) << 12);
    int band_rows = (rows >= 2) ? 2 : 1;
    int x = 1; /* 8 px left safe margin so glyphs never clip on NTSC edges */
    int x_max = SAT_COLS - 1; /* 8 px right safe margin */
    int r;

    if (cell_row < 0 || cell_row >= SAT_MAP_ROWS)
        return;
    for (r = 0; r < band_rows; ++r)
    {
        int cx;
        for (cx = 0; cx < SAT_COLS; ++cx)
            map_set(cx, cell_row + r, (unsigned short)(pal | s_space_cell));
    }
    if (!p)
        return;

    while (*p && x < x_max)
    {
        unsigned int cp;
        int n = utf8_next(p, &cp);
        const SatGlyph *g;
        int ty, tx;

        if (n <= 0) { p++; continue; }

        /* 8x16 halfwidth ASCII inside 2-row bands */
        if (band_rows >= 2 && cp >= 0x20 && cp < 0x7F &&
            sat_font_ascii16[cp - 0x20] != 0xFFFF)
        {
            unsigned short cell = sat_font_ascii16[cp - 0x20];
            map_set(x, cell_row,     (unsigned short)(pal | cell));
            map_set(x, cell_row + 1, (unsigned short)(pal | (cell + 1)));
            x += 1;
            p += n;
            continue;
        }

        g = glyph_for(cp);
        if (!g) { p += n; continue; }
        if (x + g->cols > x_max)
            break;

        {
            int draw_rows = g->rows <= band_rows ? g->rows : band_rows;
            int y_base = (band_rows >= 2 && g->rows == 1) ? cell_row + 1 : cell_row;
            for (ty = 0; ty < draw_rows; ++ty)
                for (tx = 0; tx < g->cols; ++tx)
                    map_set(x + tx, y_base + ty,
                            (unsigned short)(pal | (g->cell + ty * g->cols + tx)));
        }
        x += g->cols;
        p += n;
    }
}
