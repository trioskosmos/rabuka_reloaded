/* modmap.c — split out of src/core/modifiers.c (R3 mega-file sweep, 2027-01-02):
   the sparse modifier tables (RbModMap / RbSparseI16) and saturate_modifier.
   Verbatim move of modifiers.c:29-326. */
#include "rabuka_internal.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <limits.h>

int16_t saturate_modifier(int64_t value) {
    if (value > INT16_MAX) return INT16_MAX;
    if (value < INT16_MIN) return INT16_MIN;
    return (int16_t)value;
}

/* ── Sparse modifier tables (see include/rabuka.h) ──────────────────────
   Dynamic open addressing with linear probing and backward-shift deletion.
   Keys are stored as key+1 (0 = empty), so a zeroed RbMods is a valid empty
   set of tables. Capacity is always a power of two (0 or >= 8); `n` never
   exceeds cap/2 after an insert, so a probe chain always meets an empty slot.
   Growth rehashes into a fresh calloc'd slot array; allocation failure is
   reported loudly (never a silent drop). */
#define RB_MODMAP_INIT_CAP 8u
#define RB_MODMAP_MAX_CAP  (1u << 30)

static unsigned rb_map_bits(uint32_t cap) {
    unsigned bits = 0;
    while (((uint32_t)1 << bits) < cap) bits++;
    return bits;
}

static unsigned rb_sparse_hash(int key, unsigned bits) {
    uint32_t x = (uint32_t)(key + 1) * 2654435761u;
    return x >> (32 - bits);
}

void rb_map_oom(const char *kind, uint32_t cap, size_t slot_size) {
    fprintf(stderr, "[ALLOC_FAIL] %s grow slots=%u bytes=%zu\n",
            kind, (unsigned)cap, (size_t)cap * slot_size);
    abort();
}

static void rb_modmap_grow(RbModMap *m, uint32_t newcap) {
    RbModMapSlot *ns = (RbModMapSlot *)calloc((size_t)newcap, sizeof *ns);
    if (!ns) rb_map_oom("RbModMap", newcap, sizeof *ns);
    unsigned nbits = rb_map_bits(newcap);
    uint32_t mask = newcap - 1;
    for (uint32_t i = 0; i < m->cap; i++) {
        uint16_t k1 = m->s[i].k1;
        if (!k1) continue;
        unsigned j = rb_sparse_hash((int)k1 - 1, nbits);
        while (ns[j].k1) j = (j + 1) & mask;
        ns[j] = m->s[i];
    }
    free(m->s);
    m->s = ns;
    m->cap = newcap;
}

static int rb_modmap_index(const RbModMap *m, int key) {
    if (!m || m->cap == 0 || !m->s) return -1;
    unsigned mask = m->cap - 1;
    unsigned nbits = rb_map_bits(m->cap);
    unsigned i = rb_sparse_hash(key, nbits);
    uint16_t k1 = (uint16_t)(key + 1);
    for (;;) {
        uint16_t s = m->s[i].k1;
        if (s == 0) return -1;
        if (s == k1) return (int)i;
        i = (i + 1) & mask;
    }
}

RbModifierEntry *rb_modmap_ref(RbModMap *m, int key) {
    if (!m || key < 0 || key >= 32767) return NULL;
    if (m->cap) {
        int idx = rb_modmap_index(m, key);
        if (idx >= 0) return &m->s[idx].e;
        if ((uint64_t)m->n + 1 > (uint64_t)m->cap / 2) {
            if (m->cap >= RB_MODMAP_MAX_CAP) rb_map_oom("RbModMap", m->cap, sizeof *m->s);
            rb_modmap_grow(m, m->cap * 2);
        }
    } else {
        rb_modmap_grow(m, RB_MODMAP_INIT_CAP);
    }
    unsigned mask = m->cap - 1;
    unsigned nbits = rb_map_bits(m->cap);
    uint16_t k1 = (uint16_t)(key + 1);
    unsigned i = rb_sparse_hash(key, nbits);
    while (m->s[i].k1) {
        if (m->s[i].k1 == k1) return &m->s[i].e;
        i = (i + 1) & mask;
    }
    m->s[i].k1 = k1;
    m->s[i].e.set = 0;
    m->s[i].e.add = 0;
    m->n++;
    return &m->s[i].e;
}

const RbModifierEntry *rb_modmap_get(const RbModMap *m, int key) {
    if (key < 0 || key >= 32767) return NULL;
    int i = rb_modmap_index(m, key);
    return i < 0 ? NULL : &m->s[i].e;
}

void rb_modmap_clear_key(RbModMap *m, int key) {
    if (!m || key < 0 || key >= 32767 || m->cap == 0) return;
    int idx = rb_modmap_index(m, key);
    if (idx < 0) return;
    unsigned mask = m->cap - 1;
    unsigned nbits = rb_map_bits(m->cap);
    unsigned i = (unsigned)idx;
    for (;;) {
        m->s[i].k1 = 0;
        unsigned j = i;
        for (;;) {
            j = (j + 1) & mask;
            uint16_t k1 = m->s[j].k1;
            if (k1 == 0) { m->n--; return; }
            unsigned home = rb_sparse_hash((int)k1 - 1, nbits);
            if (((j - home) & mask) < ((j - i) & mask)) continue;
            m->s[i] = m->s[j];
            i = j;
            break;
        }
    }
}

void rb_modmap_clear(RbModMap *m) {
    if (!m) return;
    /* Keeps the slot array for reuse; entries become empty. */
    if (m->s && m->cap) memset(m->s, 0, (size_t)m->cap * sizeof *m->s);
    m->n = 0;
}

void rb_modmap_free(RbModMap *m) {
    if (!m) return;
    free(m->s);
    m->s = NULL;
    m->n = 0;
    m->cap = 0;
}

void rb_modmap_foreach(const RbModMap *m, RbModMapVisitFn fn, void *ctx) {
    if (!m || !m->s || !fn) return;
    for (uint32_t i = 0; i < m->cap; i++) {
        uint16_t k1 = m->s[i].k1;
        if (!k1) continue;
        fn((int)k1 - 1, &m->s[i].e, ctx);
    }
}

void rb_modmap_copy(RbModMap *dst, const RbModMap *src) {
    if (!dst) return;
    dst->s = NULL; dst->n = 0; dst->cap = 0;
    if (!src || !src->s || src->cap == 0) return;
    RbModMapSlot *ns = (RbModMapSlot *)calloc((size_t)src->cap, sizeof *ns);
    if (!ns) rb_map_oom("RbModMap(copy)", src->cap, sizeof *ns);
    memcpy(ns, src->s, (size_t)src->cap * sizeof *ns);
    dst->s = ns;
    dst->n = src->n;
    dst->cap = src->cap;
}

static void rb_si16_grow(RbSparseI16 *m, uint32_t newcap) {
    RbSi16Slot *ns = (RbSi16Slot *)calloc((size_t)newcap, sizeof *ns);
    if (!ns) rb_map_oom("RbSparseI16", newcap, sizeof *ns);
    unsigned nbits = rb_map_bits(newcap);
    uint32_t mask = newcap - 1;
    for (uint32_t i = 0; i < m->cap; i++) {
        uint16_t k1 = m->s[i].k1;
        if (!k1) continue;
        unsigned j = rb_sparse_hash((int)k1 - 1, nbits);
        while (ns[j].k1) j = (j + 1) & mask;
        ns[j] = m->s[i];
    }
    free(m->s);
    m->s = ns;
    m->cap = newcap;
}

static int rb_si16_index(const RbSparseI16 *m, int key) {
    if (!m || m->cap == 0 || !m->s) return -1;
    unsigned mask = m->cap - 1;
    unsigned nbits = rb_map_bits(m->cap);
    unsigned i = rb_sparse_hash(key, nbits);
    uint16_t k1 = (uint16_t)(key + 1);
    for (;;) {
        uint16_t s = m->s[i].k1;
        if (s == 0) return -1;
        if (s == k1) return (int)i;
        i = (i + 1) & mask;
    }
}

int16_t rb_si16_get(const RbSparseI16 *m, int key, int16_t def) {
    if (key < 0 || key >= 32767) return def;
    int i = rb_si16_index(m, key);
    return i < 0 ? def : m->s[i].val;
}

void rb_si16_set(RbSparseI16 *m, int key, int16_t val, int16_t def) {
    if (!m || key < 0 || key >= 32767) return;
    int idx = rb_si16_index(m, key);
    if (idx >= 0) {
        if (val == def) {
            /* erase with backward shift */
            unsigned mask = m->cap - 1;
            unsigned nbits = rb_map_bits(m->cap);
            unsigned hole = (unsigned)idx;
            for (;;) {
                m->s[hole].k1 = 0;
                unsigned j = hole;
                for (;;) {
                    j = (j + 1) & mask;
                    uint16_t jk = m->s[j].k1;
                    if (jk == 0) { m->n--; return; }
                    unsigned home = rb_sparse_hash((int)jk - 1, nbits);
                    if (((j - home) & mask) < ((j - hole) & mask)) continue;
                    m->s[hole] = m->s[j];
                    hole = j;
                    break;
                }
            }
        }
        m->s[idx].val = val;
        return;
    }
    if (val == def) return; /* default is the absent value */
    if (!m->cap) {
        rb_si16_grow(m, RB_MODMAP_INIT_CAP);
    } else if ((uint64_t)m->n + 1 > (uint64_t)m->cap / 2) {
        if (m->cap >= RB_MODMAP_MAX_CAP) rb_map_oom("RbSparseI16", m->cap, sizeof *m->s);
        rb_si16_grow(m, m->cap * 2);
    }
    unsigned mask = m->cap - 1;
    unsigned nbits = rb_map_bits(m->cap);
    uint16_t k1 = (uint16_t)(key + 1);
    unsigned i = rb_sparse_hash(key, nbits);
    while (m->s[i].k1) i = (i + 1) & mask;
    m->s[i].k1 = k1;
    m->s[i].val = val;
    m->n++;
}

void rb_si16_add(RbSparseI16 *m, int key, int delta, int16_t def) {
    int v = (int)rb_si16_get(m, key, def) + delta;
    rb_si16_set(m, key, saturate_modifier(v), def);
}

void rb_si16_clear_key(RbSparseI16 *m, int key) {
    if (!m || key < 0 || key >= 32767 || m->cap == 0) return;
    int idx = rb_si16_index(m, key);
    if (idx < 0) return;
    unsigned mask = m->cap - 1;
    unsigned nbits = rb_map_bits(m->cap);
    unsigned i = (unsigned)idx;
    for (;;) {
        m->s[i].k1 = 0;
        unsigned j = i;
        for (;;) {
            j = (j + 1) & mask;
            uint16_t k1 = m->s[j].k1;
            if (k1 == 0) { m->n--; return; }
            unsigned home = rb_sparse_hash((int)k1 - 1, nbits);
            if (((j - home) & mask) < ((j - i) & mask)) continue;
            m->s[i] = m->s[j];
            i = j;
            break;
        }
    }
}

void rb_si16_clear(RbSparseI16 *m) {
    if (!m) return;
    if (m->s && m->cap) memset(m->s, 0, (size_t)m->cap * sizeof *m->s);
    m->n = 0;
}

void rb_si16_free(RbSparseI16 *m) {
    if (!m) return;
    free(m->s);
    m->s = NULL;
    m->n = 0;
    m->cap = 0;
}

void rb_si16_foreach(const RbSparseI16 *m, RbSi16VisitFn fn, void *ctx) {
    if (!m || !m->s || !fn) return;
    for (uint32_t i = 0; i < m->cap; i++) {
        uint16_t k1 = m->s[i].k1;
        if (!k1) continue;
        fn((int)k1 - 1, m->s[i].val, ctx);
    }
}

void rb_si16_copy(RbSparseI16 *dst, const RbSparseI16 *src) {
    if (!dst) return;
    dst->s = NULL; dst->n = 0; dst->cap = 0;
    if (!src || !src->s || src->cap == 0) return;
    RbSi16Slot *ns = (RbSi16Slot *)calloc((size_t)src->cap, sizeof *ns);
    if (!ns) rb_map_oom("RbSparseI16(copy)", src->cap, sizeof *ns);
    memcpy(ns, src->s, (size_t)src->cap * sizeof *ns);
    dst->s = ns;
    dst->n = src->n;
    dst->cap = src->cap;
}
