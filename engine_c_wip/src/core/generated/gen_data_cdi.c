/* engine_c/src/core/generated/gen_data_cdi.c — CD-i variant of the offset
   tables. Instead of embedding the ~34 KB tables in the ROM image, they are
   streamed from storage (gen_data.bin) by rb_load_streaming(). gen_data.bin is
   laid out little-endian ([985 x u16 deltas][6033 x u32 string offsets]
   [4232 x u16 card-ability pairs]); the SCC68070 is big-endian, so we byte-swap
   on load.

   ── WHAT THIS FILE OWNS ───────────────────────────────────────────────────
   rb_load_gen_data() and the three g_* offset pointers. gen_data_rom.c owns
   the same set on the host/PC target; exactly one of the two may be compiled
   (see gen_data_rom.c's PLATFORM VARIANT CONTRACT).

   This variant does NOT define RBKA_NUM_ABILITIES. It used to, from
   RBKA_NUM_ABILITIES_C, and that was a multiple-definition link error the
   moment build_cdi.sh also compiled generated/gen_data.c -- which it has to,
   because src/core/card.c and src/ability/vm.c reference RBKA_CARD_ABILITY_PAIRS,
   RBKA_STRINGS_FNV and RBKA_STRINGS_TABLE_LEN by name and only gen_data.c
   defines them. The value is identical either way (gen_data.c:5 emits the same
   number gen_data.h declares as RBKA_NUM_ABILITIES_C), so the definition now
   lives in exactly one place. */
#include "rabuka_internal.h"
#include "gen_data.h"
#include <stdlib.h>
#include <string.h>

uint16_t *g_offset_deltas = NULL;
uint32_t *g_strings_offsets = NULL;
uint16_t *g_card_ability_pairs = NULL;
#ifdef CDI_DISC_DATA
/* gen_data.c is not linked under CDI_DISC_DATA (saves 98 KB of .text);
   provide the scalar ability count here. */
const uint32_t RBKA_NUM_ABILITIES = RBKA_NUM_ABILITIES_C;
#endif

/* The three pointers above aim into this buffer. It is deliberately NOT the
   buffer the caller handed us: rb_load_streaming() frees that one on the way
   out (data.c:250, `free(buf); return 0;`), so pointing at it left every
   ability offset and string offset dangling for the rest of the process. That
   was a use-after-free, and it is silent -- rb_bc_slice() summed offsets out of
   freed heap and returned a slice into whatever the allocator handed back
   next. A private copy is the only lifetime the caller cannot revoke. */
static unsigned char *s_gen_data_owned = NULL;

/* Bytes a streamed gen_data.bin must carry for this table set, in the order
   tools/gen_gen_data_bin.py writes them:
       [RBKA_NUM_ABILITIES_C          x u16 LE]
       [RBKA_NUM_STRING_OFFSETS       x u32 LE]
       [RBKA_NUM_CARD_ABILITY_PAIRS*2 x u16 LE]
   = 985*2 + 6033*4 + 4232*2 = 1970 + 24132 + 8464 = 34566 bytes. */
#define RBKA_GEN_DATA_BLOB_BYTES \
    ((long)RBKA_NUM_ABILITIES_C * 2L + \
     (long)RBKA_NUM_STRING_OFFSETS * 4L + \
     (long)RBKA_NUM_CARD_ABILITY_PAIRS * 4L)

/* returns   0  tables ready, swapped into a buffer this file owns
            -1  buf is NULL or len <= 0 -- nothing was streamed
            -2  buf is shorter than the streamed layout -- a truncated read
            -4  no memory for the owned copy
   The single caller (data.c:249) collapses all of them into its own -6.

   `len` used to be discarded with `(void)len`, so a zero-length or short read
   walked off the end of the buffer on the assumption that the caller always
   handed over a full blob. It is checked now, against the layout this file
   decodes. */
#ifdef CDI_DISC_DATA
extern void *cdi_sysram_alloc(size_t n);
#include <unistd.h>

/* Compact string offsets in owned SYSRAM: native uint32 base per 64 entries +
   native uint16 delta. Max 64-entry string span measured = 14,737 B (<65,535).
   Layout inside own: [offset deltas u16][pad to 4][str bases u32][str deltas u16]. */
#define CDI_STR_BLOCKS     (((size_t)RBKA_NUM_STRING_OFFSETS - 1u) / 64u + 1u)
#define CDI_STR_BASE_OFF   (((size_t)RBKA_NUM_ABILITIES_C * 2u + 3u) & ~(size_t)3u)
#define CDI_STR_DELTA_OFF  (CDI_STR_BASE_OFF + CDI_STR_BLOCKS * 4u)

/* Direct-from-fd gen_data.bin loader for CDI_DISC_DATA: avoids staging the
   whole 40,158 B file in a temporary malloc buffer. Reads offset deltas and
   64-entry string-offset blocks straight into the compact owned table. */
int rb_load_gen_data_cdi_fd(int fd, long len) {
    if (fd < 0 || len < RBKA_GEN_DATA_BLOB_BYTES) return -2;
    size_t nso = (size_t)RBKA_NUM_STRING_OFFSETS;
    size_t dbytes = (size_t)RBKA_NUM_ABILITIES_C * 2u;
    size_t own_bytes = CDI_STR_DELTA_OFF + nso * 2u;
    unsigned char *own = (unsigned char *)cdi_sysram_alloc(own_bytes);
    if (!own) return -4;

    if (lseek(fd, 0, SEEK_SET) != 0) return -3;
    size_t got_total = 0;
    while (got_total < dbytes) {
        long got = read(fd, own + got_total, dbytes - got_total);
        if (got <= 0) return -3;
        got_total += (size_t)got;
    }
    uint16_t *d16 = (uint16_t *)own;
    for (int i = 0; i < RBKA_NUM_ABILITIES_C; i++) {
        unsigned char *b = own + (size_t)i * 2u;
        uint16_t lo = b[0], hi = b[1];
        d16[i] = (uint16_t)(lo | (hi << 8));
    }
    g_offset_deltas = d16;

    uint32_t *bases = (uint32_t *)(own + CDI_STR_BASE_OFF);
    uint16_t *sd = (uint16_t *)(own + CDI_STR_DELTA_OFF);
    unsigned char chunk[256];
    for (size_t b = 0; b < CDI_STR_BLOCKS; b++) {
        size_t base_idx = b * 64u;
        size_t cnt = (base_idx + 64u <= nso) ? 64u : (nso - base_idx);
        size_t need = cnt * 4u, have = 0;
        while (have < need) {
            long got = read(fd, chunk + have, need - have);
            if (got <= 0) return -3;
            have += (size_t)got;
        }
        uint32_t v0 = (uint32_t)chunk[0] | ((uint32_t)chunk[1] << 8) |
                      ((uint32_t)chunk[2] << 16) | ((uint32_t)chunk[3] << 24);
        bases[b] = v0;
        for (size_t k = 0; k < cnt; k++) {
            const unsigned char *q = chunk + k * 4u;
            uint32_t v = (uint32_t)q[0] | ((uint32_t)q[1] << 8) |
                         ((uint32_t)q[2] << 16) | ((uint32_t)q[3] << 24);
            sd[base_idx + k] = (uint16_t)(v - v0);
        }
    }
    s_gen_data_owned = own;
    g_strings_offsets = NULL;
    g_card_ability_pairs = NULL;
    return 0;
}
#endif

#ifdef CDI_DISC_DATA
uint32_t rb_gen_string_off(uint32_t i) {
    if (!s_gen_data_owned || i >= (uint32_t)RBKA_NUM_STRING_OFFSETS) return 0;
    const uint32_t *bases = (const uint32_t *)(s_gen_data_owned + CDI_STR_BASE_OFF);
    const uint16_t *d = (const uint16_t *)(s_gen_data_owned + CDI_STR_DELTA_OFF);
    return bases[i >> 6] + d[i];
}
#endif

int rb_load_gen_data(const unsigned char *buf, long len) {
    if (!buf || len <= 0) return -1;
    if (len < RBKA_GEN_DATA_BLOB_BYTES) return -2;

#ifdef CDI_DISC_DATA
    /* CDI_DISC_DATA uses pre-baked const card_ability runs (gen_card_ab_cdi.h)
       and never reads g_card_ability_pairs, so skip the 9,840 B pairs tail.
       String offsets are kept as compact base+delta instead of u32 (saves
       another ~13.6 KB SYSRAM vs full-width offsets). */
    size_t own_bytes = CDI_STR_DELTA_OFF + (size_t)RBKA_NUM_STRING_OFFSETS * 2u;
    unsigned char *own = (unsigned char *)cdi_sysram_alloc(own_bytes);
    if (!own) return -4;
    s_gen_data_owned = own;

    /* offset deltas: RBKA_NUM_ABILITIES_C x u16 LE -> native uint16 */
    uint16_t *d16 = (uint16_t *)own;
    for (int i = 0; i < RBKA_NUM_ABILITIES_C; i++) {
        const unsigned char *q = buf + (size_t)i * 2u;
        d16[i] = (uint16_t)((uint16_t)q[0] | ((uint16_t)q[1] << 8));
    }
    g_offset_deltas = d16;

    /* string offsets: read u32 LE from buf, pack base + uint16 delta (native) */
    const unsigned char *p = buf + (size_t)RBKA_NUM_ABILITIES_C * 2u;
    uint32_t *bases = (uint32_t *)(own + CDI_STR_BASE_OFF);
    uint16_t *sd = (uint16_t *)(own + CDI_STR_DELTA_OFF);
    for (size_t b = 0; b < CDI_STR_BLOCKS; b++) {
        const unsigned char *q = p + (b * 64u) * 4u;
        bases[b] = (uint32_t)q[0] | ((uint32_t)q[1] << 8) |
                   ((uint32_t)q[2] << 16) | ((uint32_t)q[3] << 24);
    }
    for (size_t i = 0; i < (size_t)RBKA_NUM_STRING_OFFSETS; i++) {
        const unsigned char *q = p + i * 4u;
        uint32_t v = (uint32_t)q[0] | ((uint32_t)q[1] << 8) |
                     ((uint32_t)q[2] << 16) | ((uint32_t)q[3] << 24);
        sd[i] = (uint16_t)(v - bases[i >> 6]);
    }
    g_strings_offsets = NULL;   /* readers on CDI_DISC_DATA use rb_gen_string_off */
    g_card_ability_pairs = NULL;
    return 0;
#else
    unsigned char *own = (unsigned char *)malloc((size_t)RBKA_GEN_DATA_BLOB_BYTES);
    if (!own) return -4;
    memcpy(own, buf, (size_t)RBKA_GEN_DATA_BLOB_BYTES);

    /* Release the PREVIOUS owned copy only once the replacement exists, so a
       failed allocation leaves the tables already in use untouched. */
    free(s_gen_data_owned);
    s_gen_data_owned = own;

    /* offset deltas: RBKA_NUM_ABILITIES_C x uint16, little-endian -> big-endian */
    g_offset_deltas = (uint16_t *)own;
    for (int i = 0; i < RBKA_NUM_ABILITIES_C; i++) {
        uint16_t v = g_offset_deltas[i];
        g_offset_deltas[i] = (uint16_t)(((v >> 8) & 0xFF) | ((v & 0xFF) << 8));
    }
    /* string offsets: RBKA_NUM_STRING_OFFSETS x uint32, little-endian -> big-endian */
    const unsigned char *p = own + (size_t)RBKA_NUM_ABILITIES_C * 2u;
    g_strings_offsets = (uint32_t *)p;
    for (int i = 0; i < RBKA_NUM_STRING_OFFSETS; i++) {
        uint32_t v = g_strings_offsets[i];
        v = ((v & 0xFF000000u) >> 24) | ((v & 0x00FF0000u) >> 8) |
            ((v & 0x0000FF00u) << 8)  | ((v & 0x000000FFu) << 24);
        g_strings_offsets[i] = v;
    }
    /* card/ability pairs: RBKA_NUM_CARD_ABILITY_PAIRS*2 x uint16, LE -> BE */
    const unsigned char *q = p + (size_t)RBKA_NUM_STRING_OFFSETS * 4u;
    g_card_ability_pairs = (uint16_t *)q;
    for (int i = 0; i < RBKA_NUM_CARD_ABILITY_PAIRS * 2; i++) {
        uint16_t v = g_card_ability_pairs[i];
        g_card_ability_pairs[i] = (uint16_t)(((v >> 8) & 0xFF) | ((v & 0xFF) << 8));
    }
    return 0;
#endif
}
