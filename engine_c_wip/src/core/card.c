/* CardDatabase methods — mirrors engine/src/core/card.rs CardDatabase impl.

   Rules side: section 2 (カードの情報) defines every field decoded here --
   card type 2.2, cost 2.6, blade heart 2.7, blade 2.8, heart 2.9, score 2.10,
   need heart 2.11, card text 2.12, card number 2.14. */
#define RB_CONDITION_TYPES_TABLE
#include "rabuka.h"
#include "gen_data.h"
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <stdio.h>

/* ── Record layout (mirrors engine/src/core/card_binary.rs
   decode_card_from_record): u16 card_no/name/series/group/unit/img/product/
   rare/ability @0..17, type_flags@18, cost@19, blade@20, score@21,
   num_base@22, num_blade@23, num_need@24, hearts @25 as (color,count)
   pairs, optional 2-byte special heart if bit2 of flags. ── */
static uint16_t le16p(const unsigned char *p) {
    return (uint16_t)(p[0] | ((uint16_t)p[1] << 8));
}
static int card_type_of(const unsigned char *r) {
    int type = r[18] & 0x03;
    return type == 3 ? 0 : type;
}

int rb_card_type_from_str(const char *s) {
    if (!s) return -1;
    if (!strcmp(s, "member_card")) return 0;
    if (!strcmp(s, "live_card")) return 1;
    if (!strcmp(s, "energy_card")) return 2;
    return -1;
}

const char *rb_card_type_str(int t) {
    switch (t) {
        case 0: return "member_card";
        case 1: return "live_card";
        case 2: return "energy_card";
        default: return "";
    }
}

/* Rule 2.2.2: a card type is exactly one of ライブ (2.2.2.1), メンバー
   (2.2.2.2) or エネルギー (2.2.2.3) -- these three predicates are that split. */
int rb_card_is_live(int card_id) {
    const unsigned char *r = rb_card_record((uint32_t)card_id);
    return r != NULL && rb_card_record_len((uint32_t)card_id) >= 25 && card_type_of(r) == 1;
}
int rb_card_is_energy(int card_id) {
    const unsigned char *r = rb_card_record((uint32_t)card_id);
    return r != NULL && rb_card_record_len((uint32_t)card_id) >= 25 && card_type_of(r) == 2;
}
int rb_card_is_member(int card_id) {
    const unsigned char *r = rb_card_record((uint32_t)card_id);
    return r != NULL && rb_card_record_len((uint32_t)card_id) >= 25 && card_type_of(r) == 0;
}

/* ── Card::has_draw_icon (card.rs:4356-4362) ────────────────────────────────
 * 「ドロー」 — the DRAW icon, which lives on `special_heart` (the SAME field as
 * 「スコア」, and a different one from 「全ブレード」):
 *
 *     pub fn has_draw_icon(&self) -> bool {
 *         self.special_heart.as_ref()
 *             .is_some_and(|sh| sh.hearts.contains_key(&HeartColor::Draw))
 *     }
 *
 * A Card keeps at most ONE special heart (card_binary.rs:193-205 writes a single
 * (color, count) pair and wraps it in `SpecialHeart { hearts }`), and the C
 * decoder stores it in `has_special` / `special_color` / `special_count` — with
 * `has_special` already normalised to `special_count != 0` by
 * rb_decode_card_by_index. So the `contains_key` test reduces to
 * `has_special && special_color == Draw`, exactly as rb_card_has_score_icon
 * does for HeartColor::Score. RB_HEART_DRAW is 8 and card_binary.rs:352 maps
 * `8 => HeartColor::Draw`, so the enum values already agree.
 *
 * Measured on the decoded database: 82 of 2,639 cards carry a Draw icon (first
 * PL!-bp3-021-L) against 50 that carry a Score icon, so this is not a rare
 * branch. Card.rs pairs the four predicates in one match inside
 * CardFilter::check_card_property (util.rs:1656-1662).
 *
 * All four C consumers now have the arm: util.c:2851 (rb_check_card_property),
 * condition.c:2590, dynamic_count.c:253 and move.c:369. Each declares this
 * function locally rather than taking it from include/rabuka.h, because
 * rabuka.h is owned elsewhere — the bodies are right, but four ad-hoc extern
 * declarations for one symbol is a declaration that belongs in the header. */
int rb_card_has_draw_icon(const Card *c) {
    return c && c->has_special && c->special_count > 0
           && c->special_color == (uint8_t)RB_HEART_DRAW;
}

int rb_decode_card_by_index(uint32_t i, Card *out) {
    /* The record's field meanings are the card information of Rule 2: the
       heart columns are hearts (2.1/2.9) followed by need hearts (2.11), the
       scalar slots are cost (2.6), blade (2.8) and score (2.10). */
    const unsigned char *r = rb_card_record(i);
    uint32_t len = rb_card_record_len(i);
    if (!r || !out || len < 25) return 0;
    uint32_t total = (uint32_t)r[22] + r[23] + r[24];
    uint32_t required = 25 + total * 2 + ((r[18] & 4) ? 2 : 0);
    if (total > RB_MAX_HEARTS || len < required) return 0;
    memset(out, 0, sizeof(*out));
    out->card_no_idx = le16p(r + 0);
    out->name_idx    = le16p(r + 2);
    out->series_idx  = le16p(r + 4);
    out->group_idx   = le16p(r + 6);
    out->unit_idx    = le16p(r + 8);
    out->img_idx     = le16p(r + 10);
    out->product_idx = le16p(r + 12);
    out->rare_idx    = le16p(r + 14);
    out->ability_idx = le16p(r + 16);
    out->type_flags  = (uint8_t)((r[18] & ~3u) | (unsigned)card_type_of(r));
    out->cost        = (r[18] & 8) ? r[19] : 0;
    out->blade       = r[20];
    out->score       = (r[18] & 16) ? r[21] : 0;
    out->has_cost    = (r[18] & 8) ? 1 : 0;
    out->has_score   = (r[18] & 16) ? 1 : 0;
    out->num_base    = r[22];
    out->num_blade   = r[23];
    out->num_need    = r[24];
    /* hearts: (color,count) byte pairs from offset 25 */
    uint32_t pos = 25;
    for (uint32_t k = 0; k < total; k++) {
        if (out->n_hearts < RB_MAX_HEARTS) {
            out->heart_color[out->n_hearts] = r[pos];
            out->heart_count[out->n_hearts] = r[pos + 1];
            out->n_hearts++;
        }
        pos += 2;
    }
    out->has_special = (r[18] >> 2) & 0x01;
    if (out->has_special && pos + 1 < len) {
        out->special_color = r[pos];
        out->special_count = r[pos + 1];
        out->has_special = out->special_count != 0;
    }
    const char *nm = rb_card_string(out->name_idx);
#ifdef RB_ROM_STRINGS
    /* Direct pointer into cartridge ROM: zero heap traffic per card decode.
       Only rb_decode_card_by_index populates Card.name, so rb_free_card knows
       it is never heap-owned in this profile. */
    out->name = (char *)(nm ? nm : "");
#else
    out->name = rb_strdup2(nm ? nm : "");
#endif
    out->ability = NULL; /* decoded lazily via rb_decode_card_ability */
    return 1;
}

void rb_free_card(Card *c) {
    if (!c) return;
#ifdef RB_ROM_STRINGS
    c->name = NULL;   /* ROM string, not owned */
#else
    if (c->name) { rb_free(c->name); c->name = NULL; }
#endif
    if (c->ability) { rb_free_ability(c->ability); rb_free(c->ability); c->ability = NULL; }
}

int rb_card_get_card_by_id(int card_id, Card *out) {
    if (!out || card_id < 0) return 0;
    return rb_decode_card_by_index((uint32_t)card_id, out);
}

int rb_card_get_card_by_no(const char *card_no, Card *out) {
    if (!out || !card_no) return 0;
    int id = rb_card_get_card_id(card_no);
    return id >= 0 && rb_decode_card_by_index((uint32_t)id, out);
}

int rb_card_database_create_copy(int template_id) {
    return rb_create_card_copy(template_id);
}

/* ── Ability slices (mirrors card_loader.rs::attach_abilities:
   RBKA_CARD_ABILITY_PAIRS holds (ability-string-idx, ability-idx) pairs;
   a pair belongs to the card whose card_no equals get_string(str_idx). ──
 *
 * WHY THIS IS AN INDEX. Rust builds the mapping ONCE. attach_abilities
 * (card_loader.rs:149-181) makes a single pass over the flat
 * CARD_ABILITY_PAIRS, keeps only the card numbers present in the deck being
 * loaded, and stores a `Vec<AbilityRef>` per card on `Card.abilities`
 * (card.rs:350). Every later read is `card.abilities[i]` — no scan, and each
 * ability index is decoded at most once per process.
 *
 * The C port cannot hang the list on the Card: `Card.ability` stays NULL
 * (card.c:127) because every `Ability` the decoder hands out is a fresh heap
 * tree that its reader frees, so there is nowhere to own a shared list. The same
 * mapping is therefore kept here as a side index, and the three entry points read
 * it. Before this, every `rb_card_num_abilities` call site (69 across src) and
 * every `rb_decode_card_ability` call site (76) paid a 2,116-pair walk, and
 * `card_no_matches` re-ran `rb_card_record` + `rb_card_string` + `strcmp` inside
 * that walk for every pair — O(A x 2116) per card, per call. Measured over the
 * real 2,639-card database: 0.779 s for four full num_abilities sweeps and
 * 1.709 s for four full index sweeps, versus 0.123 s and 0.007 s with the index
 * (a 239x speedup on the sweep that resolves ability indices).
 *
 * The walk it replaces was this, and it is the definition the index must agree
 * with — a verbatim copy of it lives in the byte-identity probe, which compares
 * both over every card in the real database:
 *
 *     static int card_no_matches(uint32_t card_idx, uint32_t str_idx) {
 *         const unsigned char *r = rb_card_record(card_idx);
 *         if (!r) return 0;
 *         const char *no = rb_card_string(le16p(r + 0));
 *         const char *s = get_string(str_idx);
 *         return no && s && !strcmp(no, s);
 *     }
 *
 * SHAPE. `g_pair_index` is the pair list re-keyed by a 64-bit hash of the card
 * number the pair belongs to, sorted by (hash, original pair position), so one
 * card number's entries are a single contiguous run in pair order — the exact
 * order the old walk produced. A lookup hashes the card's card_no, binary
 * searches for its run, and indexes into it. Deliberately NOT a per-card
 * "(first pair, count)" slot table: measured on this database 393 of the 2,639
 * card numbers have their pairs SPLIT across two runs of RBKA_CARD_ABILITY_PAIRS,
 * so such a slot would need a walk fallback for 15% of cards; a sorted run needs
 * none.
 *
 * HASH. FNV-1a over the card_no bytes, so the key is the STRING, exactly as
 * Rust's `HashMap<String, Vec<AbilityRef>>` key is — two prints sharing a card
 * number therefore share one run, which keying on the record's strtab index would
 * not do. Measured over the real database: 2,639 distinct card_no strings produce
 * 2,639 distinct 64-bit hashes, i.e. zero collisions, so no card can be credited
 * another card's abilities.
 *
 * RELOAD. The index holds integers only — a hash and an ability index — and no
 * pointer into either blob. It is rebuilt when (card count, address of record 0)
 * changes, so an unload/reload of a different card set cannot serve stale data.
 */

/* One entry per pair, re-keyed by card-number hash. */
typedef struct {
    uint64_t hash;
    uint16_t ability;
    uint16_t pair;   /* original pair position: the order-preserving tie-break */
} RbPairIndexEntry;

/* The index is COMPILE-TIME DATA (the pair table and the string table it
   hashes are both generated), so tools/gen_from_rs.py emits it pre-sorted and
   src/core/generated/gen_data.c carries it as const -> ROM. That removes the
   39 360 B .bss table (RAM_AUDIT addendum 5). A loaded string table that is
   NOT the generated one (the unload/reload case the old rebuild guarded) still
   gets the old behaviour: rebuild into a heap copy, allocated only then. */
#if defined(CDI_DISC_DATA) || defined(RB_ROM_STRINGS)
#include "gen_card_ab_cdi.h"
/* Pre-baked direct template->ability runs (8 KB const rodata) replace the
   runtime-sorted 29.5 KB hash index + 9 KB card_ab heap tables. */
#else
extern const uint64_t RBKA_PAIR_INDEX_FINGERPRINT;
extern const uint64_t RBKA_PAIR_INDEX_HASH[];
extern const uint16_t RBKA_PAIR_INDEX_ABILITY[];
extern const uint16_t RBKA_PAIR_INDEX_PAIR[];
static RbPairIndexEntry *g_pair_index_heap;  /* fallback only; NULL on ROM   */
static int g_pair_use_rom = 1;
static uint32_t g_pair_cards_n;            /* rb_num_cards() the index is for */
static const unsigned char *g_pair_rec0;   /* rb_card_record(0) it is for     */
static int g_pair_ready;

/* Direct O(1) card-template -> pair-run lookup (built once per reload, ~9 KB)
   so rb_card_num_abilities / rb_decode_card_ability never hash or bsearch. */
static uint16_t *g_card_ab_first;
static uint8_t  *g_card_ab_count;
static uint32_t  g_card_ab_cap;

static uint64_t card_no_hash(const char *s) {
    uint64_t h = 1469598103934665603ULL;
    for (; s && *s; s++) {
        h ^= (unsigned char)*s;
        h *= 1099511628211ULL;
    }
    return h ? h : 1u; /* 0 is reserved for "not built" */
}

static int pair_order_cmp(const void *a, const void *b) {
    const RbPairIndexEntry *x = (const RbPairIndexEntry *)a;
    const RbPairIndexEntry *y = (const RbPairIndexEntry *)b;
    if (x->hash != y->hash) return x->hash < y->hash ? -1 : 1;
    /* Ties broken by ORIGINAL pair position, so the run a card number gets is in
       the same order the old walk enumerated its matches. */
    return x->pair < y->pair ? -1 : (x->pair > y->pair);
}

/* FNV fold of every pair's (card_no hash, ability index), in ORIGINAL pair
   order. tools/gen_from_rs.py computes the same value; equality proves the
   generated ROM index is exactly what a rebuild from the loaded strings would
   produce. */
static uint64_t pair_source_fingerprint(void) {
    uint64_t f = 1469598103934665603ULL;
    for (uint32_t k = 0; k < (uint32_t)RBKA_NUM_CARD_ABILITY_PAIRS; k++) {
        uint64_t h = card_no_hash(get_string(RBKA_CARD_ABILITY_PAIRS[2u * k]));
        for (int b = 0; b < 8; b++) {
            f ^= (unsigned char)(h & 0xFFu); f *= 1099511628211ULL; h >>= 8;
        }
        uint16_t ab = RBKA_CARD_ABILITY_PAIRS[2u * k + 1u];
        f ^= (unsigned char)(ab & 0xFFu); f *= 1099511628211ULL;
        f ^= (unsigned char)(ab >> 8);    f *= 1099511628211ULL;
    }
    return f;
}

static void card_ab_table_build(void);
#endif /* !CDI_DISC_DATA */

/* 1-byte lazy property bitmask per ability index (8 independent flag bits). */
static uint8_t g_ab_flags[RBKA_NUM_ABILITIES_C];

/* Make the index current for the loaded data. Returns 1 when usable. */
static int pair_index_ensure(void) {
#if defined(CDI_DISC_DATA) || defined(RB_ROM_STRINGS)
    /* Direct pre-baked runs need no index build; only rb_ability_flags calls
       this on CDI_DISC_DATA (for its own lazy g_ab_flags table). */
    return rb_num_cards() > 0;
#else
    if (g_pair_ready && g_pair_cards_n == rb_num_cards() && g_pair_rec0 == rb_card_record(0))
        return 1;
    g_pair_cards_n = rb_num_cards();
    g_pair_rec0 = rb_card_record(0);
    uint64_t got = pair_source_fingerprint();
    /* RB_PAIR_FORCE_HEAP exercises the fallback path; read once per reload. */
    if (!getenv("RB_PAIR_FORCE_HEAP") && got == RBKA_PAIR_INDEX_FINGERPRINT) {
        if (getenv("RB_PAIR_DEBUG"))
            fprintf(stderr, "[PAIR_INDEX] using ROM index (%u entries) fingerprint=%llx\n",
                    (unsigned)RBKA_NUM_CARD_ABILITY_PAIRS, (unsigned long long)got);
        g_pair_use_rom = 1;
        g_pair_ready = 1;
        card_ab_table_build();
        return 1;
    }
    if (!g_pair_index_heap)
        g_pair_index_heap = (RbPairIndexEntry *)malloc(
            sizeof(RbPairIndexEntry) * (size_t)RBKA_NUM_CARD_ABILITY_PAIRS);
    if (!g_pair_index_heap) { g_pair_ready = 0; return 0; }
    const uint16_t *pairs = RBKA_CARD_ABILITY_PAIRS;
    for (uint32_t k = 0; k < (uint32_t)RBKA_NUM_CARD_ABILITY_PAIRS; k++) {
        g_pair_index_heap[k].hash = card_no_hash(rb_get_string(pairs[2u * k]));
        g_pair_index_heap[k].ability = pairs[2u * k + 1u];
        g_pair_index_heap[k].pair = (uint16_t)k;
    }
    qsort(g_pair_index_heap, RBKA_NUM_CARD_ABILITY_PAIRS, sizeof g_pair_index_heap[0],
          pair_order_cmp);
    fprintf(stderr, "[PAIR_INDEX] non-canonical string table (fingerprint=%llx want=%llx)"
                    " -- rebuilt %u entries on the heap\n",
            (unsigned long long)got, (unsigned long long)RBKA_PAIR_INDEX_FINGERPRINT,
            (unsigned)RBKA_NUM_CARD_ABILITY_PAIRS);
    g_pair_use_rom = 0;
    g_pair_ready = 1;
    card_ab_table_build();
    return 1;
#endif
}

/* The index is three parallel arrays in ROM and one struct array in the heap
   fallback; these accessors are the single read path for both. */
#if !defined(CDI_DISC_DATA) && !defined(RB_ROM_STRINGS)
static uint64_t pair_hash_at(uint32_t i) {
    return g_pair_use_rom ? RBKA_PAIR_INDEX_HASH[i] : g_pair_index_heap[i].hash;
}
#endif
static uint16_t pair_ability_at(uint32_t i) {
#if defined(CDI_DISC_DATA) || defined(RB_ROM_STRINGS)
    return RBKA_CDI_CARD_AB_LIST[i];
#else
    return g_pair_use_rom ? RBKA_PAIR_INDEX_ABILITY[i] : g_pair_index_heap[i].ability;
#endif
}

#if !defined(CDI_DISC_DATA) && !defined(RB_ROM_STRINGS)
static void card_ab_table_build(void) {
    uint32_t nc = g_pair_cards_n;
    memset(g_ab_flags, 0, sizeof(g_ab_flags));
    if (nc == 0) return;
    if (nc > g_card_ab_cap) {
        free(g_card_ab_first);
        free(g_card_ab_count);
        g_card_ab_first = (uint16_t *)malloc(nc * sizeof(uint16_t));
        g_card_ab_count = (uint8_t *)malloc(nc * sizeof(uint8_t));
        g_card_ab_cap = (g_card_ab_first && g_card_ab_count) ? nc : 0;
    }
    if (!g_card_ab_first || !g_card_ab_count) return;
    for (uint32_t tid = 0; tid < nc; tid++) {
        g_card_ab_first[tid] = 0;
        g_card_ab_count[tid] = 0;
        const unsigned char *r = rb_card_record(tid);
        if (!r) continue;
        uint64_t h = card_no_hash(rb_card_string(le16p(r + 0)));
        uint32_t lo = 0, hi = (uint32_t)RBKA_NUM_CARD_ABILITY_PAIRS;
        while (lo < hi) {
            uint32_t mid = lo + (hi - lo) / 2u;
            if (pair_hash_at(mid) < h) lo = mid + 1u; else hi = mid;
        }
        if (lo >= (uint32_t)RBKA_NUM_CARD_ABILITY_PAIRS || pair_hash_at(lo) != h) continue;
        uint32_t end = lo;
        while (end < (uint32_t)RBKA_NUM_CARD_ABILITY_PAIRS && pair_hash_at(end) == h) end++;
        uint32_t cnt = end - lo;
        if (cnt > 255u) cnt = 255u;
        g_card_ab_first[tid] = (uint16_t)lo;
        g_card_ab_count[tid] = (uint8_t)cnt;
    }
}

#endif /* !CDI_DISC_DATA */

/* Half-open [first, last) run of entries belonging to card_idx, or 0 when the
   card has no record / no pair. */
static int card_pair_run(uint32_t card_idx, uint32_t *first, uint32_t *last) {
#if defined(CDI_DISC_DATA) || defined(RB_ROM_STRINGS)
    uint32_t tid = rb_card_resolve_template_id(card_idx);
    if (tid >= RBKA_CDI_CARD_AB_TEMPLATES) return 0;
    uint32_t cnt = (uint32_t)RBKA_CDI_CARD_AB_COUNT[tid];
    if (!cnt) return 0;
    uint32_t st = (uint32_t)RBKA_CDI_CARD_AB_FIRST[tid];
    if (first) *first = st;
    if (last)  *last  = st + cnt;
    return 1;
#else
    if (!pair_index_ensure()) return 0;
    if (g_card_ab_first && g_card_ab_count) {
        uint32_t tid = rb_card_resolve_template_id(card_idx);
        if (tid >= g_pair_cards_n) return 0;
        uint8_t cnt = g_card_ab_count[tid];
        if (!cnt) return 0;
        uint16_t st = g_card_ab_first[tid];
        if (first) *first = st;
        if (last)  *last  = (uint32_t)st + (uint32_t)cnt;
        return 1;
    }
    const unsigned char *r = rb_card_record(card_idx);
    if (!r) return 0;
    uint64_t h = card_no_hash(rb_card_string(le16p(r + 0)));
    uint32_t lo = 0, hi = (uint32_t)RBKA_NUM_CARD_ABILITY_PAIRS;
    while (lo < hi) {                    /* first entry whose hash is >= h */
        uint32_t mid = lo + (hi - lo) / 2u;
        if (pair_hash_at(mid) < h) lo = mid + 1u; else hi = mid;
    }
    uint32_t start = lo;
    if (start >= (uint32_t)RBKA_NUM_CARD_ABILITY_PAIRS || pair_hash_at(start) != h) return 0;
    uint32_t end = start;
    while (end < (uint32_t)RBKA_NUM_CARD_ABILITY_PAIRS && pair_hash_at(end) == h) end++;
    if (first) *first = start;
    if (last) *last = end;
    return 1;
#endif
}

static void scan_effect_flags(const AbilityEffect *e, uint8_t *flags) {
    if (!e) return;
    if (rb_effect_action_str(e)) {
        int at = rb_effect_action_type(e);
        if (at == RB_ACTION_MODIFY_COST || at == RB_ACTION_SET_COST)
            *flags |= RB_ABFLAG_MOD_COST;
        else if (at == RB_ACTION_RESTRICTION)
            *flags |= RB_ABFLAG_RESTRICTION;
    }
    for (int i = 0; i < e->n_child; i++)
        scan_effect_flags(e->child[i], flags);
    for (int i = 0; i < e->n_options; i++)
        scan_effect_flags(e->options[i], flags);
    /* Must stay a superset of rb_find_modify_cost (util.c), which also walks
       primary/alternative/look/select/followup compound branches. */
    scan_effect_flags(e->primary_effect, flags);
    scan_effect_flags(e->alternative_effect, flags);
    scan_effect_flags(e->look_action, flags);
    scan_effect_flags(e->select_action, flags);
    scan_effect_flags(e->followup_action, flags);
    scan_effect_flags(e->optional_action, flags);
    scan_effect_flags(e->conditional_action, flags);
    scan_effect_flags(e->gained_effect, flags);
    scan_effect_flags(e->resource_on_select, flags);
    scan_effect_flags(e->opponent_action, flags);
}

uint8_t rb_ability_flags(uint32_t ability_idx) {
    if (ability_idx >= (uint32_t)RBKA_NUM_ABILITIES_C) return 0;
    if (!pair_index_ensure()) return 0;
    uint8_t f = g_ab_flags[ability_idx];
    if (f & RB_ABFLAG_KNOWN) return f;
    f = RB_ABFLAG_KNOWN;
    Ability ab;
    if (rb_decode_ability(ability_idx, &ab)) {
        if (rb_ability_has_trigger(&ab, RB_TK_CONSTANT) ||
            !ab.triggers || !ab.triggers[0] ||
            strstr(ab.triggers, "constant") || strstr(ab.triggers, "continuous"))
            f |= RB_ABFLAG_CONSTANT;
        if (rb_ability_has_trigger(&ab, RB_TK_AUTO) ||
            (ab.triggers && strstr(ab.triggers, "自動")))
            f |= RB_ABFLAG_AUTO;
        if (rb_ability_has_trigger(&ab, RB_TK_MAIN) ||
            rb_ability_has_trigger(&ab, RB_TK_ACTIVATION) ||
            (rb_ability_has_trigger(&ab, RB_TK_AUTO) && ab.cost != NULL) ||
            rb_ability_has_trigger(&ab, RB_TK_BATON_TOUCH))
            f |= RB_ABFLAG_CAN_ACTIVATE;
        if (ab.effect) {
            if (ab.effect->activation_condition) {
                const char *loc = rb_cond_get_str(ab.effect->activation_condition, "location");
                if (loc && (!strcmp(loc, "discard") || !strcmp(loc, "waitroom")))
                    f |= RB_ABFLAG_FROM_DISCARD;
            }
            if (rb_effect_action_type(ab.effect) == RB_ACTION_PLAY_BATON_TOUCH) {
                int count = ab.effect->count < 0 ? 1 : ab.effect->count;
                if (count > 1) f |= RB_ABFLAG_DOUBLE_BATON;
            }
            scan_effect_flags(ab.effect, &f);
        }
        rb_free_ability(&ab);
    }
    g_ab_flags[ability_idx] = f;
    return f;
}

uint8_t rb_card_ability_flags(uint32_t card_idx, int n) {
    uint32_t aidx = 0;
    if (!rb_card_get_ability_idx(card_idx, n, &aidx)) return 0;
    return rb_ability_flags(aidx);
}

int rb_card_num_abilities(uint32_t card_idx) {
    uint32_t first, last;
    if (!card_pair_run(card_idx, &first, &last)) return 0;
    return (int)(last - first);
}

int rb_card_get_ability_idx(uint32_t card_idx, int n, uint32_t *out_ability_idx) {
    if (n < 0) return 0;
    uint32_t first, last;
    if (!card_pair_run(card_idx, &first, &last)) return 0;
    if ((uint32_t)n >= last - first) return 0;
    if (out_ability_idx) *out_ability_idx = pair_ability_at(first + (uint32_t)n);
    return 1;
}
int rb_decode_card_ability(uint32_t card_idx, int n, Ability *out) {
    uint32_t aidx = 0;
    if (!rb_card_get_ability_idx(card_idx, n, &aidx)) return 0;
    return rb_decode_ability(aidx, out);
}

/* ── CardDatabase::normalize_name (card.rs:675): strip all whitespace.
   Covers ASCII whitespace plus U+3000 (ideographic space, E3 80 80). ── */
static size_t card_utf8_char(const char *s, uint32_t *cp) {
    const unsigned char *p = (const unsigned char *)s;
    size_t n = 1;
    uint32_t v = p[0];
    if (p[0] >= 0xC2 && p[0] <= 0xDF) { n = 2; v &= 0x1F; }
    else if (p[0] >= 0xE0 && p[0] <= 0xEF) { n = 3; v &= 0x0F; }
    else if (p[0] >= 0xF0 && p[0] <= 0xF4) { n = 4; v &= 0x07; }
    for (size_t i = 1; i < n; i++) {
        if ((p[i] & 0xC0) != 0x80) { *cp = p[0]; return 1; }
        v = (v << 6) | (p[i] & 0x3F);
    }
    *cp = v;
    return n;
}

static int card_whitespace(uint32_t cp) {
    return (cp >= 0x09 && cp <= 0x0D) || cp == 0x20 || cp == 0x85
        || cp == 0xA0 || cp == 0x1680 || (cp >= 0x2000 && cp <= 0x200A)
        || cp == 0x2028 || cp == 0x2029 || cp == 0x202F || cp == 0x205F
        || cp == 0x3000;
}

static uint32_t card_no_codepoint(uint32_t cp) {
    if (cp >= 'a' && cp <= 'z') return cp - 'a' + 'A';
    if (cp >= 0xFF41 && cp <= 0xFF5A) return cp - 0xFF41 + 'A';
    switch (cp) {
        case 0xFF0B: return '+';
        case 0xFF01: return '!';
        case 0xFF0D: return '-';
        case 0xFF0A: return '*';
        case 0xFF03: return '#';
        default: return cp;
    }
}

void rb_card_normalize_no(const char *src, char *out, size_t out_sz) {
    /* Rule 2.14.2: deck construction refers to cards by card number, so every
       equivalent spelling (full-width, rarity suffix variants) must normalize
       to one string. */
    if (!out || !out_sz) return;
    size_t w = 0;
    if (src) {
        while (*src) {
            uint32_t cp;
            size_t n = card_utf8_char(src, &cp);
            uint32_t normalized = card_no_codepoint(cp);
            size_t written = normalized == cp ? n : 1;
            if (written >= out_sz - w) break;
            if (normalized == cp) memmove(out + w, src, n);
            else out[w] = (char)normalized;
            w += written;
            src += n;
        }
    }
    out[w] = 0;
}

int rb_card_equivalent_rarity(const char *rarity, char *out, size_t out_sz) {
    const char *canonical = NULL;
    if (rarity) {
        if (!strcmp(rarity, "P+") || !strcmp(rarity, "P2") || !strcmp(rarity, "P＋")) canonical = "P＋";
        else if (!strcmp(rarity, "R+") || !strcmp(rarity, "R2") || !strcmp(rarity, "R＋")) canonical = "R＋";
        else if (!strcmp(rarity, "L+") || !strcmp(rarity, "L2") || !strcmp(rarity, "L＋")) canonical = "L＋";
        else if (!strcmp(rarity, "N+") || !strcmp(rarity, "N2") || !strcmp(rarity, "N＋")) canonical = "N＋";
        else if (!strcmp(rarity, "PR+") || !strcmp(rarity, "PR＋")) canonical = "PR＋";
    }
    if (!canonical) return 0;
    size_t len = strlen(canonical);
    if (!out || len >= out_sz) return 0;
    memcpy(out, canonical, len + 1);
    return 1;
}

/* ── map_series_to_group (card.rs:796) — the canonical group for a series.
    Returns a string literal, so the pointer is stable for the process
    lifetime (Rust returns Box<str> built from the same literals). ── */
const char *rb_card_series_to_group(const char *series) {
    if (!series) return "";
    if (!strcmp(series, "ラブライブ！")) return "μ's";
    if (!strcmp(series, "ラブライブ！サンシャイン!!")) return "Aqours";
    if (!strcmp(series, "ラブライブ！虹ヶ咲学園スクールアイドル同好会")) return "虹ヶ咲";
    if (!strcmp(series, "ラブライブ！スーパースター!!")) return "Liella!";
    if (!strcmp(series, "蓮ノ空女学院スクールアイドルクラブ")
     || !strcmp(series, "ラブライブ！蓮ノ空女学院スクールアイドルクラブ")) return "蓮ノ空";
    return "";
}

void rb_map_series_to_group(const char *series, char *out, size_t out_sz) {
    if (!out || !out_sz) return;
    const char *group = rb_card_series_to_group(series);
    size_t len = strlen(group);
    if (len >= out_sz) { out[0] = 0; return; }
    memcpy(out, group, len + 1);
}

/* ── Card::group (card_binary.rs:153-174). The blob stores an explicit group
    string; cards.bin leaves it empty for every record, so the group is derived
    from the series exactly as Card::deserialize does. Callers that want the
    group must use this instead of rb_card_string(card->group_idx): the raw
    index resolves to "" and every group predicate then matches every card. ── */
const char *rb_card_group_name(int card_id) {
    /* Rule 2.4.1: the group name is the name of the idol group the card
       belongs to (2.4.2 gives its logo notation). */
    if (card_id < 0) return "";
    const unsigned char *r = rb_card_record((uint32_t)card_id);
    if (!r || rb_card_record_len((uint32_t)card_id) < 25) return "";
    const char *group = rb_card_string(le16p(r + 6));
    if (group && *group) return group;
    return rb_card_series_to_group(rb_card_string(le16p(r + 4)));
}

void rb_card_normalize_name(const char *src, char *out, size_t out_sz) {
    if (!out || out_sz == 0) return;
    size_t w = 0;
    if (src) {
        while (*src) {
            uint32_t cp;
            size_t n = card_utf8_char(src, &cp);
            if (!card_whitespace(cp)) {
                if (n >= out_sz - w) break;
                memmove(out + w, src, n);
                w += n;
            }
            src += n;
        }
    }
    out[w] = 0;
}

/* ── parse_operator (condition.rs:293): delegates to RbOperator table ── */
int rb_parse_operator(const char *s) {
    return rb_operator_from_str(s);
}

int rb_parse_operation(const char *s) {
    static const char *const names[] = {
        "add", "decrease", "increase", "remove", "set", "subtract", "set_from_reference"
    };
    if (!s) return -1;
    for (size_t i = 0; i < sizeof(names) / sizeof(names[0]); i++)
        if (!strcmp(s, names[i])) return (int)i;
    return -1;
}

int rb_distinct_info_is_distinct(const char *s) {
    return s && *s && strcmp(s, "false") != 0;
}

/* ── card.rs enum string tables (card.rs:2544-2933). Int encodings follow the
   Rust discriminant order documented in rabuka.h (Active=0/Wait=1; Self=0/
   Opponent=1; MemberCard=0/LiveCard=1/EnergyCard=2; Stage=0/Hand=1/Deck=2/
   DeckTop=3/Discard=4/EnergyZone=5/LiveCardZone=6/SuccessLiveZone=7/
   UnderMember=8/RevealedCards=9). ── */

const char *rb_card_state_str(int s) {
    switch (s) {
        case 0: return "active";
        case 1: return "wait";
        default: return "";
    }
}

int rb_card_state_from_str(const char *s) {
    if (s && !strcmp(s, "active")) return 0;
    return 1;
}

const char *rb_comparison_target_str(int s) {
    switch (s) {
        case 0: return "self";
        case 1: return "opponent";
        default: return "";
    }
}

int rb_comparison_target_from_str(const char *s) {
    if (s && !strcmp(s, "opponent")) return 1;
    return 0;
}

/* DEAD-WRONG, FIXED 2026-10-04. Rust's CardProperty has FOUR variants
   (core/card.rs:2750-2765): HasBladeHeart, HasScoreIcon, HasAllBlade and
   HasDrawIcon, the last added with `PL!-pb2-001-PP` and carrying the comment
   that its clause 「…ドローを持つカードがある場合」 had no property phrase to
   match and so parsed as a bare location filter. Both of these tables carried
   only three arms, so index 3 round-tripped to index 0 -- a card printed with
   the ドロー icon read back as has_blade_heart, and `from_str("has_draw_icon")`
   silently answered HasBladeHeart. Neither table has a caller (both are dead),
   which is why nothing fires today and why this was a latent bug rather than a
   live one; the arms are added anyway so the twin is correct before anyone
   wires it.

   REACHABILITY, measured over cards/abilities.json: the `card_property` key
   carries 49 nodes -- has_blade_heart 34, has_score_icon 12, has_all_blade 2,
   **has_draw_icon 1** (abilities.json:13305). So one real card-ability pair
   depends on this variant existing. The LIVE C path does not go through these
   tables: `rb_check_card_property` (src/ability/util.c:3263) matches the
   raw string and calls `rb_card_has_draw_icon` (card.rs:4406) directly, which
   is why the suite corpus does not move. The tables are the enum-level twin
   and were the only place the variant was missing. */
const char *rb_card_property_str(int s) {
    switch (s) {
        case 0: return "has_blade_heart";
        case 1: return "has_score_icon";
        case 2: return "has_all_blade";
        case 3: return "has_draw_icon";
        default: return "";
    }
}

/* Mirror CardProperty::from_str (card.rs:2778-2785) -- a wire decode table
   returning a value, not a fallible parser: "has_score_icon" -> 1,
   "has_all_blade" -> 2, "has_draw_icon" -> 3, EVERYTHING ELSE -> 0. The
   has_draw_icon arm was missing here too; see rb_card_property_str above. */
int rb_card_property_from_str(const char *s) {
    if (!s) return 0;
    if (!strcmp(s, "has_score_icon")) return 1;
    if (!strcmp(s, "has_all_blade")) return 2;
    if (!strcmp(s, "has_draw_icon")) return 3;
    return 0;
}

const char *rb_placement_order_str(int s) {
    return s == 0 ? "any_order" : "";
}

const char *rb_distinct_type_str(int s) {
    switch (s) {
        case 0: return "card_name";
        case 1: return "true";
        case 2: return "distinct";
        default: return "";
    }
}

const char *rb_comparison_type_str(int s) {
    switch (s) {
        case 0: return "score";
        case 1: return "cost";
        case 2: return "count";
        case 3: return "equality";
        case 4: return "energy_relative";
        default: return "";
    }
}

int rb_comparison_type_from_str(const char *s) {
    if (!s) return 0;
    if (!strcmp(s, "cost")) return 1;
    if (!strcmp(s, "count")) return 2;
    if (!strcmp(s, "equality")) return 3;
    if (!strcmp(s, "energy_relative")) return 4;
    return 0;
}

const char *rb_ability_filter_str(int s) {
    switch (s) {
        case 0: return "no_ability";
        case 1: return "has_ability";
        case 2: return "has_ability_type";
        case 3: return "no_ability_type";
        default: return "";
    }
}

int rb_ability_filter_from_str(const char *s) {
    if (!s) return 0;
    if (!strcmp(s, "has_ability")) return 1;
    if (!strcmp(s, "has_ability_type")) return 2;
    if (!strcmp(s, "no_ability_type")) return 3;
    return 0;
}

const char *rb_condition_target_str(int s) {
    switch (s) {
        case 0: return "self";
        case 1: return "opponent";
        case 2: return "both";
        case 3: return "either";
        default: return "";
    }
}

const char *rb_condition_card_type_str(int s) {
    switch (s) {
        case 0: return "member_card";
        case 1: return "live_card";
        case 2: return "energy_card";
        default: return "";
    }
}

int rb_condition_card_type_from_str(const char *s) {
    if (s && !strcmp(s, "live_card")) return 1;
    if (s && !strcmp(s, "energy_card")) return 2;
    return 0;
}

const char *rb_location_str(int s) {
    switch (s) {
        case 0: return "stage";
        case 1: return "hand";
        case 2: return "deck";
        case 3: return "deck_top";
        case 4: return "discard";
        case 5: return "energy_zone";
        case 6: return "live_card_zone";
        case 7: return "success_live_card_zone";
        case 8: return "under_member";
        case 9: return "revealed_cards";
        default: return "";
    }
}

/* ── Short display label for a card: its name run through
   CardDatabase::normalize_name (card.rs:675, `rb_card_normalize_name` below).
   Rust has no `Card::short_label` — `short_label` in card.rs:4494 is
   HeartColor's, and strips whitespace from a COLOUR NAME — but this is what the
   Rust display paths compute for a card label (`Card.name` normalized), so the
   name above used to cite a method that does not exist. ── */
const char *rb_card_short_label(int card_id) {
    /* Rule 2.3.1: the card name is the card's own identifier. */
    static char label[64];
    Card c;
    if (!rb_decode_card_by_index((uint32_t)card_id, &c)) return "";
    const char *name = rb_card_string(c.name_idx);
    rb_card_normalize_name(name ? name : "", label, sizeof(label));
    rb_free_card(&c);
    return label;
}

/* ── Ability::has_trigger (card.rs:834): parse triggers text, match kind ── */
int rb_ability_has_trigger(const Ability *a, RbTriggerKind kind) {
    if (!a || !a->triggers) return 0;
    const char *p = a->triggers;
    while (*p) {
        const char *start = p;
        const char *end = p;
        int leading = 1;
        while (*p && *p != ',') {
            uint32_t cp;
            size_t n = card_utf8_char(p, &cp);
            if (!card_whitespace(cp)) {
                if (leading) start = p;
                leading = 0;
                end = p + n;
            }
            p += n;
        }
        if (!leading && (size_t)(end - start) < 64) {
            char token[64];
            size_t len = (size_t)(end - start);
            memcpy(token, start, len);
            token[len] = 0;
            RbTriggerKind parsed;
            if (rb_parse_triggers(token, &parsed, 1) == 1 && parsed == kind) return 1;
        }
        if (*p) p++;
    }
    return 0;
}

/* ── util.rs::has_cannot_baton_touch_protection: any effect of the existing
   card's abilities with restriction_type == cannot_baton_touch, unless the
   incoming card matches exclude_group_names. Recurses into sub-effects
   (same walk as engine.c effect_has_restriction).
   Rule 9.6.2.3.3: baton touch is sending the member in the chosen area to the
   waitroom instead of waiting energy, lowering the cost by that member's cost
   (9.6.2.3.3.1 names the 'baton touch' event); this restriction forbids it. ── */
static int fx_blocks_baton(const AbilityEffect *e, int incoming) {
    if (!e) return 0;
    const char *rt = rb_effect_extra(e, "restriction_type");
    if (rt && !strcmp(rt, "cannot_baton_touch")) {
        const char *ex = rb_effect_extra(e, "exclude_group_names");
        if (ex && *ex && rb_card_matches_group_str((uint32_t)incoming, ex)) return 0;
        return 1;
    }
    for (int i = 0; i < e->n_child; i++)
        if (fx_blocks_baton(e->child[i], incoming)) return 1;
    if (fx_blocks_baton(e->primary_effect, incoming)) return 1;
    if (fx_blocks_baton(e->alternative_effect, incoming)) return 1;
    if (fx_blocks_baton(e->look_action, incoming)) return 1;
    if (fx_blocks_baton(e->select_action, incoming)) return 1;
    if (fx_blocks_baton(e->followup_action, incoming)) return 1;
    if (fx_blocks_baton(e->optional_action, incoming)) return 1;
    if (fx_blocks_baton(e->conditional_action, incoming)) return 1;
    return 0;
}
int rb_has_cannot_baton_touch_protection(int incoming_card_id, int existing_card_id) {
    int n = rb_card_num_abilities((uint32_t)existing_card_id);
    for (int i = 0; i < n; i++) {
        Ability ab;
        memset(&ab, 0, sizeof(ab));
        if (!rb_decode_card_ability((uint32_t)existing_card_id, i, &ab)) continue;
        int hit = fx_blocks_baton(ab.effect, incoming_card_id)
               || fx_blocks_baton(ab.cost, incoming_card_id);
        rb_free_ability(&ab);
        if (hit) return 1;
    }
    return 0;
}

/* ── Condition/AbilityEffect field getters (card.rs get_cache/get_group_names/
   get_position/get_distinct, position_any). C conditions are generic key/value
   nodes; each getter scans for its key. ── */
static const CondValue *cond_find(const Condition *c, const char *key) {
    if (!c || !key) return NULL;
    for (uint32_t i = 0; i < c->n_fields; i++)
        if (c->fields[i].key && !strcmp(c->fields[i].key, key)) return &c->fields[i].v;
    return NULL;
}
/* R2 typed projection: fill Condition.typed from the decoded fields[] using
   the generated descriptor table (one binary search per field, zero heap
   allocation). Both bytecode-decoded and manually constructed conditions get
   the same typed view; no key strcmp remains in the evaluator migration. */
static const RbCondFieldDesc *cond_field_desc(const char *key) {
    if (!key) return NULL;
    int lo = 0, hi = RB_COND_FIELD_COUNT - 1;
    while (lo <= hi) {
        int mid = (lo + hi) / 2;
        int cmp = strcmp(rb_cond_fields[mid].key, key);
        if (cmp == 0) return &rb_cond_fields[mid];
        if (cmp < 0) lo = mid + 1;
        else hi = mid - 1;
    }
    return NULL;
}
void rb_cond_project_typed(Condition *c) {
    /* Cached projection; the only in-place field mutations are the two
       overlays in resolver.c, which set typed_valid = 0 explicitly. */
    if (!c || c->typed_valid) return;
    memset(&c->typed, 0, sizeof(c->typed));
    memset(c->typed_slots, 0xFF, sizeof(c->typed_slots));
    for (uint32_t i = 0; i < c->n_fields; i++) {
        const CondField *f = &c->fields[i];
        if (!f->key) continue;
        const RbCondFieldDesc *d = cond_field_desc(f->key);
        if (!d) continue;
        int id = (int)(d - rb_cond_fields);
        /* First match wins, mirroring cond_find's linear scan. */
        if (c->typed_slots[id] == 0xFFFF) c->typed_slots[id] = (uint16_t)i;
        char *slot = (char *)&c->typed + d->offset;
        const CondValue *v = &f->v;
        switch (d->kind) {
        case RB_COND_F_STR: {
            const char *s = (v->tag == RB_TAG_STR) ? v->s : NULL;
            if (!s && v->tag == RB_TAG_ARRAY && v->arr_n > 0 && v->arr)
                s = (v->arr[0].tag == RB_TAG_STR) ? v->arr[0].s : NULL;
            *(const char **)slot = s;
            break;
        }
        case RB_COND_F_BOOL: {
            int8_t b = -1;
            if (v->tag == RB_TAG_TRUE) b = 1;
            else if (v->tag == RB_TAG_FALSE) b = 0;
            else if (v->tag == RB_TAG_I64) b = v->i ? 1 : 0;
            *(int8_t *)slot = b;
            break;
        }
        case RB_COND_F_U8:
            *(int16_t *)slot = (v->tag == RB_TAG_I64) ? (int16_t)v->i : (int16_t)-1;
            break;
        case RB_COND_F_OP:
            *(int8_t *)slot = (v->tag == RB_TAG_STR && v->s)
                              ? (int8_t)rb_operator_from_str(v->s) : (int8_t)-1;
            break;
        case RB_COND_F_STRVEC: case RB_COND_F_U8VEC:
        case RB_COND_F_CONDVEC: case RB_COND_F_EFFECTVEC: {
            RbCondVec vec = { NULL, 0 };
            if (v->tag == RB_TAG_ARRAY && v->arr && v->arr_n > 0) {
                vec.v = v->arr;
                vec.n = v->arr_n;
            }
            *(RbCondVec *)slot = vec;
            break;
        }
        case RB_COND_F_OBJ: case RB_COND_F_COND: case RB_COND_F_EFFECT:
            *(const void **)slot = (v->tag == RB_TAG_OBJECT ||
                                    v->tag == RB_TAG_OBJVAR) ? (const void *)v->cond : NULL;
            break;
        default: break;
        }
    }
    c->typed_valid = 1;
}

/* O(1) ID-addressed condition field readers (493 migrated call sites in
   condition.c): typed_slots[] maps a generated RbCondFieldId directly to its
   CondValue index, so evaluator field lookup has ZERO key strcmp. The returned
   CondValue* points into the Condition's own fields[] (stable across calls,
   no static scratch). Values are read with their original tag semantics:
   C's decoder stores some Rust enum/struct fields as plain strings (e.g.
   cost_limit_operator, distinct, position), so a shape-only projection would
   silently drop those values. The typed mirror is audited by
   tools/r2_typed_condition_audit.c. */
const CondValue *rb_cond_val(const Condition *c, int field_id) {
    if (!c || field_id < 0 || field_id >= RB_COND_FIELD_COUNT) return NULL;
    rb_cond_project_typed((Condition *)c);
    uint16_t idx = c->typed_slots[field_id];
    return idx == 0xFFFF ? NULL : &c->fields[idx].v;
}
const char *rb_cond_str(const Condition *c, int field_id) {
    const CondValue *v = rb_cond_val(c, field_id);
    return (v && v->tag == RB_TAG_STR) ? v->s : NULL;
}
int rb_cond_int(const Condition *c, int field_id, int *out) {
    const CondValue *v = rb_cond_val(c, field_id);
    if (!v) return 0;
    if (v->tag == RB_TAG_I64) { if (out) *out = (int)v->i; return 1; }
    if (v->tag == RB_TAG_TRUE) { if (out) *out = 1; return 1; }
    if (v->tag == RB_TAG_FALSE) { if (out) *out = 0; return 1; }
    if (v->tag == RB_TAG_STR && v->s) { if (out) *out = atoi(v->s); return 1; }
    return 0;
}
int rb_cond_bool(const Condition *c, int field_id, int *out) {
    const CondValue *v = rb_cond_val(c, field_id);
    if (!v) return 0;
    if (v->tag == RB_TAG_TRUE) { if (out) *out = 1; return 1; }
    if (v->tag == RB_TAG_FALSE) { if (out) *out = 0; return 1; }
    if (v->tag == RB_TAG_STR && v->s) { if (out) *out = (!strcmp(v->s, "true")); return 1; }
    return 0;
}
const struct Condition *rb_cond_obj(const Condition *c, int field_id) {
    const CondValue *v = rb_cond_val(c, field_id);
    return (v && v->tag == RB_TAG_OBJVAR) ? v->cond : NULL;
}
RbCondVec rb_cond_vec(const Condition *c, int field_id) {
    RbCondVec empty = { NULL, 0 };
    const CondValue *v = rb_cond_val(c, field_id);
    if (v && v->tag == RB_TAG_ARRAY && v->arr && v->arr_n > 0) {
        empty.v = v->arr;
        empty.n = v->arr_n;
    }
    return empty;
}

/* R2 structural equality — the Rust `Condition: PartialEq` twin used by
   condition_cache (resolver.rs:563-590). Field ORDER is not significant:
   Rust compares named struct fields, whereas C's decoded node is a flat
   key/value array whose injected overlay fields may be appended in either
   order. No pointer bits enter the comparison. */
static int cond_value_equal(const CondValue *a, const CondValue *b);
static int cond_obj_equal(const Condition *a, const Condition *b) {
    if (a == b) return 1;
    if (!a || !b) return 0;
    if (a->variant != b->variant || a->n_fields != b->n_fields) return 0;
    for (uint32_t i = 0; i < a->n_fields; i++) {
        const char *key = a->fields[i].key;
        if (!key || !cond_find(b, key)) return 0;
        if (!cond_value_equal(&a->fields[i].v, cond_find(b, key))) return 0;
    }
    return 1;
}
static int cond_value_equal(const CondValue *a, const CondValue *b) {
    if (a == b) return 1;
    if (!a || !b || a->tag != b->tag) return 0;
    switch (a->tag) {
    case RB_TAG_NULL: case RB_TAG_FALSE: case RB_TAG_TRUE: return 1;
    case RB_TAG_I64: return a->i == b->i;
    case RB_TAG_F64: return a->i == b->i; /* union payload: raw bit equality */
    case RB_TAG_STR:
        if (a->s == b->s) return 1;
        return a->s && b->s && strcmp(a->s, b->s) == 0;
    case RB_TAG_OBJECT: case RB_TAG_OBJVAR:
        return cond_obj_equal(a->cond, b->cond);
    case RB_TAG_ARRAY:
        if (a->arr_n != b->arr_n) return 0;
        for (uint16_t i = 0; i < a->arr_n; i++)
            if (!cond_value_equal(a->arr ? &a->arr[i] : NULL,
                                  b->arr ? &b->arr[i] : NULL)) return 0;
        return 1;
    default: return 0;
    }
}
int rb_condition_equal(const Condition *a, const Condition *b) {
    return cond_obj_equal(a, b);
}
int rb_condition_get_cache(const Condition *c, int *out) {
    const CondValue *v = cond_find(c, "cache");
    if (!v) return 0;
    int b = 0;
    if (v->tag == RB_TAG_TRUE) b = 1;
    else if (v->tag == RB_TAG_FALSE) b = 0;
    else if (v->tag == RB_TAG_I64) b = (v->i != 0);
    else return 0;
    if (out) *out = b;
    return 1;
}
const char *rb_condition_get_group_names(const Condition *c) {
    const CondValue *v = cond_find(c, "group_names");
    if (v && v->tag == RB_TAG_STR && v->s) return v->s;
    if (v && v->tag == RB_TAG_ARRAY && v->arr && v->arr_n
        && v->arr[0].tag == RB_TAG_STR) return v->arr[0].s;
    return NULL;
}
const char *rb_condition_get_position(const Condition *c) {
    const CondValue *v = cond_find(c, "position");
    if (v && v->tag == RB_TAG_STR && v->s) return v->s;
    /* nested PositionInfo struct shape: { position: "..." } */
    if (v && (v->tag == RB_TAG_OBJECT || v->tag == RB_TAG_OBJVAR) && v->cond) {
        const CondValue *inner = cond_find(v->cond, "position");
        if (inner && inner->tag == RB_TAG_STR && inner->s) return inner->s;
    }
    return NULL;
}
int rb_condition_get_distinct(const Condition *c) {
    const CondValue *v = cond_find(c, "distinct");
    if (!v) return 0;
    if (v->tag == RB_TAG_TRUE) return 1;
    if (v->tag == RB_TAG_FALSE) return 0;
    if (v->tag == RB_TAG_I64) return (int)v->i;
    if (v->tag == RB_TAG_STR && v->s) return *v->s && strcmp(v->s, "false") != 0;
    if (v->tag == RB_TAG_OBJECT || v->tag == RB_TAG_OBJVAR) return 1;
    return 0;
}
const char *rb_effect_position_any(const AbilityEffect *e) {
    return rb_effect_extra(e, "position");
}

const char *rb_effect_exclude_heart_colors_any(const AbilityEffect *e) {
    return rb_effect_extra(e, "exclude_heart_colors");
}
const char *rb_effect_heart_colors_any(const AbilityEffect *e) {
    const char *value = rb_effect_extra(e, "heart_colors");
    return value ? value : rb_effect_extra(e, "heart_color");
}
const char *rb_effect_per_unit_heart_colors_any(const AbilityEffect *e) {
    return rb_effect_extra(e, "per_unit_heart_colors");
}
int rb_effect_options_any(const AbilityEffect *e, const AbilityEffect **out, int max) {
    if (!e || e->n_options <= 0) return 0;
    int n = e->n_options;
    if (n > max) n = max;
    if (out) {
        for (int i = 0; i < n; i++) out[i] = e->options[i];
    }
    return n;
}
int rb_effect_repeat_limit_any(const AbilityEffect *e) {
    if (!e) return -1;
    if (e->repeat_limit > 0) return e->repeat_limit;
    const char *value = rb_effect_extra(e, "repeat_limit");
    if (!value || !*value) return -1;
    char *end = NULL;
    long parsed = strtol(value, &end, 10);
    if (end == value || *end || parsed < 0 || parsed > 255) return -1;
    return (int)parsed;
}
const char *rb_effect_destination_any(const AbilityEffect *e) {
    if (!e) return NULL;
    if (rb_effect_dest_str(e) && *rb_effect_dest_str(e)) return rb_effect_dest_str(e);
    return rb_effect_extra(e, "destination");
}
int rb_effect_is_under_self(const AbilityEffect *e) {
    const char *value = rb_effect_extra(e, "under_self");
    return value && (!strcmp(value, "true") || strtol(value, NULL, 10) != 0);
}
const char *rb_effect_action_by_any(const AbilityEffect *e) {
    return rb_effect_extra(e, "action_by");
}
const char *rb_effect_action_by(const AbilityEffect *e) {
    return rb_effect_action_by_any(e);
}
const char *rb_effect_picker_any(const AbilityEffect *e) {
    return rb_effect_extra(e, "picker");
}
int rb_effect_non_stackable_any(const AbilityEffect *e, int *out) {
    const char *value = rb_effect_extra(e, "non_stackable");
    if (out) *out = value && (!strcmp(value, "true") || strtol(value, NULL, 10) != 0);
    return value != NULL;
}

/* ── (original CardDatabase-method ports follow) ── */

/* CardDatabase::get_card_id (card.rs:576). The five-step fallback chain —
   exact, normalized, base+rarity (exact / equivalent rarities / any rarity),
   stripped rarity, contains — lives in one place, rb_find_card_by_no (data.c),
   so this entry point cannot drift from the engine-wide lookup. */
int rb_card_get_card_id(const char *card_no) {
    return rb_find_card_by_no(card_no);
}

int rb_card_get_card_names(int card_id, char *out, size_t out_sz) {
    /* Rule 2.3.2.1: a member card whose name contains '&' is treated as
       having each of those names -- the '&' split below.
       Q65/Q69/Q81: a multi-name card is referenced by each constituent name
       (core/card/data.rs:1485 get_card_names). */
    if (!out || !out_sz) return 0;
    out[0] = 0;
    const unsigned char *r = rb_card_record((uint32_t)card_id);
    if (!r || rb_card_record_len((uint32_t)card_id) < 4) return 0;
    const char *name = rb_card_string(le16p(r + 2));
    if (!name) return 0;
    size_t w = 0;
    int count = 1;
    while (*name) {
        uint32_t cp;
        size_t n = card_utf8_char(name, &cp);
        if (cp == '&' || cp == 0xFF06) {
            if (w + 1 >= out_sz) { out[0] = 0; return 0; }
            out[w++] = 0;
            count++;
        } else if (!card_whitespace(cp)) {
            if (n >= out_sz - w) { out[0] = 0; return 0; }
            memcpy(out + w, name, n);
            w += n;
        }
        name += n;
    }
    out[w] = 0;
    return count;
}
int rb_card_get_card(const char *card_no) {
    if (!card_no) return 0;
    return rb_find_card_by_no(card_no) >= 0 ? 1 : 0;
}
int rb_card_has_trigger(int card_id, int kind) {
    int n = rb_card_num_abilities((uint32_t)card_id);
    for (int i = 0; i < n; i++) {
        Ability ab;
        if (!rb_decode_card_ability((uint32_t)card_id, i, &ab)) continue;
        int r = rb_ability_has_trigger(&ab, (RbTriggerKind)kind);
        rb_free_ability(&ab);
        if (r) return 1;
    }
    return 0;
}
const char *rb_ability_triggerless_text(const Ability *a) {
    if (!a) return "";
    if (a->triggerless_text) return a->triggerless_text;
    const char *text = a->full_text ? a->full_text : "";
    while (*text) {
        uint32_t cp;
        size_t n = card_utf8_char(text, &cp);
        if (!card_whitespace(cp)) break;
        text += n;
    }
    if (!strncmp(text, "【", strlen("【"))) {
        const char *rest = text + strlen("【");
        const char *end = strstr(rest, "】");
        if (end) return text + (end - rest) + strlen("】");
    }
    return text;
}

int rb_card_triggerless_text(int card_id, char *out, size_t out_sz) {
    if (!out || !out_sz) return 0;
    out[0] = 0;
    Ability ab = {0};
    if (!rb_decode_card_ability((uint32_t)card_id, 0, &ab)) return 0;
    const char *text = rb_ability_triggerless_text(&ab);
    size_t len = strlen(text);
    if (len >= out_sz) { rb_free_ability(&ab); return 0; }
    memcpy(out, text, len + 1);
    rb_free_ability(&ab);
    return 1;
}
const char *rb_effect_target_name(const AbilityEffect *e) {
    return e && e->target ? e->target : "self";
}

const char *rb_effect_source_or(const AbilityEffect *e, const char *default_source) {
    if (e && rb_effect_source_str(e) && *rb_effect_source_str(e)) return rb_effect_source_str(e);
    if (e) {
        const char *source = rb_effect_extra(e, "source");
        if (source && *source) return source;
    }
    return default_source;
}

int rb_effect_count_or(const AbilityEffect *e, int default_count) {
    return e && e->count >= 0 ? e->count : default_count;
}

static int card_extra_int(const AbilityEffect *e, const char *key, int *out) {
    const char *v = rb_effect_extra(e, key);
    if (!v || !*v) return 0;
    char *end;
    long parsed = strtol(v, &end, 10);
    if (*end || parsed < 0 || parsed > 255) return 0;
    *out = (int)parsed;
    return 1;
}

static void card_filter_set_text(char *dst, size_t dst_sz, const char *src) {
    if (!src || !*src) return;
    size_t len = strlen(src);
    if (len < dst_sz) memcpy(dst, src, len + 1);
}

/* Split a flattened wire list into `max` fixed-width slots. `elem` is the slot
   width because the two callers have DIFFERENT widths: name_fragments is 64
   (card.rs card_names_any) and ability_filter_triggers is 32. */
static void card_filter_list(const char *src, char *dst, size_t elem, int max, int *count) {
    *count = 0;
    if (!src || !*src || !dst || elem == 0) return;
    while (*src && *count < max) {
        while (*src == ',' || *src == ' ' || *src == '[' || *src == ']' || *src == '"') src++;
        const char *start = src;
        while (*src && *src != ',' && *src != ']' && *src != ' ') src++;
        size_t len = (size_t)(src - start);
        if (len && len < elem) {
            char *slot = dst + (size_t)(*count) * elem;
            memcpy(slot, start, len);
            slot[len] = 0;
            (*count)++;
        }
    }
}

/* Split the JSON array carried by the `or_ability_filters` extra into one fixed
   slot per branch. vm.c stringifies the array of OBJVAR as
   [{"$variant":N,"$fields":{...}},{...}] (decode_text_value, vm.c:182-197), so
   a branch runs from its '{' to the '}' that closes its nested "$fields" object
   — every field a branch owns lives inside that object, so the fragment is
   self-contained and the matcher never has to look at the array again. */
static void card_filter_or_branches(const char *src, char dst[][RB_CF_OR_STR], int max, int *count) {
    *count = 0;
    if (!src || !*src || !dst || max <= 0) return;
    const char *p = src;
    while (*p && *count < max) {
        const char *obj = strchr(p, '{');
        if (!obj) break;
        const char *end = strchr(obj, '}');
        if (!end) break;
        size_t len = (size_t)(end - obj) + 1;
        if (len > sizeof(dst[0]) - 1) len = sizeof(dst[0]) - 1;
        memcpy(dst[*count], obj, len);
        dst[*count][len] = 0;
        (*count)++;
        p = end + 1;
    }
}

/* util.rs:1847 require_all_heart_colors is `Option<bool>`; the wire carries the
   literal "true"/"false" (or an integer), which is the same decoding
   card_filter_from_effect already applies to exclude_self and negation. */
static int card_extra_bool(const AbilityEffect *e, const char *key) {
    const char *v = rb_effect_extra(e, key);
    return v && (!strcmp(v, "true") || strtol(v, NULL, 10) != 0);
}

static void card_filter_cost_values(const char *src, int dst[16], int *count) {
    *count = 0;
    if (!src || !*src) return;
    while (*src && *count < 16) {
        while (*src == ',' || *src == ' ' || *src == '[' || *src == ']' || *src == '"') src++;
        if (!*src) break;
        char *end;
        long value = strtol(src, &end, 10);
        if (end == src || value < 0 || value > 255) break;
        dst[(*count)++] = (int)value;
        src = end;
    }
}

/* Rust has TWO builders over AbilityEffect and they disagree on exactly one
 * field: CardFilter::from_effect copies heart_colors UNCONDITIONALLY
 * (util/filter.rs:655), while AbilityEffect::filter_subset copies them only
 * when filter_targets_by_heart_colors is set (core/card/effect.rs:1769 --
 * "a gained resource color must not become a target filter"). `gated` picks
 * the subset reading; the ungated reading is rb_effect_filter_from_effect. */
static void card_filter_from_effect(const AbilityEffect *e, RbCardFilter *out, int gated) {
    if (!e || !out) return;
    const char *card_type = e->card_type_field[0] ? e->card_type_field : rb_effect_extra(e, "card_type");
    card_filter_set_text(out->card_type, sizeof(out->card_type), card_type);
    /* ── group_names / exclude_group_names / groups[] ─────────────────────────
     * util.rs:1840 + :1863-1867 + :1870-1874. Three fields, one input.
     *
     * An inclusion and an exclusion of the SAME group set can never both hold,
     * and that is exactly what the extractor produces when it hoists a clause's
     * group onto an effect that also carries the clause's exclusion. MEASURED
     * over 2639 cards / 2116 ability pairs: 12 nodes carry
     * `exclude_group_names`, 741 carry `group_names`, and EXACTLY 3 carry
     * BOTH — all three with the two lists byte-equal (百生 吟子
     * PL!HS-bp5-004, abilities.json:8144-8153). The exclusion is the intended
     * reading — the text is 『スリーズブーケ以外』 — so where the sets are equal
     * the redundant inclusion is dropped; no reading is lost, because there is
     * no card that is both. Before this, those 3 nodes demanded a card be
     * スリーズブケット AND not スリーズブケット, so the candidate set was always
     * empty and the ability could never grant anything.
     *
     * `group` is `.first()` and `groups` is the WHOLE list (util.rs:1870-1874);
     * util.c's matcher splits `group` and `.any()`s `groups`, so both are fed
     * from the deduped list. */
    const char *group_names = rb_effect_extra(e, "group_names");
    const char *exclude_gn = rb_effect_extra(e, "exclude_group_names");
    /* R1c typed slices (vm.c pre-pass) take precedence over CSV strings:
       exact element lists, no comma/space splitting. */
    int typed_group_n = e->filter_group_names.n;
    int typed_excl_n  = e->filter_exclude_group_names.n;
    if (exclude_gn && *exclude_gn)
        card_filter_set_text(out->exclude_group_names, sizeof(out->exclude_group_names), exclude_gn);
    if (typed_excl_n > 0)
        out->exclude_group_names_idx = e->filter_exclude_group_names;
    /* util.rs:1864-1867 ALSO drops the INCLUSION when the two sets are equal
     * ("an inclusion and an exclusion of the SAME group set cannot both be
     * satisfied ... the exclusion is the intended reading"). MEASURED over
     * cards/abilities.json: EXACTLY ONE effect node of 3 053 walked
     * effect+cost nodes carries both keys (百生 吟子,
     * PL!HS-bp5-004-{AR,P,R}, ab#0), and its two lists are byte-equal AND equal
     * after whitespace removal and NFKC (micro-sign) folding. 4 abilities carry
     * exclude_group_names at all, and 0 nodes carry a bare `group` key, so the
     * rb_effect_extra(e, "group") fallback below is dead on this corpus.
     *
     * `excluded_matches` (core/card.rs:894) DOC/BODY CONTRADICTION, ADJUDICATED
     * 2026-10-04: the BODY is authoritative and this line lands against it.
     *   1. It is what Rust executes; a doc comment cannot change `==`.
     *   2. Its only caller is `AbilityEffect::filter_subset` (card.rs:2413), and
     *      both inputs are strings lifted off the SAME effect object.
     *      Normalisation in Rust is a CARD lookup (card_matches_group_str),
     *      unavailable to a string-vs-string test, so the doc's claim is not
     *      implementable at that call site.
     *   3. It is MOOT on this corpus (byte-equal, see above): both readings
     *      give the same verdict.
     * Rust's sibling rule in `CardFilter::from_effect` (util.rs:1864-1867) has
     * the other shape - `Vec ==` over the whole list, order-sensitive, exact
     * bytes. vm.c flattens a wire array into ONE comma-joined extras string, so
     * `strcmp(group_names, exclude_gn) == 0` here is byte-equivalent to that
     * `Vec ==`, order sensitivity included, and the one corpus node is
     * byte-equal either way.
     *
     * `group_names` is nulled rather than `group` because in C both
     * `out->group` and `out->groups[]` are fed from this one local below:
     * nulling it here is what leaves BOTH empty while exclude_group_names -
     * set above, straight from the wire value - survives, which is the intended
     * reading. `has_filter` still counts exclude_group_names, so the filter is
     * still built. */
    int group_eq_excl = 0;
    if (typed_group_n > 0 && typed_excl_n > 0) {
        group_eq_excl = (typed_group_n == typed_excl_n);
        for (int i = 0; group_eq_excl && i < typed_group_n; i++)
            if (e->filter_group_names.idx[i] != e->filter_exclude_group_names.idx[i])
                group_eq_excl = 0;
    } else if (exclude_gn && *exclude_gn && group_names && !strcmp(group_names, exclude_gn)) {
        group_eq_excl = 1;
    }
    if (group_eq_excl) { group_names = NULL; typed_group_n = 0; }
    if (typed_group_n > 0) {
        /* filter.rs:650-654: group = group_names.first(), groups = whole list. */
        const char *first = rb_get_string(e->filter_group_names.idx[0]);
        if (first && *first) {
            card_filter_set_text(out->group, sizeof(out->group), first);
            out->has_group = 1;
        }
        for (int i = 0; i < typed_group_n && i < 8; i++) {
            const char *g = rb_get_string(e->filter_group_names.idx[i]);
            if (g && *g) {
                size_t len = strlen(g);
                if (len < sizeof(out->groups[0])) {
                    memcpy(out->groups[out->n_groups], g, len + 1);
                    out->n_groups++;
                }
            }
        }
    } else {
        const char *group = group_names;
        if (!group) group = rb_effect_extra(e, "group");
        if (group && *group) {
            card_filter_set_text(out->group, sizeof(out->group), group);
            out->has_group = 1;
        }
        if (group_names && *group_names)
            card_filter_list(group_names, (char *)out->groups,
                             sizeof(out->groups[0]), 8, &out->n_groups);
    }
    /* util.rs:1878-1879 — `cost_limit_min` / `cost_limit_max` are the card-text
     * spellings of ">=" / "<=" and are counted by has_filter (util.rs:1461-1462).
     * MEASURED: 1 node each. They are NOT folded into `cost_limit`: Rust keeps
     * them as separate Option<u8>s and passes the operators literally into the
     * same matcher at util.rs:1744-1752, which util.c already does. */
    if (card_extra_int(e, "cost_limit_min", &out->cost_limit_min))
        out->has_cost_limit_min = 1;
    if (card_extra_int(e, "cost_limit_max", &out->cost_limit_max))
        out->has_cost_limit_max = 1;
    /* util.rs:1924-1925 — 「元々拥有一个ハート」 only ever means the printed total,
     * so unlike the blade bounds this is NOT gated on `original_value`. The
     * operator is `.or(Some("<="))`, i.e. it is ALWAYS Some whenever the total
     * is, so the operator string is a complete presence flag — which is exactly
     * how util.c's local_filter_from_public reads it. MEASURED: 8 nodes carry
     * the total and all 8 also carry an explicit operator, so the default is
     * belt-and-braces here, but it is written unconditionally to keep the
     * presence flag total. */
    if (card_extra_int(e, "heart_total_limit", &out->original_heart_total)) {
        const char *oht_op = rb_effect_extra(e, "heart_total_operator");
        card_filter_set_text(out->original_heart_operator, sizeof(out->original_heart_operator),
                             (oht_op && *oht_op) ? oht_op : "<=");
    }
    if (card_extra_int(e, "cost_limit", &out->cost_limit)) {
        out->has_cost_limit = 1;
        card_filter_set_text(out->cost_op, sizeof(out->cost_op), rb_effect_extra(e, "cost_limit_operator"));
        if (!out->cost_op[0]) card_filter_set_text(out->cost_op, sizeof(out->cost_op), rb_effect_extra(e, "operator"));
    }
    const char *characters = rb_effect_extra(e, "characters");
    if (characters && *characters) {
        card_filter_set_text(out->characters, sizeof(out->characters), characters);
        out->has_characters = 1;
    }
    if (e->filter_characters.n > 0) {
        out->characters_idx = e->filter_characters;
        out->has_characters = 1;
    }
    const char *exclude_characters = rb_effect_extra(e, "exclude_characters");
    if (exclude_characters && *exclude_characters) {
        card_filter_set_text(out->exclude_characters, sizeof(out->exclude_characters), exclude_characters);
        out->has_exclude_characters = 1;
    }
    if (e->filter_exclude_characters.n > 0) {
        out->exclude_characters_idx = e->filter_exclude_characters;
        out->has_exclude_characters = 1;
    }
    const char *exclude_self = rb_effect_extra(e, "exclude_self");
    if (exclude_self && (!strcmp(exclude_self, "true") || strtol(exclude_self, NULL, 10) != 0)) {
        out->exclude_self_id = -1;
        out->has_exclude_self = 1;
    }
    const char *ability_filter = rb_effect_extra(e, "ability_filter");
    if (ability_filter && *ability_filter) card_filter_set_text(out->ability_filter, sizeof(out->ability_filter), ability_filter);
    /* util.rs:1880 `ability_filter_triggers: effect.ability_filter_triggers_any()`.
       Rust models it as `Option<Vec<String>>`; the bytecode decoder flattens the
       array into ONE comma-joined extra (the same flattening as group_names), so
       the wire form here is a single string and has to be split. util.rs:1442
       counts this field in `has_filter()`, and util.c:1396-1414 keys the whole
       no_ability_type / has_ability_type verdict off it — with the list at 0
       both collapsed to "unconstrained", i.e. they filtered nothing. */
    card_filter_list(rb_effect_extra(e, "ability_filter_triggers"),
                     (char *)out->ability_filter_triggers,
                     sizeof(out->ability_filter_triggers[0]), 8,
                     &out->n_ability_filter_triggers);
    if (e->filter_ability_filter_triggers.n > 0)
        out->ability_filter_triggers_idx = e->filter_ability_filter_triggers;
    const char *negation = rb_effect_extra(e, "negation");
    out->negation = negation && (!strcmp(negation, "true") || strtol(negation, NULL, 10) != 0);
    const char *heart_gate = rb_effect_extra(e, "filter_targets_by_heart_colors");
    int heart_gate_ok = !gated ||
        (heart_gate && (!strcmp(heart_gate, "true") || strtol(heart_gate, NULL, 10) != 0));
    if (heart_gate_ok) {
        if (e->filter_heart_colors.n > 0) {
            for (int i = 0; i < e->filter_heart_colors.n && out->n_heart_colors < 8; i++) {
                const char *hc = rb_get_string(e->filter_heart_colors.idx[i]);
                if (hc && *hc) {
                    size_t len = strlen(hc);
                    if (len < sizeof(out->heart_colors[0])) {
                        memcpy(out->heart_colors[out->n_heart_colors], hc, len + 1);
                        out->n_heart_colors++;
                    }
                }
            }
        } else {
            const char *heart_colors = rb_effect_extra(e, "heart_colors");
            if (heart_colors && *heart_colors) {
                const char *cursor = heart_colors;
                while (*cursor && out->n_heart_colors < 8) {
                    while (*cursor == ',' || *cursor == ' ' || *cursor == '[' || *cursor == ']' || *cursor == '"') cursor++;
                    const char *start = cursor;
                    while (*cursor && *cursor != ',' && *cursor != ']' && *cursor != ' ') cursor++;
                    size_t len = (size_t)(cursor - start);
                    if (len && len < sizeof(out->heart_colors[0])) {
                        memcpy(out->heart_colors[out->n_heart_colors], start, len);
                        out->heart_colors[out->n_heart_colors][len] = 0;
                        out->n_heart_colors++;
                    }
                }
            }
        }
    }
    /* util.rs:1837-1838. `require_all_heart_colors` flips the heart-colour test
       from ANY to EVERY (util.rs:1512-1535) and `heart_color_count` is the
       per-colour threshold in util.rs:1522-1534. Both were left at 0 here, so a
       card that needed "EVERY listed colour, at least 2 each" was matched with
       the ANY/1-ignoring rule. Both are consumed by util.c:1306-1335. */
    out->require_all_heart_colors = card_extra_bool(e, "require_all_heart_colors");
    card_extra_int(e, "heart_color_count", &out->heart_color_count);
    /* util.rs:1839-1841 + util.rs:1546-1569. 「元々持つハート」/「必要ハートが
       N個」 — the printed need-heart total, optionally per colour, with its own
       operator (default ">=", util.rs:1567). util.rs:1436-1437 counts both
       need_heart_total and need_heart_color in has_filter(). effects/score.c
       :124-138 and effects/move.c:759-760 were each patching these in AFTER
       this function, which is the same drift class as the look.c copy. */
    card_filter_set_text(out->need_heart_operator, sizeof(out->need_heart_operator),
                         rb_effect_extra(e, "need_heart_operator"));
    card_filter_set_text(out->need_heart_color, sizeof(out->need_heart_color),
                         rb_effect_extra(e, "need_heart_color"));
    if (card_extra_int(e, "need_heart_total", &out->need_heart_total))
        out->has_need_heart_total = 1;
    /* util.rs:1818 / :1882 `card_property: effect.card_property_any()`, read by
       CardFilter::check_card_property (util.rs:1654-1673) and counted by
       util.rs:1444. This used to sit behind #ifdef RB_CARD_FILTER_CARD_PROPERTY
       so that it could not compile until include/rabuka.h advertised the member.
       The header now carries `char card_property[64]` unconditionally
       (rabuka.h:2438), so the switch has nothing left to switch on: there is no
       build in which the field exists and the population is off, and no build in
       which the population exists and the field does not. A compile-time switch
       that can only ever take one value is a lie about intent, so the #ifdef is
       GONE rather than defined in the Makefile — Rust has no such switch and
       neither does the C port now. util.c's RF_CARD_PROPERTY went the same way;
       see that file for the matcher side. */
    card_filter_set_text(out->card_property, sizeof(out->card_property),
                         rb_effect_extra(e, "card_property"));
    if (card_extra_int(e, "original_blade_limit", &out->original_blade_limit)) {
        out->has_original_blade = 1;
        card_filter_set_text(out->original_blade_op, sizeof(out->original_blade_op), rb_effect_extra(e, "original_blade_operator"));
    } else if (card_extra_int(e, "blade_limit", &out->original_blade_limit)) {
        const char *original = rb_effect_extra(e, "original_value");
        if (original && (!strcmp(original, "true") || strtol(original, NULL, 10) != 0)) {
            out->has_original_blade = 1;
            card_filter_set_text(out->original_blade_op, sizeof(out->original_blade_op), rb_effect_extra(e, "blade_limit_operator"));
        }
    }
    if (card_extra_int(e, "cost_total", &out->cost_total)) {
        out->has_cost_total = 1;
        card_filter_set_text(out->cost_total_op, sizeof(out->cost_total_op), rb_effect_extra(e, "cost_total_operator"));
    }
    if (e->n_filter_cost_values > 0) {
        for (int i = 0; i < e->n_filter_cost_values && i < 16; i++)
            out->cost_values[out->n_cost_values++] = e->filter_cost_values[i];
    } else {
        const char *cost_values = rb_effect_extra(e, "cost_values");
        if (cost_values) card_filter_cost_values(cost_values, out->cost_values, &out->n_cost_values);
    }
    const char *card_names = rb_effect_extra(e, "card_names");
    if (card_names) card_filter_list(card_names, (char *)out->name_fragments,
                                     sizeof(out->name_fragments[0]), 8, &out->n_name_fragments);
    if (e->filter_card_names.n > 0) out->name_fragments_idx = e->filter_card_names;
    const char *name_constraint = rb_effect_extra(e, "name_constraint");
    if (name_constraint && *name_constraint && !out->n_name_fragments) {
        card_filter_set_text(out->name_fragments[0], sizeof(out->name_fragments[0]), name_constraint);
        out->n_name_fragments = 1;
    }
    /* util.rs:1881 `or_ability_filters: effect.or_ability_filters_any()` — a
       `Vec<AbilityFilterBranch>` (card.rs:942-945: {ability_filter,
       ability_filter_triggers}), counted by has_filter at util.rs:1443 and
       matched by check_ability_filter at util.rs:1634-1650. vm.c's
       decode_extra_value (vm.c:200-237) cannot flatten an array of objects into
       a CSV, so it stringifies the whole array instead; the extra therefore
       arrives as JSON and the branch list has to be unpacked here. Each slot
       keeps ONE branch object verbatim, '{' through the first '}', which is the
       close of the nested "$fields" object and therefore the end of every field
       a branch owns. util.c's matcher reads the two keys out of each slot. */
    card_filter_or_branches(rb_effect_extra(e, "or_ability_filters"),
                            out->or_ability_filters,
                            (int)(sizeof(out->or_ability_filters) / sizeof(out->or_ability_filters[0])),
                            &out->n_or_ability_filters);
    if (e->n_filter_or_branches > 0) {
        out->n_or_branches_typed = e->n_filter_or_branches;
        for (int i = 0; i < e->n_filter_or_branches && i < 4; i++)
            out->or_branches_typed[i] = e->filter_or_branches[i];
    }
    out->distinct = rb_distinct_info_is_distinct(rb_effect_extra(e, "distinct"));
    /* filter.rs:687-701 / effect.rs:1826-1850: blade_limit becomes
       original_blade_limit ONLY when original_value is true (handled above via
       has_original_blade); otherwise it is current_blade_limit, which is NOT
       evaluated by matches() but post-filtered via rb_filter_current_blade at
       the resource/target candidate sites. */
    {
        const char *ov = rb_effect_extra(e, "original_value");
        int is_orig = ov && (!strcmp(ov, "true") || strtol(ov, NULL, 10) != 0);
        if (!is_orig && card_extra_int(e, "blade_limit", &out->blade_limit)) {
            out->has_blade_limit = 1;
            card_filter_set_text(out->blade_op, sizeof(out->blade_op), rb_effect_extra(e, "blade_limit_operator"));
        }
    }
    /* has_filter() — the C twin of CardFilter::has_filter (util.rs:1456-1477).
       Every term Rust lists for a field RbCardFilter actually carries is here:
       card_type, group, groups, exclude_group_names, cost_limit, cost_limit_min,
       cost_limit_max, characters, exclude_characters, heart_colors,
       need_heart_total, need_heart_color, name_fragments, original_blade_limit,
       original_heart_total, ability_filter, ability_filter_triggers,
       card_property, or_ability_filters, distinct. The five extra terms
       (has_exclude_self,
       negation, has_cost_total, n_cost_values, has_blade_limit) are the C
       extensions effects/score.c:147-152 and effects/move.c:767 mirror when they
       recompute this flag by hand; they are left in place so the two stay in
       step. Note that Rust's has_filter does NOT count `exclude_cards` /
       `exclude_names` even though matches() reads them (util.rs:1489-1513) —
       they are filled programmatically AFTER construction, so the C matches. */
    out->has_filter = !!(out->card_type[0] || out->has_group || out->n_groups ||
                         out->exclude_group_names[0] ||
                         out->has_cost_limit || out->has_cost_limit_min || out->has_cost_limit_max ||
                         out->has_characters || out->has_exclude_characters || out->has_exclude_self ||
                         out->ability_filter[0] || out->n_ability_filter_triggers || out->negation ||
                         out->n_heart_colors || out->has_need_heart_total || out->need_heart_color[0] ||
                         out->has_original_blade || out->original_heart_operator[0] ||
                         out->has_cost_total || out->n_cost_values || out->n_name_fragments ||
                         out->distinct || out->has_blade_limit ||
                         out->card_property[0] || out->n_or_ability_filters
                         );
}

int rb_effect_filter_subset(const AbilityEffect *e, RbCardFilter *out) {
    if (!out) return 0;
    memset(out, 0, sizeof(*out));
    if (!e) return 0;
    card_filter_from_effect(e, out, 1);
    return out->has_filter;
}

/* CardFilter::from_effect (util/filter.rs:608) -- the UNGATED builder:
 * heart_colors copy unconditionally (filter.rs:655).
 * Q149/Q172: heart-total filters count every colour, granted hearts
 * included; Q195: original_blade_limit reads the DB blade; Q129: cost
 * conditions read the modified/current cost. */
int rb_effect_filter_from_effect(const AbilityEffect *e, RbCardFilter *out) {
    if (!out) return 0;
    memset(out, 0, sizeof(*out));
    if (!e) return 0;
    card_filter_from_effect(e, out, 0);
    return out->has_filter;
}

/* rb_condition_filter_subset is GONE (checklist G3).
 *
 * It read eight Condition keys (card_type, group_names, cost_limit,
 * cost_limit_operator/operator, characters, exclude_characters, cost_values,
 * card_names, distinct) and built an RbCardFilter that the group arm resolved
 * through the SAME `group_names.first()` membership test
 * rb_card_matches_effect_group performs -- card.rs:1852-1856 populates
 * `group` with `group_names.first()` and util.rs:1515-1530 (check_group) tests
 * exactly that one name. So for every input a caller can produce the condition
 * twin and the effect twin agree on the only term that can reject a card, and
 * the twin had ZERO callers: a whole-repo grep for the symbol over *.c, *.h,
 * *.py, *.md and the Makefile returned only the definition and the declaration
 * (never a call). Rust has no Condition-side filter builder either --
 * CardFilter::from_effect takes an AbilityEffect (util.rs:1838), so there is no
 * public Rust item this was a twin of. The declaration was removed from
 * include/rabuka.h in the same edit; leaving one without the other is the exact
 * failure this item exists to prevent. */

int rb_effect_value_or_count(const AbilityEffect *e, int default_value) {
    if (e) {
        int value;
        if (card_extra_int(e, "value", &value)) return value;
        if (e->count >= 0) return e->count;
    }
    return default_value;
}
/* 「(対戦相手のカードの効果でも発動する。)」
 *
 * Rust: `AbilityEffect::fires_on_opponent_effects` (card.rs:1419) returns
 * `self.fires_on_opponent_effects.unwrap_or(false)` — the parser-stamped bool
 * the bytecode carries under the key "fires_on_opponent_effects"
 * (effect_decoder_gen.rs:70), read off THE effect. Nothing re-derives it from
 * text, and nothing asks about the other abilities of the card.
 *
 * This used to substring-match 「発動する」 and 「相手」 inside the `parenthetical`
 * extra instead. Measured over the real database both answers are identical —
 * 10 effects carry the flag, exactly those 10 match the heuristic, 0
 * disagreements either way — so the change is a no-op on the corpus; it is made
 * because the flag is the actual Rust predicate and the JP matching was a second,
 * independent source that could drift on any future wording.
 *
 * NOTE for the caller: this is still a CARD-level query, i.e. "does any ability
 * of this card fire on opponent effects", which Rust has no equivalent of. See
 * game_state_abilities.c:2061 — that fallback arms effects Rust would not, and
 * the residual is measurable (4 (card, effect) pairs on flagged cards).
 */
int rb_card_fires_on_opponent_effects(int card_id) {
    int n = rb_card_num_abilities((uint32_t)card_id);
    for (int i = 0; i < n; i++) {
        Ability ab = {0};
        if (!rb_decode_card_ability((uint32_t)card_id, i, &ab)) continue;
        int fires = 0;
        for (int e = 0; e < 2 && !fires; e++) {
            const AbilityEffect *fx = e == 0 ? ab.effect : ab.cost;
            if (!fx) continue;
            { const char *rb_xv = rb_effect_extra(fx, "fires_on_opponent_effects"); if ((rb_xv != NULL)
                    && !strcmp(rb_xv, "true")) fires = 1; }
        }
        rb_free_ability(&ab);
        if (fires) return 1;
    }
    return 0;
}
/* Q228: a per-group reduction is subtracted per pay_energy step, clamped at
   zero -- 海未 bp5-004 pays 4E - groups x 1, down to 0
   (core/card/effect.rs:752 effective_energy_cost_total). */
static int effect_energy_total(const AbilityEffect *e, int groups_on_stage) {
    if (!e) return 0;
    if (rb_effect_action_type(e) == RB_ACTION_PAY_ENERGY) {
        int printed = e->count < 0 ? 0 : rb_saturate_u8(e->count);
        const char *energy = rb_effect_extra(e, "energy_count");
        if (!energy || !*energy) energy = rb_effect_extra(e, "energy");
        if (energy && *energy) {
            char *end;
            long value = strtol(energy, &end, 10);
            if (*energy && !*end && value >= 0 && value <= 255) printed = (int)value;
        }
        int reduction = rb_saturate_u8(e->cost_reduction_per_group)
                      * rb_saturate_u8(groups_on_stage);
        return rb_saturate_u8(printed - rb_saturate_u8(reduction));
    }
    int total = 0;
    for (int i = 0; i < e->n_child; i++)
        total = rb_saturate_u8(total + effect_energy_total(e->child[i], groups_on_stage));
    return total;
}
static int effect_optional_payment(const AbilityEffect *e) {
    if (!e) return 0;
    if (rb_effect_action_type(e) == RB_ACTION_PAY_ENERGY && e->is_optional) return 1;
    for (int i = 0; i < e->n_child; i++)
        if (effect_optional_payment(e->child[i])) return 1;
    return 0;
}
int rb_card_energy_cost_total(int card_id) {
    Ability ab = {0};
    if (!rb_decode_card_ability((uint32_t)card_id, 0, &ab)) return 0;
    int total = effect_energy_total(ab.cost, 0);
    rb_free_ability(&ab);
    return total;
}
int rb_card_has_optional_payment(int card_id) {
    Ability ab = {0};
    if (!rb_decode_card_ability((uint32_t)card_id, 0, &ab)) return 0;
    int optional = effect_optional_payment(ab.cost);
    rb_free_ability(&ab);
    return optional;
}
int rb_card_effective_energy_cost_total(int card_id, int groups_on_stage) {
    Ability ab = {0};
    if (!rb_decode_card_ability((uint32_t)card_id, 0, &ab)) return 0;
    int total = effect_energy_total(ab.cost, groups_on_stage);
    rb_free_ability(&ab);
    return total;
}

/* ── HeartMap (card.rs:170-223) over a Card's heart slice.
    A Card stores base | blade | need | special back to back in
    heart_color[]/heart_count[], so a HeartMap is the half-open slice
    [from, from+len) of one section. The mutators take `int *len` because in
    Rust the map owns its length: insert pushes, remove retains (shrinking),
    and clear empties. Iteration order is insertion order, i.e. blob order. ── */

static int card_slice_ok(const Card *c, int from, int len) {
    return c && from >= 0 && len >= 0 && from + len <= c->n_hearts;
}

int rb_heartmap_len(const Card *c, int from, int len) {
    return card_slice_ok(c, from, len) ? len : 0;
}

int rb_heartmap_is_empty(const Card *c, int from, int len) {
    return rb_heartmap_len(c, from, len) == 0;
}

int rb_heartmap_values_sum(const Card *c, int from, int len) {
    if (!card_slice_ok(c, from, len)) return 0;
    int sum = 0;
    for (int i = 0; i < len; i++) sum += c->heart_count[from + i];
    return sum;
}

int rb_heartmap_get(const Card *c, int from, int len, int color, int *out) {
    if (!card_slice_ok(c, from, len)) return 0;
    for (int i = 0; i < len; i++) {
        if (c->heart_color[from + i] == (uint8_t)color) {
            if (out) *out = c->heart_count[from + i];
            return 1;
        }
    }
    return 0;
}

int rb_heartmap_contains_key(const Card *c, int from, int len, int color) {
    return rb_heartmap_get(c, from, len, color, NULL);
}

/* keys()/values() indexed over the entries in insertion order. */
int rb_heartmap_key_at(const Card *c, int from, int len, int i) {
    if (!card_slice_ok(c, from, len) || i < 0 || i >= len) return -1;
    return c->heart_color[from + i];
}

int rb_heartmap_value_at(const Card *c, int from, int len, int i) {
    if (!card_slice_ok(c, from, len) || i < 0 || i >= len) return -1;
    return c->heart_count[from + i];
}

/* insert(): replace the value when the color is present, otherwise push the
   new key and grow the map. A push only fits when the slice is the tail of
   the stored array and there is spare capacity. */
int rb_heartmap_insert(Card *c, int from, int *len, int color, int val) {
    if (!c || !len || *len < 0 || val < 0 || val > 255) return 0;
    if (from < 0 || from + *len > c->n_hearts) return 0;
    for (int i = 0; i < *len; i++) {
        if (c->heart_color[from + i] == (uint8_t)color) {
            c->heart_count[from + i] = (uint8_t)val;
            return 1;
        }
    }
    if (from + *len != c->n_hearts || c->n_hearts >= RB_MAX_HEARTS) return 0;
    c->heart_color[c->n_hearts] = (uint8_t)color;
    c->heart_count[c->n_hearts] = (uint8_t)val;
    c->n_hearts++;
    (*len)++;
    return 1;
}

/* remove(): retain every entry whose color differs, shrinking the map. */
void rb_heartmap_remove(Card *c, int from, int *len, int color) {
    if (!c || !len || *len < 0 || from < 0 || from + *len > c->n_hearts) return;
    int w = from;
    for (int i = 0; i < *len; i++) {
        int idx = from + i;
        if (c->heart_color[idx] == (uint8_t)color) continue;
        if (w != idx) {
            c->heart_color[w] = c->heart_color[idx];
            c->heart_count[w] = c->heart_count[idx];
        }
        w++;
    }
    int old = *len;
    for (int i = w; i < from + old; i++) {
        c->heart_color[i] = 0;
        c->heart_count[i] = 0;
    }
    *len = w - from;
}

/* clear(): drop every entry; the map is empty afterwards. */
void rb_heartmap_clear(Card *c, int from, int *len) {
    if (!c || !len || *len < 0 || from < 0 || from + *len > c->n_hearts) return;
    for (int i = from; i < from + *len; i++) {
        c->heart_color[i] = 0;
        c->heart_count[i] = 0;
    }
    *len = 0;
}

/* entry_or_default(): the current value for the color, inserting a 0 entry
   when absent. Returns the value the caller would mutate. */
int rb_heartmap_entry_or_default(Card *c, int from, int *len, int color) {
    int value = 0;
    if (rb_heartmap_get(c, from, len ? *len : 0, color, &value)) return value;
    rb_heartmap_insert(c, from, len, color, 0);
    return 0;
}