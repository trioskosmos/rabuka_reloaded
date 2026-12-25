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
uint32_t SYS_getStackPointer(void);

/* Stack/heap guard shared by staged memory.c and genesis_main.c.
   Boot SP = 0xE1000000 - 0x200 = 0xE0FFFE00. We lower SGDK's heapEnd
   (MEMORY_HIGH) by GUARD_SIZE below the stack ceiling and fill that band with
   a canary word; a stack frame crossing into it corrupts the canary before it
   can scribble the highest live heap blocks. */
#define RB_GEN_TOP        0xE1000000u
#define RB_GEN_STACK_SIZE 0x1E00u
#define RB_GEN_GUARD_SIZE 0x0200u
#define RB_GEN_STACK_CEIL (RB_GEN_TOP - RB_GEN_STACK_SIZE)
#define RB_GEN_HEAP_TOP   (RB_GEN_STACK_CEIL - RB_GEN_GUARD_SIZE)
#define RB_GEN_CANARY     0xAA55AA55u

void rb_stack_canary_init(void);
int  rb_stack_canary_check(uint32_t sp, uint16_t free_bytes,
                           uint32_t *out_min_sp, uint16_t *out_min_free,
                           uint32_t *out_hits);

#endif
