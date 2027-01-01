/* Canonical per-unit tally resolution.
   C twin of engine/src/ability/util/per_unit.rs.

   ONE owner for every per-unit clause:
     - zone table + zone card pools (host-scoped under-member, reveal-owner
       scoped revealed_cards, stage orientation filter);
     - filtered tallies, colour counts, score sums and distinct-cost units;
     - constant-per-unit units, the raw per-unit multiplier and the discard
       per-unit count;
     - the score-path per-unit profile (modify_score / modify_required_hearts;
       engine/src/ability/effects/score.rs per_unit_matching_count);
     - the dynamic-count / draw profile (engine/src/ability/util/per_unit.rs
       GainCountRequest + DRAW_PROFILE / GAIN_PROFILE callers).

   Callers in util.c, score.c, dynamic_count.c and draw.c used to hold their
   own near-duplicate copies of this arithmetic; they now forward here. */

#include "rabuka_internal.h"
#include "per_unit.h"
#include "group_names.h"
#include <string.h>
#include <stdio.h>
#include <stdlib.h>

/* util.c:2453 legacy (card_type, group) matcher — declared here like
   dynamic_count.c does; not exported in rabuka.h. */
int rb_count_matching(const int *cards, int n, const char *card_type, const char *group);

/* ── Shared parsing helpers ─────────────────────────────────────────────── */

/* Comma / space / ideographic-comma separated list of colour names -> indices. */
int rb_parse_color_list(const char *s, int *out, int max) {
    if (!s || !*s) return 0;
    char buf[256]; strncpy(buf, s, sizeof(buf) - 1); buf[sizeof(buf) - 1] = 0;
    char *tok = strtok(buf, ",、 ");
    int n = 0;
    while (tok && n < max) {
        /* predicates.rs:944-985 matches HeartColor IDENTITY against the
           base/need HeartMap keys -- bucketing here renamed BAll to Heart00. */
        out[n++] = (int)rb_parse_heart_color(tok);
        tok = strtok(NULL, ",、 ");
    }
    return n;
}

/* "heart01,heart04,…" (the decoder's flattened heart_colors multiset) -> an
   8-bit mask of the named colours. A token is a run of ASCII letters/digits and
   anything else — ',', the ideographic '、', '[', ']', '"', space — separates,
   so no separator spelling has to be enumerated. */
static unsigned pu_color_mask(const char *list) {
    unsigned mask = 0;
    if (!list) return 0;
    for (const char *p = list; *p; ) {
        const char *start = p;
        while ((*p >= 'a' && *p <= 'z') || (*p >= 'A' && *p <= 'Z') ||
               (*p >= '0' && *p <= '9'))
            p++;
        size_t len = (size_t)(p - start);
        if (p == start) { p++; continue; }
        if (len > 5 && !strncmp(start, "heart", 5)) {
            int v = 0, nd = 0;
            for (size_t k = 5; k < len; k++) {
                if (start[k] < '0' || start[k] > '9') { nd = 0; break; }
                v = v * 10 + (start[k] - '0');
                nd++;
            }
            if (nd > 0 && v >= 0 && v < 8) mask |= 1u << v;
        }
    }
    return mask;
}

/* Does decoded card `c` print a heart of colour `col` (0..7) in its BASE or
   NEED heart map? Mirrors util.rs::card_matches_heart_colors and the
   heart_colors per-unit count. NEVER the blade map. Undecodable card satisfies
   the colour test for the score predicate (`return 1`). */
static int pu_card_has_heart_color(int cid, int col) {
    Card c; if (!rb_decode_card_by_index((uint32_t)cid, &c)) return 1;
    int blade_end = c.num_base + c.num_blade;
    int r = 0;
    for (int i = 0; i < c.n_hearts; i++) {
        if ((int)c.heart_color[i] != col || c.heart_count[i] <= 0) continue;
        if (i < c.num_base || i >= blade_end) { r = 1; break; }
    }
    rb_free_card(&c);
    return r;
}

/* util.rs:2646-2653 — the `heart_colors` per-unit arm asks "does `cid` carry a
   heart of colour `col` in EITHER map?" (base OR need, blade span skipped;
   `count > 0` load-bearing since the C decode keeps zero-count pairs). */
static int pu_card_has_base_or_need(int cid, int col) {
    Card c;
    if (!rb_decode_card_by_index((uint32_t)cid, &c)) return 0;
    int blade_end = c.num_base + c.num_blade;
    int r = 0;
    for (int i = 0; i < c.n_hearts; i++) {
        if ((int)c.heart_color[i] != col || c.heart_count[i] == 0) continue;
        if (i < c.num_base || i >= blade_end) { r = 1; break; }
    }
    rb_free_card(&c);
    return r;
}

/* util.rs:1128-1138 `card_matches_heart_colors` — base-first, NOT an OR: a card
   that PRINTS base hearts is judged on its printed hearts alone; only a card
   with no base_heart map at all (a live card) falls back to need_heart. */
static int pu_card_has_base_first(int cid, int col) {
    Card c;
    if (!rb_decode_card_by_index((uint32_t)cid, &c)) return 0;
    int start, end;
    if (c.num_base > 0) { start = 0; end = c.num_base; }
    else { start = c.num_base + c.num_blade; end = c.n_hearts; }
    int r = 0;
    for (int i = start; i < end && i < c.n_hearts; i++)
        if ((int)c.heart_color[i] == col && c.heart_count[i] > 0) { r = 1; break; }
    rb_free_card(&c);
    return r;
}

/* OR semantics over the list, i.e. util.rs::card_matches_heart_colors. */
static int pu_heart_color_matches(int cid, const char *hc) {
    if (!hc || !*hc) return 1;
    int colors[8];
    int n = rb_parse_color_list(hc, colors, 8);
    for (int i = 0; i < n; i++)
        if (pu_card_has_heart_color(cid, colors[i])) return 1;
    return 0;
}

/* Duplicate normalised names collapse to one unit (util.rs apply_distinct_filter). */
static int pu_apply_distinct(int *ids, int n) {
#ifdef RB_PROFILE_TIGHT
    uint32_t seen_h[RB_MAX_ZONE];
    int nseen = 0, kept = 0;
    for (int i = 0; i < n; i++) {
        Card c;
        char key[96];
        if (rb_decode_card_by_index((uint32_t)ids[i], &c)) {
            rb_card_normalize_name(c.name ? c.name : "", key, sizeof key);
            rb_free_card(&c);
        } else {
            key[0] = 0;
        }
        uint32_t h = 2166136261u;
        for (const unsigned char *p = (const unsigned char *)key; *p; p++)
            h = (h ^ (uint32_t)*p) * 16777619u;
        int dup = 0;
        for (int s = 0; s < nseen; s++)
            if (seen_h[s] == h) { dup = 1; break; }
        if (dup) continue;
        if (nseen < RB_MAX_ZONE) seen_h[nseen++] = h;
        ids[kept++] = ids[i];
    }
    return kept;
#else
    /* 48 KB scratch, heap and allocated once (RAM audit): as a local it made
       the frame 49 472 B, above the Dreamcast 32 KiB KOS main-thread stack.
       Single-threaded, no self re-entry. */
    static char (*seen)[96];
    if (!seen) {
        seen = (char (*)[96])rb_malloc(sizeof(char[96]) * RB_MAX_ZONE);
        if (!seen) return n;
    }
    int nseen = 0, kept = 0;
    for (int i = 0; i < n; i++) {
        Card c;
        char key[96];
        if (rb_decode_card_by_index((uint32_t)ids[i], &c)) {
            rb_card_normalize_name(c.name ? c.name : "", key, sizeof key);
            rb_free_card(&c);
        } else {
            key[0] = 0;
        }
        int dup = 0;
        for (int s = 0; s < nseen; s++)
            if (!strcmp(seen[s], key)) { dup = 1; break; }
        if (dup) continue;
        if (nseen < RB_MAX_ZONE) {
            snprintf(seen[nseen], sizeof seen[0], "%s", key);
            nseen++;
        }
        ids[kept++] = ids[i];
    }
    return kept;
#endif
}

/* single-card CardFilter::matches */
static int pu_filter_matches(const RbCardFilter *f, int cid) {
    if (cid < 0) return 0;
    int one = cid;
    int out[1];
    return rb_matching_ids(f, &one, 1, out, 1) == 1;
}

/* ── Per-unit clause vocabulary ───────────────────────────────────────────
   Rust's per-unit / zone / source / aggregate fields use ONE closed set of
   wire spellings across every profile (tally, score, draw, gain, cost). A
   sorted table resolves a clause once to a typed enum; callers switch on the
   enum instead of repeating synonym lists hand-transcribed at each site.
   Semantic overlap is intentional: "hand"/"card"/"枚" all map to distinct
   enum constants so each profile can keep its own exact precedence while
   sharing one spelling table. */
typedef enum {
    RB_PU_UNKNOWN = 0,
    RB_PU_ACTIVATING_CARD, RB_PU_CARD, RB_PU_COST, RB_PU_DISCARD,
    RB_PU_DISTINCT_COST, RB_PU_ENERGY, RB_PU_ENERGY_DECK,
    RB_PU_ENERGY_UNDER_MEMBER, RB_PU_HAND, RB_PU_HEART_COLORS,
    RB_PU_LIVE_CARD_ZONE, RB_PU_MEMBER, RB_PU_MEMBER_WITH_ENERGY_UNDER,
    RB_PU_MEMBERS, RB_PU_PAID_ENERGY, RB_PU_PRECEDING_MOVED,
    RB_PU_PREVIOUS_MOVED_CARDS, RB_PU_SCORE, RB_PU_SELECTED, RB_PU_STAGE,
    RB_PU_STAGE_AND_REVEALED_CARDS, RB_PU_SURPLUS_HEART,
    RB_PU_THIS_COST_WAITED, RB_PU_UNDER, RB_PU_UNDER_MEMBER,
    RB_PU_WAITROOM, RB_PU_WAITROOM_CARD,
    RB_PU_TSU, RB_PU_SHITA, RB_PU_HITO, RB_PU_MAI
} RbPuClause;

static const struct { const char *wire; uint16_t code; } rb_pu_clause_pairs[] = {
    { "activating_card",          RB_PU_ACTIVATING_CARD },
    { "card",                     RB_PU_CARD },
    { "cost",                     RB_PU_COST },
    { "discard",                  RB_PU_DISCARD },
    { "distinct_cost",            RB_PU_DISTINCT_COST },
    { "energy",                   RB_PU_ENERGY },
    { "energy_deck",              RB_PU_ENERGY_DECK },
    { "energy_under_member",      RB_PU_ENERGY_UNDER_MEMBER },
    { "hand",                     RB_PU_HAND },
    { "heart_colors",             RB_PU_HEART_COLORS },
    { "live_card_zone",           RB_PU_LIVE_CARD_ZONE },
    { "member",                   RB_PU_MEMBER },
    { "member_with_energy_under", RB_PU_MEMBER_WITH_ENERGY_UNDER },
    { "members",                  RB_PU_MEMBERS },
    { "paid_energy",              RB_PU_PAID_ENERGY },
    { "preceding_moved",          RB_PU_PRECEDING_MOVED },
    { "previous_moved_cards",     RB_PU_PREVIOUS_MOVED_CARDS },
    { "score",                    RB_PU_SCORE },
    { "selected",                 RB_PU_SELECTED },
    { "stage",                    RB_PU_STAGE },
    { "stage_and_revealed_cards", RB_PU_STAGE_AND_REVEALED_CARDS },
    { "surplus_heart",            RB_PU_SURPLUS_HEART },
    { "this_cost_waited",         RB_PU_THIS_COST_WAITED },
    { "under",                    RB_PU_UNDER },
    { "under_member",             RB_PU_UNDER_MEMBER },
    { "waitroom",                 RB_PU_WAITROOM },
    { "waitroom_card",            RB_PU_WAITROOM_CARD },
    { "\xE3\x81\xA4",             RB_PU_TSU },   /* つ */
    { "\xE4\xB8\x8B",             RB_PU_SHITA }, /* 下 */
    { "\xE4\xBA\xBA",             RB_PU_HITO },  /* 人 */
    { "\xE6\x9E\x9A",             RB_PU_MAI },   /* 枚 */
};

static int pu_clause_from_str(const char *s) {
    if (!s) return RB_PU_UNKNOWN;
    int lo = 0, hi = (int)(sizeof(rb_pu_clause_pairs) / sizeof(rb_pu_clause_pairs[0])) - 1;
    while (lo <= hi) {
        int mid = lo + (hi - lo) / 2;
        int cmp = strcmp(s, rb_pu_clause_pairs[mid].wire);
        if (cmp == 0) return rb_pu_clause_pairs[mid].code;
        if (cmp < 0) hi = mid - 1; else lo = mid + 1;
    }
    return RB_PU_UNKNOWN;
}

RbPerUnitDesc rb_effect_pu_desc(const AbilityEffect *e) {
    RbPerUnitDesc d;
    memset(&d, 0, sizeof d);
    if (!e) { d.clause = d.source_clause = d.location_clause = RB_PU_UNKNOWN;
              d.type_zone = -1; d.location_zone = -1; return d; }
    const char *put = rbe_per_unit_type_str(e);
    const char *loc = rbe_location_str(e);
    const char *src = rbe_per_unit_source_str(e);
    const char *hc = rbe_per_unit_heart_colors_str(e);
    const char *mode = rbe_per_unit_mode_str(e);
    d.clause = put ? pu_clause_from_str(put) : RB_PU_UNKNOWN;
    d.source_clause = src ? pu_clause_from_str(src) : RB_PU_UNKNOWN;
    d.location_clause = loc ? pu_clause_from_str(loc) : RB_PU_UNKNOWN;
    d.type_zone = put ? rb_per_unit_zone_from_str(put) : -1;
    d.location_zone = loc ? rb_core_zone_from_str(loc) : -1;
    d.mode = mode ? (int8_t)rb_per_unit_mode_from_str(mode) : RB_PUM_NONE;
    if (hc) {
        int colors[8];
        int n = rb_parse_color_list(hc, colors, 8);
        for (int i = 0; i < n && i < 8; i++) d.heart_colors[i] = (int8_t)colors[i];
        d.n_heart_colors = (int8_t)n;
    }
    return d;
}

/* per_unit_source predicate shared with effects/state.c, which does not see
   the file-private RbPuClause enum. */
int rb_per_unit_source_is_previous_moved(const char *s) {
    return pu_clause_from_str(s) == RB_PU_PREVIOUS_MOVED_CARDS;
}

/* DistinctType::from_str (vm.rs:1051) — closed 3-name vocabulary. */
static const struct { const char *wire; int code; } s_pu_distinct_pairs[] = {
    { "card_name", RB_DISTINCT_CARDNAME },
    { "distinct",  RB_DISTINCT_DISTINCT },
    { "true",      RB_DISTINCT_TRUE },
};
static int pu_distinct_from_str(const char *s) {
    if (!s) return RB_DISTINCT_NONE;
    int lo = 0, hi = (int)(sizeof(s_pu_distinct_pairs) / sizeof(s_pu_distinct_pairs[0])) - 1;
    while (lo <= hi) {
        int mid = lo + (hi - lo) / 2;
        int cmp = strcmp(s, s_pu_distinct_pairs[mid].wire);
        if (cmp == 0) return s_pu_distinct_pairs[mid].code;
        if (cmp < 0) hi = mid - 1; else lo = mid + 1;
    }
    return RB_DISTINCT_NONE;
}

/* ── Per-unit zone table and card pools ─────────────────────────────────── */

/* util.rs::per_unit_zone — the ONE generated zone spelling table for every
   per-unit clause, returning RbCoreZone (never a second zone vocabulary).
   -1 means the clause names no zone this engine can count; the tally caller
   then reads the count as 1 and the score-sum caller as 0. `枚` is the only
   contextual legacy spelling: the hand unless the clause is restricted to
   member cards, in which case it is the under-member zone. */
static int pu_unit_zone_code(const char *per_unit_type, const char *card_type) {
    int z = rb_per_unit_zone_from_str(per_unit_type);
    if (z >= 0) return z;
    if (pu_clause_from_str(per_unit_type) == RB_PU_MAI)
        return (card_type && rb_effect_card_type_is(card_type, RB_ECT_MEMBER_CARD))
                   ? RB_CORE_ZONE_UNDER_MEMBER : RB_CORE_ZONE_HAND;
    return -1;
}

/* Effect location / per_unit_location fields use the broader effect vocabulary
   (rb_constant_per_unit_zone), so after the per-unit table try the engine-wide
   legacy condition-zone decoder — still the ONE RbCoreZone enum. */
static int pu_effect_zone_code(const char *zone, const char *card_type) {
    int z = pu_unit_zone_code(zone, card_type);
    return z >= 0 ? z : rb_cond_zone_from_str(zone);
}

/* util.rs under_member_cards: ONE member's under-cards when the host is known
   and on stage; every member's only when the host is unknown. Walking every
   bag otherwise multiplied a gain by every member on stage. */
int rb_under_member_zone_cards(const RbPlayer *P, int host_card_id, int *ids, int max) {
    int area = -1;
    if (host_card_id >= 0)
        for (int s = 0; s < RB_STAGE_SIZE; s++)
            if (P->stage[s] == host_card_id) { area = s; break; }
    int lo = (area >= 0) ? area : 0;
    int hi = (area >= 0) ? area + 1 : RB_STAGE_SIZE;
    int n = 0;
    for (int s = lo; s < hi; s++)
        for (int i = 0; i < P->under_cards[s].n && n < max; i++)
            ids[n++] = P->under_cards[s].v[i];
    return n;
}

/* The cards a per-unit clause ranges over, in Rust's order and scoping. The
   wait/active state filter is STAGE-only. revealed_cards is owner-scoped to
   the target seat and drops unrecorded owners fail-closed. */
static int per_unit_zone_cards(const GameState *g, int pl, int zone,
                               const char *state_filter, int host_card_id,
                               int *ids, int max) {
    const RbPlayer *P = &g->p[pl];
    if (zone == RB_CORE_ZONE_UNDER_MEMBER)
        return rb_under_member_zone_cards(P, host_card_id, ids, max);
    if (zone == RB_CORE_ZONE_STAGE) {
        int n = 0;
        for (int i = 0; i < RB_STAGE_SIZE && n < max; i++) {
            int cid = P->stage[i];
            if (cid == RB_EMPTY_SLOT) continue;
            if (state_filter) {
                const char *ori = rb_mods_get_orientation((RbMods *)&g->mods, cid);
                if (!rb_orientation_matches_state(ori, state_filter)) continue;
            }
            ids[n++] = cid;
        }
        return n;
    }
    if (zone == RB_CORE_ZONE_REVEALED_CARDS) {
        int n = 0;
        for (int i = 0; i < g->revealed.n && n < max; i++) {
            if (rb_revealed_owner_at(g, i) != pl) continue;
            ids[n++] = g->revealed.v[i].card;
        }
        return n;
    }
    /* Rust zone_cards(ZoneId::EnergyDeck): the energy draw pile is a real
       per-unit zone (PL!N-bp8-005-*). */
    if (zone == RB_CORE_ZONE_ENERGY_DECK) {
        int n = 0;
        for (int i = 0; i < P->energy_deck.n && n < max; i++)
            ids[n++] = P->energy_deck.v[i];
        return n;
    }
    const char *zstr = rb_core_zone_to_str(zone);
    return zstr ? rb_zone_cards(g, pl, zstr, ids, max) : 0;
}

/* ── Filtered tally / heart colours / MemberWithEnergyUnder / score sum ─── */

static int per_unit_distinct_heart_colors(const GameState *g, int pl,
                                          const RbCardFilter *f, const char *heart_colors) {
    unsigned want = pu_color_mask(heart_colors);
    if (want == 0) return 0;
    const RbPlayer *P = &g->p[pl];
    unsigned found = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++) {
        int cid = P->stage[i];
        if (cid == RB_EMPTY_SLOT) continue;
        if (rb_count_matching_filter(f, &cid, 1) != 1) continue;
        for (int c = 0; c < 8; c++)
            if ((want & (1u << c)) && pu_card_has_base_or_need(cid, c))
                found |= 1u << c;
    }
    int n = 0;
    for (int c = 0; c < 8; c++) n += (found >> c) & 1u;
    return n;
}

static int per_unit_member_with_energy_under(const GameState *g, int pl, const RbCardFilter *f) {
    int n = 0;
    for (int s = 0; s < RB_STAGE_SIZE; s++) {
        int cid = g->p[pl].stage[s];
        if (cid == RB_EMPTY_SLOT) continue;
        if (f && f->n_groups > 0) {
            int ok = 0;
            for (int gi = 0; gi < f->n_groups && !ok; gi++)
                if (rb_card_matches_group_str(cid, f->groups[gi])) ok = 1;
            if (!ok) continue;
        }
        int has = 0;
        for (int k = 0; k < g->p[pl].under_cards[s].n && !has; k++)
            if (rb_card_is_energy(g->p[pl].under_cards[s].v[k])) has = 1;
        if (has) n++;
    }
    return n;
}

/* Mirror util.rs::count_filtered over a pool: filter, optional heart colours
   (base-first), then distinct(0/1) dedupe by normalised name. Returns count;
   when `out_ids` != ids the surviving ids are compacted into `ids`. */
static int per_unit_count_filtered_pool(int *ids, int n, const RbCardFilter *f,
                                        const char *heart_colors) {
    unsigned want = pu_color_mask(heart_colors);
    int kept = 0;
    for (int i = 0; i < n; i++) {
        int cid = ids[i];
        if (rb_count_matching_filter(f, &cid, 1) != 1) continue;
        if (want != 0) {
            int hit = 0;
            for (int c = 0; c < 8 && !hit; c++)
                if ((want & (1u << c)) && pu_card_has_base_first(cid, c)) hit = 1;
            if (!hit) continue;
        }
        ids[kept++] = cid;
    }
    n = kept;
    if (f && rb_distinct_should_dedupe((RbDistinctType)f->distinct))
        n = pu_apply_distinct(ids, n);
    return n;
}

/* util.rs::resolve_per_unit_count for a caller holding a whole CardFilter.
   `per_unit_count` deliberately does NOT divide here: Rust returns the card
   TALLY and each caller applies the divisor. */
int rb_per_unit_count_full(const GameState *g, int pl, const char *per_unit_type,
                           const RbCardFilter *filter, const char *heart_colors,
                           const char *state_filter, int host_card_id) {
    if (!per_unit_type) return 1;
    int pc = pu_clause_from_str(per_unit_type);
    if (pc == RB_PU_HEART_COLORS)
        return per_unit_distinct_heart_colors(g, pl, filter, heart_colors);
    if (pc == RB_PU_MEMBER_WITH_ENERGY_UNDER || pc == RB_PU_ENERGY_UNDER_MEMBER)
        return per_unit_member_with_energy_under(g, pl, filter);
    int zone = pu_unit_zone_code(per_unit_type, filter ? filter->card_type : NULL);
    if (zone < 0) return 1;
    int ids[RB_MAX_ZONE];
    int n = per_unit_zone_cards(g, pl, zone, state_filter, host_card_id, ids, RB_MAX_ZONE);
    return per_unit_count_filtered_pool(ids, n, filter, heart_colors);
}

/* Mirror util.rs::resolve_per_unit_score_sum — the SUM of the PRINTED scores
   of the cards the clause matches, for 「…のスコアの合計Nにつき」. */
static int per_unit_score_sum(const GameState *g, int pl, const char *per_unit_type,
                              const RbCardFilter *f, const char *state_filter,
                              int host_card_id) {
    int zone = pu_unit_zone_code(per_unit_type, f ? f->card_type : NULL);
    if (zone < 0) return 0;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
    RB_TIGHT_HEAP_ARRAY(int, kept, RB_MAX_ZONE);
    if (!ids || !kept) return 0;
#else
    int ids[RB_MAX_ZONE];
    int kept[RB_MAX_ZONE];
#endif
    int n = per_unit_zone_cards(g, pl, zone, state_filter, host_card_id, ids, RB_MAX_ZONE);
    int m = rb_matching_ids(f, ids, n, kept, RB_MAX_ZONE);
    long total = 0;
    for (int i = 0; i < m; i++) {
        Card c;
        if (!rb_decode_card_by_index((uint32_t)kept[i], &c)) continue;
        total += c.score;
        rb_free_card(&c);
    }
    if (total > 255) total = 255;
    return (int)total;
}

/* util.rs::distinct_cost_units -- `per_unit_aggregate: "distinct_cost"` counts
   DISTINCT EFFECTIVE COSTS, not cards. */
int rb_per_unit_distinct_cost(const GameState *g, int pl, int zone,
                              const RbCardFilter *f, int host_card_id) {
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
    RB_TIGHT_HEAP_ARRAY(int, kept, RB_MAX_ZONE);
    RB_TIGHT_HEAP_ARRAY(int, seen, RB_MAX_ZONE);
    if (!ids || !kept || !seen) return 0;
#else
    int ids[RB_MAX_ZONE];
    int kept[RB_MAX_ZONE];
    int seen[RB_MAX_ZONE];
#endif
    int n = per_unit_zone_cards(g, pl, zone, NULL, host_card_id, ids, RB_MAX_ZONE);
    int m = rb_matching_ids(f, ids, n, kept, RB_MAX_ZONE);
    RB_DEBUG_LOG("[PU_DC] pl=%d zone=%d host=%d ct='%s' group='%s' n=%d m=%d\n",
                 pl, zone, host_card_id,
                 (f && f->card_type[0]) ? f->card_type : "-",
                 (f && f->group[0]) ? f->group : "-", n, m);
    int n_seen = 0;
    for (int i = 0; i < m; i++) {
        Card c;
        if (!rb_decode_card_by_index((uint32_t)kept[i], &c)) continue;
        /* hearts.rs:84 effective_cost: a non-zero set override replaces the
           printed cost, additive deltas apply on top (the old hand-rolled sum
           added the set-inclusive total on top of the set override again). */
        int eff = rb_mods_effective_cost(g, kept[i], (int)c.cost);
        rb_free_card(&c);
        if (eff < 0) eff = 0;
        int dup = 0;
        for (int j = 0; j < n_seen; j++) if (seen[j] == eff) { dup = 1; break; }
        if (!dup && n_seen < RB_MAX_ZONE) seen[n_seen++] = eff;
    }
    return n_seen;
}

/* ── Constant per-unit units (hearts.rs:52-114) ─────────────────────────── */

int rb_constant_per_unit_units(const AbilityEffect *effect, const GameState *g, int pl,
                               int host_card_id) {
    const char *zone_str = rb_constant_per_unit_zone(effect);
    int zone = pu_effect_zone_code(zone_str, NULL);
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbCardFilter, f_heap);
    if (!f_heap) return 0;
#define f (*f_heap)
#else
    RbCardFilter f;
#endif
    rb_effect_filter_subset(effect, &f);
    /* filter.rs:722-808 resolve_excluded_names_with_selection -- the C filter
       builder has no GameState, so exclude_by_name_source is resolved HERE. */
    {
        const char *src = rbe_exclude_by_name_source_str(effect);
        if (src && *src) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
            if (!ids) return 0;
#else
            int ids[RB_MAX_ZONE];
#endif
            int n_ids = 0;
            int sc = pu_clause_from_str(src);
            if (sc == RB_PU_SELECTED) {
                for (int i = 0; i < g->n_selected_cards && n_ids < RB_MAX_ZONE; i++)
                    ids[n_ids++] = g->selected_cards[i];
            } else if (sc == RB_PU_ACTIVATING_CARD) {
                if (g->activating_card >= 0) ids[n_ids++] = g->activating_card;
            } else if (sc == RB_PU_PRECEDING_MOVED) {
                int mvs[RB_MAX_ZONE];
                int mvn = rb_game_moved_batch(g, mvs, RB_MAX_ZONE);
                for (int i = 0; i < mvn && n_ids < RB_MAX_ZONE; i++)
                    ids[n_ids++] = mvs[i];
            }
            for (int i = 0; i < n_ids && f.n_exclude_names < 8; i++) {
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_ARRAY(char, names, 192);
                if (!names) return 0;
#else
                char names[192];
#endif
                int nn = rb_card_get_card_names(ids[i], names, 192);
                const char *nm = nn > 0 ? names : NULL;
                if (nm && *nm && f.n_exclude_names < 8) {
                    char *dst = f.exclude_names[f.n_exclude_names++];
                    size_t dl = sizeof f.exclude_names[0] - 1;
                    strncpy(dst, nm, dl);
                    dst[dl] = '\0';
                }
            }
            if (f.n_exclude_names > 0) f.has_filter = 1;
        }
    }
    f.exclude_self_id = host_card_id;
    f.has_exclude_self = (host_card_id >= 0);
    if (f.has_exclude_self) f.has_filter = 1;
    RbPerUnitDesc desc = rb_effect_pu_desc(effect);

    /* per_unit.rs PerUnitArm::ActivatedThisTurn -- the unit pool is the per-turn
       ACTIVATION HISTORY, not a zone. */
    {
        int att = rbe_activated_this_turn_int(effect) == 1;
        if (att) {
            const char *put = rbe_per_unit_type_str(effect);
            int put_code = desc.clause;
            int member_only = !put || !*put || put_code == RB_PU_MEMBER ||
                              put_code == RB_PU_MEMBERS || put_code == RB_PU_HITO;
            const char *groups = rbe_group_names_str(effect);
            int n = 0;
            for (int i = 0; i < g->cards_activated_this_turn.n; i++) {
                int cid = g->cards_activated_this_turn.v[i];
                if (cid < 0) continue;
                if (member_only &&
                    (rb_card_is_live(cid) || rb_card_is_energy(cid))) continue;
                if (groups && *groups) {
#ifdef RB_PROFILE_TIGHT
                    RB_TIGHT_HEAP_ARRAY(char, buf, 192);
                    if (!buf) return 0;
#else
                    char buf[192];
#endif
                    snprintf(buf, 192, "%s", groups);
                    int ok = 0;
                    for (char *tok = strtok(buf, ","); tok && !ok; tok = strtok(NULL, ",")) {
                        while (*tok == ' ') tok++;
                        if (*tok && rb_card_matches_group_str(cid, tok)) ok = 1;
                    }
                    if (!ok) continue;
                }
                n++;
            }
            int puc = effect->per_unit_count > 0 ? effect->per_unit_count : 1;
            return n / puc;
        }
    }

    const char *state = rbe_state_str(effect);
    int per_count;
    /* Typed mode dispatch (util/per_unit.rs::resolve_constant_per_unit):
       HostCost -> DistinctCost -> ScoreSum -> tally. A missing or unexpected
       mode logs an error and falls back to the tally policy, exactly like
       Rust's resolver; sibling field spellings no longer pick the branch. */
    int mode = desc.mode;
    switch (mode) {
    case RB_PUM_HOST_COST: {
        int base = 0;
        Card hc;
        if (host_card_id >= 0 &&
            rb_decode_card_by_index((uint32_t)host_card_id, &hc)) {
            base = hc.cost;
            rb_free_card(&hc);
        }
        per_count = base + rb_mods_get_cost((RbMods *)&g->mods, host_card_id);
        if (per_count < 0) per_count = 0;
        break;
    }
    case RB_PUM_DISTINCT_COST:
        per_count = rb_per_unit_distinct_cost(g, pl, zone, &f, host_card_id);
        break;
    case RB_PUM_SCORE_SUM:
        per_count = per_unit_score_sum(g, pl, zone_str, &f, state, host_card_id);
        break;
    case RB_PUM_TALLY:
        per_count = rb_per_unit_count_full(g, pl, zone_str, &f, NULL, state, host_card_id);
        break;
    default:
        if (rb_debug_enabled("RB_PER_UNIT_DEBUG"))
            fprintf(stderr, "[PER_UNIT] constant chain: per_unit_mode=%s is missing or not a constant mode — falling back to tally\n",
                    rbe_per_unit_mode_str(effect) ? rbe_per_unit_mode_str(effect) : "(null)");
        per_count = rb_per_unit_count_full(g, pl, zone_str, &f, NULL, state, host_card_id);
        break;
    }

    int per_unit_count = effect->per_unit_count > 0 ? effect->per_unit_count : 1;
    const char *puc = rbe_per_unit_count_str(effect);
    if (effect->per_unit_count <= 0 && puc && *puc) per_unit_count = atoi(puc);
    if (per_unit_count < 1) per_unit_count = 1;
    int units = per_count / per_unit_count;
    int max_flag = rbe_max_int(effect) == 1;
    if (max_flag && effect->count >= 0) {
        int cap = effect->count;
        if (units > cap) units = cap;
    }
#ifdef RB_PROFILE_TIGHT
#undef f
#endif
    return units;
}

/* ── Raw multipliers and the public tally / discard entry points ────────── */

static int pu_stage_count_with_state(const GameState *g, const RbPlayer *P, const char *state) {
    int count = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++) {
        int cid = P->stage[i];
        if (cid == RB_EMPTY_SLOT) continue;
        if (state) {
            const char *ori = rb_mods_get_orientation((RbMods *)&g->mods, cid);
            if (!rb_orientation_matches_state(ori, state)) continue;
        }
        count++;
    }
    return count;
}

static int pu_member_with_energy_under(const RbPlayer *P, const char *group_csv) {
    int n = 0;
    for (int s = 0; s < RB_STAGE_SIZE; s++) {
        int cid = P->stage[s];
        if (cid == RB_EMPTY_SLOT) continue;
        if (group_csv && *group_csv && !rb_card_matches_group_csv(cid, group_csv)) continue;
        int has_energy = 0;
        for (int j = 0; j < P->under_cards[s].n; j++) {
            if (rb_card_is_energy(P->under_cards[s].v[j])) { has_energy = 1; break; }
        }
        if (has_energy) n++;
    }
    return n;
}

/* util.rs::calculate_per_unit_multiplier — raw zone lengths, no filter. */
static int pu_raw_per_unit_multiplier(const GameState *g, int pl, const char *per_unit_type,
                                      const char *state_filter, const char *group_csv) {
    if (!per_unit_type) return 1;
    const RbPlayer *P = &g->p[pl];
    switch (pu_clause_from_str(per_unit_type)) {
    case RB_PU_MEMBER: case RB_PU_HITO: case RB_PU_MEMBERS:
        return pu_stage_count_with_state(g, P, state_filter);
    case RB_PU_MEMBER_WITH_ENERGY_UNDER: case RB_PU_ENERGY_UNDER_MEMBER:
        return pu_member_with_energy_under(P, group_csv);
    case RB_PU_HAND: case RB_PU_CARD: case RB_PU_MAI:
        return P->hand.n;
    case RB_PU_ENERGY: return P->energy.n;
    case RB_PU_LIVE_CARD_ZONE: return P->live.n;
    case RB_PU_DISCARD: return P->discard.n;
    case RB_PU_UNDER_MEMBER: case RB_PU_SHITA: {
        int n = 0;
        for (int s = 0; s < RB_STAGE_SIZE; s++) n += P->under_cards[s].n;
        return n;
    }
    default: return 1;
    }
}

/* Mirror util.rs::resolve_per_unit_count (card_type, group pair contract). */
int rb_resolve_per_unit_count(const GameState *g, int pl, const char *per_unit_type,
                              const char *card_type, const char *group,
                              const char *state_filter, int host_card_id) {
    if (!per_unit_type) return 1;
    /* 「1つにつき」 on a cost that pays ENERGY counts the energy paid by the
       most recent cost step (GameModifiers::last_cost_energy_count). */
    int pc = pu_clause_from_str(per_unit_type);
    if (pc == RB_PU_TSU)
        return ((RbMods *)&g->mods)->last_cost_energy_count;
    /* "waitroom" and "live" are already in the generated per-unit table;
       "under" is the one legacy spelling that still needs normalising. */
    if (pc == RB_PU_UNDER) per_unit_type = "under_member";
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbCardFilter, f_heap);
    if (!f_heap) return 0;
#define f (*f_heap)
#else
    RbCardFilter f;
#endif
    memset(&f, 0, sizeof f);
    if (card_type) strncpy(f.card_type, card_type, sizeof f.card_type - 1);
    if (group)     strncpy(f.group, group, sizeof f.group - 1);
    f.has_filter = (card_type && card_type[0]) || (group && group[0]);
    if (!f.has_filter) f.has_filter = 0;
    /* preserve the (card_type, group) pair contract: no distinct / colours */
    int r = rb_per_unit_count_full(g, pl, per_unit_type, &f, NULL, state_filter, host_card_id);
#ifdef RB_PROFILE_TIGHT
#undef f
#endif
    return r;
}

/* Mirror util.rs::resolve_discard_per_unit_count. Rust reads the RESOLVER-owned
   moved batch first, never the global movement ring; only the old approximation
   falls back to recently_moved when nothing was tracked. */
int rb_resolve_discard_per_unit_count(const GameState *g, int last_discard_count,
                                      const char *card_type, const char *group) {
    int nm = g ? rb_resolver_moved_count(g) : 0;
    if (nm > 0) {
        const int16_t *moved = rb_resolver_moved_cards(g, NULL);
        int *ids = (int *)malloc((size_t)nm * sizeof(*ids));
        if (!ids) { fprintf(stderr, "[ALLOC_FAIL] per_unit moved ids=%d\n", nm); abort(); }
        for (int i = 0; i < nm; i++) ids[i] = moved[i];
        int matched = rb_count_matching(ids, nm, card_type, group);
        free(ids);
        return matched;
    }
    if (g->recently_moved.n > 0) {
        RB_AUTO_HEAP_ARRAY(int, ids, g->recently_moved.n);
        for (int i = 0; i < g->recently_moved.n; i++) ids[i] = g->recently_moved.v[i];
        return rb_count_matching(ids, g->recently_moved.n, card_type, group);
    }
    return last_discard_count;
}

/* ── Score-path per-unit profile (score.rs per_unit_matching_count) ─────── */

/* score.rs per-unit zones. Returns -1 for an unknown zone so the caller can
   reproduce util.rs's `_ => return 1`. */
static int pu_score_zone_cards(const RbPlayer *P, int zone, int *out, int max) {
    int n = 0;
    switch (zone) {
    case RB_CORE_ZONE_STAGE:
        for (int i = 0; i < RB_STAGE_SIZE && n < max; i++)
            if (P->stage[i] != RB_EMPTY_SLOT) out[n++] = P->stage[i];
        return n;
    case RB_CORE_ZONE_HAND:
        for (int i = 0; i < P->hand.n && n < max; i++) out[n++] = P->hand.v[i];
        return n;
    case RB_CORE_ZONE_UNDER_MEMBER:
        for (int s = 0; s < RB_STAGE_SIZE; s++)
            for (int i = 0; i < P->under_cards[s].n && n < max; i++)
                out[n++] = P->under_cards[s].v[i];
        return n;
    case RB_CORE_ZONE_DISCARD:
    case RB_CORE_ZONE_WAITROOM:
        for (int i = 0; i < P->discard.n && n < max; i++) out[n++] = P->discard.v[i];
        return n;
    case RB_CORE_ZONE_LIVE_CARD_ZONE:
        for (int i = 0; i < P->live.n && n < max; i++) out[n++] = P->live.v[i];
        return n;
    case RB_CORE_ZONE_SUCCESS_LIVE_ZONE:
        for (int i = 0; i < P->success.n && n < max; i++) out[n++] = P->success.v[i];
        return n;
    default:
        return -1;
    }
}

int rb_score_per_unit_count(const GameState *gs, int pl, const RbCardFilter *filter,
                            const char *zone, const char *heart_colors,
                            const RbPerUnitDesc *desc, const char *state_filter) {
    const RbPlayer *P = &gs->p[pl];
    int zc = pu_clause_from_str(zone);

    /* score.rs:130-138 -- 「これによりウェイトにしたメンバー1人につき」 counts
       the members waited BY THIS COST, not a stage tally. */
    if (desc && desc->source_clause == RB_PU_THIS_COST_WAITED)
        return gs->n_last_cost_waited_members;

    /* score.rs:52-100 / :169-173 -- 「余剰ハートの heart02 2つにつき」 counts
       SURPLUS HEARTS. The per-colour breakdown lives on the performance
       snapshot written before ライブ成功時 abilities fire. A colour filter with
       no snapshot fails CLOSED at 0. */
    if (zc == RB_PU_SURPLUS_HEART) {
        int ncol = desc ? desc->n_heart_colors : 0;
        if (ncol > 0) {
            if (!gs->live_surplus_ready_this_turn) return 0;
            /* score.rs:37-56: newest snapshot for this player in the current
               turn; the list is the whole game's history. */
            for (int si = gs->n_snapshots - 1; si >= 0; si--) {
                if (gs->snapshots[si].player != pl ||
                    gs->snapshots[si].turn != gs->turn)
                    continue;
                int total = 0;
                for (int c = 0; c < ncol; c++)
                    total += gs->snapshots[si].surplus_per_color[desc->heart_colors[c]];
                return total;
            }
            return 0;
        }
        return (pl == 0) ? gs->self_live_surplus_count
                         : gs->opponent_live_surplus_count;
    }

    /* score.rs:174-178 -- `paid_energy` is the generic 「Nつにつき」 counter
       applied to an ENERGY cost. */
    if (zc == RB_PU_PAID_ENERGY) {
        if (rb_debug_enabled("RB_MOVE_DEBUG"))
            fprintf(stderr, "[PER_UNIT_paid_energy] last_cost_energy_count=%d\n",
                    gs->mods.last_cost_energy_count);
        return gs->mods.last_cost_energy_count;
    }

    /* util.rs:2320-2344 — per_unit_type "heart_colors" counts the DISTINCT
       heart colours carried by stage members that pass the filter. */
    if (zc == RB_PU_HEART_COLORS) {
        int colors[8];
        int ncol = rb_parse_color_list(heart_colors, colors, 8);
        if (ncol == 0) return 0;
        int stage[RB_STAGE_SIZE]; int ns = 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (P->stage[i] != RB_EMPTY_SLOT) stage[ns++] = P->stage[i];
        int found[8]; memset(found, 0, sizeof found);
        for (int i = 0; i < ns; i++) {
            if (!pu_filter_matches(filter, stage[i])) continue;
            for (int c = 0; c < ncol; c++)
                if (pu_card_has_heart_color(stage[i], colors[c])) found[colors[c]] = 1;
        }
        int r = 0;
        for (int c = 0; c < 8; c++) r += found[c];
        return r;
    }

    /* score.rs:154-168 -- the UNION of the stage and the reveal buffer. The
       filter's `distinct` keeps one unit per NAME across both halves. */
    if (zc == RB_PU_STAGE_AND_REVEALED_CARDS) {
        int pool[RB_MAX_ZONE]; int np = 0;
        for (int i = 0; i < RB_STAGE_SIZE && np < RB_MAX_ZONE; i++)
            if (P->stage[i] != RB_EMPTY_SLOT) pool[np++] = P->stage[i];
        for (int i = 0; i < gs->revealed.n && np < RB_MAX_ZONE; i++) {
            if (rb_revealed_owner_at(gs, i) != pl) continue;
            pool[np++] = gs->revealed.v[i].card;
        }
        int keep2[RB_MAX_ZONE]; int nk2 = 0;
        for (int i = 0; i < np; i++) {
            if (!pu_filter_matches(filter, pool[i])) continue;
            if (heart_colors && *heart_colors &&
                !pu_heart_color_matches(pool[i], heart_colors)) continue;
            keep2[nk2++] = pool[i];
        }
        if (filter->distinct) nk2 = pu_apply_distinct(keep2, nk2);
        return nk2;
    }

    /* score.rs:225-227 — the つ counter is the energy paid by the current cost
       step. */
    if (zc == RB_PU_TSU) return gs->mods.last_cost_energy_count;

    /* util.rs:2350-2357 — "枚" is under_member only when the filter already
       pins card_type to member_card, otherwise it counts hand cards. */
    const char *eff_zone_str = zone;
    if (zc == RB_PU_MAI)
        eff_zone_str = (filter->card_type[0] && rb_effect_card_type_is(filter->card_type, RB_ECT_MEMBER_CARD))
                     ? "under_member" : "hand";
    int eff_zone = pu_effect_zone_code(eff_zone_str, filter->card_type);

    /* score.rs:151-153 -- revealed buffer through the same filter. */
    if (zone && rb_core_zone_is(zone, RB_CORE_ZONE_REVEALED_CARDS)) {
        int keep[RB_MAX_ZONE]; int nk = 0;
        for (int i = 0; i < gs->revealed.n && nk < RB_MAX_ZONE; i++) {
            if (rb_revealed_owner_at(gs, i) != pl) continue;
            int cid = gs->revealed.v[i].card;
            if (!pu_filter_matches(filter, cid)) continue;
            if (heart_colors && *heart_colors &&
                !pu_heart_color_matches(cid, heart_colors)) continue;
            keep[nk++] = cid;
        }
        if (filter->distinct) nk = pu_apply_distinct(keep, nk);
        return nk;
    }

    int ids[RB_MAX_ZONE];
    int n = pu_score_zone_cards(P, eff_zone, ids, RB_MAX_ZONE);
    if (n < 0) return 1;
    if (n == 0) return 0;

    /* util.rs:2404-2413 — the state filter only applies to the literal stage
       zone (preserve the pre-existing C gate for "member"/"人" aliases). */
    if (state_filter && pu_clause_from_str(eff_zone_str) == RB_PU_STAGE) {
        int kept = 0;
        for (int i = 0; i < n; i++) {
            const char *ori = rb_mods_get_orientation((RbMods *)&gs->mods, ids[i]);
            if (!rb_orientation_matches_state(ori, state_filter)) continue;
            ids[kept++] = ids[i];
        }
        n = kept;
    }

    int keep[RB_MAX_ZONE];
    if (!heart_colors || !*heart_colors) {
        int nk = 0;
        for (int i = 0; i < n; i++)
            if (pu_filter_matches(filter, ids[i]))
                keep[nk++] = ids[i];
        n = nk;
    } else {
        int nk = 0;
        for (int i = 0; i < n; i++) {
            if (!pu_filter_matches(filter, ids[i])) continue;
            if (!pu_heart_color_matches(ids[i], heart_colors)) continue;
            keep[nk++] = ids[i];
        }
        n = nk;
    }
    if (filter->distinct) n = pu_apply_distinct(keep, n);
    return n;
}

/* ── Dynamic-count / draw union (CANONICAL profile arms) ────────────────── */

/* util.rs::resolve_per_unit_count / calculate_per_unit_multiplier union used by
   look/score/dynamic callers (location wins over per_unit_type; "heart_colors"
   is matched before `location`; "つ" is last_cost_energy_count; "discard" reads
   the moved batch). */
int rb_dynamic_per_unit_units(const GameState *g, int pl, int host_cid,
                              const AbilityEffect *e, const char *card_type) {
    const char *put = rbe_per_unit_type_str(e);
    const char *loc = rbe_location_str(e);
    const char *heart_colors = rbe_heart_colors_str(e);
    const char *state_filter = rbe_state_str(e);
    RbPerUnitDesc desc = rb_effect_pu_desc(e);

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbCardFilter, f_heap);
    if (!f_heap) return 0;
#define f (*f_heap)
#else
    RbCardFilter f;
#endif
    rb_effect_filter_subset(e, &f);
    if (f.has_group && f.group[0]) {
        char gbuf[128];
        const char *g1 = rb_group_name_first(f.group, gbuf, sizeof gbuf);
        strncpy(f.group, g1 ? g1 : "", sizeof f.group - 1);
        f.group[sizeof f.group - 1] = 0;
        if (!f.group[0]) f.has_group = 0;
    }

    /* score.rs:219-224 — "heart_colors" is a PSEUDO-zone matched BEFORE the
       `location` lookup. */
    int put_code = desc.clause;
    int loc_code = desc.location_clause;
    if (put_code == RB_PU_HEART_COLORS) {
        int r = per_unit_distinct_heart_colors(g, pl, &f, heart_colors);
        return r;
    }

    /* score.rs:225-227 / resource.rs — 「1つにつき」 is last_cost_energy_count. */
    if (put_code == RB_PU_TSU || loc_code == RB_PU_TSU) {
        return g->mods.last_cost_energy_count;
    }

    /* util.rs:2560-2575 / deck.rs:258-269 — per_unit_type "discard" counts the
       cards MOVED BY THE CURRENT COST/EFFECT BATCH through the effect filter,
       with last_cost_discard_count as fallback. */
    if (put && rb_core_zone_is(put, RB_CORE_ZONE_DISCARD)) {
        int r = rb_resolve_discard_per_unit_count(g, g->mods.last_cost_discard_count,
                                                  card_type, f.has_group ? f.group : NULL);
        return r;
    }

    int zone = pu_unit_zone_code(loc ? loc : put, card_type);
    if (zone < 0) {
        return 1;
    }

    const RbPlayer *P = &g->p[pl];
    int ids[RB_MAX_ZONE];
    int n = 0;
    if (zone == RB_CORE_ZONE_STAGE) {
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (P->stage[i] != RB_EMPTY_SLOT) ids[n++] = P->stage[i];
        if (state_filter && *state_filter) {
            int kept = 0;
            for (int i = 0; i < n; i++) {
                const char *ori = rb_mods_get_orientation((RbMods *)&g->mods, ids[i]);
                if (!rb_orientation_matches_state(ori, state_filter)) continue;
                ids[kept++] = ids[i];
            }
            n = kept;
        }
        /* per_unit.rs:561-574 -- exclude_self drops the ACTIVATING card from
           the grouped-stage tally (Q362). */
        {
            int xs = rbe_exclude_self_int(e) == 1;
            if (xs && g->activating_card >= 0) {
                int kept = 0;
                for (int i = 0; i < n; i++) {
                    if (ids[i] == g->activating_card) continue;
                    ids[kept++] = ids[i];
                }
                n = kept;
            }
        }
    } else if (zone == RB_CORE_ZONE_UNDER_MEMBER) {
        n = rb_under_member_zone_cards(P, host_cid, ids, RB_MAX_ZONE);
    } else if (zone == RB_CORE_ZONE_DISCARD || zone == RB_CORE_ZONE_WAITROOM) {
        for (int i = 0; i < P->discard.n && n < RB_MAX_ZONE; i++)
            ids[n++] = P->discard.v[i];
    } else if (zone == RB_CORE_ZONE_LIVE_CARD_ZONE) {
        for (int i = 0; i < P->live.n && n < RB_MAX_ZONE; i++)
            ids[n++] = P->live.v[i];
    } else if (zone == RB_CORE_ZONE_SUCCESS_LIVE_ZONE) {
        for (int i = 0; i < P->success.n && n < RB_MAX_ZONE; i++)
            ids[n++] = P->success.v[i];
    } else if (zone == RB_CORE_ZONE_HAND) {
        for (int i = 0; i < P->hand.n && n < RB_MAX_ZONE; i++)
            ids[n++] = P->hand.v[i];
    } else {
        return 1;
    }
    int r = per_unit_count_filtered_pool(ids, n, &f, heart_colors);
#ifdef RB_PROFILE_TIGHT
#undef f
#endif
    return r;
}

/* Draw-path per-unit matching count (deck.rs DRAW_PROFILE). Returns the raw
   count; the draw caller applies scale_per_unit_draw_count (discard/energy
   divide by per_unit_count, every other type multiplies). */
int rb_draw_per_unit_matching_count(const GameState *g, int pl,
                                    const AbilityEffect *e, int last_discard_count) {
    const char *put = rbe_per_unit_type_str(e);
    RbPerUnitDesc desc = rb_effect_pu_desc(e);

    if (desc.source_clause == RB_PU_THIS_COST_WAITED)
        return g->n_last_cost_waited_members;

    if (put && rb_core_zone_is(put, RB_CORE_ZONE_DISCARD)) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(RbCardFilter, pf_heap);
        if (!pf_heap) return 0;
#define pf (*pf_heap)
#else
        RbCardFilter pf;
#endif
        rb_effect_filter_subset(e, &pf);
        int disc;
        if (g->recently_moved.n > 0) {
            RB_AUTO_HEAP_ARRAY(int, ids, g->recently_moved.n);
            for (int i = 0; i < g->recently_moved.n; i++) ids[i] = g->recently_moved.v[i];
            disc = rb_count_matching_filter(&pf, ids, g->recently_moved.n);
        }
        else
            disc = last_discard_count;
#ifdef RB_PROFILE_TIGHT
#undef pf
#endif
        return disc;
    }

    const char *pu_group = rbe_group_names_str(e);
    int put_code = desc.clause;
    /* util/per_unit.rs:661-666 — draw per changed-state member (e.g.
       PL!-pb2-018-P+ 「これによりアクティブにしたメンバー1人につき、カードを1枚引く」). */
    if (put_code == RB_PU_MEMBER && (!pu_group || !pu_group[0])) {
        extern int rb_rules_peek_changed_state_members(GameState *g, int *out, int cap);
        int changed[64];
        int nch = rb_rules_peek_changed_state_members((GameState *)g, changed, 64);
        if (nch > 0) return nch;
    }
    if ((put_code == RB_PU_MEMBER || put_code == RB_PU_MEMBERS) &&
        pu_group && pu_group[0]) {
        /* util/per_unit.rs GroupedStageMembers (DRAW_PROFILE). */
        char gbuf[128];
        snprintf(gbuf, sizeof gbuf, "%s", pu_group);
        const char *names[8];
        int nnames = 0;
        char *gp = gbuf;
        while (*gp && nnames < 8) {
            names[nnames++] = gp;
            char *comma = strchr(gp, ',');
            if (!comma) break;
            *comma = '\0';
            gp = comma + 1;
        }
        int excl = rbe_exclude_self_int(e) == 1;
        const char *state = rbe_state_str(e);
        int n = 0;
        for (int s = 0; s < RB_STAGE_SIZE; s++) {
            int cid = g->p[pl].stage[s];
            if (cid == RB_EMPTY_SLOT) continue;
            if (excl && cid == g->activating_card) continue;
            if (state) {
                const char *o = rb_mods_get_orientation((RbMods *)&g->mods, cid);
                if (!rb_orientation_matches_state(o, state)) continue;
            }
            if (!rb_card_matches_any_group(cid, names, nnames)) continue;
            n++;
        }
        return n;
    }

    return pu_raw_per_unit_multiplier(g, pl, put,
                                      rbe_state_str(e), pu_group);
}

/* ── Constant ModifyCost per-unit units (modifiers.rs:1194-1259) ────────── */

int rb_cost_per_unit_units(const GameState *g, int pl, const AbilityEffect *e,
                           int host_card_id) {
    /* modifiers.rs:2694-2705 -- `per_unit_aggregate: "distinct_cost"` routes to
       hearts.rs:61-87 distinct_cost_units: DISTINCT EFFECTIVE COSTS among the
       HOST-SCOPED under-member stack, filtered by the effect's filter. */
    const char *agg = rbe_per_unit_aggregate_str(e);
    if (pu_clause_from_str(agg) == RB_PU_DISTINCT_COST) {
        int zone = pu_effect_zone_code(rb_constant_per_unit_zone(e), NULL);
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(RbCardFilter, f_heap);
        if (!f_heap) return 0;
#define f (*f_heap)
#else
        RbCardFilter f;
#endif
        rb_effect_filter_subset(e, &f);
        f.exclude_self_id = host_card_id;
        f.has_exclude_self = (host_card_id >= 0);
        if (f.has_exclude_self) f.has_filter = 1;
        int n_seen = rb_per_unit_distinct_cost(g, pl, zone, &f, host_card_id);
#ifdef RB_PROFILE_TIGHT
#undef f
#endif
        return n_seen;
    }
    const char *per_unit_loc = rbe_per_unit_location_str(e);
    const char *loc = rbe_location_str(e);
    const char *count_zone = (per_unit_loc && *per_unit_loc) ? per_unit_loc
                             : ((loc && *loc) ? loc : "hand");
    const char *group_csv = rbe_group_names_str(e);
    char group_buf[128];
    const char *group = rb_group_name_first(group_csv, group_buf, sizeof group_buf);
    if (group && *group && rb_core_zone_is(count_zone, RB_CORE_ZONE_STAGE)) {
        int n = 0;
        for (int s = 0; s < RB_STAGE_SIZE; s++) {
            int id = g->p[pl].stage[s];
            if (id == RB_EMPTY_SLOT) continue;
            if (rb_card_matches_group_str(id, group)) n++;
        }
        return n;
    }
    if (rb_core_zone_is(count_zone, RB_CORE_ZONE_UNDER_MEMBER)) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, under, RB_STAGE_SIZE * 16);
        RB_TIGHT_HEAP_ARRAY(int, host, RB_STAGE_SIZE * 16);
        if (!under || !host) return 0;
#else
        int under[RB_STAGE_SIZE * 16];
        int host[RB_STAGE_SIZE * 16];
#endif
        int m = rb_stage_under_cards_with_hosts(&g->p[pl], under, host,
                                                 RB_STAGE_SIZE * 16);
        if (!group || !*group) return m;
        int n = 0;
        for (int i = 0; i < m; i++)
            if (rb_card_matches_group_str(under[i], group)) n++;
        return n;
    }
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
    if (!ids) return 0;
#else
    int ids[RB_MAX_ZONE];
#endif
    return rb_zone_cards(g, pl, count_zone, ids, RB_MAX_ZONE);
}

/* ── Gain-resource per-unit multiplier (resource.rs calculate_gain_multiplier) */

int rb_gain_per_unit_multiplier(const GameState *g, int who,
                                const AbilityEffect *e, int per_unit,
                                int base_count, const char *per_unit_type) {
    if (!per_unit) return base_count;
    const char *loc = rbe_location_str(e);
    const char *zone = loc ? loc : per_unit_type;
    RbPerUnitDesc desc = rb_effect_pu_desc(e);
    /* per_unit.rs:621-637 PerUnitOverride::PreviousMovedCards -- the cards the
       preceding action moved are the unit pool, NOT a zone tally. With a
       recipient POSITION named, `card_type` describes the recipient and is
       cleared for the count (the group stays). */
    if (desc.source_clause == RB_PU_PREVIOUS_MOVED_CARDS) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(RbCardFilter, pf_heap);
        if (!pf_heap) return base_count;
#define pf (*pf_heap)
#else
        RbCardFilter pf;
#endif
        rb_effect_filter_subset(e, &pf);
        if (rbe_position_str(e)) pf.card_type[0] = 0;
        /* per_unit.rs:621-636 + :970-992 resolve_discard_per_unit_count:
           MovedBatchFiltered { pool: req.this_ability_moved, fallback:
           last_discard_count }. When THIS resolution moved nothing, the
           unfiltered last_cost_discards scalar is used — never the global
           recently_moved batch. */
        int nm = rb_resolver_moved_count(g);
        int n = 0;
        if (nm > 0) {
            const int16_t *moved16 = rb_resolver_moved_cards(g, NULL);
            int *moved = (int *)malloc((size_t)nm * sizeof(*moved));
            if (!moved) { fprintf(stderr, "[ALLOC_FAIL] per_unit moved ids=%d\n", nm); abort(); }
            for (int i = 0; i < nm; i++) moved[i] = moved16[i];
            n = rb_count_matching_filter(&pf, moved, nm);
            free(moved);
        } else if (g) {
            n = g->mods.last_cost_discard_count > 0 ? g->mods.last_cost_discard_count : 0;
        }
        int puc = e->per_unit_count > 0 ? e->per_unit_count
                                        : rbe_per_unit_count_atoi(e, 1);
        if (puc <= 0) puc = 1;
        int units = n / puc;
        int cap = e->repeat_limit > 0 ? e->repeat_limit
                                      : rbe_repeat_limit_atoi(e, 0);
        if (cap > 0 && units > cap) units = cap;
        int base = rbe_resource_icon_count_atoi(e, e->count > 0 ? e->count : 1);
        if (base < 0) base = 1;
        if (rb_debug_enabled("RB_MOVE_DEBUG"))
            fprintf(stderr, "[GAIN_PREVMOVED] moved=%d matched=%d units=%d base=%d\n",
                    nm, n, units, base);
        return units * base;
#ifdef RB_PROFILE_TIGHT
#undef pf
#endif
    }
    /* One zone vocabulary: decode once onto RbCoreZone instead of repeating
       rb_core_zone_is string lookups at every branch. */
    int zc = pu_clause_from_str(zone);
    int z = rb_cond_zone_from_str(zone);
    /* per_unit.rs:845-858 `per_unit_zone`: "card" and "hand" are the HAND zone. */
    if (zc == RB_PU_CARD) z = RB_CORE_ZONE_HAND;
    int matching = 0;
    int helper_units = -1;   /* >= 0: matching already went through the divisor */
    if (zc == RB_PU_PAID_ENERGY) matching = g->mods.last_cost_energy_count;
    else if (zc == RB_PU_TSU) matching = g->p[who].energy_active;
    else if (zone && z != RB_CORE_ZONE_UNDER_MEMBER && z != RB_CORE_ZONE_DISCARD &&
             z != RB_CORE_ZONE_WAITROOM && zc != RB_PU_WAITROOM_CARD &&
             z != RB_CORE_ZONE_ENERGY_DECK) {
        /* The generic zone tally is Rust resolve_per_unit_count with the FULL
           CardFilter, already ported as rb_constant_per_unit_units. The helper
           applies per_unit_count and the `max` cap itself. */
        helper_units = rb_constant_per_unit_units(e, g, who, g->activating_card);
    } else if (zone) matching = rb_count_in_zone(g, who, zone);

    /* under_member is not a plain zone count: scope to the HOST's under-cards,
       apply the effect's filter terms, then the distinct-name rule. */
    if (zone && rb_core_zone_is(zone, RB_CORE_ZONE_UNDER_MEMBER)) {
        int host = g->activating_card;
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, pool, RB_MAX_ZONE);
        RB_TIGHT_HEAP_ARRAY(int, kept, RB_MAX_ZONE);
        if (!pool || !kept) return base_count;
#else
        int pool[RB_MAX_ZONE];
        int kept[RB_MAX_ZONE];
#endif
        int np = 0;
        if (host >= 0) {
            for (int sl = 0; sl < RB_STAGE_SIZE; sl++)
                if (g->p[who].stage[sl] == host) {
                    for (int k = 0; k < g->p[who].under_cards[sl].n && np < RB_MAX_ZONE; k++)
                        pool[np++] = g->p[who].under_cards[sl].v[k];
                    break;
                }
        } else {
            for (int sl = 0; sl < RB_STAGE_SIZE; sl++)
                for (int k = 0; k < g->p[who].under_cards[sl].n && np < RB_MAX_ZONE; k++)
                    pool[np++] = g->p[who].under_cards[sl].v[k];
        }
        const char *uct = e->card_type_field[0] ? e->card_type_field : NULL;
        const char *ugr = rbe_group_names_str(e);
        const char *ucp = rbe_card_property_str(e);
        int uneg_on = rbe_negation_int(e) == 1;
        int nk = 0;
        for (int i = 0; i < np; i++) {
            int cid = pool[i];
            if (uct && *uct && !card_matches_card_type_filter(cid, uct)) continue;
            if (ugr && !rb_card_matches_group_csv(cid, ugr)) continue;
            if (ucp && *ucp) {
                Card c;
                const Card *card = rb_decode_card_by_index((uint32_t)cid, &c) ? &c : NULL;
                int passes = rb_check_card_property(ucp, uneg_on, card);
                if (card) rb_free_card(&c);
                if (!passes) continue;
            }
            kept[nk++] = cid;
        }
        const char *ds = rbe_distinct_str(e);
        RbDistinctType dt = (RbDistinctType)pu_distinct_from_str(ds);
        if (rb_debug_enabled("RB_MOVE_DEBUG"))
            fprintf(stderr, "[UNDER_MEMBER_COUNT] host=%d pool=%d kept=%d distinct=%s\n",
                    host, np, nk, ds ? ds : "-");
        if (dt == RB_DISTINCT_CARDNAME) {
            /* query.rs:184-185: for DistinctType::CardName the per-unit count
               is the JOINT-AWARE unit count (Q278/Q279). */
            matching = rb_count_distinct_member_name_units(kept, nk);
        } else if (rb_distinct_should_dedupe(dt)) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, deduped, RB_MAX_ZONE);
            if (!deduped) return base_count;
#else
            int deduped[RB_MAX_ZONE];
#endif
            nk = rb_apply_distinct_filter(kept, nk, dt, deduped, RB_MAX_ZONE);
            matching = nk;
        } else {
            matching = nk;
        }
    }
    int ptc = pu_clause_from_str(per_unit_type);
    if (ptc == RB_PU_DISCARD || ptc == RB_PU_WAITROOM ||
        ptc == RB_PU_WAITROOM_CARD) {
        if (g->recently_moved.n > 0) {
            /* Rust resolve_per_unit_matching_count applies the effect's WHOLE
               CardFilter to the moved set (per_unit.rs:960-962 count_filtered). */
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_VAR(RbCardFilter, pf2_heap);
            if (!pf2_heap) return base_count;
#define pf (*pf2_heap)
#else
            RbCardFilter pf;
#endif
            rb_effect_filter_subset(e, &pf);
            RB_AUTO_HEAP_ARRAY(int, ids, g->recently_moved.n);
            for (int i = 0; i < g->recently_moved.n; i++) ids[i] = g->recently_moved.v[i];
            matching = rb_count_matching_filter(&pf, ids, g->recently_moved.n);
        } else {
            matching = g->mods.last_cost_discard_count;
        }
#ifdef RB_PROFILE_TIGHT
#undef pf
#endif
    } else if (ptc == RB_PU_ENERGY_DECK) {
        matching = g->recently_moved.n;
    }
    int per_unit_count = e->per_unit_count > 0 ? e->per_unit_count
                                               : rbe_per_unit_count_atoi(e, 1);
    if (per_unit_count <= 0) per_unit_count = 1;
    int units = (helper_units >= 0) ? helper_units : matching / per_unit_count;
    int is_max = rbe_max_bool(e);
    if (is_max && e->count > 0 && units > e->count) units = e->count;
    int cap = e->repeat_limit > 0 ? e->repeat_limit
                                  : rbe_repeat_limit_atoi(e, 0);
    if (cap > 0 && units > cap) units = cap;
    int per_unit_base = is_max ? 1
        : rbe_resource_icon_count_atoi(e, e->count > 0 ? e->count : 1);
    if (per_unit_base < 0) per_unit_base = 1;
    return units * per_unit_base;
}
