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

#include "rabuka.h"
#include "per_unit.h"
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

/* ── Per-unit zone table and card pools ─────────────────────────────────── */

/* Mirror util.rs::per_unit_zone: which zone a per-unit clause counts over.
   NULL means the clause names no zone this engine can count; the tally caller
   then reads the count as 1 and the score-sum caller as 0. `枚` is the hand
   unless the filter restricts the clause to member cards, in which case it is
   the under-member zone. */
static const char *per_unit_zone_name(const char *per_unit_type, const RbCardFilter *f) {
    if (!per_unit_type) return NULL;
    if (!strcmp(per_unit_type, "stage") || !strcmp(per_unit_type, "member") ||
        !strcmp(per_unit_type, "人") || !strcmp(per_unit_type, "members"))
        return "stage";
    if (!strcmp(per_unit_type, "hand") || !strcmp(per_unit_type, "card")) return "hand";
    if (!strcmp(per_unit_type, "under_member")) return "under_member";
    if (!strcmp(per_unit_type, "枚"))
        return (f && f->card_type[0] && !strcmp(f->card_type, "member_card"))
                   ? "under_member" : "hand";
    if (!strcmp(per_unit_type, "discard")) return "discard";
    if (!strcmp(per_unit_type, "revealed_cards")) return "revealed_cards";
    if (!strcmp(per_unit_type, "live_card_zone")) return "live";
    if (!strcmp(per_unit_type, "success_live_zone") ||
        !strcmp(per_unit_type, "success_live_card_zone"))
        return "success";
    return NULL;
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
            ids[n++] = P->under_cards[s].cards[i];
    return n;
}

/* The cards a per-unit clause ranges over, in Rust's order and scoping. The
   wait/active state filter is STAGE-only. revealed_cards is owner-scoped to
   the target seat and drops unrecorded owners fail-closed. */
static int per_unit_zone_cards(const GameState *g, int pl, const char *zone,
                               const char *state_filter, int host_card_id,
                               int *ids, int max) {
    const RbPlayer *P = &g->p[pl];
    if (!strcmp(zone, "under_member"))
        return rb_under_member_zone_cards(P, host_card_id, ids, max);
    if (!strcmp(zone, "stage")) {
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
    if (!strcmp(zone, "revealed_cards")) {
        int n = 0;
        for (int i = 0; i < g->n_revealed && n < max; i++) {
            if (rb_revealed_owner_at(g, i) != pl) continue;
            ids[n++] = g->revealed_cards[i];
        }
        return n;
    }
    return rb_zone_cards(g, pl, zone, ids, max);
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
            if (rb_card_is_energy(g->p[pl].under_cards[s].cards[k])) has = 1;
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
    if (!strcmp(per_unit_type, "heart_colors"))
        return per_unit_distinct_heart_colors(g, pl, filter, heart_colors);
    if (!strcmp(per_unit_type, "member_with_energy_under") ||
        !strcmp(per_unit_type, "energy_under_member"))
        return per_unit_member_with_energy_under(g, pl, filter);
    const char *zone = per_unit_zone_name(per_unit_type, filter);
    if (!zone) return 1;
    int ids[RB_MAX_ZONE];
    int n = per_unit_zone_cards(g, pl, zone, state_filter, host_card_id, ids, RB_MAX_ZONE);
    return per_unit_count_filtered_pool(ids, n, filter, heart_colors);
}

/* Mirror util.rs::resolve_per_unit_score_sum — the SUM of the PRINTED scores
   of the cards the clause matches, for 「…のスコアの合計Nにつき」. */
static int per_unit_score_sum(const GameState *g, int pl, const char *per_unit_type,
                              const RbCardFilter *f, const char *state_filter,
                              int host_card_id) {
    const char *zone = per_unit_zone_name(per_unit_type, f);
    if (!zone) return 0;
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
int rb_per_unit_distinct_cost(const GameState *g, int pl, const char *zone,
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
    int n_seen = 0;
    for (int i = 0; i < m; i++) {
        Card c;
        if (!rb_decode_card_by_index((uint32_t)kept[i], &c)) continue;
        /* game_modifiers.rs:1302 effective_cost: a non-zero set override
           replaces the printed cost, additive deltas apply on top. */
        int addv = rb_mods_get_cost((RbMods *)&g->mods, kept[i]);
        int setv = rb_mods_get_cost_set((RbMods *)&g->mods, kept[i]);
        int eff = (setv != 0 ? setv : (int)c.cost) + addv;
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
    const char *zone = rb_constant_per_unit_zone(effect);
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
        const char *src = rb_effect_extra(effect, "exclude_by_name_source");
        if (src && *src) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
            if (!ids) return 0;
#else
            int ids[RB_MAX_ZONE];
#endif
            int n_ids = 0;
            if (!strcmp(src, "selected")) {
                for (int i = 0; i < g->n_selected_cards && n_ids < RB_MAX_ZONE; i++)
                    ids[n_ids++] = g->selected_cards[i];
            } else if (!strcmp(src, "activating_card")) {
                if (g->activating_card >= 0) ids[n_ids++] = g->activating_card;
            } else if (!strcmp(src, "preceding_moved")) {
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
                if (nm && *nm && f.n_exclude_names < 8)
                    snprintf(f.exclude_names[f.n_exclude_names++],
                             sizeof f.exclude_names[0], "%s", nm);
            }
            if (f.n_exclude_names > 0) f.has_filter = 1;
        }
    }
    f.exclude_self_id = host_card_id;
    f.has_exclude_self = (host_card_id >= 0);
    if (f.has_exclude_self) f.has_filter = 1;

    /* per_unit.rs PerUnitArm::ActivatedThisTurn -- the unit pool is the per-turn
       ACTIVATION HISTORY, not a zone. */
    {
        const char *att = rb_effect_extra(effect, "activated_this_turn");
        if (att && (!strcmp(att, "true") || !strcmp(att, "1"))) {
            const char *put = rb_effect_extra(effect, "per_unit_type");
            int member_only = !put || !*put || !strcmp(put, "member") ||
                              !strcmp(put, "members") || !strcmp(put, "\xE4\xBA\xBA");
            const char *groups = rb_effect_extra(effect, "group_names");
            int n = 0;
            for (int i = 0; i < g->n_cards_activated_this_turn; i++) {
                int cid = g->cards_activated_this_turn[i];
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

    const char *aggregate = rb_effect_extra(effect, "per_unit_aggregate");
    const char *state = rb_effect_extra(effect, "state");
    const char *raw_put = rb_effect_extra(effect, "per_unit_type");
    int per_count;
    if (raw_put && !strcmp(raw_put, "cost")) {
        int base = 0;
        Card hc;
        if (host_card_id >= 0 &&
            rb_decode_card_by_index((uint32_t)host_card_id, &hc)) {
            base = hc.cost;
            rb_free_card(&hc);
        }
        per_count = base + rb_mods_get_cost((RbMods *)&g->mods, host_card_id);
        if (per_count < 0) per_count = 0;
    } else if (aggregate && !strcmp(aggregate, "distinct_cost")) {
        per_count = rb_per_unit_distinct_cost(g, pl, zone, &f, host_card_id);
    } else if (aggregate && !strcmp(aggregate, "score")) {
        per_count = per_unit_score_sum(g, pl, zone, &f, state, host_card_id);
    } else {
        per_count = rb_per_unit_count_full(g, pl, zone, &f, NULL, state, host_card_id);
    }

    int per_unit_count = effect->per_unit_count > 0 ? effect->per_unit_count : 1;
    const char *puc = rb_effect_extra(effect, "per_unit_count");
    if (effect->per_unit_count <= 0 && puc && *puc) per_unit_count = atoi(puc);
    if (per_unit_count < 1) per_unit_count = 1;
    int units = per_count / per_unit_count;
    const char *max_str = rb_effect_extra(effect, "max");
    if (max_str && !strcmp(max_str, "true") && effect->count >= 0) {
        int cap = effect->count;
        if (units > cap) units = cap;
    }
#ifdef RB_PROFILE_TIGHT
#undef f
#endif
    return units;
}

/* ── Raw multipliers and the public tally / discard entry points ────────── */

/* Mirror util.rs::calculate_per_unit_multiplier. */
int rb_calculate_per_unit_multiplier(const GameState *g, int pl, const char *per_unit_type,
                                     const char *state_filter) {
    if (!per_unit_type) return 1;
    const RbPlayer *P = &g->p[pl];
    if (!strcmp(per_unit_type, "member") || !strcmp(per_unit_type, "人") ||
        !strcmp(per_unit_type, "members")) {
        int count = 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++) {
            int cid = P->stage[i];
            if (cid == RB_EMPTY_SLOT) continue;
            if (state_filter) {
                const char *ori = rb_mods_get_orientation((RbMods *)&g->mods, cid);
                if (!rb_orientation_matches_state(ori, state_filter)) continue;
            }
            count++;
        }
        return count;
    }
    if (!strcmp(per_unit_type, "hand") || !strcmp(per_unit_type, "card") ||
        !strcmp(per_unit_type, "枚")) {
        return P->hand.n;
    }
    if (!strcmp(per_unit_type, "energy")) return P->energy.n;
    if (!strcmp(per_unit_type, "live_card_zone")) return P->live.n;
    if (!strcmp(per_unit_type, "discard")) return P->discard.n;
    if (!strcmp(per_unit_type, "under_member") || !strcmp(per_unit_type, "下")) {
        int n = 0;
        for (int s = 0; s < RB_STAGE_SIZE; s++) n += P->under_cards[s].n;
        return n;
    }
    return 1;
}

/* Mirror util.rs::resolve_per_unit_count (card_type, group pair contract). */
int rb_resolve_per_unit_count(const GameState *g, int pl, const char *per_unit_type,
                              const char *card_type, const char *group,
                              const char *state_filter, int host_card_id) {
    if (!per_unit_type) return 1;
    /* 「1つにつき」 on a cost that pays ENERGY counts the energy paid by the
       most recent cost step (GameModifiers::last_cost_energy_count). */
    if (!strcmp(per_unit_type, "つ"))
        return ((RbMods *)&g->mods)->last_cost_energy_count;
    if (!strcmp(per_unit_type, "waitroom"))      per_unit_type = "discard";
    else if (!strcmp(per_unit_type, "under"))    per_unit_type = "under_member";
    else if (!strcmp(per_unit_type, "live"))     per_unit_type = "live_card_zone";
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
        int ids[RB_RESOLVER_SEL_CAP];
        for (int i = 0; i < nm; i++) ids[i] = moved[i];
        return rb_count_matching(ids, nm, card_type, group);
    }
    if (g->n_recently_moved > 0)
        return rb_count_matching(g->recently_moved, g->n_recently_moved, card_type, group);
    return last_discard_count;
}

/* ── Score-path per-unit profile (score.rs per_unit_matching_count) ─────── */

/* score.rs per-unit zones. Returns -1 for an unknown zone so the caller can
   reproduce util.rs's `_ => return 1`. */
static int pu_score_zone_cards(const RbPlayer *P, const char *zone, int *out, int max) {
    if (!zone) return -1;
    int n = 0;
    if (!strcmp(zone, "stage") || !strcmp(zone, "member") ||
        !strcmp(zone, "人") || !strcmp(zone, "members")) {
        for (int i = 0; i < RB_STAGE_SIZE && n < max; i++)
            if (P->stage[i] != RB_EMPTY_SLOT) out[n++] = P->stage[i];
        return n;
    }
    if (!strcmp(zone, "hand") || !strcmp(zone, "card")) {
        for (int i = 0; i < P->hand.n && n < max; i++) out[n++] = P->hand.cards[i];
        return n;
    }
    if (!strcmp(zone, "under_member") || !strcmp(zone, "下")) {
        for (int s = 0; s < RB_STAGE_SIZE; s++)
            for (int i = 0; i < P->under_cards[s].n && n < max; i++)
                out[n++] = P->under_cards[s].cards[i];
        return n;
    }
    if (!strcmp(zone, "discard") || !strcmp(zone, "waitroom")) {
        for (int i = 0; i < P->discard.n && n < max; i++) out[n++] = P->discard.cards[i];
        return n;
    }
    if (!strcmp(zone, "live_card_zone") || !strcmp(zone, "live") ||
        !strcmp(zone, "live_zone")) {
        for (int i = 0; i < P->live.n && n < max; i++) out[n++] = P->live.cards[i];
        return n;
    }
    if (!strcmp(zone, "success_live_zone") || !strcmp(zone, "success_live_card_zone") ||
        !strcmp(zone, "success")) {
        for (int i = 0; i < P->success.n && n < max; i++) out[n++] = P->success.cards[i];
        return n;
    }
    return -1;
}

int rb_score_per_unit_count(const GameState *gs, int pl, const RbCardFilter *filter,
                            const char *zone, const char *heart_colors,
                            const char *per_unit_heart_colors,
                            const char *state_filter, const char *per_unit_source) {
    const RbPlayer *P = &gs->p[pl];

    /* score.rs:130-138 -- 「これによりウェイトにしたメンバー1人につき」 counts
       the members waited BY THIS COST, not a stage tally. */
    if (per_unit_source && !strcmp(per_unit_source, "this_cost_waited"))
        return gs->n_last_cost_waited_members;

    /* score.rs:52-100 / :169-173 -- 「余剰ハートの heart02 2つにつき」 counts
       SURPLUS HEARTS. The per-colour breakdown lives on the performance
       snapshot written before ライブ成功時 abilities fire. A colour filter with
       no snapshot fails CLOSED at 0. */
    if (zone && !strcmp(zone, "surplus_heart")) {
        int colors[8];
        int ncol = rb_parse_color_list(per_unit_heart_colors, colors, 8);
        if (ncol > 0) {
            if (!gs->live_surplus_ready_this_turn) return 0;
            for (int si = 0; si < gs->n_snapshots; si++) {
                if (gs->snapshots[si].player != pl) continue;
                int total = 0;
                for (int c = 0; c < ncol; c++)
                    total += gs->snapshots[si].surplus_per_color[colors[c]];
                return total;
            }
            return 0;
        }
        return (pl == 0) ? gs->self_live_surplus_count
                         : gs->opponent_live_surplus_count;
    }

    /* score.rs:174-178 -- `paid_energy` is the generic 「Nつにつき」 counter
       applied to an ENERGY cost. */
    if (zone && !strcmp(zone, "paid_energy")) {
        if (getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[PER_UNIT_paid_energy] last_cost_energy_count=%d\n",
                    gs->mods.last_cost_energy_count);
        return gs->mods.last_cost_energy_count;
    }

    /* util.rs:2320-2344 — per_unit_type "heart_colors" counts the DISTINCT
       heart colours carried by stage members that pass the filter. */
    if (zone && !strcmp(zone, "heart_colors")) {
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
    if (zone && !strcmp(zone, "stage_and_revealed_cards")) {
        int pool[RB_MAX_ZONE]; int np = 0;
        for (int i = 0; i < RB_STAGE_SIZE && np < RB_MAX_ZONE; i++)
            if (P->stage[i] != RB_EMPTY_SLOT) pool[np++] = P->stage[i];
        for (int i = 0; i < gs->n_revealed && np < RB_MAX_ZONE; i++) {
            if (rb_revealed_owner_at(gs, i) != pl) continue;
            pool[np++] = gs->revealed_cards[i];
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
    if (zone && !strcmp(zone, "つ")) return gs->mods.last_cost_energy_count;

    /* util.rs:2350-2357 — "枚" is under_member only when the filter already
       pins card_type to member_card, otherwise it counts hand cards. */
    const char *eff_zone = zone;
    if (zone && !strcmp(zone, "枚"))
        eff_zone = (filter->card_type[0] && !strcmp(filter->card_type, "member_card"))
                 ? "under_member" : "hand";

    /* score.rs:151-153 -- revealed buffer through the same filter. */
    if (zone && !strcmp(zone, "revealed_cards")) {
        int keep[RB_MAX_ZONE]; int nk = 0;
        for (int i = 0; i < gs->n_revealed && nk < RB_MAX_ZONE; i++) {
            if (rb_revealed_owner_at(gs, i) != pl) continue;
            int cid = gs->revealed_cards[i];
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

    /* util.rs:2404-2413 — the state filter only applies to stage cards. */
    if (state_filter && eff_zone && !strcmp(eff_zone, "stage")) {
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

/* util.rs per_unit_zone with the C-side alias spellings accepted by the
   dynamic/draw callers (waitroom, live, live_zone, success). */
static const char *pu_dynamic_zone(const char *unit, const char *card_type) {
    if (!unit) return NULL;
    if (!strcmp(unit, "stage") || !strcmp(unit, "member") ||
        !strcmp(unit, "\xE4\xBA\xBA") || !strcmp(unit, "members"))
        return "stage";
    if (!strcmp(unit, "hand") || !strcmp(unit, "card")) return "hand";
    if (!strcmp(unit, "under_member")) return "under_member";
    if (!strcmp(unit, "\xE6\x9D\xAF"))                    /* 枚 */
        return (card_type && !strcmp(card_type, "member_card")) ? "under_member"
                                                                : "hand";
    if (!strcmp(unit, "discard") || !strcmp(unit, "waitroom")) return "discard";
    if (!strcmp(unit, "live_card_zone") || !strcmp(unit, "live") ||
        !strcmp(unit, "live_zone")) return "live";
    if (!strcmp(unit, "success_live_zone") || !strcmp(unit, "success_live_card_zone") ||
        !strcmp(unit, "success")) return "success";
    return NULL;
}

/* util.rs::resolve_per_unit_count / calculate_per_unit_multiplier union used by
   look/score/dynamic callers (location wins over per_unit_type; "heart_colors"
   is matched before `location`; "つ" is last_cost_energy_count; "discard" reads
   the moved batch). */
int rb_dynamic_per_unit_units(const GameState *g, int pl, int host_cid,
                              const AbilityEffect *e, const char *card_type) {
    const char *put = rb_effect_extra(e, "per_unit_type");
    const char *loc = rb_effect_extra(e, "location");
    const char *heart_colors = rb_effect_extra(e, "heart_colors");
    const char *state_filter = rb_effect_extra(e, "state");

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
    if (put && !strcmp(put, "heart_colors")) {
        int r = per_unit_distinct_heart_colors(g, pl, &f, heart_colors);
#ifdef RB_PROFILE_TIGHT
#undef f
#endif
        return r;
    }

    /* score.rs:225-227 / resource.rs — 「1つにつき」 is last_cost_energy_count. */
    if (put && !strcmp(put, "\xE3\x81\xA4")) {
#ifdef RB_PROFILE_TIGHT
#undef f
#endif
        return g->mods.last_cost_energy_count;
    }
    if (loc && !strcmp(loc, "\xE3\x81\xA4")) {
#ifdef RB_PROFILE_TIGHT
#undef f
#endif
        return g->mods.last_cost_energy_count;
    }

    /* util.rs:2560-2575 / deck.rs:258-269 — per_unit_type "discard" counts the
       cards MOVED BY THE CURRENT COST/EFFECT BATCH through the effect filter,
       with last_cost_discard_count as fallback. */
    if (put && !strcmp(put, "discard")) {
        int r = rb_resolve_discard_per_unit_count(g, g->mods.last_cost_discard_count,
                                                  card_type, f.has_group ? f.group : NULL);
#ifdef RB_PROFILE_TIGHT
#undef f
#endif
        return r;
    }

    const char *zone = pu_dynamic_zone(loc ? loc : put, card_type);
    if (!zone) {
#ifdef RB_PROFILE_TIGHT
#undef f
#endif
        return 1;
    }

    const RbPlayer *P = &g->p[pl];
    int ids[RB_MAX_ZONE];
    int n = 0;
    if (!strcmp(zone, "stage")) {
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
            const char *xs = rb_effect_extra(e, "exclude_self");
            if (xs && (!strcmp(xs, "true") || !strcmp(xs, "1")) &&
                g->activating_card >= 0) {
                int kept = 0;
                for (int i = 0; i < n; i++) {
                    if (ids[i] == g->activating_card) continue;
                    ids[kept++] = ids[i];
                }
                n = kept;
            }
        }
    } else if (!strcmp(zone, "under_member")) {
        n = rb_under_member_zone_cards(P, host_cid, ids, RB_MAX_ZONE);
    } else if (!strcmp(zone, "discard")) {
        for (int i = 0; i < P->discard.n && n < RB_MAX_ZONE; i++)
            ids[n++] = P->discard.cards[i];
    } else if (!strcmp(zone, "live")) {
        for (int i = 0; i < P->live.n && n < RB_MAX_ZONE; i++)
            ids[n++] = P->live.cards[i];
    } else if (!strcmp(zone, "success")) {
        for (int i = 0; i < P->success.n && n < RB_MAX_ZONE; i++)
            ids[n++] = P->success.cards[i];
    } else if (!strcmp(zone, "hand")) {
        for (int i = 0; i < P->hand.n && n < RB_MAX_ZONE; i++)
            ids[n++] = P->hand.cards[i];
    } else {
#ifdef RB_PROFILE_TIGHT
#undef f
#endif
        return 1;
    }
    int r = per_unit_count_filtered_pool(ids, n, &f, heart_colors);
#ifdef RB_PROFILE_TIGHT
#undef f
#endif
    return r;
}

/* Mirrors util::calculate_per_unit_multiplier's stage_count closure:
   occupied stage slots filtered by orientation (no modifier => "active"). */
static int pu_draw_stage_count(const GameState *g, const RbPlayer *P, const char *state) {
    int c = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++) {
        int cid = P->stage[i];
        if (cid == RB_EMPTY_SLOT) continue;
        if (state) {
            const char *o = rb_mods_get_orientation((RbMods *)&g->mods, cid);
            if (o) { if (strcmp(o, state) != 0) continue; }
            else if (strcmp(state, "active") != 0) continue;
        }
        c++;
    }
    return c;
}

/* MemberWithEnergyUnder arm for the raw multiplier. */
static int pu_draw_member_with_energy_under(const RbPlayer *P, const char *group_csv) {
    char gbuf[64];
    const char *names[4];
    int nnames = 0;
    if (group_csv && *group_csv) {
        strncpy(gbuf, group_csv, sizeof(gbuf) - 1);
        gbuf[sizeof(gbuf) - 1] = '\0';
        char *p = gbuf;
        while (*p && nnames < 4) {
            names[nnames++] = p;
            char *comma = strchr(p, ',');
            if (!comma) break;
            *comma = '\0';
            p = comma + 1;
        }
    }
    int n = 0;
    for (int s = 0; s < RB_STAGE_SIZE; s++) {
        int cid = P->stage[s];
        if (cid == RB_EMPTY_SLOT) continue;
        if (!rb_card_matches_any_group(cid, names, nnames)) continue;
        int has_energy = 0;
        for (int j = 0; j < P->under_cards[s].n; j++) {
            if (rb_card_is_energy(P->under_cards[s].cards[j])) { has_energy = 1; break; }
        }
        if (has_energy) n++;
    }
    return n;
}

/* Raw per-unit multiplier (no filter). */
static int pu_draw_per_unit_multiplier(const GameState *g, const RbPlayer *P,
                                       const char *per_unit_type, const char *state,
                                       const char *group_csv) {
    if (!per_unit_type) return 1;
    if (!strcmp(per_unit_type, "member") || !strcmp(per_unit_type, "人") ||
        !strcmp(per_unit_type, "members"))
        return pu_draw_stage_count(g, P, state);
    if (!strcmp(per_unit_type, "member_with_energy_under") ||
        !strcmp(per_unit_type, "energy_under_member"))
        return pu_draw_member_with_energy_under(P, group_csv);
    if (!strcmp(per_unit_type, "hand") || !strcmp(per_unit_type, "card") ||
        !strcmp(per_unit_type, "枚"))
        return P->hand.n;
    if (!strcmp(per_unit_type, "energy")) return P->energy.n;
    if (!strcmp(per_unit_type, "live_card_zone")) return P->live.n;
    if (!strcmp(per_unit_type, "discard")) return P->discard.n;
    if (!strcmp(per_unit_type, "under_member") || !strcmp(per_unit_type, "下")) {
        int n = 0;
        for (int s = 0; s < RB_STAGE_SIZE; s++) n += P->under_cards[s].n;
        return n;
    }
    return 1;
}

/* Draw-path per-unit matching count (deck.rs DRAW_PROFILE). Returns the raw
   count; the draw caller applies scale_per_unit_draw_count (discard/energy
   divide by per_unit_count, every other type multiplies). */
int rb_draw_per_unit_matching_count(const GameState *g, int pl,
                                    const AbilityEffect *e, int last_discard_count) {
    const char *put = rb_effect_extra(e, "per_unit_type");
    const char *per_unit_source = rb_effect_extra(e, "per_unit_source");

    if (per_unit_source && !strcmp(per_unit_source, "this_cost_waited"))
        return g->n_last_cost_waited_members;

    if (put && !strcmp(put, "discard")) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(RbCardFilter, pf_heap);
        if (!pf_heap) return 0;
#define pf (*pf_heap)
#else
        RbCardFilter pf;
#endif
        rb_effect_filter_subset(e, &pf);
        int disc;
        if (g->n_recently_moved > 0)
            disc = rb_count_matching_filter(&pf, g->recently_moved, g->n_recently_moved);
        else
            disc = last_discard_count;
#ifdef RB_PROFILE_TIGHT
#undef pf
#endif
        return disc;
    }

    const char *pu_group = rb_effect_extra(e, "group_names");
    if (put && (!strcmp(put, "member") || !strcmp(put, "members")) &&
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
        const char *ex = rb_effect_extra(e, "exclude_self");
        int excl = ex && !strcmp(ex, "true");
        const char *state = rb_effect_extra(e, "state");
        int n = 0;
        for (int s = 0; s < RB_STAGE_SIZE; s++) {
            int cid = g->p[pl].stage[s];
            if (cid == RB_EMPTY_SLOT) continue;
            if (excl && cid == g->activating_card) continue;
            if (state) {
                const char *o = rb_mods_get_orientation((RbMods *)&g->mods, cid);
                if (o) { if (strcmp(o, state) != 0) continue; }
                else if (strcmp(state, "active") != 0) continue;
            }
            if (!rb_card_matches_any_group(cid, names, nnames)) continue;
            n++;
        }
        return n;
    }

    return pu_draw_per_unit_multiplier(g, &g->p[pl], put,
                                       rb_effect_extra(e, "state"), pu_group);
}

/* ── Constant ModifyCost per-unit units (modifiers.rs:1194-1259) ────────── */

int rb_cost_per_unit_units(const GameState *g, int pl, const AbilityEffect *e,
                           int host_card_id) {
    /* modifiers.rs:2694-2705 -- `per_unit_aggregate: "distinct_cost"` routes to
       hearts.rs:61-87 distinct_cost_units: DISTINCT EFFECTIVE COSTS among the
       HOST-SCOPED under-member stack, filtered by the effect's filter. */
    const char *agg = rb_effect_extra(e, "per_unit_aggregate");
    if (agg && !strcmp(agg, "distinct_cost")) {
        const char *zone = rb_constant_per_unit_zone(e);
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
    const char *per_unit_loc = rb_effect_extra(e, "per_unit_location");
    const char *loc = rb_effect_extra(e, "location");
    const char *count_zone = (per_unit_loc && *per_unit_loc) ? per_unit_loc
                             : ((loc && *loc) ? loc : "hand");
    const char *group_csv = rb_effect_extra(e, "group_names");
    char group_buf[128];
    const char *group = rb_group_name_first(group_csv, group_buf, sizeof group_buf);
    if (group && *group && !strcmp(count_zone, "stage")) {
        int n = 0;
        for (int s = 0; s < RB_STAGE_SIZE; s++) {
            int id = g->p[pl].stage[s];
            if (id == RB_EMPTY_SLOT) continue;
            if (rb_card_matches_group_str(id, group)) n++;
        }
        return n;
    }
    if (!strcmp(count_zone, "under_member")) {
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

static int pu_extra_true(const AbilityEffect *e, const char *k) {
    const char *v = rb_effect_extra(e, k);
    return v && (!strcmp(v, "true") || !strcmp(v, "1"));
}

static int pu_extra_int(const AbilityEffect *e, const char *k, int dflt) {
    const char *v = rb_effect_extra(e, k);
    if (!v || !*v) return dflt;
    return atoi(v);
}

int rb_card_matches_group_csv(int card_id, const char *group_csv) {
    if (!group_csv || !*group_csv) return 0;
    const char *p = group_csv;
    while (*p) {
        while (*p == ',' || *p == ' ') p++;
        if (!*p) break;
        const char *start = p;
        while (*p && *p != ',' && *p != ' ') p++;
        size_t len = (size_t)(p - start);
        if (len && len < 128) {
            char buf[128];
            memcpy(buf, start, len);
            buf[len] = '\0';
            if (rb_card_matches_group_str(card_id, buf)) return 1;
        }
    }
    return 0;
}

int rb_gain_per_unit_multiplier(const GameState *g, int who,
                                const AbilityEffect *e, int per_unit,
                                int base_count, const char *per_unit_type) {
    if (!per_unit) return base_count;
    const char *loc = rb_effect_extra(e, "location");
    const char *zone = loc ? loc : per_unit_type;
    /* per_unit.rs:621-637 PerUnitOverride::PreviousMovedCards -- the cards the
       preceding action moved are the unit pool, NOT a zone tally. With a
       recipient POSITION named, `card_type` describes the recipient and is
       cleared for the count (the group stays). */
    if (rb_effect_extra(e, "per_unit_source") &&
        !strcmp(rb_effect_extra(e, "per_unit_source"), "previous_moved_cards")) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(RbCardFilter, pf_heap);
        if (!pf_heap) return base_count;
#define pf (*pf_heap)
#else
        RbCardFilter pf;
#endif
        rb_effect_filter_subset(e, &pf);
        if (rb_effect_extra(e, "position")) pf.card_type[0] = 0;
        /* per_unit.rs:621-636 + :970-992 resolve_discard_per_unit_count:
           MovedBatchFiltered { pool: req.this_ability_moved, fallback:
           last_discard_count }. When THIS resolution moved nothing, the
           unfiltered last_cost_discards scalar is used — never the global
           recently_moved batch. */
        int nm = rb_resolver_moved_count(g);
        int n = 0;
        if (nm > 0) {
            const int16_t *moved16 = rb_resolver_moved_cards(g, NULL);
            int moved[RB_RESOLVER_SEL_CAP];
            for (int i = 0; i < nm; i++) moved[i] = moved16[i];
            n = rb_count_matching_filter(&pf, moved, nm);
        } else if (g) {
            n = g->mods.last_cost_discard_count > 0 ? g->mods.last_cost_discard_count : 0;
        }
        int puc = e->per_unit_count > 0 ? e->per_unit_count
                                        : pu_extra_int(e, "per_unit_count", 1);
        if (puc <= 0) puc = 1;
        int units = n / puc;
        int cap = e->repeat_limit > 0 ? e->repeat_limit
                                      : pu_extra_int(e, "repeat_limit", 0);
        if (cap > 0 && units > cap) units = cap;
        int base = pu_extra_int(e, "resource_icon_count", e->count > 0 ? e->count : 1);
        if (base < 0) base = 1;
        if (getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[GAIN_PREVMOVED] moved=%d matched=%d units=%d base=%d\n",
                    nm, n, units, base);
        return units * base;
#ifdef RB_PROFILE_TIGHT
#undef pf
#endif
    }
    /* per_unit.rs:845-858 `per_unit_zone`: "card" and "hand" are the HAND zone. */
    if (zone && (!strcmp(zone, "card") || !strcmp(zone, "hand"))) zone = "hand";
    int matching = 0;
    int helper_units = -1;   /* >= 0: matching already went through the divisor */
    if (zone && !strcmp(zone, "paid_energy")) matching = g->mods.last_cost_energy_count;
    else if (zone && !strcmp(zone, "つ")) matching = g->p[who].energy_active;
    else if (zone && strcmp(zone, "under_member") && strcmp(zone, "discard") &&
             strcmp(zone, "waitroom") && strcmp(zone, "waitroom_card") &&
             strcmp(zone, "energy_deck")) {
        /* The generic zone tally is Rust resolve_per_unit_count with the FULL
           CardFilter, already ported as rb_constant_per_unit_units. The helper
           applies per_unit_count and the `max` cap itself. */
        helper_units = rb_constant_per_unit_units(e, g, who, g->activating_card);
    } else if (zone) matching = rb_count_in_zone(g, who, zone);

    /* under_member is not a plain zone count: scope to the HOST's under-cards,
       apply the effect's filter terms, then the distinct-name rule. */
    if (zone && !strcmp(zone, "under_member")) {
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
                        pool[np++] = g->p[who].under_cards[sl].cards[k];
                    break;
                }
        } else {
            for (int sl = 0; sl < RB_STAGE_SIZE; sl++)
                for (int k = 0; k < g->p[who].under_cards[sl].n && np < RB_MAX_ZONE; k++)
                    pool[np++] = g->p[who].under_cards[sl].cards[k];
        }
        const char *uct = e->card_type_field[0] ? e->card_type_field : NULL;
        const char *ugr = rb_effect_extra(e, "group_names");
        const char *ucp = rb_effect_extra(e, "card_property");
        const char *uneg = rb_effect_extra(e, "negation");
        int nk = 0;
        for (int i = 0; i < np; i++) {
            int cid = pool[i];
            if (uct && *uct && !card_matches_card_type_filter(cid, uct)) continue;
            if (ugr && !rb_card_matches_group_csv(cid, ugr)) continue;
            if (ucp && *ucp) {
                Card c;
                const Card *card = rb_decode_card_by_index((uint32_t)cid, &c) ? &c : NULL;
                int passes = rb_check_card_property(ucp, uneg && !strcmp(uneg, "true"), card);
                if (card) rb_free_card(&c);
                if (!passes) continue;
            }
            kept[nk++] = cid;
        }
        const char *ds = rb_effect_extra(e, "distinct");
        RbDistinctType dt = RB_DISTINCT_NONE;
        if (ds) {
            if (!strcmp(ds, "card_name")) dt = RB_DISTINCT_CARDNAME;
            else if (!strcmp(ds, "true")) dt = RB_DISTINCT_TRUE;
            else if (!strcmp(ds, "distinct")) dt = RB_DISTINCT_DISTINCT;
        }
        if (getenv("RB_MOVE_DEBUG"))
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
    if (per_unit_type &&
        (!strcmp(per_unit_type, "discard") || !strcmp(per_unit_type, "waitroom") ||
         !strcmp(per_unit_type, "waitroom_card"))) {
        if (g->n_recently_moved > 0) {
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
            matching = rb_count_matching_filter(&pf, g->recently_moved, g->n_recently_moved);
        } else {
            matching = g->mods.last_cost_discard_count;
        }
#ifdef RB_PROFILE_TIGHT
#undef pf
#endif
    } else if (per_unit_type && !strcmp(per_unit_type, "energy_deck")) {
        matching = g->n_recently_moved;
    }
    int per_unit_count = e->per_unit_count > 0 ? e->per_unit_count
                                               : pu_extra_int(e, "per_unit_count", 1);
    if (per_unit_count <= 0) per_unit_count = 1;
    int units = (helper_units >= 0) ? helper_units : matching / per_unit_count;
    int is_max = pu_extra_true(e, "max");
    if (is_max && e->count > 0 && units > e->count) units = e->count;
    int cap = e->repeat_limit > 0 ? e->repeat_limit
                                  : pu_extra_int(e, "repeat_limit", 0);
    if (cap > 0 && units > cap) units = cap;
    int per_unit_base = is_max ? 1
        : pu_extra_int(e, "resource_icon_count", e->count > 0 ? e->count : 1);
    if (per_unit_base < 0) per_unit_base = 1;
    return units * per_unit_base;
}
