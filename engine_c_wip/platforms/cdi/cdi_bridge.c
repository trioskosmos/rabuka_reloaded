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

static void setIcf(int a, int b)
{
    dc_wrli(s_vp, s_lctA, 0, 7, cp_icf(PA, a));
    dc_wrli(s_vp, s_lctB, 0, 7, cp_icf(PB, b));
}

/* Palette indices 0..7 for the CLUT7 framebuffer (Plane A, bank 0). */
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

#define FCT_PAL_START 12

/* Single-plane CLUT7 setup on Plane A (Plane B disabled). */
static void setupPlaneA(void)
{
    int i;
    s_fctA = dc_crfct(s_vp, PA, 160, 0);
    s_lctA = dc_crlct(s_vp, PA, 280 * 2 + 2, 0);
    dc_nop(s_vp, s_lctA, 0, 0, 280 * 2 + 2, 8);
    dc_flnk(s_vp, s_fctA, s_lctA, 0);

    s_fctBuffer[0]  = cp_icm(ICM_CLUT7, ICM_OFF, NM_1, EV_OFF, CS_A);
    s_fctBuffer[1]  = cp_tci(MIX_OFF, TR_OFF, TR_OFF);
    s_fctBuffer[2]  = cp_po(PR_AB);
    s_fctBuffer[3]  = cp_bkcol(BK_LOW, BK_BLUE);
    s_fctBuffer[4]  = cp_tcol(PA, 0, 0, 0);
    s_fctBuffer[5]  = cp_mcol(PA, 0, 0, 0);
    s_fctBuffer[6]  = cp_yuv(PA, 16, 128, 128);
    s_fctBuffer[7]  = cp_phld(PA, PH_OFF, 1);
    s_fctBuffer[8]  = cp_icf(PA, ICF_MIN);
    s_fctBuffer[9]  = cp_matte(0, MO_END, MF_MF0, ICF_MAX, 0);
    s_fctBuffer[10] = cp_dprm(RMS_NORMAL, PRF_X2, BP_NORMAL);
    s_fctBuffer[11] = cp_cbnk(0);
    for (i = 0; i < 8; i++) {
        s_fctBuffer[FCT_PAL_START + i] = cp_clut(i, s_pal[i][0], s_pal[i][1], s_pal[i][2]);
    }
    dc_wrfct(s_vp, s_fctA, 0, FCT_PAL_START + 8, s_fctBuffer);
}

/* cdi-debugcontrol/src/video.c:setupPlaneB() (kept for cp_sig VBLANK event) */
static void setupPlaneB(void)
{
    s_fctB = dc_crfct(s_vp, PB, 160, 0);
    s_lctB = dc_crlct(s_vp, PB, 280 * 2 + 2, 0);
    dc_nop(s_vp, s_lctB, 0, 0, 280 * 2 + 2, 8);
    dc_flnk(s_vp, s_fctB, s_lctB, 0);

    s_fctBuffer[0]  = cp_sig();
    s_fctBuffer[1]  = cp_nop();
    s_fctBuffer[2]  = cp_nop();
    s_fctBuffer[3]  = cp_nop();
    s_fctBuffer[4]  = cp_tcol(PB, 0, 0, 0);
    s_fctBuffer[5]  = cp_mcol(PB, 0, 0, 0);
    s_fctBuffer[6]  = cp_yuv(PB, 16, 128, 128);
    s_fctBuffer[7]  = cp_phld(PB, PH_OFF, 1);
    s_fctBuffer[8]  = cp_icf(PB, ICF_MIN);
    s_fctBuffer[9]  = cp_nop();
    s_fctBuffer[10] = cp_dprm(RMS_NORMAL, PRF_X2, BP_NORMAL);
    dc_wrfct(s_vp, s_fctB, 0, 11, s_fctBuffer);
}

int cdi_b_video_init(void)
{
    int i;

    s_vp = (int)cdi_b_in[0];
    if (s_vp <= 0) return -1;

    /* PAL 384x280 on cdimono1 (lineSkip = 0, pixelStart = 0). */
    dc_setcmp(s_vp, 0);
    s_lineSkip = 0;
    s_pixelStart = 0;
    dc_intl(s_vp, 0);
    gc_hide(s_vp);

    setupPlaneA();
    setupPlaneB();
    dc_exec(s_vp, s_fctA, s_fctB);

    /* Single-plane CLUT7 in VIDEO1 (Bank 0): rabuka.app occupies Bank 1
       (VIDEO2, 460 KB of 512 KB), so VIDEO2 cannot hold a 108 KB Plane B. */
    setIcf(ICF_MIN, ICF_MIN);
    s_paCursor = (u_char *)srqcmem(108544, VIDEO1);
    if (s_paCursor == (u_char *)-1 || s_paCursor == 0) return -2;

    /* Clear Plane A to index 0 (volatile prevents xcc from synthesizing a
       Microware-ABI memset() call that would collide with newlib's stack-ABI memset). */
    {
        volatile u_int *vp = (volatile u_int *)s_paCursor;
        i = 108544 / 4;
        while (i--) *vp++ = 0;
    }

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
        dc_wrfct(s_vp, s_fctA, FCT_PAL_START + idx, 1, &c);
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
