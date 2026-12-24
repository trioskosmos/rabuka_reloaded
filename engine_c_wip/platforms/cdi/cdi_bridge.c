/* ============================================================================
 * cdi_bridge.c -- Microware xcc bridge over the official CD-i C libraries.
 *
 * Compiled with m68k-os9-xcc so dc_*, pt_*, srqcmem and _ev_* use Microware's
 * headers and library objects. Talks to the newlib-built engine ONLY through
 * cdi_b_in[]/cdi_b_out[] and zero-arg functions (never calls Microware
 * open/malloc/stdio), avoiding symbol collisions and ABI mismatch.
 *
 * Video setup is a verbatim transcription of the documented, proven
 * cdi-debugcontrol/src/{video,graphics,main}.c call sequence.
 * ==========================================================================*/

#include <csd.h>
#include <sysio.h>
#include <ucm.h>
#include <memory.h>
#include <events.h>

unsigned long cdi_b_in[16];
unsigned long cdi_b_out[16];

static int s_vp = -1;
static int s_fctA, s_fctB, s_lctA, s_lctB;
static u_int s_fctBuffer[160];
static u_int s_pixelStart;
static u_int s_lineSkip;
static u_char *s_paCursor;
static u_char *s_pbBackground;

/* cdi-debugcontrol/src/main.c palette macros */
#define LCT_ROW_START 2
#define cl_row(i) ((((i) >> 2) << 1) + LCT_ROW_START)
#define cl_col(i) (((i) & 3) + 1)

static void setIcf(int a, int b)
{
    dc_wrli(s_vp, s_lctA, 0, 7, cp_icf(PA, a));
    dc_wrli(s_vp, s_lctB, 0, 7, cp_icf(PB, b));
}

/* cdi-debugcontrol/src/video.c:setupPlaneA() */
static void setupPlaneA(void)
{
    s_fctA = dc_crfct(s_vp, PA, 160, 0);
    s_lctA = dc_crlct(s_vp, PA, 280 * 2 + 2, 0);
    dc_nop(s_vp, s_lctA, 0, 0, 280 * 2 + 2, 8);
    dc_flnk(s_vp, s_fctA, s_lctA, 0);

    s_fctBuffer[0] = cp_icm(ICM_CLUT7, ICM_CLUT7, NM_1, EV_OFF, CS_A);
    s_fctBuffer[1] = cp_tci(MIX_OFF, TR_OFF, TR_OFF);
    s_fctBuffer[2] = cp_po(PR_AB);
    s_fctBuffer[3] = cp_bkcol(BK_BLACK, BK_LOW);
    s_fctBuffer[4] = cp_tcol(PA, 0, 0, 0);
    s_fctBuffer[5] = cp_mcol(PA, 0, 0, 0);
    s_fctBuffer[6] = cp_yuv(PA, 16, 128, 128);
    s_fctBuffer[7] = cp_phld(PA, PH_OFF, 1);
    s_fctBuffer[8] = cp_icf(PA, ICF_MIN);
    s_fctBuffer[9] = cp_matte(0, MO_END, MF_MF0, ICF_MAX, 0);
    s_fctBuffer[10] = cp_dprm(RMS_NORMAL, PRF_X2, BP_NORMAL);
    s_fctBuffer[11] = cp_cbnk(0);
    s_fctBuffer[12] = cp_clut(0,  11,  32,  72); /* 0: dark blue backdrop */
    s_fctBuffer[13] = cp_clut(1, 255, 255, 255); /* 1: white text */
    s_fctBuffer[14] = cp_clut(2, 255, 220,  60); /* 2: yellow highlight */
    s_fctBuffer[15] = cp_clut(3,  80, 220, 230); /* 3: cyan accent */
    s_fctBuffer[16] = cp_clut(4,  11,  94, 216); /* 4: blue */
    s_fctBuffer[17] = cp_clut(5,  90, 230, 110); /* 5: green */
    s_fctBuffer[18] = cp_clut(6, 180,  32,  42); /* 6: red */
    s_fctBuffer[19] = cp_clut(7, 192, 203, 220); /* 7: light grey */
    dc_wrfct(s_vp, s_fctA, 0, 20, s_fctBuffer);
}

/* cdi-debugcontrol/src/video.c:setupPlaneB() */
static void setupPlaneB(void)
{
    s_fctB = dc_crfct(s_vp, PB, 160, 0);
    s_lctB = dc_crlct(s_vp, PB, 280 * 2 + 2, 0);
    dc_nop(s_vp, s_lctB, 0, 0, 280 * 2 + 2, 8);
    dc_flnk(s_vp, s_fctB, s_lctB, 0);

    s_fctBuffer[0] = cp_sig();
    s_fctBuffer[1] = cp_nop();
    s_fctBuffer[2] = cp_nop();
    s_fctBuffer[3] = cp_nop();
    s_fctBuffer[4] = cp_tcol(PB, 0, 0, 0);
    s_fctBuffer[5] = cp_mcol(PB, 0, 0, 0);
    s_fctBuffer[6] = cp_yuv(PB, 16, 128, 128);
    s_fctBuffer[7] = cp_phld(PB, PH_OFF, 1);
    s_fctBuffer[8] = cp_icf(PB, ICF_MIN);
    s_fctBuffer[9] = cp_nop();
    s_fctBuffer[10] = cp_dprm(RMS_NORMAL, PRF_X2, BP_NORMAL);
    dc_wrfct(s_vp, s_fctB, 0, 10, s_fctBuffer);
}

/* Palette indices 0..7 for the CLUT7 framebuffer. Follows documented
   cp_clut(index, r, g, b) with cp_cbnk(0) = colors 0-63 of plane A. */
static const unsigned char s_pal[8][3] = {
    { 11,  32,  72},   /* 0: dark blue opaque backdrop (no Plane B needed) */
    {255, 255, 255},   /* 1: white text */
    {255, 220,  60},   /* 2: yellow highlight */
    { 80, 220, 230},   /* 3: cyan accent */
    { 11,  94, 216},   /* 4: blue */
    { 90, 230, 110},   /* 5: green */
    {180,  32,  42},   /* 6: red */
    {192, 203, 220}    /* 7: light grey */
};

int cdi_b_video_init(void)
{
    int i;
    u_int *p;

    s_vp = (int)cdi_b_in[0];
    if (s_vp <= 0) return -1;

    /* NTSC TV on cdimono1: 384x240, 20-line top overscan.
       cdi-debugcontrol/src/video.c:initVideo(), videoMode == 1. */
    dc_setcmp(s_vp, 0);
    s_lineSkip = 20;
    s_pixelStart = s_lineSkip * 384;
    dc_intl(s_vp, 0);
    gc_hide(s_vp);

    setupPlaneA();
    setupPlaneB();
    dc_exec(s_vp, s_fctA, s_fctB);

    /* Single-plane opaque CLUT7 framebuffer (saves 108,544 B vs allocating
       a second Plane B framebuffer just for a solid backdrop). */
    setIcf(ICF_MIN, ICF_MIN);
    s_paCursor = (u_char *)srqcmem(108544, VIDEO1);
    s_pbBackground = 0;
    if (s_paCursor == (u_char *)-1 || s_paCursor == 0) return -2;

    /* cdi-debugcontrol/src/main.c:initProgram() -- fill 8 rows of SET CLUT BANK
       and write CLUT entries at cl_row(i), cl_col(i) into Plane A LCT. */
    for (i = 0; i < 8; i++) {
        dc_wrli(s_vp, s_lctA, 2 * i + LCT_ROW_START, 0, cp_cbnk(0));
    }
    for (i = 0; i < 32; i++) {
        u_int c;
        if (i < 8) c = cp_clut(i, s_pal[i][0], s_pal[i][1], s_pal[i][2]);
        else       c = cp_clut(i, 255, 255, 255);
        dc_wrli(s_vp, s_lctA, cl_row(i), cl_col(i), c);
    }

    /* Clear Plane A framebuffer to index 0 (dark blue backdrop). */
    p = (u_int *)s_paCursor;
    i = 108544 / 4;
    while (i--) *p++ = 0;

    /* Display line start pointer for Plane A; keep Plane B disabled (ICF_MIN). */
    dc_wrli(s_vp, s_lctA, 0, 0, cp_dadr((int)s_paCursor + (int)s_pixelStart));
    setIcf(ICF_MAX, ICF_MIN);

    cdi_b_out[0] = (unsigned long)s_paCursor;
    cdi_b_out[1] = (unsigned long)s_pixelStart;
    cdi_b_out[2] = (unsigned long)s_lineSkip;
    cdi_b_out[3] = (unsigned long)s_lctA;
    return 0;
}

void cdi_b_set_pal(void)
{
    int idx = (int)cdi_b_in[2];
    if (s_vp <= 0 || idx < 0 || idx > 7) return;
    {
        u_int c = cp_clut(idx, (int)cdi_b_in[3], (int)cdi_b_in[4], (int)cdi_b_in[5]);
        dc_wrli(s_vp, s_lctA, cl_row(idx), cl_col(idx), c);
        dc_wrli(s_vp, s_lctB, cl_row(idx), cl_col(idx), c);
    }
}

void cdi_b_poll_ptr(void)
{
    int path = (int)cdi_b_in[1];
    int btn = 0, x = 0, y = 0;
    int rc;
    if (path <= 0) return;
    rc = pt_coord(path, &btn, &x, &y);
    cdi_b_out[4] = (unsigned long)(unsigned int)btn;
    cdi_b_out[5] = (unsigned long)(unsigned int)x;
    cdi_b_out[6] = (unsigned long)(unsigned int)y;
    cdi_b_out[8] = (unsigned long)rc;
}

void cdi_b_ptr_center(void)
{
    int path = (int)cdi_b_in[1];
    if (path <= 0) return;
    pt_pos(path, 256, 256);
}

unsigned long cdi_b_srqcmem(void)
{
    char *p = srqcmem((int)cdi_b_in[6], (int)cdi_b_in[7]);
    if (p == (char *)-1) return 0UL;
    return (unsigned long)p;
}

int cdi_b_wait_vbl(void)
{
    static int evId = -1;
    if (evId < 0) {
        evId = _ev_link("line_event");
        cdi_b_out[7] = (unsigned long)evId;
    }
    if (evId <= 0) return 0;
    _ev_wait(evId, 1, 1);
    return 1;
}
