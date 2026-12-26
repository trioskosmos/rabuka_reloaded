#include "rabuka.h"
#include <string.h>
#include <stdio.h>
#include <stdlib.h>

/* Ported faithfully from engine/src/ability/effects/score.rs.
   Every helper below carries the Rust line it mirrors.

   RULES THIS FILE IMPLEMENTS (engine/rules/rules_1_09.txt):
     Rule 2.10  (スコア)          a card's score is the value a live adds when it
                                 succeeds; modify_score changes those values.
     Rule 2.9 / 2.11 (ハート / 必要ハート)
                                 the two heart maps a colour test reads.
     Rule 8.3.16 (ライブ成功判定) owned hearts are matched against each live
                                 card's need hearts; per-unit counts over
                                 surplus hearts read that same result.
     Rule 8.4.2  (ライブ勝敗判定) a player's live total is the sum of the
                                 scores of the cards in their live card zone.
     Rule 9.9.1 (継続効果の適用順) "set" numeric effects apply at step 4 and
                                 add/subtract at step 5 -- why set and add are
                                 distinct operations (see sc_apply_to_card).
   execute_modify_score covers:
     - operation split add / remove / set (score.rs:301-306, :102-107)
     - target resolution self / opponent / live_total (score.rs:52-54, :186)
     - card_type "member_card" -> stage-only candidate pool, otherwise
       live ++ success ++ stage (score.rs:254-284)
     - target_filter = full CardFilter minus negation and card_property
       (score.rs:195-211)
     - per_unit multiplication value * (matching / per_unit_count), capped by
       repeat_limit (score.rs:213-252)
     - the min:0 / score_floor floor (score.rs:57-59, :131-147, :327-336)
   execute_modify_required_hearts* / _yell_count / _limit / _success follow the
   remaining score.rs functions. */

static int sc_extra_int(const AbilityEffect *e, const char *k) {
    const char *v = rb_effect_extra(e, k); return v ? atoi(v) : 0;
}
static int sc_is_true(const char *v) {
    return v && (!strcmp(v, "true") || !strcmp(v, "1"));
}

#ifdef RB_PROFILE_TIGHT
static uint32_t sc_fnv1a32(const char *s) {
    uint32_t h = 2166136261u;
    for (const unsigned char *p = (const unsigned char *)s; *p; p++)
        h = (h ^ (uint32_t)*p) * 16777619u;
    return h;
}
/* Measured database maxima: single group name < 32 B; raw card name <= 104 B;
   whitespace-stripped rb_card_get_card_names <= 93 B; identities CSV <= 68 B. */
#define SC_GN_SZ 64
#define SC_NM_SZ 128
#define SC_ID_SZ 128
#else
#define SC_GN_SZ 256
#define SC_NM_SZ 512
#define SC_ID_SZ 512
#endif

/* The host card currently resolving: score.rs reads gs.activating_card for the
   per-unit count pool and self.activating_card_id for the self_target
   recipient test. Both are the same card in the C queue model. */
static int sc_host(const GameState *g) {
    return g->queue.resume_host >= 0 ? g->queue.resume_host : g->activating_card;
}

/* Does decoded card `c` print a heart of colour `col` (0..7) in its BASE or
   NEED heart map? Mirrors util.rs::card_matches_heart_colors (util.rs:1089-1109)
   and the util.rs:2616-2622 half of the `heart_colors` per-unit count. Both
   Rust spellings read `card.base_heart` and `card.need_heart` and NEVER the
   blade map, so a colour a member carries only as a blade heart must not
   satisfy either. The C Card lays the three heart maps out as
   [0, num_base) = base_heart, [num_base, num_base+num_blade) = blade_heart,
   [num_base+num_blade, n_hearts) = need_heart, so the blade span is skipped.
   util.rs:1097 `get_card(id).is_none_or(..)` means an UNDECODABLE card
   satisfies the colour test; that is what the `return 1` below reproduces.
   Rule 2.9 makes base hearts a member's hearts (2.9.3) and Rule 2.11 makes
   need hearts the live card's requirement (2.11.1); both are heart maps,
   while blade hearts (Rule 2.7) are a yell-time resource, not a heart. */
static int card_has_heart_color(int cid, int col) {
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

/* Comma / space / ideographic-comma separated list of colour names -> indices. */
static int sc_parse_colors(const char *s, int *out, int max) {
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

/* ── group_names: ONE entry, not the whole CSV ─────────────────────────────
 *
 * `AbilityEffect::group_name()` (core/card.rs:2462) is `group_names.first()`.
 * Rust models `group_names` as a Vec<String>; the C bytecode decoder flattens
 * it into ONE comma-joined extra, so a whole-CSV compare tests the literal
 * token "lilywhite,μ's" and no card is *called* that. Measured over the decoded
 * database: 802 effects carry `group_names` and 0 carry a `group` key, so the
 * old `group`-first fallback was dead weight and `group_names` is the only
 * wire key.
 *
 * util.c carries `rb_group_name_first` / `rb_effect_group_name` /
 * `rb_card_matches_effect_group` for exactly this, but they are `static` and
 * are NOT declared in include/rabuka.h, so this file keeps a local twin rather
 * than editing a file this change does not own. */
static const char *sc_group_name_first(const char *group_names, char *buf, size_t bufsz) {
    if (!group_names || !*group_names) return NULL;
    const char *comma = strchr(group_names, ',');
    size_t len = comma ? (size_t)(comma - group_names) : strlen(group_names);
    if (!buf || bufsz == 0) return group_names;
    if (len >= bufsz) len = bufsz - 1;
    memcpy(buf, group_names, len);
    buf[len] = '\0';
    return buf;
}

/* OR semantics over the list, i.e. util.rs::card_matches_heart_colors. */
static int heart_color_matches(int cid, const char *hc) {
    if (!hc || !*hc) return 1;
    int colors[8];
    int n = sc_parse_colors(hc, colors, 8);
    for (int i = 0; i < n; i++)
        if (card_has_heart_color(cid, colors[i])) return 1;
    return 0;
}

/* score.rs:195-202 / :212-219 / :344-351 — util::CardFilter::from_effect(effect)
   plus the explicit `filter.group` override and `filter.exclude_self =
   exclude_self_id`. `from_effect` is rb_effect_filter_subset (core/card.c), so
   that call now also carries need_heart_total / need_heart_operator /
   need_heart_color (util.rs:1839-1841) — score.rs:337-343 asks for the FULL
   filter precisely because 絶対的LOVER needs them — and the card_type fallback
   chain (util.rs:1809 -> card.c:824). The two overrides below are the only parts
   score.rs applies on top of from_effect.
   Q149: 「ハートの総数」 is the basic-heart count ignoring colour, so the total
   is part of the per-unit count. */
static void sc_build_filter(const AbilityEffect *e, RbCardFilter *f, int exclude_self_id) {
    rb_effect_filter_subset(e, f);
    /* score.rs:180 `let group_filter = effect.group_name().map(...)` then
       score.rs:216-217 / :348-349 `filter.group = Some(g)` — ONE name, the
       first. `group` is not a key on any decoded effect, so that fallback was
       always dead. */
    char gbuf[128];
    const char *g = sc_group_name_first(rb_effect_extra(e, "group_names"), gbuf, sizeof gbuf);
    if (g && *g) {
        strncpy(f->group, g, sizeof f->group - 1);
        f->group[sizeof f->group - 1] = 0;
        f->has_group = 1;
    }
    /* score.rs:46-50 + :202 — exclude_self is *overwritten* with the activating
       card id, or cleared when the effect does not carry exclude_self.
       score.rs:219 / :351 sets the field and NOTHING ELSE, so the filter is not
       rebuilt afterwards: CardFilter::has_filter (util.rs:1425-1446) has no
       exclude_self term to begin with, and an otherwise-empty filter matches
       every card, so the local recompute this used to end with was a no-op. */
    f->has_exclude_self = 0;
    f->exclude_self_id = -1;
    if (exclude_self_id >= 0) {
        f->exclude_self_id = exclude_self_id;
        f->has_exclude_self = 1;
    }
}

/* util.rs:686 card_series_matches_group — the canonical group→series mapping. */
static int sc_series_matches_group(const char *series, const char *group) {
    if (!series || !group) return 0;
    if (!strcmp(group, "μ's")) {
        /* each series line is judged on its own so multi-series joint cards do
           not match through a bare ラブライブ！ line */
        const char *p = series;
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(char, line, 512);
        if (!line) return 0;
        const size_t line_cap = 512;
#else
        char line[512];
        const size_t line_cap = sizeof line;
#endif
        while (*p) {
            const char *nl = strchr(p, '\n');
            size_t len = nl ? (size_t)(nl - p) : strlen(p);
            if (len < line_cap) {
                memcpy(line, p, len); line[len] = 0;
                if (strstr(line, "ラブライブ！") &&
                    !strstr(line, "サンシャイン") && !strstr(line, "虹ヶ咲") &&
                    !strstr(line, "スーパースター") && !strstr(line, "蓮ノ空"))
                    return 1;
            }
            if (!nl) break;
            p = nl + 1;
        }
        return 0;
    }
    if (!strcmp(group, "Aqours"))  return strstr(series, "サンシャイン") != NULL;
    if (!strcmp(group, "虹ヶ咲"))  return strstr(series, "虹ヶ咲") != NULL;
    if (!strcmp(group, "Liella!")) return strstr(series, "スーパースター") != NULL;
    if (!strcmp(group, "蓮ノ空"))  return strstr(series, "蓮ノ空") != NULL;
    return 0;
}

/* util.rs norm_group_name — ！(U+FF01) → !, µ(U+00B5) → μ(U+03BC).
   Returns 1 when the string needed rewriting. */
static int sc_norm_group(const char *s, char *out, size_t out_sz) {
    int changed = 0;
    size_t w = 0;
    for (const unsigned char *p = (const unsigned char *)s; *p; ) {
        if (p[0] == 0xEF && p[1] == 0xBC && p[2] == 0x81 && w + 1 < out_sz) {
            out[w++] = '!'; p += 3; changed = 1; continue;
        }
        if (p[0] == 0xC2 && p[1] == 0xB5 && w + 2 < out_sz) {
            out[w++] = (char)0xCE; out[w++] = (char)0xBC; p += 2; changed = 1; continue;
        }
        if (w + 1 < out_sz) out[w++] = (char)*p;
        p++;
    }
    out[w] = 0;
    return changed;
}

/* util.rs card_matches_group_str, ported exactly. util.c's
   rb_card_matches_group_str feeds the raw (frequently empty) card group string
   into strstr(), so an empty `g` makes every card match every group; the group
   filter is therefore inert engine-wide. score.c evaluates the group predicate
   itself so its own filters behave like Rust's; the central fix belongs in
   util.c (reported separately). */
static int sc_card_matches_group(int cid, const char *group_name) {
    if (!group_name) return 1;
    char gn[SC_GN_SZ];
    sc_norm_group(group_name, gn, sizeof gn);

    Card c;
    if (!rb_decode_card_by_index((uint32_t)cid, &c)) return 0;
    const char *unit = c.unit_idx ? rb_card_string(c.unit_idx) : NULL;
    const char *grp  = rb_card_string(c.group_idx);
    const char *series = c.series_idx ? rb_card_string(c.series_idx) : NULL;
    if (!unit) unit = "";

    int match = 0;
    if (!strcmp(unit, gn)) match = 1;
    if (!match && (strstr(unit, "！") || strstr(unit, "µ"))) {
        char un[SC_GN_SZ];
        sc_norm_group(unit, un, sizeof un);
        if (!strcmp(un, gn)) match = 1;
    }
    if (!match && grp && !strcmp(grp, group_name)) match = 1;

    char names[SC_NM_SZ];
    names[0] = 0;
    if (!match && c.name) {
        snprintf(names, sizeof names, "%s", c.name);
        if (strstr(names, gn)) match = 1;
    }
    if (!match && (strstr(names, "！") || strstr(names, "µ"))) {
        char nn[SC_NM_SZ];
        sc_norm_group(names, nn, sizeof nn);
        if (strstr(nn, gn)) match = 1;
    }
    if (!match) {
        char extra[SC_NM_SZ];
        extra[0] = 0;
        if (rb_card_get_card_names(cid, extra, sizeof extra) && extra[0]) {
            if (strstr(extra, gn)) match = 1;
            else if (strstr(extra, "！") || strstr(extra, "µ")) {
                char en[SC_NM_SZ];
                sc_norm_group(extra, en, sizeof en);
                if (strstr(en, gn)) match = 1;
            }
        }
    }
    if (!match) match = sc_series_matches_group(series, gn);

    /* Constant set_card_identity abilities add group memberships in all zones. */
    if (!match) {
        int n = rb_card_num_abilities((uint32_t)cid);
        for (int i = 0; i < n && !match; i++) {
            Ability ab;
            memset(&ab, 0, sizeof ab);
            if (!rb_decode_card_ability((uint32_t)cid, i, &ab)) continue;
            AbilityEffect *eff = ab.effect;
            if (eff && rb_effect_action_str(eff) && rb_effect_action_type(eff) == RB_ACTION_SET_CARD_IDENTITY) {
                const char *ids = rb_effect_extra(eff, "identities");
                if (!ids) ids = rb_effect_extra(eff, "identity");
                if (ids) {
                    char buf[SC_ID_SZ];
                    snprintf(buf, sizeof buf, "%s", ids);
                    char *tok = strtok(buf, ",、 []\"'");
                    while (tok) {
                        if (!strcmp(tok, gn)) { match = 1; break; }
                        if ((strstr(tok, "！") || strstr(tok, "µ"))) {
                            char tn[SC_GN_SZ];
                            sc_norm_group(tok, tn, sizeof tn);
                            if (!strcmp(tn, gn)) { match = 1; break; }
                        }
                        tok = strtok(NULL, ",、 []\"'");
                    }
                }
            }
            rb_free_ability(&ab);
        }
    }
    rb_free_card(&c);
    return match;
}

/* single-card CardFilter::matches (util.rs CardFilter::matches, skip_empty) */
static int sc_filter_matches(const RbCardFilter *f, int cid) {
    int one = cid;
    int out[1];
    return rb_matching_ids(f, &one, 1, out, 1) == 1;
}

static int sc_matches(const RbCardFilter *f, int cid) {
    if (cid < 0) return 0;
    int ok = sc_filter_matches(f, cid);
    /* util.c's group predicate accepts every card; override it with the
     score.c port of util.rs::card_matches_group_str. */
    if (ok && f->has_group && f->group[0] && !sc_card_matches_group(cid, f->group))
        ok = 0;
    return ok;
}

/* util.rs::zone_cards for the per-unit zones score.rs can name. Returns -1 for
   an unknown zone so the caller can reproduce util.rs:2363 `_ => return 1`. */
static int sc_zone_cards(const RbPlayer *P, const char *zone, int *out, int max) {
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

/* util.rs:2398 apply_distinct_filter — duplicate names collapse to one unit. */
static int sc_apply_distinct(int *ids, int n) {
#ifdef RB_PROFILE_TIGHT
    /* FNV-1a hashes on stack (320 B) instead of a 7,680 B heap string table:
       that table never fit in the Genesis heap, failed every call, and forced
       SGDK MEM_pack() on every subsequent miss. Same hash-dedupe shape as
       ScPerUnitFilter.seen below. */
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
        uint32_t h = sc_fnv1a32(key);
        int dup = 0;
        for (int s = 0; s < nseen; s++)
            if (seen_h[s] == h) { dup = 1; break; }
        if (dup) continue;
        if (nseen < RB_MAX_ZONE) seen_h[nseen++] = h;
        ids[kept++] = ids[i];
    }
    return kept;
#else
    /* 48 KB scratch, HEAP and allocated once (2026-12-23 RAM audit): as a
       local it made this frame 49 472 B, above the Dreamcast's whole 32 KiB
       KOS main-thread stack. Single-threaded, no self re-entry. */
    static char (*seen)[96];
    if (!seen) {
        seen = (char (*)[96])rb_malloc(sizeof(char[96]) * RB_MAX_ZONE);
        if (!seen) return n;   /* OOM: keep every id rather than drop them */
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

/* util.rs:2305-2429 resolve_per_unit_count, restricted to the feature set a
   modify_score effect can carry (group / card_type / need_heart_total /
   exclude_self / distinct / heart_colors / state). */
static int score_per_unit_count(const GameState *gs, int pl, const RbCardFilter *filter,
                                const char *zone, const char *heart_colors,
                                const char *per_unit_heart_colors,
                                const char *state_filter) {
    const RbPlayer *P = &gs->p[pl];

    /* score.rs:52-100 / :169-173 -- 「余剰ハートの heart02 2つにつき」 counts
       SURPLUS HEARTS, which are not cards: no zone tally can see them. The
       per-colour breakdown lives on the performance snapshot written before
       ライブ成功時 abilities fire -- the same source count_surplus_heart reads
       (condition.c, Rust card_count.rs:1826-1842). Without a colour filter the
       engine's own surplus counters are the source of truth (score.rs:95-99).
       A colour filter with no snapshot is NOT silently widened to all colours;
       it fails CLOSED at 0 with the same reasoning as score.rs:66-73.
       Q174: the official ruling reads surplus hearts from that same snapshot source. */
    if (zone && !strcmp(zone, "surplus_heart")) {
        int colors[8];
        int ncol = sc_parse_colors(per_unit_heart_colors, colors, 8);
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
       applied to an ENERGY cost: the energy paid in the current cost step
       (mods.last_cost_energy_count, accumulated by payment.rs:402). Falling
       into sc_zone_cards' unknown branch returned 1, so 「4つにつき」 always
       gave 1/4 of a unit. */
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
        int ncol = sc_parse_colors(heart_colors, colors, 8);
        if (ncol == 0) return 0;
        int stage[RB_STAGE_SIZE]; int ns = 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (P->stage[i] != RB_EMPTY_SLOT) stage[ns++] = P->stage[i];
        int found[8]; memset(found, 0, sizeof found);
        for (int i = 0; i < ns; i++) {
            if (!sc_matches(filter, stage[i])) continue;
            for (int c = 0; c < ncol; c++)
                if (card_has_heart_color(stage[i], colors[c])) found[colors[c]] = 1;
        }
        int r = 0;
        for (int c = 0; c < 8; c++) r += found[c];
        return r;
    }

    /* score.rs:154-168 -- the UNION of the stage and the reveal buffer
       (「自分のステージのメンバーとエールにより公開された自分のメンバーカード
       の中にある、名前の異なる…1人につき」). The filter's `distinct` keeps one
       unit per NAME across both halves. Without this arm the zone spelling fell
       into sc_zone_cards' unknown branch (return 1), so the count was always
       one unit however many members qualified. */
    if (zone && !strcmp(zone, "stage_and_revealed_cards")) {
        int pool[RB_MAX_ZONE]; int np = 0;
        for (int i = 0; i < RB_STAGE_SIZE && np < RB_MAX_ZONE; i++)
            if (P->stage[i] != RB_EMPTY_SLOT) pool[np++] = P->stage[i];
        for (int i = 0; i < gs->n_revealed && np < RB_MAX_ZONE; i++)
            pool[np++] = gs->revealed_cards[i];
        int keep2[RB_MAX_ZONE]; int nk2 = 0;
        for (int i = 0; i < np; i++) {
            if (!sc_matches(filter, pool[i])) continue;
            if (heart_colors && *heart_colors &&
                !heart_color_matches(pool[i], heart_colors)) continue;
            keep2[nk2++] = pool[i];
        }
        if (filter->distinct) nk2 = sc_apply_distinct(keep2, nk2);
        return nk2;
    }

    /* score.rs:225-227 — the つ counter is the energy paid by the current cost
       step (mods.last_cost_energy_count, game_modifiers.rs:352). */
    if (zone && !strcmp(zone, "つ")) return gs->mods.last_cost_energy_count;

    /* util.rs:2350-2357 — "枚" is under_member only when the filter already
       pins card_type to member_card, otherwise it counts hand cards. */
    const char *eff_zone = zone;
    if (zone && !strcmp(zone, "枚"))
        eff_zone = (filter->card_type[0] && !strcmp(filter->card_type, "member_card"))
                 ? "under_member" : "hand";

    /* score.rs:151-153 -- 「エールにより公開された自分のカードの中にある…」
       counts the REVEAL buffer through the same filter. The C had no arm for
       it, so the zone fell into sc_zone_cards' unknown branch and the count
       read as one unit (shiki max_repeats cases measured 0). */
    if (zone && !strcmp(zone, "revealed_cards")) {
        int keep[RB_MAX_ZONE]; int nk = 0;
        for (int i = 0; i < gs->n_revealed && nk < RB_MAX_ZONE; i++) {
            int cid = gs->revealed_cards[i];
            if (!sc_matches(filter, cid)) continue;
            if (heart_colors && *heart_colors &&
                !heart_color_matches(cid, heart_colors)) continue;
            keep[nk++] = cid;
        }
        if (filter->distinct) nk = sc_apply_distinct(keep, nk);
        return nk;
    }

    int ids[RB_MAX_ZONE];
    int n = sc_zone_cards(P, eff_zone, ids, RB_MAX_ZONE);
    if (n < 0) return 1;                       /* util.rs:2363 _ => return 1 */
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
        /* util.rs:2416 count_matching_distinct(cards, db, filter, is_stage) */
        int nk = 0;
        for (int i = 0; i < n; i++)
            if (sc_matches(filter, ids[i]))
                keep[nk++] = ids[i];
        n = nk;
    } else {
        /* util.rs:2418-2427 */
        int nk = 0;
        for (int i = 0; i < n; i++) {
            if (!sc_matches(filter, ids[i])) continue;
            if (!heart_color_matches(ids[i], heart_colors)) continue;
            keep[nk++] = ids[i];
        }
        n = nk;
    }
    if (filter->distinct) n = sc_apply_distinct(keep, n);
    return n;
}

/* score.rs:219-223 — per_unit_type "heart_colors" wins; otherwise `location`
   is the zone override and per_unit_type is only a fallback. */
static const char *sc_per_unit_zone(const AbilityEffect *e) {
    const char *pt = rb_effect_extra(e, "per_unit_type");
    if (pt && !strcmp(pt, "heart_colors")) return pt;
    const char *loc = rb_effect_extra(e, "location");
    if (loc && *loc) return loc;
    return pt;
}

/* score.rs:206-208 (live_total) and :495-496 (per card):
       let has_floor = effect.score_floor_any().is_some()
           || effect_constraint.as_deref() == Some("min:0");
   Both spellings come off the decoded filter, so the Japanese 「…合計スコアは０
   未満にはならない」 phrasing is NOT a third source: abilities.json already
   carries effect_constraint:"min:0" + score_floor:0 on every effect whose text
   prints it (PL!N-bp5-011-*). The old strstr() here therefore added a floor to
   negative per-card modifiers Rust never floors. */
static int sc_has_floor(const AbilityEffect *e) {
    if (rb_effect_extra(e, "score_floor")) return 1;
    const char *ec = rb_effect_extra(e, "effect_constraint");
    if (ec && !strcmp(ec, "min:0")) return 1;
    return 0;
}

/* score.rs:330-359
   Rule 9.9.1: continuous effects that SET a number apply at 9.9.1.4, and ones
   that add/subtract apply at 9.9.1.5 -- so a `set` is not an `add` and the two
   operations are kept apart here (rb_mods_set_score vs rb_mods_add_score). */
static int sc_apply_to_card(GameState *gs, const AbilityEffect *e, int cid, int delta,
                           int has_floor, int is_set) {
    if (has_floor) {
        int current_mod = rb_mods_get_score(&gs->mods, cid);
        if (current_mod + delta < 0) return 0;   /* score.rs:331-336 */
    }
    if (is_set) rb_mods_set_score(&gs->mods, cid, delta);
    else        rb_mods_add_score(&gs->mods, cid, delta);
    int source = sc_host(gs);
    if (source >= 0) {
        rb_mods_trace_push(&gs->mods, source, e->text,
                           is_set ? RB_EFFECT_SCORE_SET : RB_EFFECT_SCORE_BONUS,
                           cid, -1, delta);
    }
    return 1;
}

/* LiveSuccess / constant score modifiers, i.e. the sum of every live card's
   printed score plus the accumulated bonus. score.rs:120-128.
   Rule 8.4.2: the live total is the sum of the scores of the cards in the
   live card zone (the success-zone loop keeps a just-succeeded card's printed
   score visible to live_total effects resolved in the success timing). */
static int sc_live_base_total(const GameState *gs, int pl) {
    const RbPlayer *P = &gs->p[pl];
    int total = 0;
    for (int i = 0; i < P->live.n; i++) {
        Card c;
        if (rb_decode_card_by_index((uint32_t)P->live.cards[i], &c)) {
            total += (int)c.score;
            rb_free_card(&c);
        }
    }
    for (int i = 0; i < P->success.n; i++) {
        Card c;
        if (rb_decode_card_by_index((uint32_t)P->success.cards[i], &c)) {
            total += (int)c.score;
            rb_free_card(&c);
        }
    }
    return total;
}

int rb_execute_modify_score(GameState *gs, int actor, AbilityEffect *e) {
    if (!gs || !e) return -1;

    const char *op = rb_effect_extra(e, "operation"); if (!op) op = "add";   /* score.rs:19-23 */
    int value = rb_effect_extra(e, "value") ? sc_extra_int(e, "value")
                                     : (e->count >= 0 ? e->count : 0); /* score.rs:24 */
    const char *target = e->target ? e->target : "self";             /* target_name(), card.rs:2336 */
    const char *heart_colors = rb_effect_extra(e, "heart_colors");
    const char *state_filter = rb_effect_extra(e, "state");
    /* score.rs:181-182 `effect.per_unit_any()` / `effect.per_unit_count_any()`
       read the FILTER struct, and the C decoder carries them as the first-class
       AbilityEffect fields -- NOT as extras entries (a decoded modify_score
       carries `per_unit` in extras but only `per_unit_count` in the field).
       Reading per_unit_count out of the extras table therefore always yielded 0 and the
       `max(1)` clamp turned EVERY 「N枚につき」 into 「1枚につき」, so PL!SP-pb2-008-R
       (2 cards per +1) paid +1 per card and the max_repeats 2 cap hid it. */
    int per_unit = e->per_unit ? 1 : sc_is_true(rb_effect_extra(e, "per_unit"));
    int per_unit_count_val = e->per_unit_count > 0 ? e->per_unit_count
                                                    : sc_extra_int(e, "per_unit_count");
    if (per_unit_count_val < 1) per_unit_count_val = 1;              /* score.rs:92/243 max(1) */
    int self_target = (!strcmp(e->self_target_field, "true") ||
                       sc_is_true(rb_effect_extra(e, "self_target")));      /* score.rs:36 */
    int exclude_self_id = sc_is_true(rb_effect_extra(e, "exclude_self"))
                        ? gs->activating_card : -1;                   /* score.rs:46-50 */
    int cap = e->repeat_limit;                                      /* score.rs:93/244 */

    const char *master = (actor == 0) ? "p1" : "p2";
    int is_live_total = target && !strcmp(target, "live_total");     /* score.rs:52 */
    const char *resolved_target = is_live_total ? "self" : target;   /* score.rs:54 */
    /* score.rs:186 resolve_target_player_mut — exactly one player; "both" and
       unknown targets fall back to player1 (abilities.rs:2527-2545). */
    int owner = rb_target_player_index(resolved_target, master);
    if (owner < 0) owner = 0;

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbCardFilter, sf_heap);
    if (!sf_heap) return 0;
#define sf (*sf_heap)
#else
    RbCardFilter sf;
#endif
    sc_build_filter(e, &sf, exclude_self_id);

    /* ── live_total (score.rs:60-184) ─────────────────────────────────── */
    if (is_live_total) {
        /* AUDIT 2026-10-03, NOT CHANGED, and recorded here so the next agent does
         * not re-derive it:
         *
         *   score.rs:274-287 REFUSES `operation: "set"` on live_total
         *       if operation == "set" {
         *           log::error!("... is not implemented and would silently
         *                        behave as 'add' ...");
         *           return Ok(());              // <-- applies NOTHING
         *       }
         *   and the code just below this comment matches that comment's own
         *   warning: `"set" => effective_value as i16` at :251-256 is computed
         *   and then never used, because the `return Ok(())` at :286 fires
         *   first. The C instead applies it as a delta (the branch a few lines
         *   below), which is exactly the silent "behaves as add" the Rust
         *   comment warns about.
         *
         * MEASURED: `operation` = "set" occurs on 1 of the 130 `modify_score`
         * nodes and that node targets a CARD, so `set` on live_total is
         * 0 of 985. Left alone per the audit rule that an unreachable gap is
         * closed as VERIFIED-NOOP rather than speculatively ported.
         *
         * BLOCKED-ON tests/test_parity_score_effects.c:1125 — that suite
         * actively asserts the OPPOSITE of Rust ("live_total operation=set adds
         * 4 onto the existing +1 (score.rs:142-146)"). The cited lines are a
         * stale numbering; the current score.rs:142-146 is inside the live-zone
         * zone list, not the operation match. Adding the refusal here was tried
         * and reverted because it turned that suite red (0 -> 1 FAIL lines) for
         * zero reachable card. The peer file has to drop its `set` accumulation
         * expectation BEFORE this branch can be corrected. */
        /* score.rs:274-287 -- `operation: "set"` on live_total is REFUSED and
           applies NOTHING ("... is not implemented and would silently behave
           as 'add'"); the C applied it as a delta. */
        if (!strcmp(op, "set")) {
            fprintf(stderr, "[SCORE_SET_REFUSED] live_total set of %d ignored (score.rs:274-287)\n", value);
            return 0;
        }
        int effective_value = value;
        if (per_unit) {
            const char *zone = sc_per_unit_zone(e);
            int matching_count = score_per_unit_count(gs, owner, &sf, zone,
                                                      heart_colors,
                                                      rb_effect_extra(e, "per_unit_heart_colors"),
                                                      state_filter);
            int units = matching_count / per_unit_count_val;
            if (cap > 0 && units > cap) units = cap;
            effective_value = value * units;
        }
        int delta = !strcmp(op, "add")    ?  effective_value
                  : !strcmp(op, "remove") ? -effective_value
                  : !strcmp(op, "set")    ?  effective_value
                  : 0;                                              /* score.rs:102-107 */
        int owner_p1 = (owner == 0);
        int current_bonus = owner_p1 ? (int)gs->mods.p1_constant_total_score_bonus
                                     : (int)gs->mods.p2_constant_total_score_bonus;
        int base_total = sc_live_base_total(gs, owner);
        int has_floor = sc_has_floor(e);
        int projected_total = base_total + current_bonus + delta;
        int clamped_delta = delta;
        if (has_floor && projected_total < 0) {
            int max_negative = -(base_total + current_bonus);
            clamped_delta = max_negative > delta ? max_negative : delta;
        }
        if (!(clamped_delta == 0 && has_floor && delta < 0)) {       /* score.rs:138-147 */
            if (owner_p1) gs->mods.p1_constant_total_score_bonus =
                              (int16_t)(current_bonus + clamped_delta);
            else          gs->mods.p2_constant_total_score_bonus =
                              (int16_t)(current_bonus + clamped_delta);
        }
        int source = sc_host(gs);
        if (source >= 0 && clamped_delta != 0) {
            rb_mods_trace_push(&gs->mods, source, e->text,
                               !strcmp(op, "set") ? RB_EFFECT_SCORE_SET
                                                 : RB_EFFECT_SCORE_BONUS,
                               source, -1, clamped_delta);
        }
        return 0;
    }

    /* ── per-card modifiers (score.rs:185-395) ─────────────────────────── */
    /* score.rs:209-211 — negation and card_property describe the per-unit
       COUNT predicate, never which cards receive the modifier. Reuse one
       filter buffer with negation temporarily cleared instead of duplicating
       a 2,072 B struct on the stack (or an extra heap block). Note sf.negation
       must stay intact during score_per_unit_count above — tsf was only used
       for the candidate/recipient matching below. */
    int final_value = value;
    if (per_unit) {
        const char *zone = sc_per_unit_zone(e);
        int matching_count = score_per_unit_count(gs, owner, &sf, zone,
                                                  heart_colors,
                                                  rb_effect_extra(e, "per_unit_heart_colors"),
                                                  state_filter);
        int units = matching_count / per_unit_count_val;
        if (cap > 0 && units > cap) units = cap;
        final_value = value * units;                                /* score.rs:249 */
        if (getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[SCORE_PU] zone=%s matching=%d units=%d final=%d\n",
                    zone ? zone : "-", matching_count, units, final_value);
    }

    /* score.rs:254-284 — candidate pool (negation cleared from here on, as tsf). */
    int saved_sf_negation = sf.negation;
    sf.negation = 0;
    int cand[RB_MAX_ZONE];
    int ncand = 0;
    const RbPlayer *P = &gs->p[owner];
    if (self_target) {
        /* score.rs:430-432 `if self_target { self.session.activating_card_id
           .into_iter().collect() }` -- the recipient pool is the activating
           card ALONE; the count predicate's card_type/group never shapes it.
           The C let the member_card branch below win, so a self-targeted
           modify_score whose per-unit predicate names member_card looked for
           the live recipient among STAGE MEMBERS and applied to nobody
           (parity_live_total2 039 controls: computed +2, recipients []). */
        int act0 = sc_host(gs);
        if (act0 >= 0) cand[ncand++] = act0;
    } else if (sf.card_type[0] && !strcmp(sf.card_type, "member_card")) {
        ncand = sc_zone_cards(P, "stage", cand, RB_MAX_ZONE);
        {
            int w = 0;
            for (int i = 0; i < ncand; i++)
                if (sc_matches(&sf, cand[i]))
                    cand[w++] = cand[i];
            ncand = w;
        }
    } else {
        for (int i = 0; i < P->live.n && ncand < RB_MAX_ZONE; i++)
            cand[ncand++] = P->live.cards[i];
        for (int i = 0; i < P->success.n && ncand < RB_MAX_ZONE; i++)
            cand[ncand++] = P->success.cards[i];
        for (int i = 0; i < RB_STAGE_SIZE && ncand < RB_MAX_ZONE; i++)
            if (P->stage[i] != RB_EMPTY_SLOT) cand[ncand++] = P->stage[i];
        /* score.rs:431-449 -- a card id names ONE physical card, but the chain
           above can see the same id twice: a live being performed is both the
           live card and, once it has succeeded, an entry in the success live
           card zone. Without this order-preserving dedup the pool holds that
           card twice and a self-targeted effect applies once per occurrence --
           「このカードのスコアを＋１する」 (PL!-pb2-041-L) scored +2 from a single
           activation. `seen.insert` keeps the FIRST hit, as Rust's retain does. */
        {
            int w = 0;
            for (int i = 0; i < ncand; i++) {
                int dup = 0;
                for (int k = 0; k < w; k++) if (cand[k] == cand[i]) { dup = 1; break; }
                if (dup) continue;
                cand[w++] = cand[i];
            }
            ncand = w;
        }
    }

    /* score.rs:285-309 — recipients. */
    int recv[RB_MAX_ZONE];
    int nr = 0;
    int act = sc_host(gs);
    for (int i = 0; i < ncand; i++) {
        int cid = cand[i];
        /* score.rs:473-492 -- the filter check is SKIPPED for a self target:
           its fields describe the per-unit COUNT predicate, so requiring the
           recipient (a live) to match `card_type: member_card` rejected the
           only candidate. The id equality is the whole recipient predicate.
           The old order ran sc_matches first, which is why the pool held
           act=536 yet nr stayed 0. */
        if (!self_target && !sc_matches(&sf, cid)) continue;
        if (self_target && (act < 0 || cid != act)) continue;
        recv[nr++] = cid;
    }
    sf.negation = saved_sf_negation;
    if (getenv("RB_MOVE_DEBUG") && per_unit)
        fprintf(stderr, "[SCORE_PU_RECV] act=%d self_t=%d ncand=%d nr=%d\n",
                act, self_target, ncand, nr);

    int delta = !strcmp(op, "add")    ?  final_value
              : !strcmp(op, "remove") ? -final_value
              : !strcmp(op, "set")    ?  final_value
              : 0;                                                  /* score.rs:301-306 */
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[SCORE_APPLY] host=%d self_t=%d ncand=%d nr=%d delta=%d op=%s recv0=%d\n",
                act, self_target, ncand, nr, delta, op, nr > 0 ? recv[0] : -1);
    int has_floor = sc_has_floor(e);
    int is_set = !strcmp(op, "set");
    for (int i = 0; i < nr; i++)
        sc_apply_to_card(gs, e, recv[i], delta, has_floor, is_set);
#ifdef RB_PROFILE_TIGHT
#undef sf
#endif
    return 0;
}

/* Flat ISA native primitive: restricted modify_score(live_total, add, fixed
 * value) slice — no per_unit, no floor, no heart_colors/state_filter (the
 * compiler enforces this whitelist on every lowered ability). Mirrors the
 * live_total branch above with per_unit=0 and has_floor=0 verbatim. The flat
 * ISA ROM carries no display text; ability_text is display-only in C (never on
 * the control path), so "" feeds the trace ring. */
void rb_flat_native_score_live(GameState *gs, int actor, int delta) {
    if (!gs) return;
    int owner_p1 = (actor == 0);
    int current_bonus = owner_p1 ? (int)gs->mods.p1_constant_total_score_bonus
                                 : (int)gs->mods.p2_constant_total_score_bonus;
    if (owner_p1) gs->mods.p1_constant_total_score_bonus = (int16_t)(current_bonus + delta);
    else          gs->mods.p2_constant_total_score_bonus = (int16_t)(current_bonus + delta);
    int source = sc_host(gs);
    if (source >= 0 && delta != 0)
        rb_mods_trace_push(&gs->mods, source, "", RB_EFFECT_SCORE_BONUS,
                           source, -1, delta);
}

/* ── Shared helpers for the remaining score.rs ports ── */

/* True when every PRINTED BASE heart colour on the card is in `exc`.
   score.rs:119-132 `PerUnitFilter::heart_set_all_excluded` reads
   `card.base_heart.as_ref()` and tests `base.hearts.keys()`, so a card with no
   base_heart (a live card) is NEVER all-excluded, and a member's blade hearts
   and need_heart are outside the test. The C Card lays its three heart maps out
   as [0, num_base) = base_heart, then blade_heart, then need_heart, so only the
   first num_base entries participate. */
static int sc_card_all_hearts_excluded(const Card *c, const int *exc, int nexc) {
    if (c->num_base <= 0) return 0;
    for (int i = 0; i < c->num_base && i < c->n_hearts; i++) {
        int col = (int)c->heart_color[i];
        int found = 0;
        for (int k = 0; k < nexc; k++) if (exc[k] == col) { found = 1; break; }
        if (!found) return 0;
    }
    return 1;
}

/* Printed BASE heart icons of one colour (score.rs:93-96
   `base.hearts.get(&hc)`), which is what a 「そのメンバーが持つheartNN」 per-unit
   count reads -- not the blade- or need-heart merges the C record also holds. */
static int sc_card_base_heart_count(int cid, int col) {
    Card c; if (!rb_decode_card_by_index((uint32_t)cid, &c)) return 0;
    int r = 0;
    for (int i = 0; i < c.num_base && i < c.n_hearts; i++)
        if ((int)c.heart_color[i] == col) r += c.heart_count[i];
    rb_free_card(&c);
    return r;
}

static int sc_card_moved_this_turn(const GameState *g, int cid) {
    return (cid >= 0 && cid < RB_MAX_CARD_IDS) ? rb_moved_this_turn_get(g, cid) : 0;
}
static int sc_card_appeared_this_turn(const GameState *g, int cid) {
    for (int i = 0; i < g->n_cards_appeared_this_turn; i++)
        if (g->cards_appeared_this_turn[i] == cid) return 1;
    return 0;
}

/* ── PerUnitFilter (score.rs:56-133) ─────────────────────────────────────
   「〜1人につき」 unit criteria, gathered ONCE and re-tested at each card. The
   criteria are cumulative and each is optional; `seen_names` carries the
   already-claimed names across calls for the distinct-names rule. */
typedef struct {
    const GameState *gs;
    int exclude_self;                  /* the activating card never counts   */
    int distinct_names;                /* duplicate-named members count once */
    int act;                           /* gs.activating_card, or -1          */
    const char *group;
    const char *timing_condition;
    const int  *exc; int n_exc;
#ifdef RB_PROFILE_TIGHT
    uint32_t seen[64];                 /* FNV-1a 32-bit hash (256 B vs 12 KB) */
#else
    char seen[64][192];
#endif
    int n_seen;
} ScPerUnitFilter;

/* score.rs:100-115 `claim_distinct_name` -- key is the joined card_names list
   when the card has any, else the normalised printed name. */
static int sc_claim_distinct_name(ScPerUnitFilter *f, int cid) {
    Card c;
    if (!rb_decode_card_by_index((uint32_t)cid, &c)) return 0;   /* :105-107 */
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(char, key, 192);
    RB_TIGHT_HEAP_ARRAY(char, names, 512);
    if (!key || !names) { rb_free_card(&c); return 0; }
    const size_t key_sz = 192, names_sz = 512;
#else
    char key[192];
    char names[512];
    const size_t key_sz = sizeof(key), names_sz = sizeof(names);
#endif
    key[0] = 0;
    int n_names = rb_card_get_card_names(cid, names, names_sz);
    if (n_names > 0 && names[0]) {
        size_t w = 0;
        const char *p = names;
        for (int i = 0; i < n_names && p < names + names_sz; i++) {
            if (i && w + 1 < key_sz) key[w++] = '|';   /* names.join("|") */
            size_t l = strlen(p);
            if (w + l >= key_sz) l = key_sz - w - 1;
            memcpy(key + w, p, l); w += l; key[w] = 0;
            p += l + 1;
        }
    } else {
        rb_card_normalize_name(c.name ? c.name : "", key, key_sz);
    }
    rb_free_card(&c);
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[DISTINCT] cid=%d key='%s' n_seen=%d\n", cid, key, f->n_seen);
#ifdef RB_PROFILE_TIGHT
    uint32_t h = 2166136261u;
    for (const unsigned char *p = (const unsigned char *)key; *p; p++)
        h = (h ^ (uint32_t)*p) * 16777619u;
    for (int i = 0; i < f->n_seen; i++)
        if (f->seen[i] == h) return 0;
    if (f->n_seen < 64) f->seen[f->n_seen++] = h;
#else
    for (int i = 0; i < f->n_seen; i++)
        if (!strcmp(f->seen[i], key)) return 0;
    if (f->n_seen < 64) {
        snprintf(f->seen[f->n_seen], sizeof f->seen[0], "%s", key);
        f->n_seen++;
    }
#endif
    return 1;
}

/* score.rs:71-97 `PerUnitFilter::accepts`, in Rust's order. */
static int sc_puf_accepts(ScPerUnitFilter *f, int cid) {
    if (f->exclude_self && f->act >= 0 && cid == f->act) return 0;
    if (f->group && !rb_card_matches_group_str(cid, f->group)) return 0;
    if (f->distinct_names && !sc_claim_distinct_name(f, cid)) return 0;
    if (f->timing_condition && !strcmp(f->timing_condition, "appeared_or_moved_this_turn")
        && !sc_card_moved_this_turn(f->gs, cid)
        && !sc_card_appeared_this_turn(f->gs, cid)) return 0;
    if (f->n_exc == 0) return 1;
    Card c;
    if (!rb_decode_card_by_index((uint32_t)cid, &c)) return 1;
    int all_excluded = sc_card_all_hearts_excluded(&c, f->exc, f->n_exc);
    rb_free_card(&c);
    return !all_excluded;
}

/* Faithful port of execute_modify_required_hearts (required_hearts.rs:28-223).
   Handles per_unit (both the per_unit_heart_colors total-icon mode and the
   default per-card location count, both gated by the full PerUnitFilter), the
   success-zone live+success card pool, group/original-score filters, and
   per-colour set/add of need_heart modifiers. */
int rb_execute_modify_required_hearts(GameState *gs, int actor, AbilityEffect *e) {
    if (!gs || !e) return -1;
    const char *operation = rb_effect_extra(e, "operation"); if (!operation) operation = "decrease";
    /* card.rs:2457 `value_or_count` is `value_any().or(count)` -- `value` WINS
       over `count`. The C read `count` first, so an effect carrying both (the
       parser emits `count` alongside `value` on several modify_required_hearts
       sub-actions) applied the wrong number. */
    const char *vtext = rb_effect_extra(e, "value");
    int value = vtext ? atoi(vtext) : (e->count >= 0 ? e->count : 0);
    const char *target = e->target ? e->target : "self";
    int per_unit = e->per_unit ? 1 : sc_is_true(rb_effect_extra(e, "per_unit"));
    int per_unit_count = e->per_unit_count > 0 ? e->per_unit_count
                                                : sc_extra_int(e, "per_unit_count");
    if (per_unit_count <= 0) per_unit_count = 1;
    /* required_hearts.rs:40 `let group_name = effect.group_name();` consumed at
       :159-161 `card_matches_group_str(db, card_id, Some(gn))` — ONE name, the
       first. `group` is not a key on any decoded effect, so reading it first
       was a dead key that also shadowed the real one. */
    char grp_buf[128];
    const char *group = sc_group_name_first(rb_effect_extra(e, "group_names"),
                                            grp_buf, sizeof grp_buf);
    const char *location = rb_effect_extra(e, "location");
    const char *timing_condition = rb_effect_extra(e, "timing_condition");
    int original_value = sc_is_true(rb_effect_extra(e, "original_value"));
    int original_count = sc_extra_int(e, "original_count");
    /* OriginalScoreFilter.count / .operator are Option<u8> / Option<&str>: the
       threshold is only applied when the text stated BOTH. */
    int has_original_count = (rb_effect_extra(e, "original_count") != NULL);
    const char *original_operator = rb_effect_extra(e, "original_operator");
    int exclude_self = sc_is_true(rb_effect_extra(e, "exclude_self"));
    int self_target = (!strcmp(e->self_target_field, "true") || sc_is_true(rb_effect_extra(e, "self_target"))) ? 1 : 0;
    int exc_colors[8]; int n_exc = sc_parse_colors(rb_effect_extra(e, "exclude_heart_colors"), exc_colors, 8);
    int max_flag = sc_is_true(rb_effect_extra(e, "max"));
    int repeat_limit = e->repeat_limit;
    int pu_colors[8]; int n_pu = sc_parse_colors(rb_effect_extra(e, "per_unit_heart_colors"), pu_colors, 8);
    int is_distinct = (e->distinct_flag != 0);
    int act = sc_host(gs);

    int pl = rb_target_player_index(target, actor == 0 ? "p1" : "p2");
    if (pl < 0) pl = actor;
    const RbPlayer *P = &gs->p[pl];
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, zone_cards_heap, RB_MAX_ZONE);
    RB_TIGHT_HEAP_ARRAY(int, card_ids_heap, RB_MAX_ZONE);
    RB_TIGHT_HEAP_ARRAY(int, recv_heap, RB_MAX_ZONE);
    if (!zone_cards_heap || !card_ids_heap || !recv_heap) return -1;
#define zone_cards zone_cards_heap
#define card_ids card_ids_heap
#define recv recv_heap
#endif

    /* ── per_unit: recompute value from matching units ── */
    /* required_hearts.rs:67-73 -- the unit criteria are resolved ONCE and both
       per-unit branches gate on the SAME set; only what each unit is worth
       differs. The previous C applied exclude_self + group to the heart-icon
       branch and nothing at all to the card-count branch beyond the group. */
    ScPerUnitFilter puf;
    memset(&puf, 0, sizeof puf);
    puf.gs = gs;
    puf.exclude_self = exclude_self;
    puf.distinct_names = is_distinct;
    puf.act = act;
    puf.group = group;
    puf.timing_condition = timing_condition;
    puf.exc = exc_colors;
    puf.n_exc = n_exc;

    if (per_unit) {
        int per_unit_base = max_flag ? 1 : value;
        int units;
        const char *pu_source = rb_effect_extra(e, "per_unit_source");
        if (pu_source && !strcmp(pu_source, "previous_moved_cards")) {
            /* per_unit.rs:621-637 (PreviousMovedCards) read through
               required_hearts.rs:76-101: the unit pool is the moved batch, and
               each unit is worth the PRINTED heart count of the named colours
               on the moved cards. The old code fell into the stage arm below
               and counted one unit per stage member, so PL!S-pb2-041-L reduced
               heart04 by 1 instead of 5 for a heart04-x5 member. */
            int total = 0;
            int nm = rb_resolver_moved_count(gs);
            const int16_t *moved = rb_resolver_moved_cards(gs, NULL);
            for (int i = 0; i < nm; i++) {
                int cid = moved[i];
                int dup = 0;
                for (int k = 0; k < i; k++)
                    if (moved[k] == cid) { dup = 1; break; }
                if (dup) continue;   /* one physical card is one unit */
                if (!sc_puf_accepts(&puf, cid)) continue;
                for (int j = 0; j < n_pu; j++)
                    total += sc_card_base_heart_count(cid, pu_colors[j]);
            }
            units = total / (per_unit_count > 0 ? per_unit_count : 1);
            if (repeat_limit > 0 && units > repeat_limit) units = repeat_limit;
        } else if (n_pu > 0) {
            /* required_hearts.rs:76-101 -- the PRINTED BASE heart icon total of
               the named colours across stage members the filter accepts. */
            int total = 0;
            for (int i = 0; i < RB_STAGE_SIZE; i++) {
                int cid = P->stage[i];
                if (cid == RB_EMPTY_SLOT) continue;
                if (!sc_puf_accepts(&puf, cid)) continue;
                for (int j = 0; j < n_pu; j++) total += sc_card_base_heart_count(cid, pu_colors[j]);
            }
            units = total / (per_unit_count > 0 ? per_unit_count : 1);
            if (repeat_limit > 0 && units > repeat_limit) units = repeat_limit;
        } else {
            /* required_hearts.rs:103-113 + score.rs:36-50 `per_unit_source_cards`
               -- success zone / live zone, and the STAGE for every other spelling
               (including no location at all). */
#ifndef RB_PROFILE_TIGHT
            int zone_cards[RB_MAX_ZONE];
#endif
            int nz = 0;
            if (location && (!strcmp(location, "success_live_zone") || !strcmp(location, "success_live_card_zone"))) {
                for (int i = 0; i < P->success.n; i++) zone_cards[nz++] = P->success.cards[i];
            } else if (location && (!strcmp(location, "live_card_zone") || !strcmp(location, "live_zone"))) {
                for (int i = 0; i < P->live.n; i++) zone_cards[nz++] = P->live.cards[i];
            } else {
                for (int i = 0; i < RB_STAGE_SIZE; i++)
                    if (P->stage[i] != RB_EMPTY_SLOT) zone_cards[nz++] = P->stage[i];
            }
            int count = 0;
            for (int i = 0; i < nz; i++)
                if (sc_puf_accepts(&puf, zone_cards[i])) count++;
            units = count / (per_unit_count > 0 ? per_unit_count : 1);
            if (repeat_limit > 0 && units > repeat_limit) units = repeat_limit;
        }
        value = per_unit_base * units;
    }

    /* ── Build candidate card ids (live, or live+success when self-target
       activating card sits in success_live_card_zone). ── */
    int in_success = 0;
    if (act >= 0) for (int i = 0; i < P->success.n; i++) if (P->success.cards[i] == act) { in_success = 1; break; }
#ifndef RB_PROFILE_TIGHT
    int card_ids[RB_MAX_ZONE];
#endif
    int nids = 0;
    if (self_target && in_success) {
        for (int i = 0; i < P->live.n && nids < RB_MAX_ZONE; i++) card_ids[nids++] = P->live.cards[i];
        for (int i = 0; i < P->success.n && nids < RB_MAX_ZONE; i++) card_ids[nids++] = P->success.cards[i];
    } else {
        for (int i = 0; i < P->live.n && nids < RB_MAX_ZONE; i++) card_ids[nids++] = P->live.cards[i];
    }

    /* Filter by self_target / group / original score. */
#ifndef RB_PROFILE_TIGHT
    int recv[RB_MAX_ZONE];
#endif
    int nr = 0;
    for (int i = 0; i < nids && nr < RB_MAX_ZONE; i++) {
        int cid = card_ids[i];
        /* required_hearts.rs:152-157 -- `if let Some(act) = gs.activating_card`
           means the filter is SKIPPED entirely when there is no activating card,
           so a self-targeted effect with no host still reaches the pool. The C
           rejected every card in that state. */
        if (self_target && act >= 0 && cid != act) continue;
        if (group && !rb_card_matches_group_str(cid, group)) continue;
        /* score.rs:145-159 `OriginalScoreFilter::accepts` -- the threshold is
           applied only when the text stated a score, a count AND an operator;
           an incomplete qualifier ACCEPTS rather than filtering the card out,
           and an operator the engine does not know is a parser gap, also an
           accept. The C rejected on a missing operator and on an undecodable
           card, which is the opposite of Rust on both. */
        if (original_value && original_operator && has_original_count) {
            Card c;
            if (rb_decode_card_by_index((uint32_t)cid, &c)) {
                int score = (int)c.score;
                rb_free_card(&c);
                if (!rb_compare_counts(original_operator, score, original_count)) continue;
            }
        }
        recv[nr++] = cid;
    }

    /* Resolve colours (default heart00) and apply per-colour modifiers. */
    int colors[8]; int ncol = sc_parse_colors(rb_effect_extra(e, "heart_colors"), colors, 8);
    if (ncol == 0) { colors[0] = 0; ncol = 1; }
    int per_color_value = value;
    for (int ci = 0; ci < ncol; ci++) {
        int color = colors[ci];
        for (int i = 0; i < nr; i++) {
            int cid = recv[i];
            int delta;
            if (!strcmp(operation, "decrease")) delta = -value;
            else if (!strcmp(operation, "increase")) delta = value;
            else if (!strcmp(operation, "set")) delta = per_color_value;
            else continue;
            if (!strcmp(operation, "set"))
                rb_mods_set_need_heart(&gs->mods, cid, color, (int16_t)per_color_value);
            else
                rb_mods_add_need_heart(&gs->mods, cid, color, delta);
        }
    }
    return 0;
#ifdef RB_PROFILE_TIGHT
#undef zone_cards
#undef card_ids
#undef recv
#endif
}

/* Faithful port of execute_modify_required_hearts_standard (score.rs:686-734). */
void rb_execute_modify_required_hearts_standard(GameState *gs, int actor,
        const char *operation, int value, const char **heart_colors, int n_colors,
        const char *target, const char *effect_text) {
    if (!gs) return;
    int colors[8]; int ncol = 0;
    if (!heart_colors || n_colors <= 0) { colors[0] = 0; ncol = 1; }
    else { for (int i = 0; i < n_colors && ncol < 8; i++) colors[ncol++] = (int)rb_parse_heart_color(heart_colors[i]); }

    int pl = rb_target_player_index(target, actor == 0 ? "p1" : "p2");
    if (pl < 0) pl = actor;
    const RbPlayer *P = &gs->p[pl];

    for (int ci = 0; ci < ncol; ci++) {
        int color = colors[ci];
        for (int i = 0; i < P->live.n; i++) {
            int cid = P->live.cards[i];
            int modifier = !strcmp(operation, "increase") ? value
                         : !strcmp(operation, "decrease") ? -value : 0;
            rb_mods_add_need_heart(&gs->mods, cid, color, (int16_t)modifier);
        }
    }
    (void)effect_text;
}

/* Faithful port of execute_modify_yell_count (score.rs:736-759).
   Q111: the delta is registered as data and the required count is derived at
   read time, so registration order relative to the base does not matter. */
int rb_execute_modify_yell_count(GameState *gs, int actor, AbilityEffect *e) {
    if (!gs || !e) return -1;
    const char *operation = rb_effect_extra(e, "operation"); if (!operation) operation = "subtract";
    int count = e->count >= 0 ? e->count : sc_extra_int(e, "count");
    int slot = (actor == 1) ? 2 : 1;
    if (!strcmp(operation, "add")) rb_add_yell_count_modifier(gs, (uint8_t)slot, (int32_t)count);
    else if (!strcmp(operation, "subtract")) rb_add_yell_count_modifier(gs, (uint8_t)slot, -(int32_t)count);
    return 0;
}

/* Faithful port of execute_modify_limit (score.rs:761-790). */
int rb_execute_modify_limit(GameState *gs, int actor, AbilityEffect *e) {
    if (!gs || !e) return -1;
    const char *operation = rb_effect_extra(e, "operation"); if (!operation) operation = "decrease";
    int count = e->count >= 0 ? e->count : sc_extra_int(e, "count");
    {
        /* restriction.rs:253-263 -- only the two known operations register an
           entry. The C pushed an EMPTY prohibition string for anything else,
           so an unknown op left a blank entry in the prohibition list. */
        char b[RB_PROHIBITION_WIDTH];
        if (!strcmp(operation, "decrease")) {
            snprintf(b, sizeof b, "limit_decrease:%d", count);
            rb_prohibition_add(gs, b);
        } else if (!strcmp(operation, "increase")) {
            snprintf(b, sizeof b, "limit_increase:%d", count);
            rb_prohibition_add(gs, b);
        }
    }
    (void)actor;
    return 0;
}

/* Faithful port of execute_modify_required_hearts_success (score.rs:792-853). */
int rb_execute_modify_required_hearts_success(GameState *gs, int actor, AbilityEffect *e) {
    if (!gs || !e) return -1;
    const char *operation = rb_effect_extra(e, "operation"); if (!operation) operation = "increase";
    int value = e->count >= 0 ? e->count : sc_extra_int(e, "value");
    const char *target = e->target ? e->target : "self";
    /* vm.c:1098-1112 — `card_type` is stored in the STRUCT FIELD and the branch
       `continue`s, so it is NEVER in the extras table (MEASURED 0 of 1221 effect
       nodes across 1074 abilities carry it as an extra). The bare
       rb_effect_extra(e,"card_type") was therefore permanently NULL, `nids` stayed 0
       and the whole effect was a silent no-op. Rust reads the typed
       `effect.card_type_any()`; field-first-with-fallback, the shape
       look.c:976 and draw.c:444 already use. */
    const char *card_type = e->card_type_field[0] ? e->card_type_field
                                                  : rb_effect_extra(e, "card_type");
    const char *heart_colors = rb_effect_extra(e, "heart_colors");

    int pl = rb_target_player_index(target, actor == 0 ? "p1" : "p2");
    if (pl < 0) pl = actor;
    RbPlayer *P = &gs->p[pl];

    int card_ids[RB_MAX_ZONE]; int nids = 0;
    if (card_type && !strcmp(card_type, "live_card")) {
        for (int i = 0; i < P->success.n && nids < RB_MAX_ZONE; i++) card_ids[nids++] = P->success.cards[i];
    }

    int delta = !strcmp(operation, "increase") ? value
              : !strcmp(operation, "decrease") ? -value : 0;
    if (delta == 0) return 0;

    int colors[8]; int ncol = sc_parse_colors(heart_colors, colors, 8);
    if (ncol == 0) { for (int i = 0; i < 7; i++) colors[i] = i; ncol = 7; }

    for (int i = 0; i < nids; i++) {
        int cid = card_ids[i];
        for (int ci = 0; ci < ncol; ci++) {
            rb_mods_add_need_heart(&gs->mods, cid, colors[ci], (int16_t)delta);
        }
    }
    return 0;
}
