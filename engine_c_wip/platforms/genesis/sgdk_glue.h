/* engine_c/platforms/genesis/sgdk_glue.h -- minimal declarations of the SGDK
   runtime functions used by the Genesis driver. Avoids including <genesis.h>
   in engine sources (its MEM_alloc macro / strchr prototype clash with the
   standard newlib headers the engine expects). Values match SGDK's inc/*.h. */
#ifndef RABUKA_GENESIS_SGDK_GLUE_H
#define RABUKA_GENESIS_SGDK_GLUE_H
#include <stdint.h>

#define PAL0 0
#define PAL1 1
#define JOY_1 0x0000

#define BUTTON_UP    0x0001
#define BUTTON_DOWN  0x0002
#define BUTTON_LEFT  0x0004
#define BUTTON_RIGHT 0x0008
#define BUTTON_B     0x0010
#define BUTTON_C     0x0020
#define BUTTON_A     0x0040
#define BUTTON_START 0x0080

void    JOY_init(void);
uint16_t JOY_readJoypad(uint16_t joy);
void    VDP_clearTextArea(uint16_t x, uint16_t y, uint16_t w, uint16_t h);
void    VDP_setTextPalette(uint16_t pal);
void    VDP_drawText(const char *str, uint16_t x, uint16_t y);
uint32_t getTick(void);
int     SYS_doVBlankProcess(void);
void    SRAM_enable(void);
void    SRAM_writeByte(uint32_t offset, uint8_t val);
void   *MEM_alloc(uint16_t size);
void    MEM_free(void *ptr);
uint16_t MEM_getFree(void);

#endif
