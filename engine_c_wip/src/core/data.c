#include "rabuka_internal.h"
#include "gen_data.h"
#include <stdlib.h>
#include <string.h>
#include <stdio.h>

/* OS-9 a6-relative data reaches only 64 KB; CD-i marks large arrays remote. */
#ifndef RB_REMOTE
#define RB_REMOTE
#endif

#ifdef CDI_DISC_DATA
/* On-demand card/string loading for the ~1.5 MB CD-i target. Both data blobs
   stay on disc (/cd/cards.bin, /cd/abilities_strings.bin) accessed through
   newlib's OS-9 open/lseek/read; only the small fixed structures and a bounded
   string cache live in RAM. Host builds never define CDI_DISC_DATA and are
   completely unaffected. */
#include <fcntl.h>
#include <unistd.h>
#endif
#ifdef RB_ROM_STRINGS
/* Direct-ROM profile (Genesis): NUL-terminated string blobs and u32 offset
   arrays are generated const data in ROM (gen_rom_strings.h), so string and
   card-record lookups are O(1) with ZERO RAM pointer tables or parsing. */
#include "gen_rom_strings.h"
extern const unsigned char _binary_rom_card_strings_bin_start[];
extern const unsigned char _binary_rom_abstr_strings_bin_start[];
extern const unsigned char _binary_rom_card_recs_bin_start[];
#endif

#ifdef CDI_DISC_DATA
extern void *cdi_sysram_alloc(size_t n);
extern int rb_load_gen_data_cdi_fd(int fd, long len);
#else
/* combined bytecode blob defined in bytecode_blob.c */
extern const unsigned char RBKA_BYTECODE[];
extern const uint32_t RBKA_BYTECODE_LEN;
#endif

/* generated tables */
extern const uint32_t RBKA_NUM_ABILITIES;
/* These point at the offset tables. For the PC/host build they alias the
   embedded arrays (see gen_data.c); for bare-metal builds they are populated
   from gen_data.bin streamed off storage (see gen_data_cdi.c). */
extern uint16_t *g_offset_deltas;
extern uint32_t *g_strings_offsets;

#ifdef RB_ROM_STRINGS
/* Pointer tables emitted by pack.py into ROM (see romdata.s / *.inc). */
extern char **g_card_strings_rom;
extern char **g_strings_rom;
#endif

/* ── globals ── */
static unsigned char *g_cards_blob = NULL;
static long          g_cards_len = 0;
static uint32_t      g_num_cards = 0;
static char        **g_card_strings = NULL;   /* null-terminated copies */
static char         *g_card_str_arena = NULL; /* contiguous arena for g_card_strings */
static uint32_t      g_num_card_strings = 0;  /* entries in g_card_strings */
static uint32_t     *g_card_off = NULL;       /* (num_cards+1) offsets */
static unsigned char *g_card_data = NULL;     /* base of card records */
/* template_id + 1, and template ids are < g_num_cards (well under 65535):
   uint16 halves the 16 KB table with no reachable overflow (the writer below
   rejects template_id >= g_num_cards). */
/* Copy-id -> template-id+1 alias map. Template IDs (< g_num_cards) resolve
   directly, so only created copies need an entry: a 512-slot open-addressed
   hash table (2 KB .bss) replaces the flat uint16_t[4096] (8 KB .bss). */
#ifdef RB_PROFILE_TIGHT
#define RB_COPY_ALIAS_CAP 256
#else
#define RB_COPY_ALIAS_CAP 512
#endif
typedef struct { uint16_t key, val; } RbCopyAlias;
static RB_REMOTE RbCopyAlias s_copy_alias[RB_COPY_ALIAS_CAP];

static uint32_t copy_alias_hash(uint32_t copy_id) {
    /* Copy IDs are sequential (g_num_cards..g_num_cards+N); XOR-fold avoids a
       software 32-bit multiply (__mulsi3) on 68000 on every card lookup. */
    return (copy_id ^ (copy_id >> 8)) & (RB_COPY_ALIAS_CAP - 1u);
}
static int copy_alias_get(uint32_t copy_id) {
    uint32_t h = copy_alias_hash(copy_id);
    for (uint32_t n = 0; n < RB_COPY_ALIAS_CAP; n++) {
        uint32_t s = (h + n) & (RB_COPY_ALIAS_CAP - 1u);
        if (s_copy_alias[s].key == 0) return 0;
        if (s_copy_alias[s].key == copy_id) return s_copy_alias[s].val;
    }
    return 0;
}
static int copy_alias_set(uint32_t copy_id, uint16_t val) {
    uint32_t h = copy_alias_hash(copy_id);
    for (uint32_t n = 0; n < RB_COPY_ALIAS_CAP; n++) {
        uint32_t s = (h + n) & (RB_COPY_ALIAS_CAP - 1u);
        if (s_copy_alias[s].key == 0 || s_copy_alias[s].key == copy_id) {
            s_copy_alias[s].key = (uint16_t)copy_id;
            s_copy_alias[s].val = val;
            return 1;
        }
    }
    return 0;
}
static uint32_t      g_next_copy_id;

static unsigned char *g_abstr_blob = NULL;    /* abilities_strings.bin */
static long           g_abstr_len = 0;
static char         **g_strings = NULL;       /* null-terminated copies */
static char          *g_abstr_str_arena = NULL; /* contiguous arena for g_strings */

static unsigned char *g_bc = NULL;            /* concatenated ability bytecode */
static uint32_t       g_bc_len = 0;

static uint32_t le32(const unsigned char *p) {
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) |
           ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}
static uint16_t le16(const unsigned char *p) {
    return (uint16_t)p[0] | ((uint16_t)p[1] << 8);
}

static unsigned char *read_file(const char *path, long *out_len) {
    FILE *f = fopen(path, "rb");
    if (!f) return NULL;
    fseek(f, 0, SEEK_END);
    long n = ftell(f);
    fseek(f, 0, SEEK_SET);
    unsigned char *buf = malloc(n ? n : 1);
    if (!buf) { fclose(f); return NULL; }
    if (fread(buf, 1, n, f) != (size_t)n) { free(buf); fclose(f); return NULL; }
    fclose(f);
    *out_len = n;
    return buf;
}

uint32_t rb_num_cards(void)   { return g_num_cards; }
uint32_t rb_num_abilities(void){ return RBKA_NUM_ABILITIES; }

#ifdef CDI_DISC_DATA
/* ── On-demand disc-backed record + string caches (CD-i / Amiga) ───────────
   Only the offset tables (g_card_off + s_card_str_off) and the two open fds
   stay resident. Card records (88.5 KB total, max 41 B each) are fetched on
   demand into a 64-slot LRU cache (64 * 64 B = 4 KB), and strings into a
   12-slot string ring. String slots are 768 B (>= max card string 759 B and
   max ability string 635 B) so no string is ever truncated -- choice.c uses
   strstr() on descriptions. */
#define CDI_STR_SLOTS   12
#define CDI_STR_CAP     768
#define CDI_CARD_TAG    0x80000000UL
#define CDI_REC_SLOTS   64
#define CDI_REC_CAP     48   /* max measured card record = 41 B */

static int      s_cards_fd = -1;
static int      s_abstr_fd = -1;
/* Compact offsets: uint32 block base per 64 entries + uint16 deltas.
   Max 64-entry span: 7,849 B (card strtab), 1,996 B (card records) — both
   far below 65,535. One malloc block: bases at [0..nb), deltas at byte nb*4
   (4-aligned, m68k word-safe). */
static uint32_t *s_card_str_tab = NULL;   /* s_card_str_count + 1 entries */
static uint32_t *s_card_rec_tab = NULL;   /* g_num_cards + 1 entries (rel. to records) */
static uint32_t  s_card_str_count = 0;

static uint32_t *cdi_pack_u32_table(const uint32_t *vals, uint32_t count) {
    uint32_t nb = (count >> 6) + 1u;
    uint32_t *tab = (uint32_t *)malloc(nb * 4u + (size_t)(count + 1u) * 2u);
    if (!tab) return NULL;
    uint16_t *d = (uint16_t *)(tab + nb);
    for (uint32_t b = 0; b < nb; b++) tab[b] = vals[b << 6];
    for (uint32_t i = 0; i <= count; i++) d[i] = (uint16_t)(vals[i] - tab[i >> 6]);
    return tab;
}
static uint32_t cdi_tab_at(const uint32_t *tab, uint32_t count, uint32_t i) {
    uint32_t nb = (count >> 6) + 1u;
    const uint16_t *d = (const uint16_t *)(tab + nb);
    return tab[i >> 6] + d[i];
}
extern uint32_t rb_gen_string_off(uint32_t i);
static RB_REMOTE char s_str_cache[CDI_STR_SLOTS][CDI_STR_CAP];
static uint32_t  s_str_tag[CDI_STR_SLOTS];   /* 0 = empty; CDI_CARD_TAG|idx or idx */
static uint32_t  s_str_clk[CDI_STR_SLOTS];   /* last-use clock for LRU eviction */
static uint32_t  s_str_clock = 0;

static long      s_rec_base_file_off = 0; /* file offset of record 0 */
static RB_REMOTE unsigned char s_rec_cache[CDI_REC_SLOTS][CDI_REC_CAP];
static uint32_t  s_rec_tag[CDI_REC_SLOTS]; /* template id + 1; 0 = empty */
static uint32_t  s_rec_clk[CDI_REC_SLOTS];
static uint32_t  s_rec_clock = 0;

/* Ability bytecode slices: max measured slice is 336 B (avg ~98 B) across
   all RBKA_NUM_ABILITIES entries. Only one slice is live at a time in both
   callers (rb_decode_ability and the string-table self-check), so a 16-slot
   LRU (6 KB) replaces the 109 KiB resident bytecode.bin blob. */
#define CDI_BC_SLOTS    16
#define CDI_BC_CAP      384
static int      s_bc_fd = -1;
static long     s_bc_file_len = 0;
static RB_REMOTE unsigned char s_bc_cache[CDI_BC_SLOTS][CDI_BC_CAP];
static uint32_t s_bc_tag[CDI_BC_SLOTS];    /* ability idx + 1; 0 = empty */
static uint32_t s_bc_clk[CDI_BC_SLOTS];
static uint32_t s_bc_clock = 0;

static const char *cdi_cached_string(uint32_t tag, int fd, long off, long len) {
    int slot = -1;
    for (int i = 0; i < CDI_STR_SLOTS; i++) {
        if (s_str_tag[i] == tag) {
            s_str_clk[i] = ++s_str_clock;
            return s_str_cache[i];
        }
    }
    /* Find an empty slot, else evict the least-recently-used one. */
    uint32_t oldest = 0xFFFFFFFFUL;
    for (int i = 0; i < CDI_STR_SLOTS; i++) {
        if (s_str_tag[i] == 0) { slot = i; break; }
        if (s_str_clk[i] < oldest) { oldest = s_str_clk[i]; slot = i; }
    }
    if (slot < 0 || fd < 0 || len < 0 || len >= CDI_STR_CAP) return "";
    if (lseek(fd, off, SEEK_SET) != off) return "";
    ssize_t got = read(fd, s_str_cache[slot], (size_t)len);
    if (got < 0) got = 0;
    s_str_cache[slot][got] = 0;
    s_str_tag[slot] = tag;
    s_str_clk[slot] = ++s_str_clock;
    return s_str_cache[slot];
}
#endif

const char *rb_get_string(uint32_t idx) {
    static const char empty[] = "";
    uint32_t n = RBKA_NUM_STRING_OFFSETS ? (RBKA_NUM_STRING_OFFSETS - 1) : 0;
#ifdef CDI_DISC_DATA
    if (s_abstr_fd < 0 || idx >= n) return empty;
    {
        uint32_t a = rb_gen_string_off(idx);
        uint32_t b = rb_gen_string_off(idx + 1u);
        if (b <= a) return empty;
        return cdi_cached_string(idx, s_abstr_fd, (long)a, (long)(b - a));
    }
#elif defined(RB_ROM_STRINGS)
    if (idx >= RBKA_ROM_ABSTR_STR_COUNT) return empty;
    return (const char *)(_binary_rom_abstr_strings_bin_start + RBKA_ROM_ABSTR_STR_OFF[idx]);
#else
    if (g_strings == NULL || idx >= n) return empty;
    return g_strings[idx];
#endif
}

/* ── parse cards.bin from an in-memory blob ── */
static int parse_cards(const unsigned char *blob, long len) {
    g_cards_blob = (unsigned char *)blob;
    g_cards_len = len;
    if (g_cards_len < 10 || memcmp(g_cards_blob, "CARD", 4) != 0) return -2;
    g_num_cards = le16(g_cards_blob + 4);
    uint32_t strtab_len = le32(g_cards_blob + 6);
    const unsigned char *strtab = g_cards_blob + 10;
    const unsigned char *p = strtab;

#ifdef RB_ROM_STRINGS
    /* Pointer array lives in ROM (card_ptrs.inc); no arena used.
       The ROM blob's strtab is NUL-terminated (pack.py rewrites
       it that way), so the entry count is the NUL count -- NOT
       g_num_cards: the table also carries each card's number,
       JP/EN names, series and unit strings (6580 entries for
       2639 cards), and card records index the whole table. */
    g_card_strings = g_card_strings_rom;
    {
        uint32_t cnt = 0;
        const unsigned char *q;
        for (q = strtab; q < strtab + strtab_len; q++)
            if (*q == 0) cnt++;
        g_num_card_strings = cnt;
    }
    (void)p;
#else
    /* Two-pass contiguous arena: 1 malloc for the pointer table + 1 malloc for
       all NUL-terminated strings instead of ~6,580 individual mallocs. */
    size_t n = 0;
    size_t total_bytes = 0;
    while ((long)(p - strtab) < (long)strtab_len) {
        uint16_t slen = le16(p);
        p += 2 + slen;
        n++;
        total_bytes += (size_t)slen + 1u;
    }
    g_card_strings = (char **)malloc((n ? n : 1u) * sizeof(char *));
    g_card_str_arena = (char *)malloc(total_bytes ? total_bytes : 1u);
    if (!g_card_strings || !g_card_str_arena) return -4;
    p = strtab;
    char *dst = g_card_str_arena;
    for (size_t i = 0; i < n; i++) {
        uint16_t slen = le16(p); p += 2;
        memcpy(dst, p, slen);
        dst[slen] = 0;
        g_card_strings[i] = dst;
        dst += (size_t)slen + 1u;
        p += slen;
    }
    g_num_card_strings = (uint32_t)n;
#endif

    const unsigned char *lentab = strtab + strtab_len;
    const unsigned char *cardbase = lentab + g_num_cards;
    g_card_off = malloc((g_num_cards + 1) * sizeof(uint32_t));
    uint32_t off = 0;
    for (uint32_t i = 0; i < g_num_cards; i++) {
        g_card_off[i] = off;
        off += lentab[i];
    }
    g_card_off[g_num_cards] = off;
    g_card_data = (unsigned char *)cardbase;
    return 0;
}

/* ── parse abilities_strings.bin from an in-memory blob ── */
static int parse_strings(const unsigned char *blob, long len) {
    g_abstr_blob = (unsigned char *)blob;
    g_abstr_len = len;
    uint32_t n = RBKA_NUM_STRING_OFFSETS ? (RBKA_NUM_STRING_OFFSETS - 1) : 0;
#ifdef RB_ROM_STRINGS
    /* Pointer array lives in ROM (abstr_ptrs.inc); no arena used. */
    g_strings = g_strings_rom;
#else
    /* Contiguous NUL-terminated arena: 1 malloc for the pointer table + 1
       malloc for all strings (~864 KB) instead of ~6,033 individual mallocs.
       Because every string is copied into g_abstr_str_arena, the caller's raw
       abstr_blob is not needed after parse_strings() returns. */
    size_t total_bytes = 0;
    for (uint32_t i = 0; i < n; i++)
        total_bytes += (size_t)(g_strings_offsets[i + 1] - g_strings_offsets[i]) + 1u;
    g_strings = (char **)malloc((n ? n : 1u) * sizeof(char *));
    g_abstr_str_arena = (char *)malloc(total_bytes ? total_bytes : 1u);
    if (!g_strings || !g_abstr_str_arena) return -4;
    char *dst = g_abstr_str_arena;
    for (uint32_t i = 0; i < n; i++) {
        uint32_t a = g_strings_offsets[i];
        uint32_t b = g_strings_offsets[i + 1];
        uint32_t sl = b - a;
        memcpy(dst, g_abstr_blob + a, sl);
        dst[sl] = 0;
        g_strings[i] = dst;
        dst += (size_t)sl + 1u;
    }
#endif
    (void)n;
    return 0;
}

#ifdef RB_ROM_STRINGS
/* Direct-ROM profile (Genesis): NUL-terminated strings, card records, and u32
   offset arrays are generated const data in ROM (gen_rom_strings.h + rom_*.bin).
   rb_get_string / rb_card_string / rb_card_record index straight into ROM with
   ZERO RAM pointer tables, zero parsing, and zero arena copies. The blob args
   are kept for API compatibility but ignored. */
int rb_load_rom(const unsigned char *cards_blob, long cards_len,
                const unsigned char *abstr_blob, long abstr_len) {
    (void)cards_blob; (void)cards_len; (void)abstr_blob; (void)abstr_len;
    g_num_cards = RBKA_ROM_CARD_REC_COUNT;
    g_num_card_strings = RBKA_ROM_CARD_STR_COUNT;
    g_card_data = (unsigned char *)_binary_rom_card_recs_bin_start;
    g_bc = (unsigned char *)RBKA_BYTECODE;   /* ROM-embedded bytecode blob */
    g_bc_len = RBKA_BYTECODE_LEN;
    rb_card_copy_pool_reset();
    return 0;
}
#endif

/* ── load cards.bin ── */
static int load_cards(const char *dir) {
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(char, path, 1024);
    if (!path) return -1;
    const size_t path_sz = 1024;
#else
    char path[1024];
    const size_t path_sz = sizeof(path);
#endif
    snprintf(path, path_sz, "%s/cards.bin", dir);
    g_cards_blob = read_file(path, &g_cards_len);
    if (!g_cards_blob) return -1;
    if (rb_ability_debug_enabled()) fprintf(stderr, "[dbg] cards.bin loaded len=%ld\n", g_cards_len);
    return parse_cards(g_cards_blob, g_cards_len);
}

/* ── load abilities_strings.bin + build null-terminated copies ── */
static int load_strings(const char *dir) {
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(char, path, 1024);
    if (!path) return -1;
    const size_t path_sz = 1024;
#else
    char path[1024];
    const size_t path_sz = sizeof(path);
#endif
    snprintf(path, path_sz, "%s/abilities_strings.bin", dir);
    g_abstr_blob = read_file(path, &g_abstr_len);
    if (!g_abstr_blob) return -1;
    return parse_strings(g_abstr_blob, g_abstr_len);
}

#ifdef CDI_DISC_DATA
static int load_bytecode(void) { return g_bc ? 0 : -1; }
#else
/* Read RBKA_BYTECODE_LEN through a pointer so m68k OS-9 elf2mod emits a
   32-bit relocation instead of an unpatchable far move.l (d16,pc). */
static const uint32_t *volatile s_rbka_bytecode_len_ptr = &RBKA_BYTECODE_LEN;

/* ── point at the combined bytecode blob (static, no free) ── */
static int load_bytecode(void) {
    g_bc = (unsigned char *)RBKA_BYTECODE;
    g_bc_len = *s_rbka_bytecode_len_ptr;
    return 0;
}
#endif

int rb_load_mem(const unsigned char *cards_blob, long cards_len,
                const unsigned char *abstr_blob, long abstr_len) {
    if (!cards_blob || cards_len <= 0 || !abstr_blob || abstr_len <= 0) return -1;
    if (parse_cards(cards_blob, cards_len) != 0) return -2;
    if (parse_strings(abstr_blob, abstr_len) != 0) return -3;
    /* In non-RB_ROM_STRINGS builds, parse_strings() copied all strings into
       g_abstr_str_arena with NUL terminators, so the raw abstr_blob is not
       retained and the caller may free it immediately. */
#ifndef RB_ROM_STRINGS
    g_abstr_blob = NULL;
    g_abstr_len = 0;
#endif
    if (load_bytecode() != 0) return -4;
    rb_card_copy_pool_reset();
    /* Warm up the card->ability pair index during load instead of stalling on
       the first turn's Active phase. */
    (void)rb_card_num_abilities(0);
    return 0;
}

#ifdef CDI_DISC_DATA
/* Load card/ability/bytecode/gen_data from the CD-i filesys (/cd/...).
   Allocates large resident blobs from DVC SYSRAM (cdi_sysram_alloc) so the
   OS-9 module itself stays under the 512 KB per-bank F$Load ceiling. */
int rb_load_cdi(const char *data_dir) {
    char path[256];
    unsigned char hdr[10], *lentab = NULL;
    uint32_t strtab_len, nstrings = 0, i;
    long off, gd_len, bc_len;
    int fd;

    snprintf(path, sizeof(path), "%s/cards.bin", data_dir);
    s_cards_fd = open(path, O_RDONLY);
    if (s_cards_fd < 0) return -1;
    if (read(s_cards_fd, hdr, 10) != 10 || memcmp(hdr, "CARD", 4) != 0) return -2;
    g_num_cards = le16(hdr + 4);
    strtab_len = le32(hdr + 6);
    if (g_num_cards == 0 || strtab_len == 0) return -2;
    if (lseek(s_cards_fd, 10, SEEK_SET) != 10) return -3;

    /* strtab: [u16 len][bytes] repeated. Single-pass sequential scan through a
       temporary 16 KB malloc buffer (freed before returning) into a growable
       uint32 offset table sized to the ACTUAL string count (~30 KB for 7,446
       strings, not a 64 KB fixed-cap reservation). Every string fits in 16 KB
       (max slen is 759 B), so compaction + refill always completes a record. */
    {
        const size_t CHUNK = 16384u;
        unsigned char *buf = (unsigned char *)malloc(CHUNK);
        size_t start = 0, end = 0;
        uint32_t cap = 1024u, rel = 0;
        uint32_t *offs = (uint32_t *)malloc(cap * sizeof(uint32_t));
        if (!buf || !offs) { free(buf); free(offs); return -3; }

        while (rel < strtab_len) {
            size_t have = end - start;
            uint16_t slen;
            if (have < 2 || (have >= 2 && (have - 2u) < (size_t)(slen = le16(buf + start)))) {
                if (have > 0 && start > 0) memmove(buf, buf + start, have);
                start = 0; end = have;
                size_t rem = (size_t)(strtab_len - rel) - have;
                size_t want = rem < (CHUNK - end) ? rem : (CHUNK - end);
                size_t got_total = 0;
                while (got_total < want) {
                    ssize_t got = read(s_cards_fd, buf + end + got_total, want - got_total);
                    if (got <= 0) break;
                    got_total += (size_t)got;
                }
                end += got_total;
                have = end - start;
            }
            if (have < 2) { free(buf); free(offs); return -3; }
            slen = le16(buf + start);
            if ((size_t)(2u + slen) > have) { free(buf); free(offs); return -3; }
            if (nstrings + 2u > cap) {
                uint32_t ncap = cap * 2u;
                uint32_t *tmp = (uint32_t *)realloc(offs, ncap * sizeof(uint32_t));
                if (!tmp) { free(buf); free(offs); return -3; }
                offs = tmp; cap = ncap;
            }
            offs[nstrings++] = 10u + rel;
            start += 2u + slen;
            rel += 2u + slen;
        }
        offs[nstrings] = 10u + strtab_len;
        free(buf);
        s_card_str_tab = cdi_pack_u32_table(offs, nstrings);
        free(offs);
        if (!s_card_str_tab) return -3;
    }
    s_card_str_count = nstrings;
    g_num_card_strings = nstrings;

    /* lentab: g_num_cards length bytes -> g_card_off prefix sums. Records stay
       on disc; rb_card_record() pulls them through s_rec_cache on demand. */
    if (lseek(s_cards_fd, (long)(10u + strtab_len), SEEK_SET) != (long)(10u + strtab_len)) return -3;
    lentab = (unsigned char *)malloc(g_num_cards);
    uint32_t *rec_vals = (uint32_t *)malloc((g_num_cards + 1u) * sizeof(uint32_t));
    if (!lentab || !rec_vals) { free(lentab); free(rec_vals); return -4; }
    if (read(s_cards_fd, lentab, g_num_cards) != (ssize_t)g_num_cards) {
        free(lentab); free(rec_vals); return -4;
    }
    off = 0;
    for (i = 0; i < g_num_cards; i++) {
        rec_vals[i] = (uint32_t)off;
        off += lentab[i];
    }
    rec_vals[g_num_cards] = (uint32_t)off;
    free(lentab);
    s_card_rec_tab = cdi_pack_u32_table(rec_vals, g_num_cards);
    free(rec_vals);
    g_card_off = NULL;   /* host full-width table not used on CDI_DISC_DATA */
    if (!s_card_rec_tab) return -4;
    g_card_data = NULL;
    s_rec_base_file_off = (long)(10u + strtab_len) + (long)g_num_cards;
    memset(s_rec_tag, 0, sizeof(s_rec_tag));
    memset(s_rec_clk, 0, sizeof(s_rec_clk));
    s_rec_clock = 0;
    memset(s_str_tag, 0, sizeof(s_str_tag));
    s_str_clock = 0;

    snprintf(path, sizeof(path), "%s/abilities_strings.bin", data_dir);
    s_abstr_fd = open(path, O_RDONLY);
    if (s_abstr_fd < 0) return -6;

    /* gen_data.bin is streamed from fd straight into the compact owned table
       (no 40 KB staging buffer). File stays on disc. */
    snprintf(path, sizeof(path), "%s/gen_data.bin", data_dir);
    fd = open(path, O_RDONLY);
    if (fd < 0) return -7;
    gd_len = lseek(fd, 0, SEEK_END);
    if (gd_len <= 0 || lseek(fd, 0, SEEK_SET) != 0) { close(fd); return -7; }
    int gdr = rb_load_gen_data_cdi_fd(fd, gd_len);
    close(fd);
    if (gdr != 0) return -8;

    /* bytecode.bin stays on disc; rb_bc_slice() streams individual ability
       slices through s_bc_cache on demand. Keeps one fd open (3 total:
       cards, abstr, bytecode — well under Amiga's AMIGA_MAX_FDS = 8). */
    snprintf(path, sizeof(path), "%s/bytecode.bin", data_dir);
    s_bc_fd = open(path, O_RDONLY);
    if (s_bc_fd < 0) return -9;
    bc_len = lseek(s_bc_fd, 0, SEEK_END);
    if (bc_len <= 0 || lseek(s_bc_fd, 0, SEEK_SET) != 0) { close(s_bc_fd); s_bc_fd = -1; return -9; }
    s_bc_file_len = bc_len;
    memset(s_bc_tag, 0, sizeof(s_bc_tag));
    memset(s_bc_clk, 0, sizeof(s_bc_clk));
    s_bc_clock = 0;
    g_bc = NULL;                 /* not resident on CDI_DISC_DATA */
    g_bc_len = (uint32_t)bc_len;

    rb_card_copy_pool_reset();
    (void)rb_card_num_abilities(0);
    return 0;
}
#endif

int rb_load(const char *data_dir) {
    if (load_cards(data_dir) != 0) { fprintf(stderr, "load_cards failed\n"); return -1; }
#ifdef RB_HEAP_METER
    /* Only in an RB_HEAP_METER build (see src/core/alloc.c): where the peak is. */
    fprintf(stderr, "[HEAP] after cards:   live=%zu peak=%zu\n",
            rb_heap_live_bytes(), rb_heap_peak_bytes());
#endif
    if (load_strings(data_dir) != 0) { fprintf(stderr, "load_strings failed\n"); return -1; }
#ifdef RB_HEAP_METER
    fprintf(stderr, "[HEAP] after strings: live=%zu peak=%zu\n",
            rb_heap_live_bytes(), rb_heap_peak_bytes());
#endif
    if (load_bytecode() != 0) { fprintf(stderr, "load_bytecode failed\n"); return -1; }
    rb_card_copy_pool_reset();
    return 0;
}

int rb_load_streaming(const char *dir,
                      unsigned char *(*read_fn)(const char *path, long *out_len)) {
    /* Bare-metal hook: caller supplies read_fn that streams from ROM/CD/flash.
       When read_fn is provided we read both data blobs through it and parse
       them in place — no fopen, no host filesystem required. */
    if (read_fn) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(char, path, 1024);
        if (!path) return -1;
        const size_t path_sz = 1024;
#else
        char path[1024];
        const size_t path_sz = sizeof(path);
#endif
        long n = 0;
        unsigned char *buf;
        snprintf(path, path_sz, "%s/cards.bin", dir);
        buf = read_fn(path, &n);
        if (!buf) return -1;
        if (parse_cards(buf, n) != 0) { free(buf); return -2; }
        free(buf);
        snprintf(path, path_sz, "%s/abilities_strings.bin", dir);
        buf = read_fn(path, &n);
        if (!buf) return -1;
        if (parse_strings(buf, n) != 0) { free(buf); return -3; }
        free(buf);
        /* Ability bytecode: stream it from storage too (don't embed 90+ KB in
           the ROM image). Keep the buffer live — g_bc points at it. */
        snprintf(path, path_sz, "%s/bytecode.bin", dir);
        buf = read_fn(path, &n);
        if (!buf) return -4;
        g_bc = buf;        /* owned, live for the match */
        g_bc_len = (uint32_t)n;
        /* Offset tables: stream from storage too (don't embed ~24 KB). */
        snprintf(path, path_sz, "%s/gen_data.bin", dir);
        buf = read_fn(path, &n);
        if (!buf) return -5;
        if (rb_load_gen_data(buf, n) != 0) { free(buf); return -6; }
        free(buf);
        return 0;
    }
    /* No read_fn supplied: bare-metal ports must provide one. The hosted
       PC build calls rb_load() directly instead of via this path. */
    return -1;
}

void rb_unload(void) {
    /* minimal: free top-level blobs; per-card/ability freed by callers */
    free(g_cards_blob); g_cards_blob = NULL;
    free(g_abstr_blob); g_abstr_blob = NULL;
    free(g_card_off);   g_card_off = NULL;
    if (g_card_strings) { free(g_card_strings); g_card_strings = NULL; }
    if (g_card_str_arena) { free(g_card_str_arena); g_card_str_arena = NULL; }
    if (g_strings) { free(g_strings); g_strings = NULL; }
    if (g_abstr_str_arena) { free(g_abstr_str_arena); g_abstr_str_arena = NULL; }
#ifdef CDI_DISC_DATA
    if (s_card_str_tab) { free(s_card_str_tab); s_card_str_tab = NULL; }
    if (s_card_rec_tab) { free(s_card_rec_tab); s_card_rec_tab = NULL; }
    s_card_str_count = 0;
    if (s_cards_fd >= 0) { close(s_cards_fd); s_cards_fd = -1; }
    if (s_abstr_fd >= 0) { close(s_abstr_fd); s_abstr_fd = -1; }
    if (s_bc_fd >= 0) { close(s_bc_fd); s_bc_fd = -1; }
    s_bc_file_len = 0;
    memset(s_bc_tag, 0, sizeof(s_bc_tag));
    memset(s_rec_tag, 0, sizeof(s_rec_tag));
#endif
    /* g_bc points at the static RBKA_BYTECODE blob; do not free */
    g_bc = NULL;
    /* g_card_data points INTO g_cards_blob and the blob is freed above, so the
     * counter must go with it: leaving g_num_cards / g_card_data / g_num_card_strings
     * populated made rb_card_record() and rb_card_string() dereference freed
     * memory between rb_unload() and the next rb_load(). rb_load() resets all
     * three (parse_cards/parse_strings), so nothing that re-loads is affected. */
    g_cards_len = 0;
    g_abstr_len = 0;
    g_num_cards = 0;
    g_num_card_strings = 0;
    g_card_data = NULL;
    memset(s_copy_alias, 0, sizeof(s_copy_alias));
    g_next_copy_id = 0;
}

/* expose internal card data accessors for cards.c / vm.c */
int rb_register_card_copy(int copy_id, int template_id) {
    if (copy_id <= 0 || copy_id >= RB_MAX_CARD_IDS || template_id < 0 ||
        (uint32_t)template_id >= g_num_cards) return 0;
    return copy_alias_set((uint32_t)copy_id, (uint16_t)(template_id + 1));
}

void rb_card_copy_pool_reset(void)
{
    memset(s_copy_alias, 0, sizeof(s_copy_alias));
    g_next_copy_id = g_num_cards;
}

int rb_create_card_copy(int template_id)
{
    if (template_id < 0 || (uint32_t)template_id >= g_num_cards) return -1;
    if (g_next_copy_id == 0) g_next_copy_id = g_num_cards;
    if (g_next_copy_id >= RB_MAX_CARD_IDS) return -1;
    int copy_id = (int)g_next_copy_id++;
    if (!rb_register_card_copy(copy_id, template_id)) {
        g_next_copy_id--;
        return -1;
    }
    return copy_id;
}
static uint32_t rb_card_template_id(uint32_t i) {
    /* Follow the copy chain to the printed template. A copy of a copy used to
       stop after ONE hop, so the id still named a copy: rb_card_record then
       missed the template while type predicates (which only need a record)
       could still answer. Measured: parity_deploy_recover's budget filter got
       [BUDGET_CARD] cid=3032 dec=1 is_member=1. Bounded so a corrupt cycle
       cannot spin. */
    if (i >= RB_MAX_CARD_IDS) return i;
    int guard = 0;
    while (i >= g_num_cards && guard++ < 16) {
        int v = copy_alias_get(i);
        if (!v) break;
        i = (uint32_t)(v - 1);
    }
    return i;
}
uint32_t rb_card_resolve_template_id(uint32_t i) {
    return rb_card_template_id(i);
}
const unsigned char *rb_card_record(uint32_t i) {
    i = rb_card_template_id(i);
    if (i >= g_num_cards) return NULL;
#ifdef CDI_DISC_DATA
    /* 64-slot LRU record cache backed by cards.bin on disc. Tag is written
       LAST after a complete read so a partially filled slot is never served.
       Callers hold only a handful of live record pointers at once, so the
       least-recently-used slot is always safe to evict. */
    if (!s_card_rec_tab || s_cards_fd < 0) return NULL;
    uint32_t tag = i + 1u;
    int slot = -1;
    uint32_t oldest = 0xFFFFFFFFu;
    for (int s = 0; s < CDI_REC_SLOTS; s++) {
        if (s_rec_tag[s] == tag) {
            s_rec_clk[s] = ++s_rec_clock;
            return s_rec_cache[s];
        }
        if (s_rec_tag[s] == 0) { slot = s; oldest = 0; }
        else if (oldest != 0 && s_rec_clk[s] < oldest) { oldest = s_rec_clk[s]; slot = s; }
    }
    if (slot < 0) return NULL;
    /* Invalidate the evicted tag BEFORE touching bytes so a failed lseek/read
       can never leave a live tag over partially overwritten contents. */
    s_rec_tag[slot] = 0;
    uint32_t roff = cdi_tab_at(s_card_rec_tab, g_num_cards, i);
    long foff = s_rec_base_file_off + (long)roff;
    size_t len = (size_t)(cdi_tab_at(s_card_rec_tab, g_num_cards, i + 1u) - roff);
    if (len == 0 || len > CDI_REC_CAP) return NULL;
    if (lseek(s_cards_fd, foff, SEEK_SET) != foff) return NULL;
    size_t done = 0;
    while (done < len) {
        ssize_t got = read(s_cards_fd, s_rec_cache[slot] + done, len - done);
        if (got <= 0) return NULL;
        done += (size_t)got;
    }
    s_rec_tag[slot] = tag;
    s_rec_clk[slot] = ++s_rec_clock;
    return s_rec_cache[slot];
#elif defined(RB_ROM_STRINGS)
    return _binary_rom_card_recs_bin_start + RBKA_ROM_CARD_REC_OFF[i];
#else
    return g_card_data + g_card_off[i];
#endif
}
uint32_t rb_card_record_len(uint32_t i) {
    i = rb_card_template_id(i);
    if (i >= g_num_cards) return 0;
#ifdef CDI_DISC_DATA
    if (!s_card_rec_tab) return 0;
    return cdi_tab_at(s_card_rec_tab, g_num_cards, i + 1u) -
           cdi_tab_at(s_card_rec_tab, g_num_cards, i);
#elif defined(RB_ROM_STRINGS)
    return RBKA_ROM_CARD_REC_OFF[i + 1u] - RBKA_ROM_CARD_REC_OFF[i];
#else
    return g_card_off[i + 1] - g_card_off[i];
#endif
}
/* The accessors below expose card information (section 2): the cost byte is
 * コスト (2.6), the name index is カード名 (2.3), the ability index is
 * カードテキスト (2.12) and the unit index is ユニット名 (2.5).
 */
/* Tolerant COST read: same record and same byte as rb_decode_card_by_index's
   `out->cost = (r[18] & 8) ? r[19] : 0`, but WITHOUT the heart-layout validation
   that can reject a copy whose alias-resolved record length disagrees with its
   heart counts (measured: [BUDGET_CARD] cid=3024 dec=1 len=29 num_cards=3006).
   Cost lives at a fixed offset, so the check is not needed to read it.
   Returns 0 for a card with no cost, matching Rust's `and_then(|c| c.cost)`
   contribution to a sum. */
int rb_card_cost_by_id(uint32_t i) {
    const unsigned char *r = rb_card_record(i);
    if (!r) return 0;
    return (r[18] & 8) ? (int)r[19] : 0;
}
/* Card NAME string index (record offset 2, card_binary.rs:120). The name is
 * misleading -- the card_no index lives at offset 0 and is read directly by
 * card_no_at() below -- but the out-of-range value must still be the SAME
 * "absent" marker compile_cards.py writes for a missing field
 * (cards/compile_cards.py:85 and :89 use 0xFFFF for no `unit` / no `ability`),
 * not 0. Index 0 is a REAL interned string, so the old `return 0` made
 * `rb_card_string(rb_card_stridx(id))` hand back string 0 for any unknown id --
 * a silent wrong name rather than an empty one, which is the one thing Rust's
 * `get_str(...)` on the same field cannot produce. */
uint16_t rb_card_stridx(uint32_t i) {
    i = rb_card_template_id(i);
    if (i >= g_num_cards) return 0xFFFF;
    return le16(rb_card_record(i) + 2); /* name_idx at offset 2 */
}
uint16_t rb_card_ability_idx(uint32_t i) {
    i = rb_card_template_id(i);
    if (i >= g_num_cards) return 0xFFFF;
    return le16(rb_card_record(i) + 16); /* ability_idx at offset 16 */
}
const char *rb_card_string(uint16_t idx) {
    /* Group/unit/series indices come from the same cards.bin string table, but
        a malformed or foreign record could carry an index past the end of the
        table. Clamp to the real size so callers (card_matches_group_str,
        condition evaluators, etc.) never dereference an out-of-bounds slot. */
#ifdef CDI_DISC_DATA
    if (s_cards_fd < 0 || !s_card_str_tab || idx >= s_card_str_count) return "";
    {
        uint32_t base = cdi_tab_at(s_card_str_tab, s_card_str_count, idx);
        uint32_t next = cdi_tab_at(s_card_str_tab, s_card_str_count, idx + 1u);
        long slen = (next > base + 2u) ? (long)(next - base - 2u) : 0;
        return cdi_cached_string(CDI_CARD_TAG | (uint32_t)idx,
                                 s_cards_fd, (long)(base + 2u), slen);
    }
#elif defined(RB_ROM_STRINGS)
    if (idx >= RBKA_ROM_CARD_STR_COUNT) return "";
    return (const char *)(_binary_rom_card_strings_bin_start + RBKA_ROM_CARD_STR_OFF[idx]);
#else
    if (g_card_strings && idx < g_num_card_strings) return g_card_strings[idx];
    return "";
#endif
}

/* 『X』 in card text names a card whose group name (2.4) or unit name (2.5)
 * is X -- Rule 2.12.2.
 */
/* ── CANONICAL UNIT ACCESSOR (Card::unit, card_binary.rs:175-182) ───────────
   compile_cards.py writes the card's `unit` field at record offset 8 and uses
   0xFFFF as the "absent" marker (cards.json has no `unit` key for 441 of 2,639
   cards), which is exactly the None that card_binary.rs builds. Before this
   accessor the only ways to reach the unit were `Card.unit_idx` +
   `rb_card_string` — which silently yields "" for both "absent" and "index
   0xFFFF", and which callers under ability/ were not using consistently.

   Unlike `group` (which is the EMPTY STRING for every one of the 2,639 cards
   and is therefore only usable through rb_card_group_name, the series-derived
   accessor in core/card.c), `unit` is real data on 2,198 cards and names the
   unit the printed text brackets as 『X』. Every group-name comparison must be
   reachable from here. Returns a pointer into the card string table (or the
   shared "" literal), so it is stable for the process lifetime. */
const char *rb_card_unit_name(int card_id) {
    if (card_id < 0) return "";
    const unsigned char *r = rb_card_record((uint32_t)card_id);
    if (!r || rb_card_record_len((uint32_t)card_id) < 10) return "";
    uint16_t unit_idx = le16(r + 8);
    if (unit_idx == 0xFFFF) return "";       /* compile_cards.py's "no unit" */
    return rb_card_string(unit_idx);
}

/* ability slice access for vm.c
   ── MEASURED 2026-10-05, all 985 slices ──────────────────────────────────────
   The LENGTH axis IS checked, and it is the same check Rust makes: Rust's
   get_ability (vm.rs:285-294) refuses to decode when `end > decompressed.len()`
   and returns DecodeError::DecodeFailed; line 380 below is that same predicate
   against `g_bc_len`. Census over idx 0..RBKA_NUM_ABILITIES:
     RBKA_OFFSET_DELTAS sums to 98782 == RBKA_BYTECODE_LEN  (no drift)
     ok=985  overrun=0  zero_delta=0  off_table_mismatch=0
   So the 2026-09-30 byte-splice signature (one bad delta silently defaulting
   every slice after it) is not reachable through this path today.

   WHAT IS STILL WRONG, and is fixed here: `*out_len` was left UNWRITTEN on
   both NULL returns. Measured before the fix: 0 of 8 out-of-range indices had
   it written. rb_decode_ability (vm.c:1307-1311) and the empty-slice census
   (vm.c:3191-3192) both declare `uint32_t len;` uninitialised and get away with
   reading it only because `!slice || len == 0` short-circuits on the NULL — one
   call site that tested `len` first would read a stack register. A function
   with an out-parameter must define it on EVERY path.

   `idx >= OFFSET_DELTAS.len()`, which Rust checks separately at vm.rs:262-267
   because nothing forces the two generated constants to agree, has NO C
   counterpart and needs none: there is no second length to disagree with.
   RBKA_NUM_ABILITIES_C and RBKA_OFFSET_DELTAS[] are emitted by the SAME
   tools/gen_from_rs.py run (gen_data.h), and gen_data_rom.c:36 declares the
   array with `[RBKA_NUM_ABILITIES_C]`, so a stale count is a COMPILE error
   rather than a runtime one. Both variants agree: gen_data_rom.c:52 aliases the
   embedded array and gen_data_cdi.c:74-77 streams exactly RBKA_NUM_ABILITIES_C
   entries into its own copy.

   The one divergence that REMAINS, and is NOT in this file: Rust distinguishes
   an empty slice (`start >= end` -> Ok(Ability::default()), vm.rs:272-274) from
   an overrun (`Err`, vm.rs:290-293). Both arrive here as the same NULL, and
   rb_decode_ability turns NULL into a default Ability with `return 1` and no
   diagnostic (vm.c:1311). Collapsing the two is what makes an overrun silent.
   That is one line in a translation unit this batch does not own. */
const unsigned char *rb_bc_slice(uint32_t idx, uint32_t *out_len) {
    if (out_len) *out_len = 0;
#ifdef CDI_DISC_DATA
    if (!g_offset_deltas || s_bc_fd < 0) return NULL;
    if (idx >= RBKA_NUM_ABILITIES) return NULL;
    uint32_t len = g_offset_deltas[idx];
    if (len == 0 || len > CDI_BC_CAP) return NULL; /* empty slice -> default Ability */
    uint32_t tag = idx + 1u;
    int slot = -1;
    uint32_t oldest = 0xFFFFFFFFu;
    for (int s = 0; s < CDI_BC_SLOTS; s++) {
        if (s_bc_tag[s] == tag) {
            s_bc_clk[s] = ++s_bc_clock;
            if (out_len) *out_len = len;
            return s_bc_cache[s];
        }
        if (s_bc_tag[s] == 0) { slot = s; oldest = 0; }
        else if (oldest != 0 && s_bc_clk[s] < oldest) { oldest = s_bc_clk[s]; slot = s; }
    }
    if (slot < 0) return NULL;
    s_bc_tag[slot] = 0; /* invalidate BEFORE lseek/read so partial fills are never tagged live */
    uint32_t start = 0;
    for (uint32_t i = 0; i < idx; i++) start += g_offset_deltas[i];
    if (start + len > (uint32_t)s_bc_file_len) return NULL; /* overrun */
    if (lseek(s_bc_fd, (long)start, SEEK_SET) != (long)start) return NULL;
    size_t done = 0;
    while (done < (size_t)len) {
        ssize_t got = read(s_bc_fd, s_bc_cache[slot] + done, (size_t)len - done);
        if (got <= 0) return NULL;
        done += (size_t)got;
    }
    s_bc_tag[slot] = tag;
    s_bc_clk[slot] = ++s_bc_clock;
    if (out_len) *out_len = len;
    return s_bc_cache[slot];
#elif defined(RB_ROM_STRINGS)
    if (!g_bc || idx >= RBKA_ROM_AB_COUNT) return NULL;
    uint32_t start = RBKA_ROM_AB_OFF[idx];
    uint32_t len = RBKA_ROM_AB_OFF[idx + 1] - start;
    if (start + len > g_bc_len) return NULL;
    if (out_len) *out_len = len;
    return g_bc + start;
#else
    if (!g_bc || !g_offset_deltas) return NULL;
    if (idx >= RBKA_NUM_ABILITIES) return NULL;
    uint32_t start = 0;
    for (uint32_t i = 0; i < idx; i++) start += g_offset_deltas[i];
    uint32_t len = g_offset_deltas[idx];
    if (start + len > g_bc_len) return NULL;   /* vm.rs:285 — overrun */
    if (out_len) *out_len = len;
    return g_bc + start;
#endif
}

/* ── THE EXTRAS WRITE PATH: WHICH KEYS CAN EVER BE READ BACK ────────────────
 *
 * Measured 2026-10-05 by decoding all 985 abilities and walking every effect
 * (including primary / alternative / followup / optional / conditional /
 * opponent / resource_on_select / gained_effect) at every nesting depth:
 *
 *   abilities=985  decode_fail=0  empty_slice=2  effects_with_tree=983
 *   distinct extras keys populated = 128   total extras rows = 3070
 *
 * vm.c's generic scalar tail (vm.c:1190-1206) DOES store extras — it is not a
 * dropped-extras tree, and nothing here should "fix" it. But the tail is only
 * reached by keys no earlier branch `continue`d on, and the earlier branches
 * are numerous. The consequence is the thing this note exists to record:
 *
 *   SIX KEYS ARE STORED IN A STRUCT FIELD AND NEVER AS AN EXTRA, because their
 *   branch assigns the field and continues:
 *
 *     key              corpus occurrences   field vm.c        extra
 *     source                    997             e->source       NEVER
 *     destination               824             e->destination  NEVER
 *     target                   1181             e->target       NEVER
 *     count                    1779             e->count        NEVER
 *     zone                        ?             e->source       NEVER
 *     condition                  ?             e->condition    NEVER
 *     action / type / cost_type  ?             e->action       NEVER
 *     card_type                1226             e->card_type_field  NEVER
 *     per_unit_count             76             e->per_unit_count   NEVER
 *
 *   Every `*_extra(e, "source"|"destination"|"target"|"count"|"card_type"|
 *   "per_unit_count")` read in the tree is therefore PERMANENTLY NULL. There
 *   are 30 `card_type` read sites and 6 each for `source` and `target`; all 42
 *   return NULL every time.
 *
 *   ⛔ BUT `card_type` IS NOT THE EXCEPTION THE 2026-10-05 BRIEFING ASSUMED. It
 *   is NOT "genuinely written to extras" — it is measured at 0 of 983 effects,
 *   which is what vm.c:1115-1118 already said ("today the extras table never
 *   holds a `card_type` at all -- 0 of 2230 effects"). The fallback reads
 *   `card_type_field[0] ? card_type_field : fx_extra(e, "card_type")` are dead
 *   in their SECOND arm only, and the field arm is authoritative and correct.
 *
 *   ⛔ ALSO NOTE THAT `card_type` must STAY unpopulated. vm.c:1120-1134 admits
 *   only member_card / live_card / energy_card into the field and drops
 *   everything else (Rust's `CardType::from_card_str` miss arm is `_ => None`,
 *   core/card.rs:50-56); the corpus also spells it `card` 166 times and
 *   `member` 1, which Rust cannot represent either. Populating the extra with
 *   the RAW spelling would put `card` into RbCardFilter.card_type, where
 *   `card_type == "card"` matches no card and empties the candidate set.
 *
 *   WHY NO SUITE COUNT IS WRONG DESPITE 42 DEAD READ SITES: each of these nine
 *   read sites tests the STRUCT FIELD FIRST and the extra is only the fallback.
 *   A dead fallback cannot change a result. The one that was NOT written that
 *   way was `draw.c` reading `source` with no field arm, and that is the bug
 *   that cost ~10 prompts. The rule this encodes: a `*_extra` read on one of
 *   these nine keys is CORRECT only if the struct field is consulted first; a
 *   sole read is a wrong-value bug.
 *
 *   TWENTY-THREE MORE KEYS REACH THE WIRE, ARE NEVER STORED, AND HAVE NO STRUCT
 *   TWIN -- those are real losses and the arms belong in vm.c:
 *     operator 403, discard_remaining 76, dynamic_count 46, choice 8, delayed 6,
 *     answers 5, ability_filter_triggers 5, remainder_destination 3,
 *     cost_offset 3, card_names 3, lose_blade_hearts 2,
 *     require_all_heart_colors 2, keep_shuffle_under 1, per_group_count 1,
 *     or_ability_filters 1, heart_colors_from_selected_card 1, ref_value 1.
 *   The read sites for those that sit in the six files this batch owns --
 *   `card_names` and `or_ability_filters` and `ability_filter_triggers` and
 *   `require_all_heart_colors` at core/card.c, `lose_blade_hearts` at
 *   describe.c -- CANNOT be fixed read-side, because there is nothing left to
 *   read. They are reported, not patched.
 *
 *   A separate, harmless class: 28 keys are read but neither populated NOR
 *   present in cards/abilities.json (`group`, `resource_icon_count`,
 *   `cost_operator`, `name_fragments`, `original_blade_limit`, …). Dead reads
 *   with no data behind them; they cost nothing and lose nothing.
 *
 *   The census is reproducible: tools/zz_extras_census.c links against OBJ_LIB,
 *   walks the same tree, and prints one ZZKEY line per populated key. */

/* ── CardDatabase::get_card_id (card.rs:576-629) ──────────────────────────────
   The lookup is a five-step chain, reproduced here in Rust's order:

     1. exact match against the stored card_no
     2. normalized match (uppercase, fullwidth → halfwidth)
     3. split at the LAST dash into (base, requested_rarity) and try
        a. the exact base+rarity key, then
        b. the equivalent rarities (R+ / R2 / R＋ all name the R＋ print), then
        c. ANY rarity of that base
     4. strip the rarity suffix and retry the bare base
     5. substring contains, on the raw keys

   Steps 3c and 5 take the LOWEST matching key, mirroring Rust's
   `min_by(|a, b| a.0.cmp(b.0))`. Rust spells that rule out because taking the
   first HashMap entry made get_card_id non-deterministic; here the records
   happen to be stored sorted by card_no so the first match would coincide, but
   the comparison is kept so the two cannot drift apart if that ever changes.
   ── */

/* The longest card_no in cards.bin is 25 bytes ("LL-PR-007-PRLoveLive!Days"),
   so a folded copy of a STORED key always fits this stack buffer. The lookup
   KEY is a different matter: it is derived from the caller's string, and
   sizing it from strlen(card_no) is what stops a long key from being
   silently truncated — a truncated key would make the base/rarity split below
   run on a different string than Rust's parse_base_and_rarity sees, and "any
   rarity of this base" would then fire where Rust returns None. */
#define CARD_NO_FOLD_MAX 256
/* Enough for the common case without touching the heap; longer keys fall back
   to an exact-size allocation. */
#define CARD_NO_STACK_SZ 512

static const char *card_no_at(uint32_t i) {
    const unsigned char *r = rb_card_record(i);
    if (!r) return NULL;
    return rb_card_string(le16(r));
}

static int card_no_exact(const char *query) {
    for (uint32_t i = 0; i < g_num_cards; i++) {
        const char *no = card_no_at(i);
        if (no && !strcmp(no, query)) return (int)i;
    }
    return -1;
}

/* Compare a stored card_no against an ALREADY normalized key. */
static int card_no_folded_eq(const char *stored, const char *folded) {
    char candidate[CARD_NO_FOLD_MAX];
    rb_card_normalize_no(stored, candidate, sizeof(candidate));
    return strcmp(candidate, folded) == 0;
}

static int card_no_folded_lookup(const char *folded) {
    for (uint32_t i = 0; i < g_num_cards; i++) {
        const char *no = card_no_at(i);
        if (no && card_no_folded_eq(no, folded)) return (int)i;
    }
    return -1;
}

/* Step 3c: the lowest normalized card_no starting with `prefix`. */
static int card_no_folded_prefix_lowest(const char *prefix) {
    int best = -1;
    char best_no[CARD_NO_FOLD_MAX];
    size_t prefix_len = strlen(prefix);
    for (uint32_t i = 0; i < g_num_cards; i++) {
        const char *no = card_no_at(i);
        if (!no) continue;
        char candidate[CARD_NO_FOLD_MAX];
        rb_card_normalize_no(no, candidate, sizeof(candidate));
        if (strncmp(candidate, prefix, prefix_len) != 0) continue;
        if (best < 0 || strcmp(candidate, best_no) < 0) {
            best = (int)i;
            /* bounded copy: the tail of candidate is untouched padding */
            memcpy(best_no, candidate, strlen(candidate) + 1);
        }
    }
    return best;
}

/* Step 5: the lowest RAW card_no containing either needle. */
static int card_no_contains_lowest(const char *needle, const char *narrow) {
    int best = -1;
    const char *best_no = NULL;
    for (uint32_t i = 0; i < g_num_cards; i++) {
        const char *no = card_no_at(i);
        if (!no) continue;
        if (!strstr(no, needle) && !strstr(no, narrow)) continue;
        if (!best_no || strcmp(no, best_no) < 0) { best = (int)i; best_no = no; }
    }
    return best;
}

/* Steps 2-5 of get_card_id. `scratch` holds four NUL-terminated buffers laid
   out back to back — normalized, base, variant, narrow — and must be at least
   card_no_scratch_bytes(len) bytes. Every buffer is sized from the caller's
   string, never a fixed one, so no step ever sees a truncated key.

   THE LAYOUT, and why `-Wrestrict` on the three snprintf calls below is a
   false positive that must NOT be silenced. Byte offsets from `scratch`, for
   any len >= 0 (offsets are written in terms of len, not of the data, so this
   is a property of the arithmetic and not of any particular key):

       normalized  [0,        len      ]   len+1 bytes, NUL at len
       base        [len+1,    2*len+1  ]   len+1 bytes, NUL at len+1+base_len
       variant     [2*len+2,  3*len+3  ]   len+2 bytes, NUL at <= 3*len+3
       narrow      [3*len+4,  6*len+7  ]   3*len+4 bytes, NUL at <= 6*len+7

   `base` ends at 2*len+1 and `variant` begins at 2*len+2 — a one-byte gap, for
   EVERY len, including len == 0. `base` cannot be longer than `len` because
   rb_card_normalize_no (card.c:223) never expands: it copies n bytes unchanged
   or writes exactly 1 byte for a folded code point, so strlen(normalized) <=
   len, hence base_len = dash - normalized <= len. `snprintf(variant, len+2,
   ...)` is itself bounded to variant's own slot, so it cannot reach back into
   `base` either. And `narrow` begins past variant's last writable byte, so no
   step's writes touch a buffer another step still reads.

   GCC's -Wrestrict reasons about the whole OBJECT (`scratch`), not about
   sub-ranges of it: `base` and `variant` are both derived from the same
   parameter, so it warns without asking whether the derived ranges intersect.
   That heuristic is exactly right for `memcpy(dst, dst+n, k)` and exactly wrong
   here. Measured: it fires under the project's own `-Wall` (gcc 15, data.c
   :543/:571/:578), not only under -Wextra.

   So the invariant is not left as prose. `rb_card_no_scratch_layout_ok` below
   EVALUATES it, for one len, from the same arithmetic this function uses to
   place the four buffers, and `tools/audit_w_gate.c` calls it for every len in
   0..=256. The claim "the snprintf source and destination cannot overlap" is
   therefore machine-checked instead of asserted, which is the only form of
   proof that survives the next edit to the offsets.

   Do NOT silence the diagnostic. There is no in-source way to tell GCC "same
   object, but disjoint sub-ranges" — it only compares object identity — so the
   options are a `#pragma GCC diagnostic` or hand-rolling the join with memcpy
   (replaces a well-defined snprintf with 10 lines of truncation logic on the
   hottest lookup path in the file). Neither is worth it. `make warnings-audit`
   is the tripwire that notices a future edit: it fails on -Wrestrict here, and
   it deliberately does not have this file in its baseline allowlist. */
size_t rb_card_no_scratch_bytes(size_t len) {
    return 3 * (len + 1) + 2 + 3 * len + 4 + 1;
}

/* The layout invariant, as CODE rather than as a comment. For one `len`:
   every sub-range is inside the allocation and no two sub-ranges intersect.
   `base` is the only buffer the three snprintf calls read, so disjointness of
   {base} from {variant} is exactly the property -Wrestrict cannot see. */
int rb_card_no_scratch_layout_ok(size_t len) {
    size_t alloc = rb_card_no_scratch_bytes(len);
    size_t off_norm = 0;              size_t cap_norm = len + 1;
    size_t off_base = len + 1;        size_t cap_base = len + 1;
    size_t off_var  = 2 * len + 2;    size_t cap_var  = len + 2;
    size_t off_nar  = 3 * len + 4;    size_t cap_nar  = 3 * len + 4;
    const size_t off[4] = { off_norm, off_base, off_var, off_nar };
    const size_t cap[4] = { cap_norm, cap_base, cap_var, cap_nar };
    for (int i = 0; i < 4; i++) {
        if (off[i] > alloc || cap[i] > alloc - off[i]) return 0;   /* inside */
        for (int j = i + 1; j < 4; j++)
            if (off[i] < off[j] + cap[j] && off[j] < off[i] + cap[i]) return 0;
    }
    /* and the premise the argument leans on: `base_len <= len`, because
       rb_card_normalize_no never expands (card.c:223 writes 1 byte per folded
       code point and copies n bytes otherwise). `base` has len+1 bytes, so a
       base of len bytes still leaves room for its NUL. */
    return cap_base >= 1;
}

static int card_no_resolve_chain(const char *card_no, char *scratch, size_t len) {
    char *normalized = scratch;
    char *base       = scratch + (len + 1);
    char *variant    = base + (len + 1);
    char *narrow     = variant + (len + 2);

    /* 2. normalized (rb_card_normalize_no is the card.rs:634 port; folding a
       3-byte fullwidth character must write exactly ONE destination byte) */
    rb_card_normalize_no(card_no, normalized, len + 1);
    int id = card_no_folded_lookup(normalized);
    if (id >= 0) return id;

    /* 3. base + requested rarity */
    const char *dash = strrchr(normalized, '-');
    if (dash) {
        size_t base_len = (size_t)(dash - normalized);
        memcpy(base, normalized, base_len);
        base[base_len] = 0;
        const char *requested = dash + 1;
        int n;

        /* 3a. exact base + requested rarity */
        n = snprintf(variant, len + 2, "%s-%s", base, requested);
        if (n > 0 && (size_t)n < len + 2) {
            id = card_no_folded_lookup(variant);
            if (id >= 0) return id;
        }
        /* 3b. equivalent rarities. Rust builds `format!("{base}-{eq}")` with the
           CANONICAL rarity — which keeps the fullwidth ＋ ("P＋"/"R＋"/"L＋"/"N＋"
           /"PR＋", card.rs:533-547) — and looks THAT key up in
           `normalized_no_to_id`. Every key in that map went through
           normalize_card_no, which folds ＋ to '+', so no key in it can contain
           a fullwidth ＋: this arm cannot hit, in Rust or here. Port it as
           written, against `variant`, rather than "fixing" it by folding first.

           The folded form is what used to be looked up here, and it was built
           into `variant + n + 1` with `out_sz = len - n`. `n` is the length of
           `base` + '-' + the canonical, and `len` is the length of the CALLER's
           string, whose rarity suffix is what normalized DOWN to `requested`.
           Every input that reaches this arm has a fullwidth suffix in the
           caller's string (an already-ASCII suffix fails the `n < len + 2`
           guard above, so 3b never runs for it), and a fullwidth suffix has
           exactly as many bytes as the canonical. So n == len, `out_sz` is 0,
           rb_card_normalize_no returns without writing (card.c:224), and
           `folded` — uninitialised scratch — was handed to card_no_folded_lookup
           as the lookup key. With real card data (max card_no 25 bytes,
           verified against cards/cards.json) that is EVERY call to this arm. */
        char canonical[32];
        if (base_len + 1 < sizeof(canonical) &&
            rb_card_equivalent_rarity(requested, canonical, sizeof(canonical))) {
            n = snprintf(variant, len + 2, "%s-%s", base, canonical);
            if (n > 0 && (size_t)n < len + 2) {
                id = card_no_folded_lookup(variant);
                if (id >= 0) return id;
            }
        }
        /* 3c. any rarity of this base, lowest key wins */
        n = snprintf(variant, len + 2, "%s-", base);
        if (n > 0 && (size_t)n < len + 2) {
            id = card_no_folded_prefix_lowest(variant);
            if (id >= 0) return id;
        }
        /* 4. strip the rarity suffix and retry the bare base */
        id = card_no_folded_lookup(base);
        if (id >= 0) return id;
    }

    /* 5. contains step on the raw keys, narrow form widens '+' to '＋' */
    size_t w = 0;
    for (const char *p = normalized; *p; p++) {
        if (*p == '+') { memcpy(narrow + w, "\xef\xbc\x8b", 3); w += 3; }
        else narrow[w++] = *p;
    }
    narrow[w] = 0;
    return card_no_contains_lowest(normalized, narrow);
}

int rb_find_card_by_no(const char *card_no) {
    if (!card_no || !g_cards_blob) return -1;

    /* 1. exact */
    int id = card_no_exact(card_no);
    if (id >= 0) return id;

    size_t len = strlen(card_no);
    size_t need = rb_card_no_scratch_bytes(len);
    char stack_scratch[CARD_NO_STACK_SZ];
    if (need <= sizeof(stack_scratch))
        return card_no_resolve_chain(card_no, stack_scratch, len);
    char *heap_scratch = rb_malloc(need);
    if (!heap_scratch) return -1;
    id = card_no_resolve_chain(card_no, heap_scratch, len);
    rb_free(heap_scratch);
    return id;
}

void rb_effect_data_free(RbEffectData *d) {
    if (!d) return;
    switch (d->kind) {
        case RB_EFFECT_DATA_HEART_OVERRIDE:
            rb_free(d->value.heart_override.color);
            break;
        case RB_EFFECT_DATA_SINGLE_CARD:
            rb_free(d->value.single_card.color);
            break;
        case RB_EFFECT_DATA_MULTI_CARD:
            for (size_t i = 0; i < d->value.multi_card.count; ++i)
                rb_free(d->value.multi_card.items[i].color);
            rb_free(d->value.multi_card.items);
            break;
        default:
            break;
    }
    memset(d, 0, sizeof(*d));
    d->kind = RB_EFFECT_DATA_MULTI_CARD;
}

int rb_effect_data_clone(const RbEffectData *source, RbEffectData *out) {
    RbEffectData copy;
    if (!source || !out) return -1;
    if (source == out) return 0;
    copy = *source;
    switch (source->kind) {
        case RB_EFFECT_DATA_HEART_OVERRIDE:
            if (!source->value.heart_override.color) return -1;
            copy.value.heart_override.color = rb_strdup2(source->value.heart_override.color);
            if (!copy.value.heart_override.color) return -1;
            break;
        case RB_EFFECT_DATA_SINGLE_CARD:
            if (source->value.single_card.color) {
                copy.value.single_card.color = rb_strdup2(source->value.single_card.color);
                if (!copy.value.single_card.color) return -1;
            }
            break;
        case RB_EFFECT_DATA_MULTI_CARD: {
            size_t n = source->value.multi_card.count;
            copy.value.multi_card.items = NULL;
            copy.value.multi_card.count = 0;
            if (!n) break;
            if (!source->value.multi_card.items || n > SIZE_MAX / sizeof(RbCardEffectItem)) return -1;
            copy.value.multi_card.items = rb_malloc(n * sizeof(RbCardEffectItem));
            if (!copy.value.multi_card.items) return -1;
            for (size_t i = 0; i < n; ++i) {
                const RbCardEffectItem *item = &source->value.multi_card.items[i];
                RbCardEffectItem *dest = &copy.value.multi_card.items[i];
                *dest = *item;
                dest->color = item->color ? rb_strdup2(item->color) : NULL;
                if (item->color && !dest->color) {
                    rb_effect_data_free(&copy);
                    return -1;
                }
                ++copy.value.multi_card.count;
            }
            break;
        }
        case RB_EFFECT_DATA_ALL_CARDS:
        case RB_EFFECT_DATA_SET_BLADE_COUNT:
        case RB_EFFECT_DATA_SURPLUS_HEART:
        case RB_EFFECT_DATA_GAIN_ABILITY:
            break;
        default:
            return -1;
    }
    *out = copy;
    return 0;
}

/* The top-level turn split of Rule 7.1.2: 先攻通常フェイズ / 後攻通常フェイズ
 * (7.3.2.1) and then the live phase (7.8).
 */
const char *rb_turn_phase_display(RbTurnPhase phase) {
    switch (phase) {
        case RB_TURNP_NORMAL_FIRST: return "FirstAttackerNormal";
        case RB_TURNP_NORMAL_SECOND: return "SecondAttackerNormal";
        case RB_TURNP_LIVE: return "Live";
        default: return "";
    }
}

/* ── RB_PHASE_DONE: A C-ONLY RbPhase VARIANT. DO NOT "FIX" IT AWAY ────────
 * Rust's `Phase` has 13 variants and NO "done": game-over is not a phase
 * there, it is `GameResult != Ongoing` (types.rs:137-151 vs the GameResult enum
 * beside it). The C host loop needs a terminal phase to `break` out of on, so
 * rabuka.h:782 appends RB_PHASE_DONE as a 14th variant, AFTER the 13 Rust ones
 * so nothing renumbers.
 *
 * That makes this the exact shape that produced the two historical drifts the
 * tables in this file exist to catch:
 *   1. RB_PHASE_DONE HAS NO RUST DISPLAY ARM, so "Done" / "終了" below are
 *      C-only strings. They are the load-bearing part of the variant, not
 *      decoration — do not treat them as drift and do not delete them with it.
 *   2. It is also why `rb_phase_display` answers for 14 ordinals while
 *      describe.rs/enums.rs enumerate 13. A future auditor counting rows and
 *      expecting 13 will "find" a 14th and remove the wrong thing.
 * So: the two arms below are deliberate, `rb_phase_is_live_phase` correctly
 * returns false for it (game-over is not inside the live window), and it must
 * survive as long as host code compares against it. */

/* Section 7/8 phase names: RPS and Choose 1st are the pre-game steps of
 * 6.2.1.4 (one player is chosen at random, then chooses who is first),
 * Mulligan is 6.2.1.6, Active/Energy/Draw/Main are 7.4/7.5/7.6/7.7,
 * LiveCardSet is 8.2, Perform is 8.3, and Live Result is the victory
 * determination of 8.4. RB_PHASE_DONE is C-only (see above).
 */
const char *rb_phase_display(RbPhase phase) {
    switch (phase) {
        case RB_PHASE_RPS: return "RPS";
        case RB_PHASE_OPENING: return "Choose 1st";
        case RB_PHASE_MULLIGAN_FIRST: return "Mulligan (1st)";
        case RB_PHASE_MULLIGAN_SECOND: return "Mulligan (2nd)";
        case RB_PHASE_ACTIVE: return "Active";
        case RB_PHASE_ENERGY: return "Energy";
        case RB_PHASE_DRAW: return "Draw";
        case RB_PHASE_MAIN: return "Main";
        case RB_PHASE_LIVE_SET: return "LiveCardSet (1st)";
        case RB_PHASE_LIVE_SET_SECOND: return "LiveCardSet (2nd)";
        case RB_PHASE_PERFORMANCE: return "Perform (1st)";
        case RB_PHASE_PERFORMANCE_SECOND: return "Perform (2nd)";
        case RB_PHASE_VICTORY: return "Live Result";
        case RB_PHASE_DONE: return "Done";   /* C-only; see the note above */
        default: return "";
    }
}

int rb_effect_data_card_id(const RbEffectData *d, int16_t *out_card_id) {
    if (!d || !out_card_id) return 0;
    switch (d->kind) {
        case RB_EFFECT_DATA_HEART_OVERRIDE:
            *out_card_id = d->value.heart_override.card_id;
            return 1;
        case RB_EFFECT_DATA_SINGLE_CARD:
            *out_card_id = d->value.single_card.card_id;
            return 1;
        case RB_EFFECT_DATA_SET_BLADE_COUNT:
            *out_card_id = d->value.set_blade_count.card_id;
            return 1;
        case RB_EFFECT_DATA_GAIN_ABILITY:
            *out_card_id = d->value.gain_ability.card_id;
            return 1;
        default:
            return 0;
    }
}

int rb_effect_data_items(const RbEffectData *d, RbCardEffectItemRef **out_items, size_t *out_n) {
    const RbCardEffectItem *items;
    size_t n;
    RbCardEffectItemRef *refs;
    if (!out_items || !out_n) return -1;
    *out_items = NULL;
    *out_n = 0;
    if (!d) return -1;
    switch (d->kind) {
        case RB_EFFECT_DATA_SINGLE_CARD:
            items = &d->value.single_card;
            n = 1;
            break;
        case RB_EFFECT_DATA_MULTI_CARD:
            items = d->value.multi_card.items;
            n = d->value.multi_card.count;
            break;
        default:
            return 0;
    }
    if (!n) return 0;
    if (!items || n > SIZE_MAX / sizeof(*refs)) return -1;
    refs = rb_malloc(n * sizeof(*refs));
    if (!refs) return -1;
    for (size_t i = 0; i < n; ++i) {
        refs[i].card_id = items[i].card_id;
        refs[i].amount = items[i].amount;
        refs[i].color = items[i].color;
    }
    *out_items = refs;
    *out_n = n;
    return 0;
}

int rb_effect_data_is_p1(const RbEffectData *d, bool *out_is_p1) {
    if (!d || !out_is_p1 || d->kind != RB_EFFECT_DATA_SURPLUS_HEART) return 0;
    *out_is_p1 = d->value.surplus_heart.is_p1;
    return 1;
}

int rb_effect_data_old_value(const RbEffectData *d, uint8_t *out_old_value) {
    if (!d || !out_old_value || d->kind != RB_EFFECT_DATA_SURPLUS_HEART) return 0;
    *out_old_value = d->value.surplus_heart.old_value;
    return 1;
}

int rb_effect_data_count(const RbEffectData *d, uint8_t *out_count) {
    if (!d || !out_count || d->kind != RB_EFFECT_DATA_HEART_OVERRIDE) return 0;
    *out_count = d->value.heart_override.count;
    return 1;
}

int rb_effect_data_color(const RbEffectData *d, const char **out_color) {
    if (!d || !out_color) return 0;
    switch (d->kind) {
        case RB_EFFECT_DATA_HEART_OVERRIDE:
            *out_color = d->value.heart_override.color;
            return *out_color != NULL;
        case RB_EFFECT_DATA_SINGLE_CARD:
            *out_color = d->value.single_card.color;
            return *out_color != NULL;
        default:
            return 0;
    }
}

const char *rb_phase_label_jp(int phase) {
    switch (phase) {
        case RB_PHASE_RPS: return "ジャンケン";
        case RB_PHASE_OPENING: return "先攻選択";
        case RB_PHASE_MULLIGAN_FIRST: return "マリガン（先攻）";
        case RB_PHASE_MULLIGAN_SECOND: return "マリガン（後攻）";
        case RB_PHASE_ACTIVE: return "アクティブ";
        case RB_PHASE_ENERGY: return "エネルギー";
        case RB_PHASE_DRAW: return "ドロー";
        case RB_PHASE_MAIN: return "メイン";
        case RB_PHASE_LIVE_SET: return "ライブセット（先攻）";
        case RB_PHASE_LIVE_SET_SECOND: return "ライブセット（後攻）";
        case RB_PHASE_PERFORMANCE: return "パフォーマンス（先攻）";
        case RB_PHASE_PERFORMANCE_SECOND: return "パフォーマンス（後攻）";
        case RB_PHASE_VICTORY: return "ライブ勝敗判定";
        case RB_PHASE_DONE: return "終了";   /* C-only; see the note above */
        default: return "不明";
    }
}

/* The *_bonus variants are the additive layer of Rule 9.9.1 (9.9.1.5, with
 * 9.9.1.5.1 for heart and blade counts); the *_set variants that set a number
 * and heart_override are the SET layer (9.9.1.4, with 9.9.1.4.1).
 */
const char *rb_effect_type_as_str(RbEffectType t) {
    switch (t) {
        case RB_EFFECT_HEART_BONUS: return "heart_bonus";
        case RB_EFFECT_BLADE_BONUS: return "blade_bonus";
        case RB_EFFECT_SCORE_BONUS: return "score_bonus";
        case RB_EFFECT_SCORE_SET: return "score_set";
        case RB_EFFECT_TRANSFORM: return "transform";
        case RB_EFFECT_NEED_HEART_MOD: return "need_heart_mod";
        case RB_EFFECT_HEART_OVERRIDE: return "heart_override";
        case RB_EFFECT_COST_BONUS: return "cost_bonus";
        case RB_EFFECT_COST_SET: return "cost_set";
        case RB_EFFECT_BLADE_SET: return "blade_set";
        case RB_EFFECT_BLADE_TYPE_SET: return "blade_type_set";
        default: return "";
    }
}

/* AbilityZone <-> core ZoneId. Both vocabularies name the zones of section 4;
 * the reverse lookup below first folds waitroom to discard (4.12),
 * energy_zone to energy (4.7) and success_zone to success_live_zone (4.10).
 */
static const struct {
    RbAbilityZone ability;
    RbZoneId core;
} rb_ability_zone_pairs[] = {
    {RB_ABILITY_ZONE_STAGE, RB_ZONEID_STAGE},
    {RB_ABILITY_ZONE_HAND, RB_ZONEID_HAND},
    {RB_ABILITY_ZONE_DECK, RB_ZONEID_DECK},
    {RB_ABILITY_ZONE_DISCARD, RB_ZONEID_DISCARD},
    {RB_ABILITY_ZONE_ENERGY, RB_ZONEID_ENERGY},
    {RB_ABILITY_ZONE_LIVE_CARD_ZONE, RB_ZONEID_LIVE_CARD_ZONE},
    {RB_ABILITY_ZONE_SUCCESS_LIVE_ZONE, RB_ZONEID_SUCCESS_LIVE_ZONE},
    {RB_ABILITY_ZONE_REVEALED_CARDS, RB_ZONEID_REVEALED_CARDS},
    {RB_ABILITY_ZONE_DECK_TOP, RB_ZONEID_DECK_TOP},
    {RB_ABILITY_ZONE_DECK_BOTTOM, RB_ZONEID_DECK_BOTTOM},
    {RB_ABILITY_ZONE_DECK_TOP_OR_BOTTOM, RB_ZONEID_DECK_TOP_OR_BOTTOM},
    {RB_ABILITY_ZONE_FRONT, RB_ZONEID_FRONT},
    {RB_ABILITY_ZONE_LIVE_TOTAL, RB_ZONEID_LIVE_TOTAL},
    {RB_ABILITY_ZONE_THOSE_CARDS, RB_ZONEID_THOSE_CARDS},
    {RB_ABILITY_ZONE_PRECEDING_MOVED, RB_ZONEID_PRECEDING_MOVED},
    {RB_ABILITY_ZONE_RECENTLY_MOVED, RB_ZONEID_RECENTLY_MOVED},
    {RB_ABILITY_ZONE_LOOKED_AT_REMAINING, RB_ZONEID_LOOKED_AT_REMAINING},
    {RB_ABILITY_ZONE_EMPTY_AREA, RB_ZONEID_EMPTY_AREA},
    {RB_ABILITY_ZONE_SAME_AREA, RB_ZONEID_SAME_AREA},
    {RB_ABILITY_ZONE_UNDER_MEMBER, RB_ZONEID_UNDER_MEMBER},
    {RB_ABILITY_ZONE_LOOKED_AT, RB_ZONEID_LOOKED_AT}
};

RbZoneId rb_zone_id_from_ability_zone(RbAbilityZone ability_zone) {
    for (size_t i = 0; i < sizeof(rb_ability_zone_pairs) / sizeof(rb_ability_zone_pairs[0]); ++i) {
        if (rb_ability_zone_pairs[i].ability == ability_zone) return rb_ability_zone_pairs[i].core;
    }
    return RB_ZONEID_UNKNOWN;
}

int rb_zone_id_to_ability_zone(RbZoneId z, RbAbilityZone *out_ability_zone) {
    if (!out_ability_zone) return -1;
    switch (z) {
        case RB_ZONEID_WAITROOM: z = RB_ZONEID_DISCARD; break;
        case RB_ZONEID_ENERGY_ZONE: z = RB_ZONEID_ENERGY; break;
        case RB_ZONEID_SUCCESS_ZONE: z = RB_ZONEID_SUCCESS_LIVE_ZONE; break;
        default: break;
    }
    for (size_t i = 0; i < sizeof(rb_ability_zone_pairs) / sizeof(rb_ability_zone_pairs[0]); ++i) {
        if (rb_ability_zone_pairs[i].core == z) {
            *out_ability_zone = rb_ability_zone_pairs[i].ability;
            return 0;
        }
    }
    return -1;
}

/* Zone names, canonical wire spellings. The entries section 4 defines:
 * stage 4.4, hand 4.11, deck 4.8 (deck_top and deck_bottom are positions
 * within it, 4.8.2), discard/waitroom 4.12, energy/energy_zone 4.7 (4.7.4:
 * plain 'energy' means the energy zone's cards), energy_deck 4.9,
 * live_card_zone 4.6, success_zone/success_live_zone 4.10, under_member
 * 4.5.5, exclusion_zone 4.13, resolution 4.14. Entries with no section here
 * -- looked_at, revealed_cards, selected_cards, those_cards, preceding_moved,
 * recently_moved, empty_area, same_area, live_total -- are engine
 * pseudo-zones rather than rulebook zones.
 */
static const struct {
    RbZoneId id;
    const char *name;
} rb_zone_names[] = {
    {RB_ZONEID_STAGE, "stage"},
    {RB_ZONEID_HAND, "hand"},
    {RB_ZONEID_DECK, "deck"},
    {RB_ZONEID_DECK_TOP, "deck_top"},
    {RB_ZONEID_DECK_BOTTOM, "deck_bottom"},
    {RB_ZONEID_DECK_TOP_OR_BOTTOM, "deck_top_or_bottom"},
    {RB_ZONEID_DISCARD, "discard"},
    {RB_ZONEID_WAITROOM, "waitroom"},
    {RB_ZONEID_ENERGY, "energy"},
    {RB_ZONEID_ENERGY_ZONE, "energy_zone"},
    {RB_ZONEID_ENERGY_DECK, "energy_deck"},
    {RB_ZONEID_SUCCESS_ZONE, "success_zone"},
    {RB_ZONEID_LIVE_CARD_ZONE, "live_card_zone"},
    {RB_ZONEID_SUCCESS_LIVE_ZONE, "success_live_zone"},
    {RB_ZONEID_EMPTY_AREA, "empty_area"},
    {RB_ZONEID_SAME_AREA, "same_area"},
    {RB_ZONEID_UNDER_MEMBER, "under_member"},
    {RB_ZONEID_LOOKED_AT, "looked_at"},
    {RB_ZONEID_LOOKED_AT_REMAINING, "looked_at_remaining"},
    {RB_ZONEID_REVEALED_CARDS, "revealed_cards"},
    {RB_ZONEID_SELECTED_CARDS, "selected_cards"},
    {RB_ZONEID_THOSE_CARDS, "those_cards"},
    {RB_ZONEID_PRECEDING_MOVED, "preceding_moved"},
    {RB_ZONEID_RECENTLY_MOVED, "recently_moved"},
    {RB_ZONEID_FRONT, "front"},
    {RB_ZONEID_LIVE_TOTAL, "live_total"},
    {RB_ZONEID_RESOLUTION, "resolution"},
    {RB_ZONEID_EXCLUSION_ZONE, "exclusion_zone"},
    {RB_ZONEID_UNKNOWN, "unknown"}
};

/* ── ZoneId::from_str ALIAS table (types.rs:755-786) ─────────────────────────
   Every wire string Rust's `ZoneId::from_str` accepts that is NOT itself the
   canonical `as_str()` of the variant it decodes to.

   These MUST be consulted before rb_zone_names: a wire string that is BOTH an
   alias and some variant's canonical as_str() has to resolve the way Rust's
   match does.

   CORRECTED 2026-12-20: the `energy_zone -> Energy` row was STALE. Current
   Rust (core/types.rs:868-869) has TWO arms --
       "energy" => Some(ZoneId::Energy),
       "energy_zone" => Some(ZoneId::EnergyZone),
   with a comment saying the round trip must hold.  The row was written when
   from_str still had `"energy" | "energy_zone" => Energy`; keeping it made
   rb_zone_id_from_str disagree with rb_ability_zone_from_str on the very
   string, which is what parity_enums' corpus cross-check measures.  The two
   variants are the same PHYSICAL zone, which rb_zone_equivalent already
   declares for call sites that accept either.

   The four rows below are the complete alias set -- one per `"a" | "b"` arm in
   Rust's from_str:
     "stage" | "ステージ"              -> Stage
     "success_live_zone" | "success_live_card_zone" -> SuccessLiveZone
     "under_member" | "under"           -> UnderMember
     "resolution" | "resolution_zone"   -> Resolution
   A further alias arm would be a silent mis-decode here exactly as it would be
   in Rust: the string would fall through to the `_ => Unknown` arm. */
/* Rule sections for the four rows: ステージ = Stage (4.4),
 * success_live_card_zone = SuccessLiveZone (4.10), under = UnderMember
 * (4.5.5), resolution_zone = Resolution (4.14).
 */
static const struct {
    const char *alias;
    RbZoneId    id;
} rb_zone_id_aliases[] = {
    { "ステージ",                RB_ZONEID_STAGE },
    { "success_live_card_zone",  RB_ZONEID_SUCCESS_LIVE_ZONE },
    { "under",                   RB_ZONEID_UNDER_MEMBER },
    { "resolution_zone",         RB_ZONEID_RESOLUTION }
};
#define N_RB_ZONE_ID_ALIASES (sizeof(rb_zone_id_aliases) / sizeof(rb_zone_id_aliases[0]))

RbZoneId rb_zone_id_from_str(const char *s) {
    if (!s) return RB_ZONEID_UNKNOWN;
    for (size_t i = 0; i < N_RB_ZONE_ID_ALIASES; ++i) {
        if (!strcmp(s, rb_zone_id_aliases[i].alias)) return rb_zone_id_aliases[i].id;
    }
    for (size_t i = 0; i < sizeof(rb_zone_names) / sizeof(rb_zone_names[0]); ++i) {
        if (!strcmp(s, rb_zone_names[i].name)) return rb_zone_names[i].id;
    }
    /* Rust's `_ => ZoneId::Unknown` arm (types.rs:784). Total by design: this
       is a decode table with a deliberate default, not a fallible parser. */
    return RB_ZONEID_UNKNOWN;
}

const char *rb_zone_id_as_str(RbZoneId z) {
    for (size_t i = 0; i < sizeof(rb_zone_names) / sizeof(rb_zone_names[0]); ++i) {
        if (rb_zone_names[i].id == z) return rb_zone_names[i].name;
    }
    return "unknown";
}

/* The two pairs that name one physical zone: discard/waitroom are 控え室
 * (4.12) and energy/energy_zone are エネルギー置き場 (4.7).
 */
int rb_zone_equivalent(RbZoneId a, RbZoneId b) {
    return a == b ||
        (a == RB_ZONEID_DISCARD && b == RB_ZONEID_WAITROOM) ||
        (a == RB_ZONEID_WAITROOM && b == RB_ZONEID_DISCARD) ||
        (a == RB_ZONEID_ENERGY && b == RB_ZONEID_ENERGY_ZONE) ||
        (a == RB_ZONEID_ENERGY_ZONE && b == RB_ZONEID_ENERGY);
}

/* ZoneId::matches_source (types.rs:981-990): a generic 'deck' request matches
 * the main deck and its top/bottom positions, because all of them are the
 * deck of Rule 4.8; discard and waitroom are one zone (4.12).
 */
int rb_zone_matches_source(RbZoneId zone, const char *source) {
    RbZoneId requested = rb_zone_id_from_str(source);
    switch (requested) {
        case RB_ZONEID_DECK:
            return zone == RB_ZONEID_DECK || zone == RB_ZONEID_DECK_TOP ||
                   zone == RB_ZONEID_DECK_BOTTOM;
        case RB_ZONEID_DECK_TOP:
            return zone == RB_ZONEID_DECK_TOP;
        case RB_ZONEID_DECK_BOTTOM:
            return zone == RB_ZONEID_DECK_BOTTOM;
        case RB_ZONEID_DISCARD:
        case RB_ZONEID_WAITROOM:
            return zone == RB_ZONEID_DISCARD || zone == RB_ZONEID_WAITROOM;
        default:
            return zone == requested;
    }
}

/* ZoneId::matches_dest (types.rs:899-901) -- the DESTINATION twin of
   rb_zone_matches_source, and deliberately NOT the same rule.

   The asymmetry is the whole point of the pair being two functions:
   matches_source widens the generic `deck` to its subzones (a card milled off
   the top of the deck is still "placed from the deck"), but matches_dest must
   NOT, because a condition asking to place a card INTO the deck must not fire
   for a move into one specific subzone. So this is a plain
   `equivalent(from_str(dest))` with no per-zone widening at all.

   Returns 0 (false) for a NULL destination, matching Rust's
   `ZoneId::from_str(dest)` on a `&str` — a NULL cannot name a zone, so it
   cannot be equivalent to one. */
int rb_zone_matches_dest(RbZoneId zone, const char *dest) {
    if (!dest) return 0;
    return rb_zone_equivalent(zone, rb_zone_id_from_str(dest));
}

/* Phase::is_live_phase (types.rs:187-196) -- the single definition of the
   "live window": both live-card-set phases, both performances, and the victory
   determination that closes them.

   Rust keeps this as ONE `matches!` precisely because the negation was
   hand-written out in full at ability/condition/state.rs (`before_live`, as
   five separate `!matches!` clauses) and drifted when a sixth live phase was
   added: the positive sites got updated and the silent negation kept the old
   answer. Use this for BOTH polarities; never re-list the variants. */
/* The five variants are exactly the sub-phases of the live phase in Rule
 * 8.1.2: both live-card-set phases (8.2), both performance phases (8.3) and
 * the live victory determination (8.4).
 */
int rb_phase_is_live_phase(int phase) {
    switch (phase) {
        case RB_PHASE_LIVE_SET:
        case RB_PHASE_LIVE_SET_SECOND:
        case RB_PHASE_PERFORMANCE:
        case RB_PHASE_PERFORMANCE_SECOND:
        case RB_PHASE_VICTORY:
            return 1;
        default:
            return 0;
    }
}

int rb_effect_data_amount(const RbEffectData *d, int16_t *out_amount) {
    if (!d || !out_amount) return 0;
    switch (d->kind) {
        case RB_EFFECT_DATA_SINGLE_CARD:
            *out_amount = d->value.single_card.amount;
            return 1;
        case RB_EFFECT_DATA_ALL_CARDS:
            *out_amount = d->value.all_cards.amount;
            return 1;
        default:
            return 0;
    }
}

/* ══════════════════════════════════════════════════════════════════════════
   engine/src/core/constants.rs — the numeric helpers that did NOT survive the
   port as inline header macros.

   rb_saturate_u8 / rb_saturate_i16 already exist as `static inline` in
   rabuka.h; everything below was simply absent, so every call site spelled the
   arithmetic out longhand and the two failure modes the Rust doc comments call
   out by name were live: a truncating cast that wraps past a bound, and an
   out-of-range score that becomes an arbitrary number and then WINS a
   comparison it should have lost.
   ══════════════════════════════════════════════════════════════════════════ */

/* score_to_i32 (constants.rs:46-51) — narrow a score-space f64 to i32 by
   TRUNCATION, saturating out-of-range and non-finite inputs.

   The NaN guard comes first and is not redundant with the clamp: every
   comparison against NaN is false, so an unclamped NaN would slip past a
   range check and then land on 0 on one path and an arbitrary value on
   another. Rust's `as i32` is saturating; a C cast is undefined, so the
   clamp has to happen in f64 space before the narrowing. */
int rb_score_to_i32(double v) {
    if (v != v) return 0;                       /* NaN */
    if (v >= 2147483647.0) return 2147483647;
    if (v <= -2147483648.0) return -2147483647 - 1;
    return (int)v;                              /* truncates toward zero */
}

/* score_to_i32_rounded (constants.rs:61-75) — same contract, round-to-nearest
   first, and DISTINCT from rb_score_to_i32 on purpose.

   The crate has two different narrowing idioms, `(x * f).round() as i32` and a
   bare `x as i32`, and they disagree on half-values. Pick the one that
   matches the call site; this is the `round()` one. Rust spells it
   round-half-away-from-zero (`f64::round`), which is sign-symmetric add-0.5
   followed by the truncating cast — so -0.5 goes to -1, not to 0. */
int rb_score_to_i32_rounded(double v) {
    if (v != v) return 0;                       /* NaN */
    double half_away = (v >= 0.0) ? (v + 0.5) : (v - 0.5);
    if (half_away >= 2147483647.0) return 2147483647;
    if (half_away <= -2147483648.0) return -2147483647 - 1;
    return (int)half_away;
}

/* These two helpers are the two continuous-effect layers of Rule 9.9.1: a
 * printed stat plus an additive modifier is the base (9.9.1.1) plus the
 * additive layer (9.9.1.5), while a SET override standing in for the printed
 * value is the SET layer (9.9.1.4) followed by the additive one (9.9.1.5).
 */
/* effective_stat (constants.rs:87-89) — a PRINTED u8 stat plus its modifier,
   saturating to u8. The `printed + modifier` chain that condition evaluation
   and cost math all spell out. */
uint8_t rb_effective_stat(uint8_t printed, int16_t modifier) {
    return rb_saturate_u8((int)printed + (int)modifier);
}

/* overridden_stat (constants.rs:102-104) — the SIBLING of rb_effective_stat for
   the other case: a figure that already has an absolute set-override standing
   in for its printed value.

   Kept separate rather than folded in because the two inputs are not the same
   kind of number. A printed stat is a u8 — it came off the card. A set
   override is a modifier i16: 「ブレードの値が5になる」 stores whatever the
   ability said, and it stacks additively on top like any other modifier. */
uint8_t rb_overridden_stat(int16_t set, int16_t modifier) {
    return rb_saturate_u8((int)set + (int)modifier);
}

/* floored_cost (constants.rs:116-118) — effective playable cost with the
   floor-at-1 of the baton-touch price formula: `(base + modifier).max(1)`.

   The canonical home for a formula that core/player.rs (the payment itself),
   game_setup.rs (the estimates) and turn/phases.rs (the double-baton path)
   previously each spelled three different ways, with `as u8` wrapping in one
   and `try_from(..).unwrap_or(0)` in another. Saturates rather than wraps. */
uint8_t rb_floored_cost(uint8_t base, int16_t modifier) {
    uint8_t v = rb_saturate_u8((int)base + (int)modifier);
    return v < 1 ? 1 : v;
}

/* count_u32 (constants.rs:347-349) — widen a count to u32, saturating at the
   top. The old `as u32` on a huge count produced a value that then collided
   with nothing and silently failed to match its own entry. */
uint32_t rb_count_u32(size_t v) {
    return (v > (size_t)UINT32_MAX) ? UINT32_MAX : (uint32_t)v;
}

/* id_u32 (constants.rs:357-359) — widen an i16 identifier to u32 for hash
   keys, FLOORING at zero.

   Card and ability indices are non-negative by construction; the old `as u32`
   on a negative value produced a huge key instead, which then matched nothing. */
uint32_t rb_id_u32(int16_t v) {
    return (v < 0) ? 0u : (uint32_t)v;
}

/* f32_count (constants.rs:501-512) — saturating f64 -> f32.

   A plain `(float)` cast turns an out-of-range density into an infinity, which
   then propagates through the feature vector as a NaN rather than as a
   saturated 1.0. */
float rb_f32_count(double v) {
    float narrowed = (float)v;
    if (narrowed == narrowed && narrowed <= 3.40282346638528859812e+38f &&
        narrowed >= -3.40282346638528859812e+38f) {
        return narrowed;
    }
    if (v != v) return 0.0f;                    /* NaN */
    return (v > 0.0) ? 3.40282346638528859812e+38f
                     : -3.40282346638528859812e+38f;
}

