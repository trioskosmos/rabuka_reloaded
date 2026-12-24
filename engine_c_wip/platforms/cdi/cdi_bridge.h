/* ============================================================================
 * cdi_bridge.h -- Shared ABI contract between the Microware xcc bridge
 *                 (cdi_bridge.c, official CD-i libraries) and the GNU/newlib
 *                 engine (cdi_app_main.c, m68k-os9-gcc).
 *
 * Both sides are compiled for m68k with -mpcrel -ma6rel and linked into ONE
 * OS-9 module by GNU ld + elf2mod. Zero-argument function calls and global
 * arrays have identical calling conventions under Microware's -mos9call ABI
 * and newlib's standard stack ABI, so no assembly trampolines are needed.
 * ==========================================================================*/
#ifndef CDI_BRIDGE_H
#define CDI_BRIDGE_H

/* Shared parameter/result slots. Indices documented per function below. */
extern unsigned long cdi_b_in[16];
extern unsigned long cdi_b_out[16];

/* Video: cdi_b_in[0] = already-opened video fd ("/vid").
   Returns 0 on success, negative error step on failure.
   Outputs:
     cdi_b_out[0] = Plane A framebuffer base pointer (unsigned long)
     cdi_b_out[1] = pixelStart byte offset for first visible line
     cdi_b_out[2] = lineSkip
     cdi_b_out[3] = lctA id */
int cdi_b_video_init(void);

/* Palette: cdi_b_in[2] = CLUT index (0..255), cdi_b_in[3..5] = r, g, b (0..255). */
void cdi_b_set_pal(void);

/* Pointer/controller: cdi_b_in[1] = already-opened ptr fd ("/ptr").
   Outputs:
     cdi_b_out[4] = raw button bitmask from pt_coord
     cdi_b_out[5] = raw x coordinate (0..1023 space)
     cdi_b_out[6] = raw y coordinate (0..1023 space)
   cdi_b_ptr_center() re-centres pointer position to (256, 256) via pt_pos. */
void cdi_b_poll_ptr(void);
void cdi_b_ptr_center(void);

/* Colored memory request from OS-9:
   cdi_b_in[6] = byte count (or 0xFFFFFFFFUL for largest free block)
   cdi_b_in[7] = memory type (1 = SYSRAM, 0x80 = VIDEO1)
   Returns pointer as unsigned long (0 on failure). */
unsigned long cdi_b_srqcmem(void);

/* VBLANK wait via Microware event library (_ev_link("line_event"), _ev_wait).
   Returns 1 if the event link is active (and waited), 0 if unavailable. */
int cdi_b_wait_vbl(void);

#endif /* CDI_BRIDGE_H */
