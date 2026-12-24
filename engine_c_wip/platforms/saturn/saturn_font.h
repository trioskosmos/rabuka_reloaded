#ifndef SATURN_FONT_H
#define SATURN_FONT_H

/* Subsetted UTF-8 font on the VDP2 NBG0 text plane.
 * ASCII glyphs are 8x8 (1 cell row); everything else is 16x16 (2x2 cells).
 * Call sat_font_load() once after jo_core_init(), then sat_font_row() for
 * each line. cell_row counts 8-pixel cell rows (0..27 on a 320x224 screen). */

int  sat_font_load(void);
void sat_font_clear(void);
void sat_font_row(int cell_row, const char *utf8, int palette, int rows);
int  sat_font_width(const char *utf8);

#endif
