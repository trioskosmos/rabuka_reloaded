#include "rabuka_internal.h"
#include <string.h>
#include <stdlib.h>
#include <stdio.h>

/* R7b: cross-module declarations for the condition module files live in the
   internal header; the statics below remain private to this core TU. */
#include "condition_internal.h"
const CondValue *find_val(const Condition *c, const char *key);
static int eval_card_blade(const RbCondCtx *ctx, const Condition *c);
static int count_surplus_heart(const RbCondCtx *ctx, const Condition *c, const char *target);
static int eval_resource_count(const RbCondCtx *ctx, const Condition *c);
int get_count_for_condition(const RbCondCtx *ctx, const Condition *c);
int card_excluded_by_character(const Card *cc, const char *name);
static int eval_ability_filter_with_card_check(const RbCondCtx *ctx,
                                              const Condition *c, const char *filter);
int cond_distinct_is_set(const Condition *c);
/* Cluster D helpers, defined at the foot of this file. */
static int card_total_hearts(const Card *cc);
const CondValue *cond_group_names(const Condition *c);
int cond_no_excess_heart_flag(const struct GameState *g, int pl);
int baton_touch_count_for(const struct GameState *g, int pl);
int cond_matches_groups_and_type(const struct GameState *g, const Condition *c, int cid);
static int cond_heart_count_at_or_all(const struct GameState *g, int pl, int col, int idx,
                                      const Condition *c);
int cond_total_effective_cost(const struct GameState *g, const int *ids, int n);

/* Rule 2.1.1.1: heart icons are the seven colours pink/red/yellow/green/blue/
   purple/orange; 2.1.1.2 is the colourless heart and 2.1.1.3 the wildcard. */
/* Condition-level heart-colour list.
   Rust: `condition.get_heart_colors()` is a `&[String]` (predicates.rs:87-90,
   card.rs:388, card.rs:1527). The flat C decode stores it as an ARRAY of
   RB_TAG_STR CondValues (vm.c:1322 -> cond_add_str_array), or a bare
   RB_TAG_STR when only one colour was printed.
   Each entry is parsed with rb_parse_heart_color — the port of
   card.rs:parse_heart_color (`s.parse().unwrap_or(HeartColor::Heart00)`).
   Routing through it is the whole point: the old `atoi("heart01")` returns 0,
   i.e. Heart00, so every named colour collapsed to the wildcard.
   Returns the number of colours written, 0 when the field is absent/empty. */
int cond_heart_colors(const Condition *c, int *out, int max) {
    const CondValue *hv = rb_cond_val(c, RB_CF_HEART_COLORS);
    if (!hv) return 0;
    int n = 0;
    if (hv->tag == RB_TAG_STR) {
        if (hv->s && max > 0) { out[0] = (int)rb_parse_heart_color(hv->s); n = 1; }
        return n;
    }
    if (hv->tag != RB_TAG_ARRAY) return 0;
    for (uint32_t i = 0; i < hv->arr_n && n < max; i++) {
        const CondValue *e = &hv->arr[i];
        if (e->tag == RB_TAG_STR)      { if (e->s) out[n++] = (int)rb_parse_heart_color(e->s); }
        else if (e->tag == RB_TAG_I64) { out[n++] = (int)e->i; }
    }
    return n;
}
/* First entry of the condition's group_names array, or "" when absent.
   Rust takes `condition.get_group_names()?.first()` (card.rs:544) in the
   aggregate arm and `group_names.is_some()` (card.rs:539) as the presence
   test, so the C needs both the "absent" state and the first name. */
static const char *cond_first_group_name(const Condition *c) {
    const CondValue *gv = rb_cond_val(c, RB_CF_GROUP_NAMES);
    if (!gv || gv->tag != RB_TAG_ARRAY || gv->arr_n == 0) return NULL;
    for (uint32_t i = 0; i < gv->arr_n; i++)
        if (gv->arr[i].tag == RB_TAG_STR && gv->arr[i].s) return gv->arr[i].s;
    return NULL;
}
/* Present-in-base_heart test, mirroring util.c's card_has_heart_in_range over
   the [0, num_base) slice: Rust reads `card.base_heart.hearts.contains_key(&c)`
   (predicates.rs:104-110), and Card.num_base is the length of that first
   heart section (card.c:72, "base | blade | need | special"). */
int card_base_has_colour(const Card *cc, int colour) {
    for (int i = 0; i < cc->num_base && i < cc->n_hearts; i++)
        if ((int)cc->heart_color[i] == colour) return 1;
    return 0;
}
/* Printed COUNT of one colour in the base slice — HeartMap::get(&c).unwrap_or(&0)
   over base_heart (card.rs:410-421). */
static int card_base_count_of_colour(const Card *cc, int colour) {
    int total = 0;
    for (int i = 0; i < cc->num_base && i < cc->n_hearts; i++)
        if ((int)cc->heart_color[i] == colour) total += cc->heart_count[i];
    return total;
}
/* Printed base-heart COLOUR mask (count > 0) — the moved-side and stage-side
   sets of util/per_unit.rs::moved_member_included_colours. */
static uint32_t cond_card_base_colour_mask(int cid) {
    Card cc;
    if (!rb_decode_card_by_index((uint32_t)cid, &cc)) return 0;
    uint32_t mask = 0;
    for (int i = 0; i < cc.num_base && i < cc.n_hearts; i++)
        if (cc.heart_count[i] > 0 && cc.heart_color[i] < 32)
            mask |= 1u << cc.heart_color[i];
    rb_free_card(&cc);
    return mask;
}
#include <stdlib.h>

/* ── field lookup helpers ── */
const CondValue *find_val(const Condition *c, const char *key) {
    for (uint32_t i = 0; i < c->n_fields; i++) if (!strcmp(c->fields[i].key, key)) return &c->fields[i].v;
    return NULL;
}
/* R2c: fixed-key lookups throughout this file now use the O(1) typed readers
   rb_cond_{str,int,bool,obj,val}(c, RB_CF_*) from card.c. Only the three
   variable-key sites below still use this linear fallback. */
/* Per-card "moved this turn" gate  Emirrors GameState::has_card_moved_this_turn. */
int card_moved_this_turn(const GameState *g, int cid) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return 0;
    return rb_moved_this_turn_get(g, cid);
}
/* Generated from Rust ComparisonType::from_str (rb_wire_schema_gen.h) plus
   C's one legacy spelling "energy"; NULL -> RB_CCT_NONE. */
int rb_cond_cmp_type(const char *s) {
    return s ? rb_comparison_type_from_str(s) : RB_CCT_NONE;
}
/* One comparison core for every C comparison site, mirroring Rust's
   compare_with_operator (ability/util/utility.rs:24). The spelling table
   rb_compare_op_from_str is generated from that Rust function. Returns -1 for
   an unknown operator kind; each call site applies its own explicit policy. */
int rb_compare_op(int kind, int actual, int expected) {
    switch (kind) {
        case RB_CMP_GE:  return actual >= expected;
        case RB_CMP_GT:  return actual >  expected;
        case RB_CMP_LTE: return actual <= expected;
        case RB_CMP_LT:  return actual <  expected;
        case RB_CMP_EQ:  return actual == expected;
        case RB_CMP_NE:  return actual != expected;
        default:         return -1;
    }
}
/* Single condition-zone vocabulary: the generated Rust ZoneId table first,
   then the small set of legacy condition spellings the parser/ability data
   still emits outside ZoneId::from_str. Each alias folds onto the SAME
   RbCoreZone value the old condition-zone kind shared with the canonical spelling;
   "activating_card" is a card reference rather than a zone and is handled at
   its single semantic site in comparison.c. Returns -1 for NULL / unknown. */
int rb_cond_zone_from_str(const char *loc) {
    int z = rb_core_zone_from_str(loc);
    if (z >= 0) return z;
    if (!loc) return -1;
    if (!strcmp(loc, "live") || !strcmp(loc, "live_zone"))
        return RB_CORE_ZONE_LIVE_CARD_ZONE;
    if (!strcmp(loc, "success"))
        return RB_CORE_ZONE_SUCCESS_LIVE_ZONE;
    if (!strcmp(loc, "main_deck"))
        return RB_CORE_ZONE_DECK;
    if (!strcmp(loc, "revealed"))
        return RB_CORE_ZONE_REVEALED_CARDS;
    if (!strcmp(loc, "previous_moved_cards"))
        return RB_CORE_ZONE_PRECEDING_MOVED;
    return -1;
}
int rb_cond_pos_kind(const char *pos) {
    if (!pos) return RB_CPOS_NONE;
    static const int area_kinds[3] = {
        RB_CPOS_LEFT_SIDE, RB_CPOS_CENTER, RB_CPOS_RIGHT_SIDE
    };
    int area = rb_stage_side_from_str(pos);
    if (area >= 0) return area_kinds[area];
    if (!strcmp(pos, "front")) return RB_CPOS_FRONT;
    if (!strcmp(pos, "any")) return RB_CPOS_ANY;
    return RB_CPOS_OTHER;
}
int rb_cond_target_kind(const char *s) {
    if (!s) return RB_TARGET_SELF;
    return rb_target_player_from_str(s);
}
int eval_operator(int actual, const char *op, int threshold) {
    /* Two condition-only legacy aliases outside Rust's compare_with_operator;
       they are honoured at this single site only (compare_counts_op and
       cond_ref_compare treat them as unknown). */
    if (op && !strcmp(op, "eq")) return actual == threshold;
    if (op && !strcmp(op, "ne")) return actual != threshold;
    int r = rb_compare_op(rb_compare_op_from_str(op), actual, threshold);
    /* NULL / "any" / "exact" / unknown fall through to `>=`. */
    return r < 0 ? (actual >= threshold) : r;
}

int target_player_idx(int actor, const Condition *c) {
    const char *t = rb_cond_str(c, RB_CF_TARGET);
    if (!t) t = rb_cond_str(c, RB_CF_SCOPE);
    if (rb_target_player_from_str(t) == RB_TARGET_OPPONENT) return actor ^ 1;
    /* "self", "both", "either", unknown and NULL all resolve to the actor. */
    return actor;
}

/* Rule 4: each name below is one of the game's areas -- stage/member area
   4.4-4.5 (under-cards 4.5.5), live card zone 4.6, energy zone 4.7, main deck
   4.8, energy deck 4.9, success live card zone 4.10, hand 4.11, waitroom
   4.12, resolution zone 4.14. */
int count_in_zone(const struct GameState *g, int pl, const char *loc) {
    if (!loc) return 0;
    const RbPlayer *P = &g->p[pl];
    /* R2d-3: parse the zone name ONCE into Rust's typed ZoneId
       (core/types.rs:810, rb_core_zone_from_str) and switch on it instead of
       re-running a strcmp chain per zone. */
    switch (rb_core_zone_from_str(loc)) {
        case RB_CORE_ZONE_HAND: return P->hand.n;
        case RB_CORE_ZONE_STAGE: {
            int cnt = 0; for (int i=0;i<RB_STAGE_SIZE;i++) if (P->stage[i]!=RB_EMPTY_SLOT) cnt++;
            return cnt;
        }
        case RB_CORE_ZONE_DECK:
        case RB_CORE_ZONE_DECK_TOP:
        case RB_CORE_ZONE_DECK_BOTTOM: return P->deck.n;
        case RB_CORE_ZONE_DISCARD:
        case RB_CORE_ZONE_WAITROOM: return P->discard.n;
        case RB_CORE_ZONE_ENERGY:
        case RB_CORE_ZONE_ENERGY_ZONE: return P->energy.n;
        case RB_CORE_ZONE_LIVE_CARD_ZONE: return P->live.n;
        case RB_CORE_ZONE_SUCCESS_ZONE:
        case RB_CORE_ZONE_SUCCESS_LIVE_ZONE: return P->success.n;
        case RB_CORE_ZONE_RESOLUTION: return g->resolution.n;
        case RB_CORE_ZONE_REVEALED_CARDS: return g->n_revealed;
        case RB_CORE_ZONE_EMPTY_AREA: {
            int e=0; for(int i=0;i<RB_STAGE_SIZE;i++) if(P->stage[i]==RB_EMPTY_SLOT) e++;
            return e;
        }
        default: return 0;
    }
}
/* Mirror engine/src/ability/util.rs:zone_cards  Eresolve a named zone to its
   card-id list. The zone-name table is the same one Rust's `Zone::from_str`
   accepts (ability/enums.rs). Two documented extensions mirror special cases
   Rust applies at the CALL sites rather than inside zone_cards:
     • UnderMember is flattened over stage.under_cards (util::count_in_zone), and
     • RevealedCards / Resolution resolve to the GameState-level pools
       (card.rs:evaluate_location_condition reads game_state.revealed_cards
       directly before falling through to zone_cards).
   Empty stage slots (-1) are dropped here because EVERY Rust call site guards
   with `id != -1`. Returns the number of ids written to `out`. */
int zone_ids(const struct GameState *g, int pl, const char *loc, int *out, int max) {
    if (!loc || !out || max <= 0) return 0;
    const RbPlayer *P = &g->p[pl];
    int n = 0;
#define RB_ZPUSH(id) do { int _z=(id); if (n < max && _z != RB_EMPTY_SLOT) out[n++] = _z; } while (0)
    /* R2d-3: one typed ZoneId parse + switch (Rust core/types.rs:810). */
    switch (rb_core_zone_from_str(loc)) {
        case RB_CORE_ZONE_STAGE:
            for (int i=0;i<RB_STAGE_SIZE;i++) RB_ZPUSH(P->stage[i]);
            break;
        case RB_CORE_ZONE_HAND:
            for (int i=0;i<P->hand.n;i++) RB_ZPUSH(P->hand.cards[i]);
            break;
        case RB_CORE_ZONE_ENERGY_DECK:
            /* Rust Zone::from_str("energy_deck") is the ENERGY deck, a different
               bag from the main deck (Player.energy_deck). Folding it into
               P->deck made every "the card is in the energy deck" check read the
               wrong zone (measured: parity_jidou_watch2 A2's energy-return leg). */
            for (int i=0;i<P->energy_deck.n;i++) RB_ZPUSH(P->energy_deck.cards[i]);
            break;
        case RB_CORE_ZONE_DECK:
        case RB_CORE_ZONE_DECK_TOP:
        case RB_CORE_ZONE_DECK_BOTTOM:
            for (int i=0;i<P->deck.n;i++) RB_ZPUSH(P->deck.cards[i]);
            break;
        case RB_CORE_ZONE_DISCARD:
        case RB_CORE_ZONE_WAITROOM:
            for (int i=0;i<P->discard.n;i++) RB_ZPUSH(P->discard.cards[i]);
            break;
        case RB_CORE_ZONE_ENERGY:
        case RB_CORE_ZONE_ENERGY_ZONE:
            for (int i=0;i<P->energy.n;i++) RB_ZPUSH(P->energy.cards[i]);
            break;
        case RB_CORE_ZONE_LIVE_CARD_ZONE:
            for (int i=0;i<P->live.n;i++) RB_ZPUSH(P->live.cards[i]);
            break;
        case RB_CORE_ZONE_SUCCESS_ZONE:
        case RB_CORE_ZONE_SUCCESS_LIVE_ZONE:
            for (int i=0;i<P->success.n;i++) RB_ZPUSH(P->success.cards[i]);
            break;
        case RB_CORE_ZONE_UNDER_MEMBER:
            for (int s=0;s<RB_STAGE_SIZE;s++)
                for (int i=0;i<P->under_cards[s].n;i++) RB_ZPUSH(P->under_cards[s].cards[i]);
            break;
        case RB_CORE_ZONE_REVEALED_CARDS:
            for (int i=0;i<g->n_revealed;i++) RB_ZPUSH(g->revealed_cards[i]);
            break;
        case RB_CORE_ZONE_RESOLUTION:
            for (int i=0;i<g->resolution.n;i++) RB_ZPUSH(g->resolution.cards[i]);
            break;
        case RB_CORE_ZONE_RECENTLY_MOVED:
        case RB_CORE_ZONE_PRECEDING_MOVED:
        case RB_CORE_ZONE_THOSE_CARDS:
        case RB_CORE_ZONE_SELECTED_CARDS:
            for (int i=0;i<g->n_recently_moved;i++) RB_ZPUSH(g->recently_moved[i]);
            break;
        default: break;
    }
    /* Unknown / non-zone marker strings resolve to the empty slice, exactly as
       Rust's `None => &[]` / `_ => &[]` arms do. */
#undef RB_ZPUSH
    return n;
}
/* Zone ids scoped like Rust's revealed_cards_scoped: for location
   revealed_cards with target self/opponent, keep only entries whose
   RevealMeta owner is that seat (unrecorded owner fails closed). Other
   targets / locations keep the unscoped zone_ids list. */
int zone_ids_cond(const struct GameState *g, int pl, const Condition *cond,
                  const char *loc, int *out, int max) {
    if (!cond || !loc || rb_core_zone_from_str(loc) != RB_CORE_ZONE_REVEALED_CARDS)
        return zone_ids(g, pl, loc, out, max);
    const char *t = rb_cond_str(cond, RB_CF_TARGET);
    int tk = rb_target_player_from_str(t);
    int scoped = (tk == RB_TARGET_SELF || tk == RB_TARGET_OPPONENT);
    int n = 0;
    for (int i = 0; i < g->n_revealed && n < max; i++) {
        int cid = g->revealed_cards[i];
        if (cid == RB_EMPTY_SLOT) continue;
        if (scoped && rb_revealed_owner_at(g, i) != pl) continue;
        out[n++] = cid;
    }
    return n;
}
/* Mirror ability/enums.rs:Zone::from_str — the EXACT accepted spellings, and
   only the seven variants get_group_card_count (card.rs:4409-4432) matches on.
   The shared zone_ids() resolver deliberately accepts MORE spellings than
   Rust does ("live", "success", "main_deck", "center"/"left"/"right" as a
   whole zone), so routing a group count through it resolves zones Rust's
   `None` arm sends to 0. That gap is one of the three differences that made
   the earlier attempts at this count regress. Returns ZK_NONE for `None`. */
int zone_kind(const char *loc) {
    /* R2d-3: typed ZoneId parse; ZK_* keeps the seven-variant match of
       get_group_card_count (card.rs:4409-4432). */
    switch (rb_core_zone_from_str(loc)) {
        case RB_CORE_ZONE_STAGE: return ZK_STAGE;
        case RB_CORE_ZONE_HAND: return ZK_HAND;
        case RB_CORE_ZONE_DISCARD: return ZK_DISCARD;
        case RB_CORE_ZONE_WAITROOM: return ZK_WAITROOM;
        case RB_CORE_ZONE_LIVE_CARD_ZONE: return ZK_LIVE;
        case RB_CORE_ZONE_SUCCESS_LIVE_ZONE: return ZK_SUCCESS_LIVE;
        case RB_CORE_ZONE_ENERGY:
        case RB_CORE_ZONE_ENERGY_ZONE: return ZK_ENERGY;
        default: return ZK_NONE;
    }
}
int count_distinct_in_zone(const struct GameState *g, int pl, const char *loc) {
    if (!loc) return 0;
    int ids[RB_MAX_ZONE];
    int n = zone_ids(g, pl, loc, ids, RB_MAX_ZONE);
    /* distinct by card name string */
    int distinct=0;
    for(int i=0;i<n;i++){
        Card ci; if(!rb_decode_card_by_index((uint32_t)ids[i],&ci)) continue;
        int seen=0;
        for(int j=0;j<i;j++){
            Card cj; if(!rb_decode_card_by_index((uint32_t)ids[j],&cj)) continue;
            if(!strcmp(ci.name, cj.name)) seen=1;
            rb_free_card(&cj);
            if(seen) break;
        }
        if(!seen) distinct++;
        rb_free_card(&ci);
    }
    return distinct;
}
/* count_distinct_heart_types: 「ハートの種類がN種類以上」.
 * Rust card.rs:2020-2064 (count_distinct_heart_types), reached from
 * card.rs:2090 and :2440 when `unit == "types"` and the zone is the stage.
 * The count is DISTINCT COLOURS across the zone's cards, not cards and not
 * hearts: one member printing heart02/heart04/heart05 contributes 3, and
 * three copies of that same member still contribute 3. The previous port had
 * no `unit` arm at all, so 「3種類以上」 was evaluated as "3 CARDS", which
 * turned a single multi-colour member into a failing gate and three identical
 * members into a passing one. */
/* count_distinct_heart_types_req: the same count, restricted to the colours the
   condition NAMES and honouring heart_source == "blade".
   Rust card.rs:2040-2051 filters the printed map with
   required_colors.contains(c) and reads blade_heart instead of base_heart when
   heart_source is blade. Counting every printed colour instead let a member's
   heart00 raise a "N kinds" gate the text never asked about, and
   PL!N-bp5-001-AR's heart_source:"blade" was ignored outright. */
/* Rust predicates.rs:995-1011 card_holds_blade_heart_color grant arm:
   a member with NO printed blade heart counts as holding Orange while
   the owner's grant_blade_heart marker is live and its cost is <= 4.
   A card printing ANY blade heart never picks up the grant. */
int blade_grant_orange(const struct GameState *g, int pl, int cid, const Card *cc) {
    if (!g || pl < 0 || pl > 1) return 0;
    if (!g->mods.orange_blade_grant[pl]) return 0;
    if (cc->num_blade > 0) return 0;
    if (rb_card_is_live(cid) || rb_card_is_energy(cid)) return 0;
    return cc->cost <= 4;
}
int count_distinct_heart_types_req(const struct GameState *g, int pl, const char *loc,
                                          const Condition *c) {
    if (!loc) return 0;
    int req[RB_MAX_HEARTS];
    int nreq = cond_heart_colors(c, req, RB_MAX_HEARTS);
    const char *hs = rb_cond_str(c, RB_CF_HEART_SOURCE);
    int is_blade = (hs && !strcmp(hs, "blade"));
    /* card_count.rs:105-124: in the REVEALED zone a bare `unit: types` (no
       heart_colors of its own -- the elliptical tier clauses such as
       「6種類以上ある場合」) enumerates Heart01..Heart06 plus BAll as BLADE
       colours. The C counted every base colour instead, so a bare tier clause
       read 0 types on blade reveals and N cards on base ones. */
    if (rb_cond_zone_from_str(loc) == RB_CORE_ZONE_REVEALED_CARDS && nreq == 0) {
        for (int k = RB_HEART_RED; k <= RB_HEART_ALL; k++)
            if (nreq < RB_MAX_HEARTS) req[nreq++] = k;
        is_blade = 1;
    }
    int ids[RB_MAX_ZONE];
    int n = zone_ids(g, pl, loc, ids, RB_MAX_ZONE);
    int seen[RB_MAX_HEARTS];
    memset(seen, 0, sizeof seen);
    int distinct = 0;
    for (int i = 0; i < n; i++) {
        if (ids[i] < 0) continue;
        Card cc;
        if (!rb_decode_card_by_index((uint32_t)ids[i], &cc)) continue;
        int from = is_blade ? cc.num_base : 0;
        int to   = is_blade ? (cc.num_base + cc.num_blade) : cc.num_base;
        for (int k = from; k < to && k < cc.n_hearts; k++) {
            int col = (int)cc.heart_color[k];
            if (col < 0 || col >= RB_MAX_HEARTS) continue;
            if (nreq > 0) {
                int wanted = 0;
                for (int q = 0; q < nreq; q++) if (req[q] == col) { wanted = 1; break; }
                if (!wanted) continue;
            }
            if (!seen[col]) { seen[col] = 1; distinct++; }
        }
        if (is_blade && blade_grant_orange(g, pl, ids[i], &cc)) {
            int wanted = (nreq == 0);
            for (int q = 0; q < nreq; q++) if (req[q] == RB_HEART_ORANGE) { wanted = 1; break; }
            if (wanted && !seen[RB_HEART_ORANGE]) { seen[RB_HEART_ORANGE] = 1; distinct++; }
        }
        rb_free_card(&cc);
    }
    return distinct;
}
/* card_count.rs:139-169 -- in the REVEALED pool, a named heart colour with
   heart_source "blade" counts CARDS HOLDING that blade heart, not cards and not
   base hearts: the blade heart is a different pool from base_heart, so the
   ordinary filter would count printed BASE heart05 cards and pass on the wrong
   set, silently (PL!-bp8-022-L). Orange additionally has a GRANT path (Snow
   halation ab#0): a cost<=4 member with no blade heart of its own holds it
   while the owner's grant flag is live (predicates.rs:995-1011). The old C had
   no arm at all and fell through to the raw revealed-card count, which is only
   right when every revealed card happens to hold the wanted heart. */
int count_revealed_blade_holders(const struct GameState *g, int pl,
                                        const Condition *c) {
    int wanted[RB_MAX_HEARTS];
    int nw = cond_heart_colors(c, wanted, RB_MAX_HEARTS);
    if (nw <= 0) return 0;
    const char *ctype = rb_cond_str(c, RB_CF_CARD_TYPE);
    const char *group = cond_first_group_name(c);
    const CondValue *chv = rb_cond_val(c, RB_CF_CHARACTERS);
    const char *names[16];
    int n_names = 0;
    if (chv && chv->tag == RB_TAG_ARRAY)
        for (uint32_t k = 0; k < chv->arr_n && n_names < 16; k++)
            if (chv->arr[k].tag == RB_TAG_STR && chv->arr[k].s)
                names[n_names++] = chv->arr[k].s;
    int count = 0;
    for (int i = 0; i < g->n_revealed; i++) {
        int cid = g->revealed_cards[i];
        if (cid < 0) continue;
        if (ctype && !card_matches_card_type_filter(cid, ctype)) continue;
        if (group && !rb_card_matches_group_str(cid, group)) continue;
        if (n_names > 0 && !rb_card_matches_characters(cid, names, n_names)) continue;
        Card cc;
        memset(&cc, 0, sizeof cc);
        if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
        int holds = 0;
        int from = cc.num_base;
        int to = cc.num_base + cc.num_blade;
        if (to > cc.n_hearts) to = cc.n_hearts;
        for (int h = from; h < to && !holds; h++)
            for (int q = 0; q < nw; q++)
                if ((int)cc.heart_color[h] == wanted[q]) { holds = 1; break; }
        if (!holds && blade_grant_orange(g, pl, cid, &cc))
            for (int q = 0; q < nw; q++)
                if (wanted[q] == RB_HEART_ORANGE) { holds = 1; break; }
        rb_free_card(&cc);
        if (holds) count++;
    }
    return count;
}
/* Forward: the per-slot orientation predicate is defined with the state
   condition far below, but the location count needs it too. */
int orientation_matches_state(const struct GameState *g, int pl, int slot, const char *state);
/* Card-level orientation test: stage cards go through the slot (so the C-only
   `stage_wait` fallback still applies); any other zone reads the orientation
   modifier directly, which is exactly Rust's orientation_matches_state on
   `mods.get_orientation_modifier(id)` (util.rs, called from
   card_count.rs:309-314 for the revealed pool and :374-385 for the stage). */
static int orientation_matches_state_card(const struct GameState *g, int pl, int cid, const char *state) {
    if (!state) return 1;
    for (int i = 0; i < RB_STAGE_SIZE; i++)
        if (g->p[pl].stage[i] == cid) return orientation_matches_state(g, pl, i, state);
    return rb_orientation_matches_state(rb_mods_get_orientation((RbMods*)&g->mods, cid), state);
}
int zone_count_filtered_ex(const struct GameState *g, int pl, const char *loc, const char *card_type, const char *group, int exclude_cid, int has_cost_limit, int cost_limit, const char *cost_op, const char *state, const Condition *cond){
    int cond_has_chars = 0;
    int cond_has_names = 0;
    if (cond) {
        const CondValue *chv = rb_cond_val(cond, RB_CF_CARD_NAMES);
        cond_has_names = chv && chv->tag == RB_TAG_ARRAY && chv->arr_n > 0;
        chv = rb_cond_val(cond, RB_CF_CHARACTERS);
        cond_has_chars = chv && chv->tag == RB_TAG_ARRAY && chv->arr_n > 0;
    }
    if(!card_type && !group && exclude_cid < 0 && !has_cost_limit && !state && !cond_has_chars && !cond_has_names) {
        if (cond && rb_core_zone_from_str(loc) == RB_CORE_ZONE_REVEALED_CARDS) {
            const char *zt = rb_cond_str(cond, RB_CF_TARGET);
            int ztk = rb_target_player_from_str(zt);
            if (!zt || ztk == RB_TARGET_SELF || ztk == RB_TARGET_OPPONENT) {
                int ids0[RB_MAX_ZONE];
                return zone_ids_cond(g, pl, cond, loc, ids0, RB_MAX_ZONE);
            }
        }
        return count_in_zone(g,pl,loc);
    }
    /* filter: live_card vs member_card vs energy_card (+ optional group_names,
       + CardFilter.exclude_self). Mirror card.rs:evaluate_location_condition's
       `count_side` closure  Eit filters util::zone_cards(player, location) for
       EVERY zone, so the zone list comes from the shared zone_ids() resolver
       (no per-zone opt-out). */
    int ids[RB_MAX_ZONE];
    int n = zone_ids_cond(g, pl, cond, loc, ids, RB_MAX_ZONE);
    int filtered=0;
    for(int i=0;i<n;i++){
        if(exclude_cid >= 0 && ids[i] == exclude_cid) continue;
        /* Use the faithful type_flags encoding (rb_card_is_live/rb_card_is_energy),
            NOT the broken n_hearts==0&&cost==0&&blade==0 heuristic  Ereal live/energy
            cards DO have hearts/cost, so that heuristic mis-classified everything
            (mirrors the fix in rb_card_is_live/rb_card_is_energy elsewhere). */
        int is_live = rb_card_is_live(ids[i]);
        int is_energy = rb_card_is_energy(ids[i]);
        int is_member = !is_live && !is_energy;
        int match=0;
        if(card_type){
            if(rb_effect_card_type_is(card_type, RB_ECT_LIVE_CARD) && is_live) match=1;
            else if(rb_effect_card_type_is(card_type, RB_ECT_MEMBER_CARD) && is_member) match=1;
            else if(rb_effect_card_type_is(card_type, RB_ECT_ENERGY_CARD) && is_energy) match=1;
            else if(!strcmp(card_type,"card")) match=1;
        } else match=1; /* group / exclude_self filter only */
        if(match && group && !rb_card_matches_group_str(ids[i], group)) match=0;
        /* card_count.rs:374-385 (stage pool) and :309-314 (revealed pool):
           `orientation_matches_state(mods.get_orientation_modifier(id), state)`
           is part of the counted pool's filter. Without it a condition such as
           相手のステージのウェイト状態のメンバーが2人以上 counted every opponent
           member regardless of orientation. */
        if(match && state && !orientation_matches_state_card(g, pl, ids[i], state)) match=0;
        /* card_count.rs:58-71 resolve_zone_card_count hands cost_limit /
           cost_limit_operator to matching_card_ids, so every counted card is
           cost-filtered (util.rs:1095-1116, cost.or(score)). */
        if(match && has_cost_limit && !rb_card_matches_cost_limit(ids[i], cost_limit, cost_op)) match=0;
        /* location.rs:1128-1135 count_side applies the per-card original-value
           filters (check_original_blade_filter + check_original_heart_filter)
           after CardFilter::matches_with_mods. They were absent here, so
           「元々持つハートの数より多いハートを持つメンバー」 counted every
           member of the group instead of only boosted ones
           (comparison.rs:1012-1100 is the pair's body). */
        /* QA from the same pair's docs: Q195 (a set original blade keeps
           later +blade effects on top), Q116 (ブレード合計 uses modified
           values), Q172 (heart totals include ability-granted hearts, not
           yell blade hearts), Q149 (ハートの総数 = basic hearts, colour
           ignored). */
        if(match && cond &&
           (!cond_check_original_blade_filter(g, cond, ids[i]) ||
            !cond_check_original_heart_filter(g, cond, ids[i]))) match=0;
        /* location.rs:1128-1135 count_side: CardFilter::matches_with_mods
           carries the condition's `characters` list, so a named character is a
           per-card filter on the counted pool. Without it a result condition
           like 「これにより『百生吟子』を手札に加えた場合」 matched any card.
           The list arrives comma-joined (see rb_card_matches_characters). */
        if(match && cond){
            const CondValue *chv = rb_cond_val(cond, RB_CF_CHARACTERS);
            if(chv && chv->tag == RB_TAG_ARRAY && chv->arr_n > 0){
                const char *names[16]; int nn = 0;
                for(uint32_t k = 0; k < chv->arr_n && nn < 16; k++)
                    if(chv->arr[k].tag == RB_TAG_STR && chv->arr[k].s)
                        names[nn++] = chv->arr[k].s;
                if(!rb_card_matches_characters(ids[i], names, nn)) match=0;
            }
            /* location.rs CardFilter.name_fragments (util/filter.rs:518-520,
               built from card_names at :673 and matched by :853-862 --
               every fragment must be a substring of the card's name).
               Without it a 「カード名に「X」を含む」 clause counted ANY card
               of the named type: Dream Believers（105期Ver.） scored +1 off a
               waitroom live whose name lacks the substring
               (int_extra/char_extra §E dream_believers_wrong_name). */
            const CondValue *cnv = rb_cond_val(cond, RB_CF_CARD_NAMES);
            if(match && cnv && cnv->tag == RB_TAG_ARRAY && cnv->arr_n > 0){
                const char *frags[16]; int nf = 0;
                for(uint32_t k = 0; k < cnv->arr_n && nf < 16; k++)
                    if(cnv->arr[k].tag == RB_TAG_STR && cnv->arr[k].s)
                        frags[nf++] = cnv->arr[k].s;
                if(!rb_card_matches_name_fragments(ids[i], frags, nf)) match=0;
            }
        }
        /* card_count.rs:41-52 — membership is the base filter's, the weight
           only changes the total (count_as_multiple, PL!-pb2-041-L). */
        if(match) filtered += (int)rb_mods_count_as_multiple_weight(g, ids[i], -1);
    }
    return filtered;
}
/* Forward */
int eval_condition_inner_host(const RbCondCtx *ctx, const Condition *c);
/* Defined below (condition.c:~1000) but read by eval_location's
 * `activated_this_turn` arm, which Rust places before every other location
 * predicate (ability/condition/card.rs:2482). */
int cond_truthy_field(const Condition *c, const char *key);
int rb_check_phase_gate(const struct GameState *g, int actor, const Condition *c, int skip_gate);
/* ConditionContext::skip_phase_gate (engine/src/ability/condition/mod.rs:75,
   consulted at :236-239). It is a CONTEXT flag, so it applies to every nested
   evaluate_condition of one evaluation -- a depth counter reproduces that. The
   only producers are the constant-ability paths (modifiers.rs:704, :1632,
   :2645 and ability/util/cost.rs:161), which register regardless of the current
   phase: "the phase gate only matters at trigger evaluation time". */
static int rb_cond_skip_phase_gate_depth = 0;
/* card.rs:409 check_aggregate_total. Declared here because the aggregate
   short-circuit runs at FOUR Rust call sites (condition.rs:518,
   card.rs:804, card.rs:1565, card.rs:2494, state.rs:238) and the definition
   sits below them in this file. */
int rb_check_aggregate_total(const struct GameState *g, int actor, const Condition *c);
/* Same evaluator with an explicit zone, for state.rs:236's
   `location.unwrap_or("live_card_zone")` default. */
int check_aggregate_total_at(const RbCondCtx *ctx, const Condition *c,
                                    const char *loc_override);
/* comparison.rs:409 evaluate_all_cost_comparison_condition. */
int eval_all_cost_comparison(const RbCondCtx *ctx, const Condition *c);
/* util.rs:2210 compare_counts. Declared up here because eval_score
   (state.rs:1150) needs it too and the definition sits far below. */
int compare_counts_op(const char *op, int actual, int expected);
int stage_index_of_position(const char *pos);

/* Mirror engine/src/ability/condition/card.rs:resolve_target_for_scope  E   target=="self" with scope=="both" widens the scope to both players. */
static const char *resolve_target_for_scope(const Condition *c) {
    const char *target = rb_cond_str(c, RB_CF_TARGET);
    if (!target) target = "self";
    const char *scope = rb_cond_str(c, RB_CF_SCOPE);
    if (rb_target_player_from_str(target) == RB_TARGET_SELF &&
        rb_target_player_from_str(scope) == RB_TARGET_BOTH) return "both";
    return target;
}

/* Mirror engine/src/ability/condition/card.rs:evaluate_check_self_condition.
   `check_self` conditions (parser emits them for 「このカードが控え室にある、E   style gates) test whether the ACTIVATING card itself sits in the location
   instead of counting matching cards there.
   Returns -1 (Rust `None`) when the condition is not a check_self condition or
   lacks a resolvable location, so callers fall through to normal evaluation.
   Negation is NOT applied here  Ecallers own negation semantics. */
int eval_check_self(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int host_cid = ctx->host_cid;
    int cs = 0;
    if (!rb_cond_bool(c, RB_CF_CHECK_SELF, &cs) || !cs) return -1;
    if (host_cid < 0) return -1;                 /* Rust: `self.activating_card_id?` */
    const char *loc = rb_cond_str(c, RB_CF_LOCATION);
    if (!loc || !*loc) return -1;
    int ids[RB_MAX_ZONE];
    int present = 0;
    const char *scope = resolve_target_for_scope(c);
    if (rb_target_player_from_str(scope) == RB_TARGET_BOTH) {
        for (int p = 0; p < 2 && !present; p++) {
            int n = zone_ids(g, p, loc, ids, RB_MAX_ZONE);
            for (int i = 0; i < n; i++) if (ids[i] == host_cid) { present = 1; break; }
        }
    } else {
        int pl = (rb_target_player_from_str(scope) == RB_TARGET_OPPONENT) ? (actor ^ 1) : actor;
        int n = zone_ids(g, pl, loc, ids, RB_MAX_ZONE);
        for (int i = 0; i < n; i++) if (ids[i] == host_cid) { present = 1; break; }
    }
    int thr = 1; rb_cond_int(c, RB_CF_COUNT, &thr);
    return eval_operator(present ? 1 : 0, rb_cond_str(c, RB_CF_OPERATOR), thr);
}

/* ── compound (variant 0) / or ──
   condition/compound.rs:65 `evaluate_compound_condition`.

   compound.rs:90's SECOND trace line — "→ <passed>/<n> passed = PASS|FAIL" — is
   NOT reproduced here, and the reason is a real divergence rather than an
   oversight. Rust reaches that line with `passed_count` from
   `evaluate_condition_list` (compound.rs:74-88), which evaluates EVERY
   sub-condition and only then reduces to all_pass/any_pass. The C loop
   short-circuits on the first decisive child, so when a compound fails on its
   second child there is no count in hand, and inventing one would mean
   evaluating children Rust never evaluates — a diagnostic at a place Rust does
   not have one. Closing the gap means porting `evaluate_condition_list`, which
   is a behaviour change to condition evaluation rather than an
   observation-layer change, and measuring it as one. */
/* compound.rs:114-163 distinct_character_compound. 「「星空 凛」と「小泉花陽」
   がいる場合」 names TWO members, so a compound AND of character-scoped
   location conditions must find a DIFFERENT card for each child: Q314 rules
   that a DUO card printing both names is treated as EITHER one, never both.
   Returns -1 when the shape does not qualify (Rust's `None`: every child must
   be a LocationCondition carrying `characters` and a `location`), else 0/1.
   The per-child candidate filter mirrors location_character_matches: the
   child's own zone, card_type, group_names and characters. */
static int dc_assign(const int match[8][RB_MAX_ZONE], const int nm[8],
                     int nchild, int child, int *used, int nused)
{
    if (child == nchild) return 1;
    for (int k = 0; k < nm[child]; k++) {
        int id = match[child][k];
        int dup = 0;
        for (int u = 0; u < nused; u++) if (used[u] == id) { dup = 1; break; }
        if (dup) continue;
        used[nused] = id;
        if (dc_assign(match, nm, nchild, child + 1, used, nused + 1)) return 1;
    }
    return 0;
}

/* Rule 2.3.2.1: an "&" member card carries each of the separated member
   names -- the per-child assignment below has to account for that. */
static int distinct_character_compound(const RbCondCtx *ctx, const Condition *c)
{
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    const CondValue *v = rb_cond_val(c, RB_CF_CONDITIONS);
    if (!v || v->tag != RB_TAG_ARRAY || v->arr_n == 0 || v->arr_n > 8) return -1;
    int nchild = (int)v->arr_n;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_2D(int, match, 8, RB_MAX_ZONE);
    if (!match) return -1;
#else
    int match[8][RB_MAX_ZONE];
#endif
    int nm[8];
    for (int i = 0; i < nchild; i++) {
        const Condition *ch = v->arr[i].cond;
        if (!ch || ch->variant != RB_COND_LOCATION) return -1;
        const CondValue *chars = rb_cond_val(ch, RB_CF_CHARACTERS);
        const char *loc = rb_cond_str(ch, RB_CF_LOCATION);
        if (!chars || chars->tag != RB_TAG_ARRAY || chars->arr_n == 0 || !loc)
            return -1;
        const char *names[16]; int nn = 0;
        for (uint32_t k = 0; k < chars->arr_n && nn < 16; k++)
            if (chars->arr[k].tag == RB_TAG_STR && chars->arr[k].s)
                names[nn++] = chars->arr[k].s;
        int pl = target_player_idx(actor, ch);
        int ids[RB_MAX_ZONE];
        int n = zone_ids(g, pl, loc, ids, RB_MAX_ZONE);
        const char *ct = rb_cond_str(ch, RB_CF_CARD_TYPE);
        const CondValue *gv = rb_cond_val(ch, RB_CF_GROUP_NAMES);
        const char *grp = NULL;
        if (gv && gv->tag == RB_TAG_ARRAY && gv->arr_n > 0 &&
            gv->arr[0].tag == RB_TAG_STR)
            grp = gv->arr[0].s;
        nm[i] = 0;
        for (int k = 0; k < n && nm[i] < RB_MAX_ZONE; k++) {
            if (ct && *ct && !card_matches_card_type_filter(ids[k], ct)) continue;
            if (grp && *grp && !rb_card_matches_group_str(ids[k], grp)) continue;
            if (!rb_card_matches_characters(ids[k], names, nn)) continue;
            match[i][nm[i]++] = ids[k];
        }
    }
    int used[8]; int nused = 0;
    return dc_assign(match, nm, nchild, 0, used, nused);
}

static int eval_compound(const RbCondCtx *ctx, const Condition *c) {
    const char *op = rb_cond_str(c, RB_CF_OPERATOR);
    const CondValue *v = rb_cond_val(c, RB_CF_CONDITIONS);
    if (!v || v->tag != RB_TAG_ARRAY || !v->arr) return 1;
    int is_or = op && !strcmp(op, "or");

    if (!is_or) {
        int dc = distinct_character_compound(ctx, c);
        if (dc >= 0) {
            if (rb_debug_enabled("RB_MOVE_DEBUG"))
                RB_DEBUG_LOG( "[COMPOUND_DISTINCT] nchild=%u verdict=%d\n",
                        (unsigned)v->arr_n, dc);
            return dc;
        }
    }

    /* condition/compound.rs:68 — the PRE-evaluation COMPOUND line, emitted at
       the same point in the same shape: "<n> sub-conditions, operator=<op>",
       with Rust's `get_operator().unwrap_or("and")` default spelled out. */
    RbAbDebug dbg;
    rb_abdebug_init(&dbg);
    {
        const char *op_s = op ? op : "and";
        char msg[128];
        snprintf(msg, sizeof(msg), "%u sub-conditions, operator=%s",
                 (unsigned)v->arr_n, op_s);
        rb_abdebug_p(&dbg, "COMPOUND", msg);
    }

    for (uint32_t i=0;i<v->arr_n;i++) {
        const CondValue *cv = &v->arr[i];
        if (rb_debug_enabled("RB_MOVE_DEBUG")) {
            const Condition *dbg_c = (cv->tag == RB_TAG_OBJVAR || cv->tag == RB_TAG_OBJECT) ? cv->cond : NULL;
            RB_DEBUG_LOG( "[COMPOUND_CHILD] i=%u tag=%u cond=%p", i,
                    (unsigned)cv->tag, (void *)dbg_c);
            if (dbg_c)
                for (uint32_t f = 0; f < dbg_c->n_fields; f++)
                    RB_DEBUG_LOG( " %s", dbg_c->fields[f].key);
            RB_DEBUG_LOG( "\n");
        }
        if (cv->tag != RB_TAG_OBJVAR || !cv->cond) continue;
        /* Rust keeps the same ConditionEvaluator (same activating_card_id) for
           every nested condition  forward the host so check_self / not_moved /
           exclude_self keep working inside compounds. */
        int r = eval_condition_inner_host(ctx, cv->cond);
        if (is_or && r) return 1;
        if (!is_or && !r) return 0;
    }
    return is_or ? 0 : 1;
}

/* ── location / card_count (variant 1) ── */
/* card_count.rs:626-631 + :1483-1491 / :1524-1541 -- a card_count_condition
   carrying resource_type hand_count or energy is computed by
   get_count_for_condition, and for target/scope "both" the count is the SUM
   over both seats (PL!S-pb2-040-L 「自分と相手の手札の枚数の合計」 /
   「自分と相手のエネルギーの合計」). The C reached eval_location with the
   LOCATION variant and had no resource arm at all, so the clause counted a
   nameless zone (0) and the card could never satisfy either gate. Only the
   both shape is claimed; single-seat resource counts keep their old path. */
int resource_both_hand_or_energy(const struct GameState *g,
                                        const Condition *c) {
    (void)g;
    const char *rt = rb_cond_str(c, RB_CF_RESOURCE_TYPE);
    if (!rt || (strcmp(rt, "hand_count") && strcmp(rt, "energy"))) return 0;
    const char *tgt = rb_cond_str(c, RB_CF_TARGET);
    const char *scope = rb_cond_str(c, RB_CF_SCOPE);
    return rb_target_player_from_str(tgt) == RB_TARGET_BOTH ||
           rb_target_player_from_str(scope) == RB_TARGET_BOTH;
}
/* comparison.rs:719-749 get_card_total_hearts: the printed BASE heart total
   plus this card's heart modifiers. A base entry of Heart00 or All is the
   wildcard "HeartTotal::All" (-2 here); an undecodable card is None (-1). */
/* Rule 2.9: hearts are card information; a card's heart total is its printed
   icons (2.9.3) with continuous modifiers applied (9.9.1.5.1). */
static int cond_heart_total(const struct GameState *g, int cid) {
    Card cc;
    if (cid < 0 || !rb_decode_card_by_index((uint32_t)cid, &cc)) return -1;
    int all = 0, base_sum = 0;
    for (int h = 0; h < cc.num_base && h < cc.n_hearts; h++) {
        /* comparison.rs:729-731 checks Heart00 OR All (raw 10). RB_HEART_ALL
           is the C's BAll(7), whose index is the COLOURLESS bucket -- a
           different heart -- so testing it here made every b_all base heart
           read as the wildcard total. */
        if ((int)cc.heart_color[h] == RB_HEART_ANY ||
            (int)cc.heart_color[h] == RB_HEART_PINK) all = 1;
        base_sum += cc.heart_count[h];
    }
    rb_free_card(&cc);
    if (all) return -2;
    int mod = 0;
    for (int col = 0; col < 8; col++) {
        const RbModifierEntry *e = rb_modmap_get(&g->mods.heart, rb_modkey2(cid, col));
        if (e) mod += rb_modifier_total_entry(e);
    }
    return (int)rb_effective_stat((uint8_t)base_sum, (int16_t)mod);
}

/* comparison.rs:840-886 evaluate_heart_greater_than_all -- the `all=true`
   heart superlative: the ACTIVATING card must have strictly more hearts than
   every other eligible stage member on the resolved side(s). `is_both` is
   resolve_target_for_scope's both (target "both", or target self + scope
   both; card.rs:82-89). Empty comparison set is vacuously true (:867-869). */
int eval_heart_greater_than_all(const RbCondCtx *ctx,
                                       const Condition *c, int is_both) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int act = g->activating_card;
    if (act < 0) return 0;                       /* :842-845 */
    int mine = cond_heart_total(g, act);
    if (mine == -1) return 0;                    /* :847-850 */
    int excl = 0; rb_cond_bool(c, RB_CF_EXCLUDE_SELF, &excl);
    int exclude_id = excl ? act : -1;            /* :852-860 */
    const char *ct = rb_cond_str(c, RB_CF_CARD_TYPE);
    int self_seat = target_player_idx(actor, c);
    for (int side = 0; side < 2; side++) {
        if (side == 1 && !is_both) break;
        int seat = side == 0 ? self_seat : (1 - self_seat);
        for (int q = 0; q < RB_STAGE_SIZE; q++) {
            int cid = g->p[seat].stage[q];
            if (cid == RB_EMPTY_SLOT || cid == exclude_id) continue;
            if (ct && !card_matches_card_type_filter(cid, ct)) continue;
            int theirs = cond_heart_total(g, cid);
            int wins;
            if (mine == -2 && theirs == -2) wins = 0;
            else if (mine == -2)            wins = 1;
            else if (theirs == -2)          wins = 0;
            else                           wins = mine > theirs;
            if (!wins) return 0;                /* :871-883 */
        }
    }
    return 1;
}

/* comparison.rs:803-838 most_hearts_recipients -- SELECTOR form of
   evaluate_heart_greater_than_all: stage members on BOTH sides that have
   strictly more hearts than every other member. A tie for the maximum yields
   nobody. Uses cond_heart_total above so the selector and the conditional form
   cannot drift (the -2 wildcard is HeartTotal::All, -1 is None). */
int rb_condition_most_hearts(const struct GameState *g, int *out, int max)
{
    if (!g || !out || max <= 0) return 0;
    int cand[RB_STAGE_SIZE * 2];
    int n = 0;
    for (int pl = 0; pl < 2; pl++) {
        for (int q = 0; q < RB_STAGE_SIZE; q++) {
            int cid = g->p[pl].stage[q];
            if (cid == RB_EMPTY_SLOT || cid < 0) continue;
            /* is_member(): a stage slot can only hold members, but the check is
               Rust's own filter (comparison.rs:812-818) and costs nothing. */
            if (rb_card_is_live(cid) || rb_card_is_energy(cid)) continue;
            cand[n++] = cid;
        }
    }
    int nout = 0;
    for (int i = 0; i < n; i++) {
        int mine = cond_heart_total(g, cand[i]);
        if (mine == -1) continue;                       /* HeartTotal::None */
        int beats_all = 1;
        for (int j = 0; j < n && beats_all; j++) {
            if (j == i) continue;
            int theirs = cond_heart_total(g, cand[j]);
            int wins;
            if (mine == -2 && theirs == -2) wins = 0;
            else if (mine == -2)            wins = 1;
            else if (theirs == -2)          wins = 0;
            else                           wins = mine > theirs;
            if (!wins) beats_all = 0;
        }
        if (beats_all && nout < max) out[nout++] = cand[i];
    }
    return nout;
}


/* ══ D4: the branches evaluate_comparison_condition returns EARLY on, in Rust's
 * order (comparison.rs:41-95). Each was absent, so every one of these clauses
 * fell through to the numeric path at comparison.rs:97 and was answered by
 * `compare_counts` on a count that means something else. Corpus reach is on
 * each comment; all counts are nodes over 2116 card-ability pairs.
 * ═══════════════════════════════════════════════════════════════════════════ */

int cond_group_names_match(int card_id, const CondValue *gn) {
    if (!gn || card_id < 0) return 0;
    for (uint32_t i = 0; i < gn->arr_n; i++) {
        const char *t = (gn->arr[i].tag == RB_TAG_STR) ? gn->arr[i].s : NULL;
        if (t && rb_card_matches_group_str(card_id, t)) return 1;
    }
    return 0;
}

int eval_condition_inner_host(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int host_cid = ctx->host_cid;
    if (!c) return 1;
    int negation=0; rb_cond_bool(c, RB_CF_NEGATION, &negation);
    /* condition.rs:640-656 — the ONE `is_plain_location` bind the whole
       post-dispatch negation guard is built on: a `location_condition` that
       names NO count. Rust reuses it for two of its four exemptions, and the C
       had neither. */
    int is_plain_location = (c->variant == RB_COND_LOCATION) && (rb_cond_val(c, RB_CF_COUNT) == NULL);
    if (c->variant != RB_COND_COMPOUND &&
        !rb_check_phase_gate(g, actor, c, ctx->skip_phase_gate))
        return negation ? 1 : 0;
    /* engine/src/ability/condition/mod.rs:590-627 -- activation_position gates
       the ACTIVATING card's own stage slot BEFORE the type dispatch, so it
       applies to every condition type (a card whose position icon rides on a
       group_condition used to be ungated). The player is resolved as "self"
       because the activating card is on the activating player's stage by
       definition; the value may be a comma list. PL!S-cl1-004-CL is the shape:
       its [センター] rides inside a card_count_condition. */
    {
        const char *act_pos = rb_cond_str(c, RB_CF_ACTIVATION_POSITION);
        if (act_pos && host_cid >= 0) {
            int area = -1;
            for (int seat = 0; seat < 2 && area < 0; seat++)
                for (int s = 0; s < RB_STAGE_SIZE; s++)
                    if (g->p[seat].stage[s] == host_cid) { area = s; break; }
            int passes = 0;
            if (area >= 0) {
                char buf[128];
                snprintf(buf, sizeof buf, "%s", act_pos);
                for (char *tok = strtok(buf, ","); tok; tok = strtok(NULL, ",")) {
                    int want = stage_index_of_position(tok);
                    if (want >= 0 && want == area) { passes = 1; break; }
                }
            }
            if (!passes) return negation ? 1 : 0;
        }
    }
    /* Mirrors the [cond] log::debug! in condition/card.rs  Egated on the shared
       ability-debug switch so a full suite run is not flooded. */
    if (rb_ability_debug_enabled()) {
        const char *dp=rb_cond_str(c, RB_CF_POSITION), *dl=rb_cond_str(c, RB_CF_LOCATION), *dc=rb_cond_str(c, RB_CF_COMPARISON_TYPE),
            *dt=rb_cond_str(c, RB_CF_TARGET), *dcs=rb_cond_str(c, RB_CF_CHECK_SELF), *dct=rb_cond_str(c, RB_CF_COMPARISON_TARGET);
        if(dp&&!strcmp(dp,"center")) RB_DEBUG_LOG("[cond] v=%d pos=center loc=%s cmptype=%s target=%s ctgt=%s checkself=%s\n",
            c->variant, dl?dl:"-", dc?dc:"-", dt?dt:"-", dct?dct:"-", dcs?dcs:"-");
    }
    int r=1;
    /* condition.rs:510-521 — the aggregate-total SHORT-CIRCUIT, which runs
       BEFORE the variant match for every non-Temporal condition carrying
       aggregate=="total" plus a non-empty heart_colors list and a NON-stage
       location. Without it a `comparison_condition` / `score_threshold` /
       `location_condition` in that shape reached its own evaluator, which
       never looks at heart_colors, and silently counted CARDS instead of
       summing hearts. 74 corpus conditions carry aggregate:"total". */
    if (c->variant != RB_COND_TEMPORAL && c->variant != RB_COND_COMPOUND) {
        const char *agg = rb_cond_str(c, RB_CF_AGGREGATE);
        const char *loc0 = rb_cond_str(c, RB_CF_LOCATION);
        if (agg && !strcmp(agg, "total") &&
            rb_cond_val(c, RB_CF_HEART_COLORS) != NULL &&
            rb_cond_zone_from_str(loc0) != RB_CORE_ZONE_STAGE) {
            int agg_res = rb_check_aggregate_total(g, actor, c);
            if (agg_res >= 0) return negation ? !agg_res : agg_res;
        }
    }
    if (rb_debug_enabled("RB_MOVE_DEBUG"))
        RB_DEBUG_LOG( "[COND_DISPATCH] host=%d variant=%d\n", host_cid, c->variant);
    /* condition/mod.rs:497-515 -- changed_hearts_from_recolour pre-dispatch:
       the recolour action's resolution-time snapshot, compared with count/op. */
    {
        int chr = 0;
        if (rb_cond_bool(c, RB_CF_CHANGED_HEARTS_FROM_RECOLOUR, &chr) && chr) {
            int changed = (int)g->mods.last_recolour_changed_count;
            int need = 1; rb_cond_int(c, RB_CF_COUNT, &need);
            const char *op = rb_cond_str(c, RB_CF_OPERATOR);
            int verdict;
            if (op && !strcmp(op, ">"))       verdict = changed > need;
            else if (op && !strcmp(op, "="))  verdict = changed == need;
            else if (op && !strcmp(op, "<"))  verdict = changed < need;
            else if (op && !strcmp(op, "<=")) verdict = changed <= need;
            else                             verdict = changed >= need;
            if (negation) verdict = !verdict;
            return verdict;
        }
    }
    /* condition/mod.rs:522-540 — all_moved_heart_colors_included pre-dispatch:
       every printed base-heart colour of the moved member(s) must be covered by
       the target player's stage members (util/per_unit.rs::
       moved_member_included_colours returns (all, included); this condition
       gates on `all`, not on a partial overlap). */
    {
        int amh = 0;
        if (rb_cond_bool(c, RB_CF_ALL_MOVED_HEART_COLORS_INCLUDED, &amh) && amh) {
            int moved[RB_MAX_ZONE];
            int nm = rb_cond_moved_batch(ctx, moved, RB_MAX_ZONE);
            uint32_t moved_mask = 0, stage_mask = 0;
            for (int i = 0; i < nm; i++) {
                int cid = moved[i];
                if (!rb_card_is_member(cid)) continue;
                moved_mask |= cond_card_base_colour_mask(cid);
            }
            int all = 0;
            if (moved_mask) {
                const char *tgt = rb_cond_str(c, RB_CF_TARGET);
                int pl = rb_resolve_target_player(g, tgt ? tgt : "self");
                if (pl >= 0) {
                    const RbPlayer *P = &g->p[pl];
                    for (int i = 0; i < RB_STAGE_SIZE; i++) {
                        int cid = P->stage[i];
                        if (cid == RB_EMPTY_SLOT || !rb_card_is_member(cid)) continue;
                        stage_mask |= cond_card_base_colour_mask(cid);
                    }
                    all = ((moved_mask & ~stage_mask) == 0) ? 1 : 0;
                }
            }
            RB_DEBUG_LOG("[HEART_INCLUSION] n_moved=%d moved_mask=%x stage_mask=%x all=%d\n",
                         nm, (unsigned)moved_mask, (unsigned)stage_mask, all);
            if (negation) all = !all;
            return all;
        }
    }
    switch ((RbConditionVariant)c->variant) {
        case RB_COND_COMPOUND:            r = eval_compound(ctx, c); break;
        case RB_COND_LOCATION:            r = eval_location(ctx, c); break;
        case RB_COND_COMPARISON:          r = eval_comparison_inner(ctx, c); break;
        case RB_COND_MOVEMENT:            r = eval_movement(ctx, c); break;
        case RB_COND_GROUP:               r = eval_group(ctx, c); break;
        case RB_COND_APPEARANCE:          r = eval_appearance(ctx, c); break;
        case RB_COND_TEMPORAL:            r = eval_temporal(ctx, c); break;
        case RB_COND_STATE:               r = eval_state(ctx, c); break;
        case RB_COND_RESOURCE:            r = eval_resource_count(ctx, c); break;
        case RB_COND_ABILITY_FILTER:      r = eval_ability_filter(ctx, c); break;
        case RB_COND_SCORE_THRESHOLD:     r = eval_score(ctx, c); break;
        case RB_COND_CHOICE:              r = eval_choice(ctx, c); break;
        case RB_COND_COMPLEX:             r = eval_complex(ctx, c); break;
        case RB_COND_POSITION:            r = eval_position(ctx, c); break;
        case RB_COND_OPPONENT_CHOICE:
            r = eval_opponent_choice(ctx, c);
            break;
        /* Rule 8.4.4: a player with cards in its live card zone causes the
           "live succeeded" event; live_success[] is the per-seat record. */
        case RB_COND_OPPONENT_LIVE_SUCCESS: {
            int owner = host_cid >= 0 ? rb_owner_of_card(g, host_cid) : -1;
            if (owner < 0) owner = actor;
            int opponent = owner ^ 1;
            r = g->live_success[opponent] ? 1 : 0;
            int no_excess = 0;
            rb_cond_bool(c, RB_CF_NO_EXCESS_HEART, &no_excess);
            if (r) {
                if (no_excess)
                    r = opponent == 0 ? g->p1_live_success_no_excess
                                      : g->p2_live_success_no_excess;
            }
            RB_DEBUG_LOG( "[OPP_LIVE_SUCCESS_EVAL] host=%d owner=%d actor=%d opponent=%d won=%d no_excess_requested=%d result=%d\n",
                    host_cid, owner, actor, opponent, g->live_success[opponent], no_excess, r);
            break;
        }

        case RB_COND_NO_EXCESS_HEART:     r = eval_no_excess(ctx, c); break;
        case RB_COND_ALWAYS_TRUE: {
            /* condition.rs:510-521 / build_alwaystrue (vm.c:1896): the C
               folds `otherwise` / `action_success` / `custom` into one
               variant. An action_success_condition carries `action_reference`
               (vm.c:1607) and must read the resolver's last action result, not
               answer true: Rust's ActionSuccess is
               `last_action_result == Some((action, true))`
               (ability_ops.rs:641/662/719/766 publish it; compound/
               conditional_on.rs:50-54 consumes it). Without this the
               「これにより無効にした場合」 followup ran even when the
               invalidate found no target (parity_wave1a C3/C4). */
            const char *aref = rb_cond_str(c, RB_CF_ACTION_REFERENCE);
            if (aref && *aref) {
                /* The only referenced action in the corpus is
                   invalidate_ability (2 nodes), which is what this latch
                   records. */
                r = (!strcmp(aref, "invalidate_ability") &&
                     rb_resolver_last_action_result(g) == 1) ? 1 : 0;
            } else {
                r = 1;
            }
            break;
        }
        case RB_COND_ANY_OF:              r = eval_any_of(ctx, c); break;
case RB_COND_ALL_REVEALED: {
            /* Mirror condition.rs:653-693 evaluate_all_revealed_match_heart_color.
             * The colour is NOT read from the condition: Rust takes it from the
             * current queue entry's `conditional_choice`, and failing that from
             * the activating card's heart_color_multiplier override, and
             * returns FALSE when neither is available. This arm read
             * `heart_colors` off the condition, which the corpus card
             * PL!-bp6-006-P does not carry at all, and fell through to
             * "any heart on the card counts" -- so the gate passed for every
             * revealed card instead of failing closed. */
            int chosen = g->queue.selected_heart_color;
            if (chosen < 0) {
                if (g->activating_card >= 0)
                    chosen = rb_mods_get_heart_color_multiplier((RbMods *)&g->mods, g->activating_card);
            }
            if (chosen < 0) { r = 0; break; }   /* no colour chosen -> false */
            int thr = 1; rb_cond_int(c, RB_CF_COUNT, &thr);
            if (g->n_revealed == 0) { r = 0; break; }
            int matched = 0;
            for (int i = 0; i < g->n_revealed; i++) {
                int cid = g->revealed_cards[i];
                Card cc;
                if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
                /* util.rs:1044-1058 card_matches_heart_colors: base_heart for a
                 * member, need_heart for a live card. Both are the packed
                 * heart sections, so the slice bounds differ. */
                int from = rb_card_is_live(cid) ? (cc.num_base + cc.num_blade) : 0;
                int to   = rb_card_is_live(cid) ? (cc.num_base + cc.num_blade + cc.num_need)
                                                : cc.num_base;
                int has = 0;
                for (int h = from; h < to && h < cc.n_hearts && !has; h++)
                    if ((int)cc.heart_color[h] == chosen) has = 1;
                rb_free_card(&cc);
                if (has) matched++;
            }
            r = (matched >= thr) ? 1 : 0;
            break;
        }
        /* Condition::StageMembersShareHeartColour (Rust variant 20,
           condition_decoder_gen.rs:2093). */
        case RB_COND_STAGE_MEMBERS_SHARE:
            r = eval_stage_members_share_heart_colour(ctx, c);
            break;
        /* Condition::Unsupported (Rust variant 21). It FAILS CLOSED at both
           ends of the engine: condition.rs:495-497 returns false before any
           other work, and condition.rs:559 catches it again in the dispatch.
           An unmapped variant must not land on a permissive default and leave
           a bonus permanently on. */
        case RB_COND_UNSUPPORTED: r = 0; break;
        /* Any other unmapped variant is an UNKNOWN shape, not a permissive
           one. Rust has no such state: an unrecognised condition_type decodes
           to Unsupported and is false. Returning true here is what made the
           comparison fall-throughs (a `cost` + `aggregate:total` + `target:
           opponent` condition with no `position`, and a `resource_type:
           energy` + `>` + `comparison_target: opponent` with nothing else)
           score as satisfied. */
        default: r = 0; break;
    }

    /* condition.rs:636-648 — the ONE `dbg.condition(...)` per evaluated
       condition, after the dispatch and after the negation post-processing.
       Rust reaches it only for a non-compound condition: the `if let
       Condition::Compound` arm at :543-550 returns before the tracer is
       consulted at all (and compound conditions get their own COMPOUND lines
       from eval_compound above), so the guard below excludes that variant
       rather than inventing a COND line Rust does not emit. The two earlier
       Rust exits are already excluded by placement — the aggregate-total
       short-circuit returns at :519 and the phase gate at :556, both above
       this point in the C too.
         actual    = result ? get_count().unwrap_or(1) : 0     (PRE-negation `r`)
         threshold = Comparison ? get_count().unwrap_or(0) : 1 */
    /* condition.rs:643-656 — the post-dispatch negation guard. FOUR exemptions,
       not one. The C implemented only the first (Location + card_property), so
       every other shape whose evaluator ALREADY applied the negation had it
       applied twice and came out with the opposite answer:
         1. Location  && card_property            — check_card_property folds it
         2. Movement  && card_property            — the C had NO exemption
         3. plain Location && heart_type == "all" — check_heart_type_all folds
            it (predicates.rs:41-60); without this a negated 「ハートを持たない」
            counted as TRUE for a member that has no ALL heart.
         4. plain Location && location == "revealed_cards" && nothing revealed
       (2) and (3) are the ones that change a corpus answer today. */
    /* condition.rs:643-656 — the post-dispatch negation guard. FOUR exemptions,
       not one. The C implemented only the first (Location + card_property), so
       every other shape whose evaluator ALREADY applied the negation had it
       applied twice and came out with the opposite answer:
         1. Location  && card_property            — check_card_property folds it
         2. Movement  && card_property            — the C had NO exemption
         3. plain Location && heart_type == "all" — check_heart_type_all folds
            it (predicates.rs:41-60); without this a negated 「ハートを持たない」
            counted as TRUE for a member that has no ALL heart.
         4. plain Location && location == "revealed_cards" && nothing revealed
       (2) and (3) are the ones that change a corpus answer today. */
    int skip_negation = (c->variant == RB_COND_LOCATION && rb_cond_str(c, RB_CF_CARD_PROPERTY) != NULL)
                     || (c->variant == RB_COND_MOVEMENT && rb_cond_str(c, RB_CF_CARD_PROPERTY) != NULL)
                     || (is_plain_location && rb_cond_str(c, RB_CF_HEART_TYPE) &&
                         !strcmp(rb_cond_str(c, RB_CF_HEART_TYPE), "all"))
                     || (is_plain_location &&
                         rb_cond_zone_from_str(rb_cond_str(c, RB_CF_LOCATION)) == RB_CORE_ZONE_REVEALED_CARDS &&
                         g->n_revealed == 0);
    int final_result = skip_negation ? r : (negation ? !r : r);
    if (rb_ability_debug_enabled() && c->variant != RB_COND_COMPOUND) {
        int has_count = rb_cond_val(c, RB_CF_COUNT) != NULL;
        int cnt = 1;
        if (has_count) rb_cond_int(c, RB_CF_COUNT, &cnt);
        int thresh = (c->variant == RB_COND_COMPARISON) ? (has_count ? cnt : 0) : 1;
        int dbg_actual = r ? cnt : 0;
        RbAbDebug dbg;
        rb_abdebug_init(&dbg);
        rb_abdebug_condition(&dbg, c, dbg_actual, thresh, final_result);
    }

    /* condition.rs:650-660 — the SECOND `ability_filter` pass. It runs after
       the negation fold and after the verdict line, it applies to every
       non-Movement condition that carries `ability_filter`, and failing it
       returns FALSE outright rather than negating the verdict. Rust has no
       early return on the card_property path, so the gate is placed ahead of
       the C's `location_property` return rather than after it — placing it
       after is what made an earlier attempt look like an unattributable
       regression: the gate was simply never reached for the one variant whose
       filters actually carry `ability_filter`. */
    if (c->variant != RB_COND_MOVEMENT) {
        const char *afilter = rb_cond_str(c, RB_CF_ABILITY_FILTER);
        if (afilter &&
            !eval_ability_filter_with_card_check(ctx, c, afilter))
            return 0;
    }

    /* The single RETURN. `skip_negation` is the whole of condition.rs:643-656;
       the old `location_property` early return was exemption 1 spelled out
       separately, and the tail applied the negation unconditionally, which is
       why exemptions 2-4 could not exist. */
    return final_result;
}

/* R2 canonical evaluator: ONE entry taking an explicit RbCondCtx (mirrors
   Rust ConditionContext<'a>). `rb_cond_skip_phase_gate_depth` is still read by
   the internal phase gate until condition/ families migrate to ctx; ctx's
   other fields are threaded here as the migration anchor. */
int rb_cond_eval(const RbCondCtx *ctx, const Condition *c) {
    if (!ctx) return 0;
    if (c) rb_cond_project_typed((Condition *)c);
    int saved = rb_cond_skip_phase_gate_depth;
    rb_cond_skip_phase_gate_depth = ctx->skip_phase_gate ? 1 : 0;
    int r = eval_condition_inner_host(ctx, c);
    rb_cond_skip_phase_gate_depth = saved;
    return r;
}
/* A NORMAL entry point always starts with skip_phase_gate = false: a nested
   evaluation started by an effect executed from inside a constant scan gets
   its own ConditionContext in Rust, so it must not inherit the constant
   path's flag. The recursion INSIDE one evaluation (eval_complex and friends)
   calls eval_condition_inner_host directly and keeps the flag, exactly as
   Rust's nested evaluate_condition calls share one ctx. */
/* R3f: build ConditionContext from the CURRENT resolver's Selection
   (resolver.rs:681-687 / condition/mod.rs:149-177). moved_cards is the real
   per-resolution carrier on RbResolverState.selection; selected_cards stays
   the live selection list until R3f retires g->selected_cards too. */
static RbCondCtx rb_cond_ctx_make(const struct GameState *g, int actor, int host_cid,
                                  int skip_phase_gate) {
    RbCondCtx ctx;
    memset(&ctx, 0, sizeof(ctx));
    ctx.g = g;
    ctx.actor = actor;
    ctx.host_cid = host_cid;
    ctx.skip_phase_gate = skip_phase_gate;
    RbResolverState *res = rb_cur_resolver((GameState *)g);
    if (res) {
        ctx.moved_cards = res->selection.moved_cards.v;
        ctx.moved_n = res->selection.moved_cards.n;
        if (rb_debug_enabled("RB_MOVE_DEBUG"))
            RB_DEBUG_LOG( "[COND_CTX] r=%p host=%d moved_n=%d first=%d\n",
                    (void *)res, host_cid, ctx.moved_n,
                    ctx.moved_n > 0 ? ctx.moved_cards[0] : -1);
        if (res->selection.chosen_names.n > 0) {
            ctx.selected_names = (const char *const *)res->selection.chosen_names.v;
            ctx.selected_n_names = res->selection.chosen_names.n;
        }
    }
    if (g) {
        ctx.selected_cards = g->selected_cards;
        ctx.selected_n = g->n_selected_cards;
    }
    return ctx;
}

int rb_eval_condition(const struct GameState *g, int actor, const Condition *c) {
    RbCondCtx ctx = rb_cond_ctx_make(g, actor, -1, 0);
    return rb_cond_eval(&ctx, c);
}
int rb_eval_condition_for_host(const struct GameState *g, int actor, int host_cid, const Condition *c) {
    RbCondCtx ctx = rb_cond_ctx_make(g, actor, host_cid, 0);
    return rb_cond_eval(&ctx, c);
}
/* Rust event_bus.rs:617-619 `ConditionContext::with_moved_cards(self, moved_cards)`:
   the event scan's trigger batch is passed DIRECTLY as condition evidence,
   never published through a global scratch slot. R3f-3: replaces the
   g->those_cards save/restore relay in queue_zone_abilities. */
int rb_eval_condition_for_host_moved(const struct GameState *g, int actor, int host_cid,
                                     const Condition *c, const int16_t *moved_cards, int n_moved) {
    RbCondCtx ctx = rb_cond_ctx_make(g, actor, host_cid, 0);
    if (moved_cards && n_moved > 0) {
        ctx.moved_cards = moved_cards;
        ctx.moved_n = n_moved;
    }
    return rb_cond_eval(&ctx, c);
}
/* Rust ConditionContext::moved_cards / resolve_from_those_cards precedence.
   The deleted global g->those_cards used to paper over the difference between
   an enqueue-time event batch, the resolver's own moves, and the entry's
   trigger_moved_cards snapshot. ONE reader now resolves all three in Rust's
   order, so every condition arm shares the same evidence. */
int rb_cond_moved_batch(const RbCondCtx *ctx, int *out, int max) {
    if (!ctx || !out || max <= 0) return 0;
    int n = 0;
    if (ctx->moved_cards && ctx->moved_n > 0) {
        for (int i = 0; i < ctx->moved_n && n < max; i++)
            out[n++] = ctx->moved_cards[i];
        return n;
    }
    int ec = 0;
    const int16_t *snap = rb_entry_trigger_moved_cards(ctx->g, &ec);
    if (snap && ec > 0) {
        for (int i = 0; i < ec && n < max; i++)
            out[n++] = snap[i];
        return n;
    }
    const struct GameState *g = ctx->g;
    if (g) {
        for (int i = 0; i < g->n_recently_moved && n < max; i++)
            out[n++] = g->recently_moved[i];
    }
    return n;
}

/* The same precedence for effect-time readers that have only GameState. */
int rb_game_moved_batch(const struct GameState *g, int *out, int max) {
    if (!g || !out || max <= 0) return 0;
    int n = 0;
    const int16_t *own = rb_resolver_moved_cards(g, &n);
    if (own && n > 0) {
        int k = 0;
        for (int i = 0; i < n && k < max; i++) out[k++] = own[i];
        return k;
    }
    return rb_cond_moved_batch(&(RbCondCtx){ .g = g }, out, max);
}

/* The same evaluation with skip_phase_gate = true. Used only by the
   constant-ability scans (see the depth counter above). */
int rb_eval_condition_for_host_skip_phase(const struct GameState *g, int actor, int host_cid, const Condition *c) {
    RbCondCtx ctx = rb_cond_ctx_make(g, actor, host_cid, 1);
    return rb_cond_eval(&ctx, c);
}

/* ── ConditionContext::allows (condition.rs) ──
   Returns true if the effect's condition (if any) evaluates to true.
   Mirrors: effect.condition.as_ref().map_or(true, |c| self.evaluate_condition(c)) ── */
int rb_condition_allows(const struct GameState *g, int actor, const AbilityEffect *effect, int host_cid) {
    if (!effect || !effect->has_condition || !effect->condition) return 1;
    /* Preserve the ambient skip_phase_gate of an enclosing constant scan. */
    RbCondCtx ctx = rb_cond_ctx_make(g, actor, host_cid,
                                     rb_cond_skip_phase_gate_depth > 0);
    return eval_condition_inner_host(&ctx, effect->condition);
}

/* ══ Cluster D: shared predicates, ported from ability/condition/card ═══════
 *
 * card_has_all_heart (predicates.rs:8-26) is THREE legs joined by `||`, and the
 * C had one of them. That is not a "missing optimisation" - a card that gained
 * an ALL heart from an ability, or holds one from a constant ability, was
 * invisible to it. All three, in Rust's order:
 *   1. printed base_heart contains Heart00  (presence, not a non-zero count:
 *      `bh.hearts.contains_key(&HeartColor::Heart00)`)
 *   2. mods.heart_modifiers[cid][All].total() > 0
 *   3. mods.constant_heart_bonuses[cid]["all"] > 0
 * Leg 2 is read straight off the modifier ENTRY, not through rb_mods_get_heart:
 * that helper folds the Heart00 entry into every colour query (modifiers.c:67-71),
 * while predicates.rs:15-18 indexes the map for HeartColor::All alone.
 * Leg 3's C home is mods.constant_heart[cid][RB_HEART_ALL]; the "all" bucket is
 * index 7 by the same convention as rb_mods_add_heart and triggers.c:1151.
 */
static int cond_card_has_all_heart(const struct GameState *g, int cid) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return 0;
    Card cc;
    if (rb_decode_card_by_index((uint32_t)cid, &cc)) {
        int printed = card_base_has_colour(&cc, RB_HEART_PINK);
        rb_free_card(&cc);
        if (printed) return 1;
    }
    const RbModifierEntry *e = rb_modmap_get(&g->mods.heart, rb_modkey2(cid, RB_HEART_ALL));
    if (e && (int)e->set + (int)e->add > 0) return 1;
    if (rb_si16_get(&g->mods.constant_heart, rb_modkey2(cid, RB_HEART_ALL), 0) > 0) return 1;
    return 0;
}
/* check_heart_type_all_per_card (predicates.rs:68-79): the same predicate with
   the negation folded IN, because the callers at card.rs:237 / card.rs:974 sit
   inside a candidate filter and Rust returns false there rather than negating a
   verdict. */
int cond_heart_type_all_per_card(const struct GameState *g, const Condition *c, int cid) {
    const char *ht = rb_cond_str(c, RB_CF_HEART_TYPE);
    if (!ht || strcmp(ht, "all")) return 1;
    int negate = cond_truthy_field(c, "negation");
    return cond_card_has_all_heart(g, cid) != negate;
}
/* Card::is_member (card.rs:4298-4300). The C folds CardType into the low two
   bits of type_flags at decode time (core/card.c:101), and 0 is member_card. */
/* Rule 2.2.2: every card is live, member or energy -- member is the
   neither-live-nor-energy type this predicate tests. */
int cond_card_is_member(const Card *cc) { return (cc->type_flags & 3u) == 0u; }

/* check_original_blade_filter (card.rs:1236-1272). `blade_limit` +
   `blade_limit_operator` are the 9-pair corpus shape (card.rs:1244-1253); the
   count/operator arm below it only runs for a NON-member. */
int cond_check_original_blade_filter(const struct GameState *g, const Condition *c, int cid) {
    if (!cond_truthy_field(c, "original_value")) return 1;
    int limit = 0;
    if (rb_cond_int(c, RB_CF_BLADE_LIMIT, &limit)) {
        Card cc; int blade = 0;
        if (rb_decode_card_by_index((uint32_t)cid, &cc)) { blade = cc.blade; rb_free_card(&cc); }
        return compare_counts_op(rb_cond_str(c, RB_CF_BLADE_LIMIT_OPERATOR), blade, limit);
    }
    Card cc;
    if (rb_decode_card_by_index((uint32_t)cid, &cc)) {
        int is_member = cond_card_is_member(&cc);
        int blade = cc.blade;
        rb_free_card(&cc);
        if (is_member) return 1;
        const char *op = rb_cond_str(c, RB_CF_OPERATOR);
        if (!op) return 1;
        int thr = 0; rb_cond_int(c, RB_CF_COUNT, &thr);
        return compare_counts_op(op, blade, thr);
    }
    return 1;
}
/* check_original_heart_filter (card.rs:1286-1325): printed total_hearts plus
   every POSITIVE heart modifier, compared against the printed figure. */
int cond_check_original_heart_filter(const struct GameState *g, const Condition *c, int cid) {
    if (!cond_truthy_field(c, "original_value")) return 1;
    const char *op = rb_cond_str(c, RB_CF_OPERATOR);
    if (!op) return 1;
    Card cc;
    if (!rb_decode_card_by_index((uint32_t)cid, &cc)) return 1;
    if (!cond_card_is_member(&cc)) { rb_free_card(&cc); return 1; }
    int base = card_total_hearts(&cc);
    rb_free_card(&cc);
    /* comparison.rs:1077-1089: one sum over the STORED entries, then the
       shared effective-stat clamp. Asking rb_mods_get_heart per colour folds
       the Heart00 entry into every colour query, so a wildcard buff was added
       once per query (Rust's own comment: 6 + 1 + 1 = 8 times). Negative
       entries are part of the sum in Rust (no `> 0` guard). */
    int mod_total = 0;
    for (int col = 0; col < 8; col++) {
        const RbModifierEntry *e = rb_modmap_get(&g->mods.heart, rb_modkey2(cid, col));
        if (e) mod_total += (int)e->set + (int)e->add;
    }
    int cur = rb_effective_stat((uint8_t)base, (int16_t)mod_total);
    return compare_counts_op(op, cur, base);
}
/* no_excess_heart_flag (state.rs:15-22). A TWO-VALUE per-turn flag read off the
   GameState, NOT a reconstruction from score snapshots: the player is asked
   whether it is the FIRST attacker, and the answer selects which of the two
   booleans to read. src/turn/live.c:1048 is the only writer of the first one;
   `opponent_live_no_excess_heart_this_turn` has NO writer anywhere in src/ (see
   the cluster-D report), so that arm reads a cleared field - faithfully, because
   that is what the C's state holds, but the flag is NOT yet produced. */
int cond_no_excess_heart_flag(const struct GameState *g, int pl) {
    if (pl == g->first_attacker) return g->self_no_excess_heart_this_turn ? 1 : 0;
    return g->opponent_live_no_excess_heart_this_turn ? 1 : 0;
}

/* ── check_heart_type_all (condition/card/predicates.rs:28-66) ──
   First predicate of evaluate_location_condition (card.rs:788). Three
   short-circuits (heart_type != "all", a non-stage zone, no heart_type) and then
   the stage scan. The negation arm is NOT `!any(...)`: it is `any(!...)` over
   target_ids, and target_ids is the SINGLE triggering member when the queue's
   current entry has one (predicates.rs:41-56) - the whole stage otherwise. The
   previous body computed an entry INDEX into `target`, never used it, and
   scanned the whole stage, so a negated 「そのメンバーがハートを持たない場合」
   was answered about every member on the board. */
int rb_check_heart_type_all(const struct GameState *g, int actor, const Condition *c, int negation) {
    int pl = target_player_idx(actor, c);
    const char *loc = rb_cond_str(c, RB_CF_LOCATION);
    if (loc && rb_cond_zone_from_str(loc) != RB_CORE_ZONE_STAGE) return 1;
    const char *ht = rb_cond_str(c, RB_CF_HEART_TYPE);
    /* predicates.rs:30-32 — NO heart_type short-circuits to TRUE, which is not
       the same test as "a heart_type that is not all". Dropping this line makes
       every stage `location_condition` that names no heart_type ask about ALL
       hearts instead of passing. */
    if (!ht) return 1;
    if (strcmp(ht, "all")) return 1;
    const RbPlayer *P = &g->p[pl];
    int q;
    if (negation) {
        int trig = -1;
        int cur = rb_queue_current_entry(g);
        if (cur >= 0) trig = g->queue.entries[cur].triggering_member_id;
        if (trig >= 0)
            return cond_card_has_all_heart(g, trig) ? 0 : 1;
        for (q = 0; q < RB_STAGE_SIZE; q++) {
            int cid = P->stage[q];
            if (cid == RB_EMPTY_SLOT) continue;
            if (!cond_card_has_all_heart(g, cid)) return 1;
        }
        return 0;
    }
    for (q = 0; q < RB_STAGE_SIZE; q++) {
        int cid = P->stage[q];
        if (cid == RB_EMPTY_SLOT) continue;
        if (cond_card_has_all_heart(g, cid)) return 1;
    }
    return 0;
}

/* ── check_heart_colors (condition/card/predicates.rs:81-112) ──
   Every colour the condition names must be printed in the base_heart of SOME
   card on the stage. This is the predicate PL!N-bp5-026-L (TOKIMEKI Runners)
   hangs its +1 on: its ab#0 is a location condition with location "stage",
   card_type "member_card", heart_colors [heart01..heart06] and NO count, so
   without this the gate collapses to "is any member on stage".
   Only applies to the stage zone; a non-stage (or absent) location returns
   true — Rust reads `Zone::from_str("")` there, which is not Stage. ── */
/* Rule 2.9.3: a member printing several heart columns owns all of them, so a
   required colour is satisfied by any stage card printing it. */
int rb_check_heart_colors(const struct GameState *g, int actor, const Condition *c) {
    const char *loc = rb_cond_str(c, RB_CF_LOCATION);
    if (!loc || rb_cond_zone_from_str(loc) != RB_CORE_ZONE_STAGE) return 1;
    int cols[RB_MAX_HEARTS];
    int nc = cond_heart_colors(c, cols, RB_MAX_HEARTS);
    if (nc == 0) return 1;
    /* Rust predicates.rs:92-97 — a Heart00 entry makes the whole clause
       vacuous, so the stage is not inspected at all. */
    for (int i = 0; i < nc; i++) if (cols[i] == RB_HEART_PINK) return 1;
    int pl = target_player_idx(actor, c);
    const RbPlayer *P = &g->p[pl];
    /* 「…のうち合計5種類以上ある」: unit=types counts how many DISTINCT heart
       colours are collectively present and compares to `count`
       (card_count.rs:441-453 `count_distinct_heart_types` for the stage arm,
       reached because :546-561 skips check_aggregate_total for stage+types).
       The old body required EVERY named colour, so LL-bp5-001-L with 5 of 6
       answered false. Kept only when a count is printed: the 「6種類すべて」
       shapes carry no count and keep the all-required reading above. */
    int types_thr = 0;
    const char *unit = rb_cond_str(c, RB_CF_UNIT);
    if (unit && !strcmp(unit, "types") && rb_cond_int(c, RB_CF_COUNT, &types_thr)) {
        int present = 0;
        for (int i = 0; i < nc; i++) {
            int found = 0;
            for (int q = 0; q < RB_STAGE_SIZE && !found; q++) {
                int cid = P->stage[q];
                if (cid < 0) continue;
                Card cc;
                if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
                if (card_base_has_colour(&cc, cols[i])) found = 1;
                rb_free_card(&cc);
            }
            if (found) present++;
        }
        return rb_compare_counts(rb_cond_str(c, RB_CF_OPERATOR), present, types_thr);
    }
    for (int i = 0; i < nc; i++) {
        int found = 0;
        for (int q = 0; q < RB_STAGE_SIZE; q++) {
            int cid = P->stage[q];
            if (cid < 0) continue;
            Card cc;
            if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
            if (card_base_has_colour(&cc, cols[i])) found = 1;
            rb_free_card(&cc);
            if (found) break;
        }
        if (!found) return 0;
    }
    return 1;
}

/* ── check_aggregate_total (condition/card.rs) ──
   For aggregate="total" conditions: sum heart colors across stage cards and
   compare against threshold. Returns 1 if comparison passes, 0 if not,
   -1 if aggregate is not "total". ── */
/* Mirror util.rs::compare_counts: compare_with_operator(op.unwrap_or(">="), ...)
 * failing closed on an unknown operator. NULL is ">="; an unrecognised spelling
 * is false, not MET — hence the explicit policy here instead of reusing
 * eval_operator's `>=` fallback. */
int compare_counts_op(const char *op, int actual, int expected) {
    int kind = !op ? RB_CMP_GE : rb_compare_op_from_str(op);
    int r = rb_compare_op(kind, actual, expected);
    return r < 0 ? 0 : r;
}
/* Sum of a card's NEED heart section for one colour (need_heart, the third
 * slice). Rust reads card.need_heart for the LiveCardZone/SuccessLiveZone arms
 * of check_aggregate_total, so counting base hearts here was a category error. */
/* Rule 2.11.2.1: each need-heart note is one colour and its required count;
   2.11.2.2 requires every note at once. */
static int card_need_count_of_colour(const Card *cc, int col) {
    int n = 0;
    int from = cc->num_base + cc->num_blade;
    for (int h = from; h < from + cc->num_need && h < cc->n_hearts; h++)
        if ((int)cc->heart_color[h] == col) n += cc->heart_count[h];
    return n;
}
/* Whether `cid` passes eligible_cards (card.rs:395-407): an empty card_type
 * matches everything, an empty group_name matches everything. */
static int cond_card_eligible(int cid, const char *ct, const char *grp) {
    if (ct && *ct && !card_matches_card_type_filter(cid, ct)) return 0;
    if (grp && *grp && !rb_card_matches_group_str(cid, grp)) return 0;
    return 1;
}
/* Rule 8.3.15 / 8.3.16: aggregate heart totals are the owned hearts of the
   stage (member heart icons) or the need hearts of the live/success zones. */
int check_aggregate_total_at(const RbCondCtx *ctx, const Condition *c,
                                    const char *loc_override) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    const char *agg = rb_cond_str(c, RB_CF_AGGREGATE);
    if (!agg || strcmp(agg, "total")) return -1;
    int pl = target_player_idx(actor, c);
    const RbPlayer *P = &g->p[pl];
    const char *op = rb_cond_str(c, RB_CF_OPERATOR);
    int thr = 0; rb_cond_int(c, RB_CF_COUNT, &thr);
    int cols[8]; int nc = cond_heart_colors(c, cols, 8);
    const char *loc = loc_override ? loc_override : rb_cond_str(c, RB_CF_LOCATION);
    const char *ct = rb_cond_str(c, RB_CF_CARD_TYPE); if (!ct) ct = "";
    const char *grp = cond_first_group_name(c);
    int total = 0;
    int agg_loc_kind = rb_cond_zone_from_str(loc);
    if (nc > 0) {
        if (agg_loc_kind == RB_CORE_ZONE_STAGE) {
            /* card.rs:474-505: sum BASE hearts of the named colours over the
             * eligible stage members, each with its heart modifier applied. */
            for (int q = 0; q < RB_STAGE_SIZE; q++) {
                int cid = P->stage[q];
                if (cid == RB_EMPTY_SLOT) continue;
                if (!cond_card_eligible(cid, ct, grp)) continue;
                Card cc; if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
                for (int i = 0; i < nc; i++)
                    total += rb_saturate_u8(card_base_count_of_colour(&cc, cols[i])
                                            + rb_mods_get_heart((RbMods *)&g->mods, cid, cols[i]));
                rb_free_card(&cc);
            }
            if (rb_debug_enabled("RB_MOVE_DEBUG")) {
                for (int q = 0; q < RB_STAGE_SIZE; q++) {
                    int cid = P->stage[q];
                    if (cid == RB_EMPTY_SLOT) continue;
                    Card cc; int ok = rb_decode_card_by_index((uint32_t)cid, &cc);
                    RB_DEBUG_LOG( "[AGG_WHY] q=%d cid=%d no=%s elig=%d dec=%d base=%d mod=%d col=%d ct=%s grp=%s\n",
                            q, cid, ok ? rb_card_string(cc.card_no_idx) : "?", cond_card_eligible(cid, ct, grp), ok,
                            ok ? card_base_count_of_colour(&cc, cols[0]) : -1,
                            rb_mods_get_heart((RbMods *)&g->mods, cid, cols[0]), cols[0],
                            ct ? ct : "-", grp ? grp : "-");
                    if (ok) rb_free_card(&cc);
                }
            }
        } else if (agg_loc_kind == RB_CORE_ZONE_LIVE_CARD_ZONE ||
                   agg_loc_kind == RB_CORE_ZONE_SUCCESS_LIVE_ZONE) {
            /* card.rs:507-535: sum NEED hearts over BOTH the live and the
             * success live zone regardless of which one `location` names. */
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE * 2);
            if (!ids) return 0;
#else
            int ids[RB_MAX_ZONE * 2];
#endif
            int n = 0;
            for (int i = 0; i < P->live.n; i++) ids[n++] = P->live.cards[i];
            for (int i = 0; i < P->success.n; i++) ids[n++] = P->success.cards[i];
            int per_colour[8]; memset(per_colour, 0, sizeof per_colour);
            for (int i = 0; i < n; i++) {
                int cid = ids[i];
                if (cid < 0) continue;
                if (!cond_card_eligible(cid, ct, grp)) continue;
                Card cc; if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
                for (int i2 = 0; i2 < nc; i2++) {
                    int v = rb_saturate_u8(card_need_count_of_colour(&cc, cols[i2])
                                           + rb_mods_get_need_heart((RbMods *)&g->mods, cid, cols[i2]));
                    per_colour[i2] += v;
                    total += v;
                }
                rb_free_card(&cc);
            }
            /* card.rs:520-534: WITH an operator the named colours are summed
             * into one figure; WITHOUT one, EVERY named colour must
             * independently reach the threshold. */
            if (!op) {
                int threshold = thr > 0 ? thr : 1;
                for (int i2 = 0; i2 < nc; i2++) if (per_colour[i2] < threshold) return 0;
                return 1;
            }
        } else {
            return -1;
        }
        if (rb_debug_enabled("RB_MOVE_DEBUG"))
            RB_DEBUG_LOG( "[AGG_TOTAL] nc=%d total=%d op=%s thr=%d loc=%s ct=%s grp=%s\n",
                    nc, total, op ? op : "-", thr, loc ? loc : "-", ct, grp ? grp : "-");
        return compare_counts_op(op, total, thr);
    }
    /* location.rs:493-521 (Rust): location=deck AND a moved batch -> the HEART
     * TOTAL of the cards just placed by the optional cost, compared with the
     * condition's operator/count. PL!N-PR-037-PR ab#0 and PL!HS-PR-043-PR:
     * 「これによりデッキの下に置いたメンバーカードが持つハートの総数が12以上
     * の場合」. The C carried the stage / live-zone arms of check_aggregate_total
     * but not this deck arm, so the gate always read false (measured: the Rust
     * twin promo_pr_abilities_test.rs:220-228 expects 3 blades, C gave 0).
     * ctx->moved_cards IS the resolver's `selection.moved_cards`. */
    if (loc && (agg_loc_kind == RB_CORE_ZONE_DECK || agg_loc_kind == RB_CORE_ZONE_DECK_BOTTOM ||
                !strcmp(loc, "デッキ"))) {
        int batch[RB_MAX_ZONE];
        int nb = rb_cond_moved_batch(ctx, batch, RB_MAX_ZONE);
        if (nb > 0) {
            int total = 0;
            for (int i = 0; i < nb; i++) {
                int cid = batch[i];
                Card cc;
                if (cid < 0 || !rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
                for (int h = 0; h < cc.num_base && h < cc.n_hearts; h++)
                    total += cc.heart_count[h];
                rb_free_card(&cc);
            }
            if (rb_debug_enabled("RB_MOVE_DEBUG"))
                RB_DEBUG_LOG( "[HEART_TOTAL_MOVED] n=%d total=%d op=%s thr=%d\n",
                        nb, total, op ? op : "-", thr);
            return compare_counts_op(op, total, thr);
        }
    }
    /* card.rs:537-546: no heart_colors on the stage + a group list + members
     * means sum the base heart COUNT of each matching member. */
    if (agg_loc_kind == RB_CORE_ZONE_STAGE && grp && rb_effect_card_type_is(ct, RB_ECT_MEMBER_CARD)) {
        for (int q = 0; q < RB_STAGE_SIZE; q++) {
            int cid = P->stage[q];
            if (cid == RB_EMPTY_SLOT) continue;
            if (!rb_card_matches_group_str(cid, grp)) continue;
            Card cc; if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
            int base = 0;
            for (int h = 0; h < cc.num_base && h < cc.n_hearts; h++) base += cc.heart_count[h];
            total += base;
            rb_free_card(&cc);
        }
        return compare_counts_op(op, total, thr);
    }
    /* card.rs:549-566: stage + no colour/group refinement = the stage's blade
     * total, target "both" excluded (that is resolve_zone_card_count's job). */
    if (agg_loc_kind == RB_CORE_ZONE_STAGE) {
        int tgt_kind = rb_target_player_from_str(rb_cond_str(c, RB_CF_TARGET));
        if (tgt_kind != RB_TARGET_BOTH) {
            /* player.stage.total_blades(.., include_waited = true) (card.rs:588). */
            for (int q = 0; q < RB_STAGE_SIZE; q++) {
                int cid = P->stage[q];
                if (cid == RB_EMPTY_SLOT) continue;
                total += effective_blade(g, cid);
            }
            return compare_counts_op(op, total, thr);
        }
    }
    return -1;
}
/* Public entry: the condition's own `location`, exactly as the four Rust call
   sites in card.rs / condition.rs / state.rs pass it. The temporal call site
   (state.rs:236) is the only one that substitutes a default, and it uses
   check_aggregate_total_at directly. */
int rb_check_aggregate_total(const struct GameState *g, int actor, const Condition *c) {
    RbCondCtx ctx = { g, actor, -1, 0, NULL, 0, NULL, 0, NULL, 0 };
    return check_aggregate_total_at(&ctx, c, NULL);
}

/* ── Additional ported functions from Rust condition/card.rs, condition.rs ── */

/* check_phase_gate: mirror engine/src/ability/condition.rs:check_phase_gate.
   Checks whether the condition's phase restriction (if any) is satisfied. */
/* Rule 7.4 / 7.7: the active and main phases are the non-live phases this
   gate names; 8.2-8.4 are the live ones (phase_in_live). */
int rb_check_phase_gate(const struct GameState *g, int actor, const Condition *c, int skip_gate) {
    if (skip_gate) return 1;
    const char *phase = rb_cond_str(c, RB_CF_PHASE);
    if (!phase) return 1;
    if (!strcmp(phase, "main") || !strcmp(phase, "main_phase")) {
        if (g->phase != RB_PHASE_MAIN) return 0;
        int ptk = rb_target_player_from_str(rb_cond_str(c, RB_CF_PHASE_TARGET));
        if (ptk == RB_TARGET_SELF) return actor == g->active;
        if (ptk == RB_TARGET_OPPONENT) return actor != g->active;
        return 1;
    }
    if (!strcmp(phase, "active") || !strcmp(phase, "active_phase")) {
        if (g->phase != RB_PHASE_ACTIVE) return 0;
        int ptk = rb_target_player_from_str(rb_cond_str(c, RB_CF_PHASE_TARGET));
        if (ptk == RB_TARGET_SELF) return actor == g->active;
        if (ptk == RB_TARGET_OPPONENT) return actor != g->active;
        return 1;
    }
    if (!strcmp(phase, "live") || !strcmp(phase, "live_phase") ||
        !strcmp(phase, "live_card_set") || !strcmp(phase, "live_performance") || !strcmp(phase, "live_victory")) {
        if (!phase_in_live(g)) return 0;
        int ptk = rb_target_player_from_str(rb_cond_str(c, RB_CF_PHASE_TARGET));
        if (ptk == RB_TARGET_SELF) return actor == g->active;
        if (ptk == RB_TARGET_OPPONENT) return actor != g->active;
        return 1;
    }
    return 1;
}

/* evaluate_all_cost_comparison_condition: mirror card.rs:evaluate_all_cost_comparison_condition.
   At least one of self's stage members has effective cost satisfying operator against max opponent cost. */
int eval_all_cost_comparison(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int self_costs[RB_STAGE_SIZE], opp_costs[RB_STAGE_SIZE];
    int ns = collect_stage_costs(g, actor, self_costs);
    int no = collect_stage_costs(g, actor ^ 1, opp_costs);
    int max_opp = 0;
    for (int i = 0; i < no; i++) if (opp_costs[i] > max_opp) max_opp = opp_costs[i];
    const char *op = rb_cond_str(c, RB_CF_OPERATOR); if (!op) op = ">";
    for (int i = 0; i < ns; i++) if (eval_operator(self_costs[i], op, max_opp)) return 1;
    return 0;
}

/* check_card_property: mirror card.rs:check_card_property.
   Checks has_blade_heart / has_score_icon / has_all_blade / has_draw_icon for
   cards in a zone. The per-card test is the SHARED rb_check_card_property
   (ability/util.c, mirroring CardFilter::check_card_property at util.rs:1654-1673),
   the only match site in the C with all four arms; this file used to carry its own
   three-arm copy, so every 「ドロー」 card fell through to has = 0 and was rejected
   (82 of 2,639 cards). The one thing the shared helper cannot know is
   card.rs:176-180 — the yell-revealed strict variant — so that arm stays here.

   ⛔ `if (n == 0) return 1;` IS CORRECT. It was flagged as a defect by
   PARITY_CHECKLIST.md's 🔴 reconciliation box ("an empty check set is FALSE in
   Rust and TRUE in C", citing `card.rs:230-252` / `!matching.is_empty()`), and
   cluster D then REMOVED its own empty-zone assertion rather than pin behaviour
   it could not prove. The claim is FALSE, and `engine/src/ability/condition/
   card.rs` is UNMODIFIED in git (`git status --porcelain` is empty for it), so
   this is not a half-applied edit on the reference side:

       ability/condition/card.rs:133-136
           let neg = condition.get_negation().unwrap_or(false);
           if check_cards.is_empty() {
               return true;
           }

   `!matching.is_empty()` at card.rs:251 is UNREACHABLE for an empty zone: the
   early return above short-circuits first. Rust's own comment at card.rs:112-117
   says so in as many words — "the empty case below returns TRUE". So both trees
   answer TRUE on an empty check set, and the C is a faithful twin. Changing it
   to `return 0` would be a REGRESSION on 28 corpus nodes (measured below).

   Measured over the shipped bytecode with the engine's own decoder
   (tools/census_fx.c section A, 2116 card-ability pairs, 0 decode fallbacks):
   **73 `card_property` condition nodes on 59 card-ability pairs**, split
   revealed_cards 26 / (no location) 28 / success_live_card_zone 12 / stage 6 /
   discard 1, and 47 of the 73 carry `negation`. Of the four Rust `CardProperty`
   variants, all four are mapped in the C and **0 of 73 nodes carry an UNMAPPED
   value**, so Rust's other trap arm — `_ => return true` at card.rs:109, which
   the C does not have — is VERIFIED-NOOP: 0 of 73. Only 67 of the 73 land on
   RB_COND_LOCATION, which is the variant that reaches this function; the other 6
   (4 on RB_COND_MOVEMENT, 2 on RB_COND_APPEARANCE) have no C dispatch to this
   predicate at all and are recorded as a separate open item, not silently
   counted here. */
int check_card_property(const RbCondCtx *ctx, const Condition *c, const char *loc) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    const char *prop = rb_cond_str(c, RB_CF_CARD_PROPERTY);
    if (!prop) return 1;
    int pl = target_player_idx(actor, c);
    int neg = 0; rb_cond_bool(c, RB_CF_NEGATION, &neg);
    int yell_trigger = 0; rb_cond_bool(c, RB_CF_YELL_TRIGGER, &yell_trigger);
    int ids[RB_MAX_ZONE]; int n = 0;
    if (rb_cond_zone_from_str(loc) == RB_CORE_ZONE_REVEALED_CARDS) {
        n = g->n_revealed; for (int i = 0; i < n; i++) ids[i] = g->revealed_cards[i];
    } else {
        n = zone_ids(g, pl, loc, ids, RB_MAX_ZONE);
    }
    /* location.rs:62-68 -- an EMPTY check set satisfies a NEGATED clause
       vacuously (「…がない」 is true when there is nothing to find) and can never
       satisfy a positive one (「…がある」 is false). `zone_ids` already drops
       RB_EMPTY_SLOT, so `n == 0` is exactly Rust's `check_cards.is_empty()` after
       its `filter(|&&id| id != -1)`. The old unconditional `return 1` made every
       positive card_property clause pass on an empty zone (parity_live_total2
       001: the ドロー clause recovered a card from an EMPTY success zone). */
    if (n == 0) return neg;
    /* filter.rs:461-481 -- card_type, group and cost_limit are applied BEFORE
       check_card_property (:388) in CardFilter::matches_with_mods. This
       function used to test the property over the WHOLE zone, so a condition
       carrying cost_limit (e.g. 「コスト15以上」 on the draw of
       PL!N-bp5-005-R＋) fired for a cost-13 card too. cost_limit reads the
       EFFECTIVE cost here: condition-context callers pass mods (Q304). */
    const char *lct = rb_cond_str(c, RB_CF_CARD_TYPE);
    const char *lgrp = rb_cond_str(c, RB_CF_GROUP);
    const CondValue *lgv = rb_cond_val(c, RB_CF_GROUP_NAMES);
    if (lgv && lgv->tag == RB_TAG_ARRAY && lgv->arr_n > 0 && lgv->arr[0].tag == RB_TAG_STR)
        lgrp = lgv->arr[0].s;
    int lcl = 0, has_lcl = rb_cond_int(c, RB_CF_COST_LIMIT, &lcl);
    const char *lcop = rb_cond_str(c, RB_CF_COST_LIMIT_OPERATOR);
    if (rb_debug_enabled("RB_MOVE_DEBUG"))
        RB_DEBUG_LOG( "[CHK_PROP] prop=%s loc=%s pl=%d neg=%d n=%d first=%d ct=%s grp=%s cl=%d\n",
                prop, loc, pl, neg, n, n > 0 ? ids[0] : -1,
                lct ? lct : "-", lgrp ? lgrp : "-", has_lcl ? lcl : -1);
    for (int i = 0; i < n; i++) {
        Card cc; if (!rb_decode_card_by_index((uint32_t)ids[i], &cc)) continue;
        if (lct && !card_matches_card_type_filter(ids[i], lct)) { rb_free_card(&cc); continue; }
        if (lgrp && !rb_card_matches_group_str(ids[i], lgrp)) { rb_free_card(&cc); continue; }
        if (has_lcl) {
            int eff = rb_effective_stat((uint8_t)cond_card_printed_cost(g, ids[i]),
                                        (int16_t)rb_mods_get_cost((RbMods *)&g->mods, ids[i]));
            if (!compare_counts_op(lcop, eff, lcl)) { rb_free_card(&cc); continue; }
        }
        /* card.rs:175-181 — a 「エールにより公開された」 blade-heart test uses the
           STRICT predicate (any blade count, not only 1/2), and only in the
           revealed_cards zone; everywhere else it is the ordinary predicate. */
        int has = (!strcmp(prop, "has_blade_heart") && yell_trigger
                   && rb_cond_zone_from_str(loc) == RB_CORE_ZONE_REVEALED_CARDS)
                      ? (cc.num_blade > 0)
                      : rb_check_card_property(prop, 0, &cc);
        if (!strcmp(prop, "has_blade_heart") && yell_trigger)
            RB_DEBUG_LOG( "[YELL_PROPERTY] id=%d no=%s num_blade=%d base=%d hearts=%d has=%d\n",
                    ids[i], rb_card_string(cc.card_no_idx) ? rb_card_string(cc.card_no_idx) : "-",
                    cc.num_blade, cc.num_base, cc.n_hearts, has);
        rb_free_card(&cc);
        /* card.rs:234-237 — `filter.matches(...) && check_original_blade_filter
           && check_original_heart_filter && check_heart_type_all_per_card`.
           The three were absent, so `original_value`, `blade_limit` +
           `blade_limit_operator` (9 corpus pairs) and `heart_type: "all"` were
           all silently dropped from the candidate filter. Each returns FALSE
           to reject the candidate - they do not negate the verdict, which is
           why this sits inside the loop and not after it. */
        int other = cond_check_original_blade_filter(g, c, ids[i])
                 && cond_check_original_heart_filter(g, c, ids[i])
                 && cond_heart_type_all_per_card(g, c, ids[i]);
        if (has && !other) has = 0;
        if (rb_debug_enabled("RB_MOVE_DEBUG"))
            RB_DEBUG_LOG( "[CHK_PROP_CARD] id=%d has=%d other=%d\n", ids[i], has, other);
        if (neg) {
            if (has) return 0;
        } else if (has) {
            return 1;
        }
    }
    return neg ? 1 : 0;
}

/* card.rs:3327-3346 ability_filter_scope — the card set an `ability_filter` is
   evaluated against. Deliberately NARROW (card.rs:3316-3322 says so): only
   five zones, and a location outside them resolves to the ACTIVATING CARD, or
   to None when there is none — which the callers read as "nothing to inspect,
   so it passes". The C previously resolved the zone through the shared
   zone_ids(), which reaches the deck and the under-member piles, so a filter
   naming those zones inspected cards Rust never looks at. */
const int16_t *ability_filter_scope(const struct GameState *g, int pl, const char *loc,
                                       int *out_n) {
    const RbPlayer *P = &g->p[pl];
    switch (zone_kind(loc)) {
        case ZK_STAGE:        *out_n = RB_STAGE_SIZE; return P->stage;
        case ZK_HAND:         *out_n = P->hand.n;      return P->hand.cards;
        case ZK_DISCARD:
        case ZK_WAITROOM:     *out_n = P->discard.n;   return P->discard.cards;
        case ZK_ENERGY:       *out_n = P->energy.n;    return P->energy.cards;
        case ZK_LIVE:         *out_n = P->live.n;      return P->live.cards;
        default:
            /* card.rs:3344 `_ => return self.game_state.activating_card.map(|id| vec![id])`
               — the caller cannot tell that from None except by the length. */
            if (g->activating_card >= 0) { *out_n = 1; return &g->activating_card; }
            *out_n = 0;
            return NULL;
    }
}
/* Mirror card.rs::evaluate_ability_filter_condition_with_card_check
   (card.rs:3414-3469). Wired at condition.rs:650-660: a SECOND pass, after
   negation has been folded in, for every non-Movement condition that carries
   `ability_filter`; failing it discards the verdict outright rather than
   negating it. The earlier "unwired, could not attribute the regression" note
   was a placement error, not a defect in the twin: it belongs AFTER the
   negation fold and BEFORE the return, and it must not be skipped on the
   card_property path, which is where the C's early return used to hide it.
   Two fidelity points over the old body:
     • the zone list is ability_filter_scope's, not zone_ids()'s (above);
     • the `no_ability_type` test is `triggers.starts_with(excluded)` per
       ability (card.rs:3452), not a substring search over the joined trigger
       string. */
static int eval_ability_filter_with_card_check(const RbCondCtx *ctx,
                                              const Condition *c, const char *filter) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int pl = target_player_idx(actor, c);
    const char *loc = rb_cond_str(c, RB_CF_LOCATION); if (!loc) loc = "stage";
    int n = 0;
    const int16_t *ids = ability_filter_scope(g, pl, loc, &n);
    if (!ids) return 1;   /* card.rs:3425 `None => return true` */
    const CondValue *etv = rb_cond_val(c, RB_CF_ABILITY_FILTER_TRIGGERS);
    int count_needed = 1; rb_cond_int(c, RB_CF_COUNT, &count_needed);
    int match_count = 0;
    for (int i = 0; i < n; i++) {
        int cid = ids[i];
        if (cid == RB_EMPTY_SLOT) continue;
        int na = rb_card_num_abilities((uint32_t)cid);
        int has_ability = (na > 0);
        int m;
        if (!strcmp(filter, "no_ability")) m = !has_ability;
        else if (!strcmp(filter, "has_ability")) m = has_ability;
        else if (!strcmp(filter, "no_ability_type")) {
            /* card.rs:3441-3456: NONE of the card's abilities carries a trigger
               that STARTS WITH one of the excluded tokens. */
            int excluded_match = 0;
            for (int a = 0; a < na && !excluded_match; a++) {
                const Ability *ab = rb_card_ability_get((uint32_t)cid, a);
                if (!ab) continue;
                if (ab->triggers && etv && etv->tag == RB_TAG_ARRAY) {
                    for (uint32_t gi = 0; gi < etv->arr_n && !excluded_match; gi++) {
                        const char *et = (etv->arr[gi].tag == RB_TAG_STR) ? etv->arr[gi].s : NULL;
                        if (et && *et && !strncmp(ab->triggers, et, strlen(et))) excluded_match = 1;
                    }
                }
            }
            m = !excluded_match;
        } else m = 1;   /* card.rs:3457 `_ => true` */
        if (m) match_count++;
    }
    /* card.rs:3467-3468 — `compare_with_operator(operator, ..)` with the
       operator defaulting to "any", which that helper does not know, so the
       `.unwrap_or` arm is what actually runs. */
    const char *op = rb_cond_str(c, RB_CF_OPERATOR);
    if (!op) op = "any";
    return compare_counts_op(op, match_count, count_needed);
}

/* check_distinct_names: mirror card.rs:check_distinct_names.
   Validates distinct-name/cost/group constraints for cards in a zone. */
/* check_distinct_names: mirror card.rs:check_distinct_names (card.rs:569-661).
   Rust reads the flag through `DistinctInfo::is_distinct()` (core/card.rs:2603):
   the Boolean arm is the flag, the String arm is distinct unless it is "false"
   or empty. The C port called get_bool, which for RB_TAG_STR compares against
   the literal "true" only — so `distinct: "card_name"` (the shape the flat
   decode actually produces, vm.c:1311 cond_add_str) always read 0 and the whole
   arm was dead whenever the condition also named a card_type/group. */
int cond_distinct_is_set(const Condition *c) {
    const CondValue *dv = rb_cond_val(c, RB_CF_DISTINCT);
    if (!dv) {
        /* card_count.rs:30-32 -- group_reference "different_group_names" is a
           distinct-group count even without a distinct field. */
        const char *gr = rb_cond_str(c, RB_CF_GROUP_REFERENCE);
        return gr && !strcmp(gr, "different_group_names");
    }
    if (dv->tag == RB_TAG_TRUE)  return 1;
    if (dv->tag == RB_TAG_FALSE) return 0;
    if (dv->tag == RB_TAG_STR)   return dv->s && *dv->s && strcmp(dv->s, "false") != 0;
    if (dv->tag == RB_TAG_OBJVAR && dv->cond) {
        const CondValue *inner = rb_cond_val(dv->cond, RB_CF_DISTINCT);
        if (inner && inner->tag == RB_TAG_TRUE) return 1;
    }
    return 0;
}
int check_distinct_names(const RbCondCtx *ctx, const Condition *c, const char *loc) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    if (!cond_distinct_is_set(c)) return 1;
    int pl = target_player_idx(actor, c);
    /* Rust card.rs:584-599: a zone outside the listed set is not a distinctness
       question at all and returns true. */
    if (!loc) return 1;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
    if (!ids) return 1;
#else
    int ids[RB_MAX_ZONE];
#endif
    int n = 0;
    int lk = rb_cond_zone_from_str(loc);
    if (lk == RB_CORE_ZONE_STAGE) n = zone_ids(g, pl, "stage", ids, RB_MAX_ZONE);
    else if (lk == RB_CORE_ZONE_HAND) n = zone_ids(g, pl, "hand", ids, RB_MAX_ZONE);
    else if (lk == RB_CORE_ZONE_DISCARD || lk == RB_CORE_ZONE_WAITROOM) n = zone_ids(g, pl, "discard", ids, RB_MAX_ZONE);
    else if (lk == RB_CORE_ZONE_ENERGY || lk == RB_CORE_ZONE_ENERGY_ZONE) n = zone_ids(g, pl, "energy", ids, RB_MAX_ZONE);
    else if (lk == RB_CORE_ZONE_LIVE_CARD_ZONE) n = zone_ids(g, pl, "live_card_zone", ids, RB_MAX_ZONE);
    else if (lk == RB_CORE_ZONE_SUCCESS_LIVE_ZONE || lk == RB_CORE_ZONE_SUCCESS_ZONE)
        n = zone_ids(g, pl, "success", ids, RB_MAX_ZONE);
    else if (lk == RB_CORE_ZONE_REVEALED_CARDS) { n = g->n_revealed; for (int i = 0; i < n; i++) ids[i] = g->revealed_cards[i]; }
    else return 1;
    const char *group = rb_cond_str(c, RB_CF_GROUP);
    if (!group) {
        const CondValue *gnv = rb_cond_val(c, RB_CF_GROUP_NAMES);
        if (gnv && gnv->tag == RB_TAG_ARRAY && gnv->arr_n > 0 && gnv->arr[0].tag == RB_TAG_STR)
            group = gnv->arr[0].s;
    }
    int thr = 0; int has_thr = rb_cond_int(c, RB_CF_COUNT, &thr);
    const char *dtype = "card_name";
    const CondValue *dv = rb_cond_val(c, RB_CF_DISTINCT);
    if (dv && dv->tag == RB_TAG_STR && dv->s) dtype = dv->s;
    else {
        const char *gr = rb_cond_str(c, RB_CF_GROUP_REFERENCE);
        if (gr && !strcmp(gr, "different_group_names")) dtype = "group_name";
    }
    if (!strcmp(dtype, "cost")) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, seen, 256);
        if (!seen) return 1;
#else
        int seen[256] = {0};
#endif
        int nd = 0, nf = 0;
        for (int i = 0; i < n; i++) {
            if (group && !rb_card_matches_group_str(ids[i], group)) continue;
            nf++;
            Card cc; if (!rb_decode_card_by_index((uint32_t)ids[i], &cc)) continue;
            int cost = rb_saturate_u8((int)cc.cost + rb_mods_get_cost((RbMods*)&g->mods, ids[i]));
            rb_free_card(&cc);
            if (!seen[cost]) { seen[cost] = 1; nd++; }
        }
        if (has_thr) return eval_operator(nd, rb_cond_str(c, RB_CF_OPERATOR), thr);
        return nd == nf;
    }
    if (!strcmp(dtype, "group_name")) {
        /* card.rs:630-644 — DISTINCT `card.group` values over the pool. The C
           read the RAW `group` record index, which is the empty string on all
           2,639 cards, so this branch counted 0 and every 「異なるグループ名」
           `distinct: group_name` condition was unsatisfiable. Rust keys the
           set on the SERIES-DERIVED group, so rb_card_group_name() is the
           right source; cards whose derived group is empty are skipped, not
           counted (card.rs:634). With a `count`, the gate is seen.len() >= n;
           without one, seen.len() == cards.len() (a collision-free pool). */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(const char *, seen, 64);
        if (!seen) return 1;
#else
        const char *seen[64];
#endif
        int nseen = 0, nf = 0;
        for (int i = 0; i < n; i++) {
            if (ids[i] < 0) continue;
            if (group && !rb_card_matches_group_str(ids[i], group)) continue;
            nf++;
            const char *gn = rb_card_group_name(ids[i]);
            if (!gn || !*gn) continue;
            int dup = 0;
            for (int k = 0; k < nseen; k++) if (!strcmp(seen[k], gn)) { dup = 1; break; }
            if (!dup && nseen < 64) seen[nseen++] = gn;
        }
        if (has_thr) return eval_operator(nseen, rb_cond_str(c, RB_CF_OPERATOR), thr);
        return nseen == nf;
    }
    /* card_name distinct: DISTINCT card names. Rust card.rs:600-603 first
       narrows the pool to the named group, then card.rs:640-658 dedupes; the
       C port counted the whole zone, ignoring the group. */
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, filtered, RB_MAX_ZONE);
    if (!filtered) return 1;
#else
    int filtered[RB_MAX_ZONE];
#endif
    int nf = 0;
    for (int i = 0; i < n; i++) {
        if (ids[i] < 0) continue;
        if (group && !rb_card_matches_group_str(ids[i], group)) continue;
        filtered[nf++] = ids[i];
    }
    int nd = rb_count_distinct_member_name_units(filtered, nf);
    if (has_thr) return eval_operator(nd, rb_cond_str(c, RB_CF_OPERATOR), thr);
    /* Rust with no `count` asks for a collision-free assignment, i.e. every
       card must be able to take a unique name. */
    return nd == nf;
}

/* evaluate_multi_location_condition: mirror card.rs:evaluate_multi_location_condition.
   Handles conditions with multiple locations (locations array). */
int eval_multi_location(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int host_cid = ctx->host_cid;
    const CondValue *locs = rb_cond_val(c, RB_CF_LOCATIONS);
    if (!locs || locs->tag != RB_TAG_ARRAY || locs->arr_n == 0) return 0;
    const char *target = rb_cond_str(c, RB_CF_TARGET);
    const char *ctype = rb_cond_str(c, RB_CF_CARD_TYPE);
    const char *group = rb_cond_str(c, RB_CF_GROUP);
    const CondValue *gv = rb_cond_val(c, RB_CF_GROUP_NAMES);
    if (gv && gv->tag == RB_TAG_ARRAY && gv->arr_n > 0 && gv->arr[0].tag == RB_TAG_STR) group = gv->arr[0].s;
    const char *op = rb_cond_str(c, RB_CF_OPERATOR);
    int thr = 1; rb_cond_int(c, RB_CF_COUNT, &thr);
    int pl = target_player_idx(actor, c);
    /* location.rs:1265-1293 -- 「AにあるカードがBに置かれた」 two-zone
       PLACEMENT shape: the parser encodes it as `location: A` plus
       `locations: [A, B]` with no count / distinct / any_location /
       self_target marker. The union-count fallback below then asks "how many
       cards are in discard ∪ deck", which is ~always >= 1 for any real deck —
       so 花帆 PL!HS-bp8-001-R ab#1 read as permanently true and fired on
       every scan pass with nothing having moved (official QA Q339: it fires
       on an actual REFRESH, i.e. on an actual move). 「置かれた」 is past
       tense about a placement: true only when a card of THIS batch actually
       sits in the destination zone of the condition's owner
       (any_moved_card_in_zone, location.rs:1219-1245). */
    if (locs->arr_n == 2 &&
        rb_cond_val(c, RB_CF_COUNT) == NULL &&
        !cond_distinct_is_set(c) &&
        locs->arr[0].tag == RB_TAG_STR && locs->arr[1].tag == RB_TAG_STR &&
        locs->arr[0].s && locs->arr[1].s) {
        int self_tgt0 = 0, any_loc0 = 0;
        rb_cond_bool(c, RB_CF_SELF_TARGET, &self_tgt0);
        rb_cond_bool(c, RB_CF_ANY_LOCATION, &any_loc0);
        const char *cloc = rb_cond_str(c, RB_CF_LOCATION);
        if (!self_tgt0 && !any_loc0 && cloc && !strcmp(cloc, locs->arr[0].s)) {
            int zone_cards_buf[RB_MAX_ZONE];
            int ncards = zone_ids(g, pl, locs->arr[1].s, zone_cards_buf, RB_MAX_ZONE);
            if (ncards == 0) return 0;
            int batch_ids[RB_MAX_ZONE];
            int nb = rb_cond_moved_batch(ctx, batch_ids, RB_MAX_ZONE);
            if (nb == 0) return 0;
            for (int i = 0; i < nb; i++)
                for (int j = 0; j < ncards; j++)
                    if (batch_ids[i] == zone_cards_buf[j]) return 1;
            return 0;
        }
    }
    /* location.rs:1298-1309 -- 「AかB」 disjunction: with self_target and
       any_location the activating card qualifies from EITHER named zone.
       Without it the code assumed the 「AをBに」 move shape and checked only
       locs[1], so PL!-pb2-038-L counted from exactly one of its two zones. */
    {
        int self_tgt = 0, any_loc = 0;
        rb_cond_bool(c, RB_CF_SELF_TARGET, &self_tgt);
        rb_cond_bool(c, RB_CF_ANY_LOCATION, &any_loc);
        if (self_tgt && any_loc && locs->arr_n == 2) {
            int cid = g->activating_card >= 0 ? g->activating_card : host_cid;
            if (rb_debug_enabled("RB_MOVE_DEBUG"))
                RB_DEBUG_LOG( "[MULTI_ANY] cid=%d act=%d host=%d locs=%u\n",
                        cid, g->activating_card, host_cid, (unsigned)locs->arr_n);
            for (uint32_t i = 0; i < locs->arr_n; i++) {
                if (locs->arr[i].tag != RB_TAG_STR || !locs->arr[i].s) continue;
                int ids[RB_MAX_ZONE];
                int n = zone_ids(g, pl, locs->arr[i].s, ids, RB_MAX_ZONE);
                for (int j = 0; j < n; j++)
                    if (ids[j] == cid) return 1;
            }
            return 0;
        }
    }
    int combined[RB_MAX_ZONE]; int nc = 0;
    for (uint32_t i = 0; i < locs->arr_n; i++) {
        if (locs->arr[i].tag != RB_TAG_STR || !locs->arr[i].s) continue;
        int ids[RB_MAX_ZONE]; int n = zone_ids(g, pl, locs->arr[i].s, ids, RB_MAX_ZONE);
        for (int j = 0; j < n && nc < RB_MAX_ZONE; j++) combined[nc++] = ids[j];
    }
    int matching_ids[RB_MAX_ZONE];
    int nmatch = 0;
    for (int i = 0; i < nc; i++) {
        int cid = combined[i];
        if (ctype && !card_matches_card_type_filter(cid, ctype)) continue;
        if (group && !rb_card_matches_group_str(cid, group)) continue;
        if (nmatch < RB_MAX_ZONE) matching_ids[nmatch++] = cid;
    }
    int matching = nmatch;
    /* location.rs:1330-1389 -- with a distinct marker the combined pool is
       counted by DISTINCT KEY, not card count. The name-distinct arm is
       max_distinct_names (util/predicates.rs:1171-1280): each card contributes
       exactly one of its constituent names, so a duplicate print adds no unit.
       The C helper is the port's name-unit counter (util.c:2309, the twin used
       by effects/state.c for the same `distinct: card_name` key). Without this
       a 5-distinct board plus a duplicate counted 6 and satisfied 「6人以上」
       (parity_required_hearts c_five_plus_duplicate; Rust twin
       distinct_stage_waitroom_members_required_hearts_test.rs:43-50 expects
       no reduction). */
    if (cond_distinct_is_set(c)) {
        const CondValue *dv = rb_cond_val(c, RB_CF_DISTINCT);
        const char *dtype = (dv && dv->tag == RB_TAG_STR && dv->s) ? dv->s : "card_name";
        if (!strcmp(dtype, "card_name") || !strcmp(dtype, "true"))
            matching = rb_count_distinct_member_name_units(matching_ids, nmatch);
    }
    return eval_operator(matching, op, thr);
}

/* Rust GameState::locate_card (core/game_state/abilities/mod.rs:708-748): the
   first zone that physically holds the id, or -1 for "in no zone". The C had no
   twin at all; the moved-card destination filter needs exactly this fact for
   Rust's fixture-world fallback (movement.rs:604-615: an unlocatable id with an
   empty turn log is seeded, not placed, and passes). */
static int card_located_any_zone(const struct GameState *g, int cid) {
    if (!g || cid < 0) return -1;
    for (int pl = 0; pl < 2; pl++) {
        const RbPlayer *P = &g->p[pl];
        for (int i = 0; i < RB_STAGE_SIZE; i++) if (P->stage[i] == cid) return 1;
        for (int i = 0; i < P->hand.n; i++) if (P->hand.cards[i] == cid) return 1;
        for (int i = 0; i < P->discard.n; i++) if (P->discard.cards[i] == cid) return 1;
        for (int i = 0; i < P->live.n; i++) if (P->live.cards[i] == cid) return 1;
        for (int i = 0; i < P->success.n; i++) if (P->success.cards[i] == cid) return 1;
        for (int i = 0; i < P->energy.n; i++) if (P->energy.cards[i] == cid) return 1;
        for (int i = 0; i < P->deck.n; i++) if (P->deck.cards[i] == cid) return 1;
        for (int i = 0; i < P->energy_deck.n; i++) if (P->energy_deck.cards[i] == cid) return 1;
        for (int a = 0; a < RB_STAGE_SIZE; a++)
            for (int i = 0; i < P->under_cards[a].n; i++)
                if (P->under_cards[a].cards[i] == cid) return 1;
    }
    return 0;
}

/* Rust movement.rs:604-670 zone_match for one moved card: the TYPED movement
   fact first (its recorded destination), then the card's current zone, with
   the Discard arm's fixture-world fallback (an unlocatable id and an empty turn
   log means seeding, modifiers.rs:2029-2033 / movement.rs:611-614). The C used
   the physical destination zone ALONE, for the target player only. */
static int moved_dest_zone_match(const struct GameState *g, int cid,
                                 RbCoreZone destination, int is_new_movement) {
    if (cid < 0) return is_new_movement;   /* movement.rs:549-551 anonymous energy */
    /* The TYPED movement fact is consulted only for the preceding-moved shape
       (Rust movement.rs:596-603: `typed_dest` is Some only when
       !is_new_movement). A new-format source+destination watcher must find the
       card in the destination ZONE -- a batch event alone is not enough, which
       is exactly what parity_rules_conditions2 B5n and live_card_zone_movement
       assert. */
    /* QA Q277: for a source+destination watcher, the card must still occupy
       the destination at resolution time (a mid-mill deck refresh invalidates
       it). */
    if (!is_new_movement) {
        for (int j = 0; j < g->n_batch_movements; j++) {
            const RbBatchMovement *m = &g->batch_movements[j];
            if (m->moved_card_id == cid &&
                rb_core_zone_equivalent((RbCoreZone)m->dest_zone, destination))
                return 1;
        }
    }
    switch (destination) {
        case RB_CORE_ZONE_DISCARD:
        case RB_CORE_ZONE_WAITROOM: {
            for (int pl = 0; pl < 2; pl++)
                for (int i = 0; i < g->p[pl].discard.n; i++)
                    if (g->p[pl].discard.cards[i] == cid) return 1;
            return !is_new_movement && card_located_any_zone(g, cid) == 0 &&
                   g->n_batch_movements == 0;
        }
        case RB_CORE_ZONE_STAGE:
            for (int pl = 0; pl < 2; pl++)
                for (int i = 0; i < RB_STAGE_SIZE; i++)
                    if (g->p[pl].stage[i] == cid) return 1;
            return 0;
        case RB_CORE_ZONE_HAND:
            for (int pl = 0; pl < 2; pl++)
                for (int i = 0; i < g->p[pl].hand.n; i++)
                    if (g->p[pl].hand.cards[i] == cid) return 1;
            return 0;
        case RB_CORE_ZONE_ENERGY:
        case RB_CORE_ZONE_ENERGY_ZONE:
            for (int pl = 0; pl < 2; pl++)
                for (int i = 0; i < g->p[pl].energy.n; i++)
                    if (g->p[pl].energy.cards[i] == cid) return 1;
            return 0;
        case RB_CORE_ZONE_DECK:
        case RB_CORE_ZONE_DECK_TOP:
        case RB_CORE_ZONE_DECK_BOTTOM:
            for (int pl = 0; pl < 2; pl++)
                for (int i = 0; i < g->p[pl].deck.n; i++)
                    if (g->p[pl].deck.cards[i] == cid) return 1;
            return 0;
        case RB_CORE_ZONE_LIVE_CARD_ZONE:
            for (int pl = 0; pl < 2; pl++)
                for (int i = 0; i < g->p[pl].live.n; i++)
                    if (g->p[pl].live.cards[i] == cid) return 1;
            return 0;
        case RB_CORE_ZONE_SUCCESS_LIVE_ZONE:
            for (int pl = 0; pl < 2; pl++)
                for (int i = 0; i < g->p[pl].success.n; i++)
                    if (g->p[pl].success.cards[i] == cid) return 1;
            return 0;
        case RB_CORE_ZONE_ENERGY_DECK:
            for (int pl = 0; pl < 2; pl++)
                for (int i = 0; i < g->p[pl].energy_deck.n; i++)
                    if (g->p[pl].energy_deck.cards[i] == cid) return 1;
            return 0;
        case RB_CORE_ZONE_UNDER_MEMBER:
            for (int pl = 0; pl < 2; pl++)
                for (int a = 0; a < RB_STAGE_SIZE; a++)
                    for (int i = 0; i < g->p[pl].under_cards[a].n; i++)
                        if (g->p[pl].under_cards[a].cards[i] == cid) return 1;
            return 0;
        default:
            return 0;
    }
}

/* ── R3f-2: verbatim translation of condition/movement.rs ──
   movement.rs:20-33 `tm_event_matches`, :35-73 `MovedPoolLeg` /
   `MovedPoolEvidence`, :149-184 `preceding_moved_pool_evidence`,
   :301-414 `moved_source_new_format`. Replaces the T2-3 pooling
   approximation (`moved_evidence_add`) with typed, lifetime-scoped evidence
   and the turn-wide typed movement log. */
/* leg mirrors MovedPoolLeg: 0 Ctx, 1 Snapshot, 2 Global, 3 None. */
typedef struct {
    int ids[RB_MAX_RECENTLY_MOVED];
    int n;
    int leg;
    int has_snapshot;
} RbMovedPoolEvidence;

static int rb_tm_event_matches(const RbBatchMovement *m, const char *source_zone,
                               const char *dest_zone, int self_target,
                               int require_self_effect, int target_pl,
                               int empty_src_ok) {
    int src_ok = (empty_src_ok && (!source_zone || !*source_zone)) ||
                 rb_zone_matches_source((RbCoreZone)m->source_zone, source_zone);
    int cause_ok = (self_target && !require_self_effect) ||
                   (m->cause_player_id == target_pl);
    return src_ok && cause_ok &&
           rb_zone_matches_dest((RbCoreZone)m->dest_zone, dest_zone);
}

static RbMovedPoolEvidence rb_preceding_moved_pool_evidence(const RbCondCtx *ctx) {
    RbMovedPoolEvidence ev;
    memset(&ev, 0, sizeof(ev));
    const struct GameState *g = ctx->g;
    ev.has_snapshot = rb_entry_has_trigger_moved_snapshot(g);
    if (ctx->moved_cards && ctx->moved_n > 0) {
        ev.leg = 0; /* Ctx */
        ev.n = ctx->moved_n < RB_MAX_RECENTLY_MOVED ? ctx->moved_n : RB_MAX_RECENTLY_MOVED;
        for (int i = 0; i < ev.n; i++) ev.ids[i] = ctx->moved_cards[i];
        return ev;
    }
    int ec = 0;
    const int16_t *snap = rb_entry_trigger_moved_cards(g, &ec);
    if (ev.has_snapshot) {
        /* Some(ev) is terminal even when empty (A8/D105). */
        ev.leg = 1; /* Snapshot */
        for (int i = 0; i < ec && ev.n < RB_MAX_RECENTLY_MOVED; i++)
            if (snap) ev.ids[ev.n++] = snap[i];
        return ev;
    }
    if (g && g->n_recently_moved > 0) {
        ev.leg = 2; /* Global */
        ev.n = g->n_recently_moved < RB_MAX_RECENTLY_MOVED
                   ? g->n_recently_moved : RB_MAX_RECENTLY_MOVED;
        for (int i = 0; i < ev.n; i++) ev.ids[i] = g->recently_moved[i];
        return ev;
    }
    ev.leg = 3; /* None */
    return ev;
}

static int rb_moved_source_new_format(const RbCondCtx *ctx, const Condition *c,
                                      const char *source_zone, int target_pl,
                                      int *out, int max) {
    const struct GameState *g = ctx->g;
    const char *dest_zone = rb_cond_str(c, RB_CF_DESTINATION);
    int require_self_effect = 0, self_target = 0;
    rb_cond_bool(c, RB_CF_SELF_EFFECT_ONLY, &require_self_effect);
    rb_cond_bool(c, RB_CF_SELF_TARGET, &self_target);
    RbMovedPoolEvidence ev = rb_preceding_moved_pool_evidence(ctx);
    if (ev.n > 0) {
        int from_tm[RB_MAX_RECENTLY_MOVED], n_from_tm = 0;
        int tm_cids[RB_MAX_RECENTLY_MOVED], tm_strict[RB_MAX_RECENTLY_MOVED], n_tm_any = 0;
        for (int i = 0; i < g->n_turn_movements; i++) {
            const RbBatchMovement *m = &g->turn_movements[i];
            int hit = 0;
            for (int k = 0; k < ev.n; k++)
                if (ev.ids[k] == m->moved_card_id) { hit = 1; break; }
            if (!hit) continue;
            if (rb_tm_event_matches(m, source_zone, dest_zone, self_target,
                                    require_self_effect, target_pl, 1) &&
                n_from_tm < RB_MAX_RECENTLY_MOVED)
                from_tm[n_from_tm++] = m->moved_card_id;
            int strict = rb_tm_event_matches(m, source_zone, dest_zone, self_target,
                                             require_self_effect, target_pl, 0);
            int slot = -1;
            for (int k = 0; k < n_tm_any; k++)
                if (tm_cids[k] == m->moved_card_id) { slot = k; break; }
            if (slot >= 0) {
                if (strict) tm_strict[slot] = 1;
            } else if (n_tm_any < RB_MAX_RECENTLY_MOVED) {
                tm_cids[n_tm_any] = m->moved_card_id;
                tm_strict[n_tm_any] = strict;
                n_tm_any++;
            }
        }
        int result[RB_MAX_RECENTLY_MOVED], n_result = 0;
        for (int i = 0; i < ev.n; i++) {
            int cid = ev.ids[i];
            int slot = -1;
            for (int k = 0; k < n_tm_any; k++)
                if (tm_cids[k] == cid) { slot = k; break; }
            int keep;
            if (slot >= 0) {
                keep = tm_strict[slot];
            } else {
                /* M1d gate (movement.rs:359-386): a pooled id with no typed
                   movement fact passes via Snapshot leg, empty turn log, or
                   a live typed batch when no snapshot was recorded. */
                int typed_hit = 0;
                for (int j = 0; j < g->n_batch_movements; j++)
                    if (g->batch_movements[j].moved_card_id == cid) { typed_hit = 1; break; }
                keep = (ev.leg == 1) || (g->n_turn_movements == 0) ||
                       (!ev.has_snapshot && typed_hit);
            }
            if (keep && n_result < RB_MAX_RECENTLY_MOVED)
                result[n_result++] = cid;
        }
        int *chosen = n_from_tm > 0 ? from_tm : result;
        int count = n_from_tm > 0 ? n_from_tm : n_result;
        int copied = 0;
        for (int i = 0; i < count && copied < max; i++) out[copied++] = chosen[i];
        return copied;
    } else if (g->n_turn_movements > 0) {
        int copied = 0;
        for (int i = 0; i < g->n_turn_movements && copied < max; i++) {
            const RbBatchMovement *m = &g->turn_movements[i];
            if (rb_tm_event_matches(m, source_zone, dest_zone, self_target,
                                    require_self_effect, target_pl, 1))
                out[copied++] = m->moved_card_id;
        }
        return copied;
    }
    return 0;
}

/* resolve_moved_cards_source: mirror card.rs:resolve_moved_cards_source.
   Resolves the set of card IDs that satisfy a moved-card condition (preceding_moved or zone transition). */
int resolve_moved_cards_source(const RbCondCtx *ctx, const Condition *c,
                                       int *out_ids, int max, int *out_n) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int host_cid = ctx->host_cid;
    const char *src = rb_cond_str(c, RB_CF_SOURCE);
    const char *dst = rb_cond_str(c, RB_CF_DESTINATION);
    const char *ctype = rb_cond_str(c, RB_CF_CARD_TYPE);
    const char *group = rb_cond_str(c, RB_CF_GROUP);
    const CondValue *gv = rb_cond_val(c, RB_CF_GROUP_NAMES);
    if (gv && gv->tag == RB_TAG_ARRAY && gv->arr_n > 0 && gv->arr[0].tag == RB_TAG_STR) group = gv->arr[0].s;
    int pl = target_player_idx(actor, c);
    int ids[RB_MAX_ZONE]; int n = 0;
    if (rb_cond_zone_from_str(src) == RB_CORE_ZONE_THOSE_CARDS) {
        /* Mirror card.rs: source="those_cards" �� self.those_cards (cards moved by
            the immediately preceding move_cards action). */
        /* Rust card.rs: source="those_cards" resolves from the current
           ConditionContext's moved evidence (ONE shared reader). */
        n = rb_cond_moved_batch(ctx, ids, max < RB_MAX_ZONE ? max : RB_MAX_ZONE);
    } else if (rb_cond_zone_from_str(src) == RB_CORE_ZONE_PRECEDING_MOVED) {
        /* movement.rs:149-184 preceding_moved_pool_evidence. */
        RbMovedPoolEvidence ev = rb_preceding_moved_pool_evidence(ctx);
        n = ev.n < max ? ev.n : max;
        for (int i = 0; i < n; i++) ids[i] = ev.ids[i];
    } else if (dst && *dst) {
        /* movement.rs:214-218,301-414 moved_source_new_format. */
        n = rb_moved_source_new_format(ctx, c, src ? src : "", pl, ids, max < RB_MAX_ZONE ? max : RB_MAX_ZONE);
    } else {
        n = g->n_recently_moved;
        for (int i = 0; i < n && i < RB_MAX_ZONE; i++) ids[i] = g->recently_moved[i];
    }
    /* movement.rs:416-431 restrict_self_target -- when the clause says
       「このメンバー」, the moved set is narrowed to the ACTIVATING card: if it
       is in the set, exactly it; otherwise EMPTY. Applies to every source
       format. Without it a watcher fired for ANY member moving
       (parity_jidou test_other_member_stage_to_waitroom_does_not_trigger_self_
       live_recovery: kasumi recovered a live when another member was baton-
       touched). Rust's activating_card_id is the resolver's session value; the
       C's equivalent identity is g->activating_card, else the current queue
       entry's card, else the host the condition is evaluated for. */
    {
        int st = 0;
        rb_cond_bool(c, RB_CF_SELF_TARGET, &st);
        if (st) {
            int act = g->activating_card;
            if (act < 0 && g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                act = g->queue.entries[g->queue.cur].card_id;
            if (act < 0) act = host_cid;
            int w = 0;
            for (int i = 0; i < n; i++)
                if (ids[i] == act) ids[w++] = ids[i];
            if (rb_debug_enabled("RB_MOVE_DEBUG"))
                RB_DEBUG_LOG( "[RESTRICT_SELF] act=%d moved=%d kept=%d\n", act, n, w);
            n = w;
        }
    }
    /* apply filters */
    int filtered = 0;
    /* card.rs:1901-1909 — the per-candidate filter, verbatim:
     *
     *     let type_ok = card_type.is_empty()
     *         || util::card_matches_type(card_db, cid, Some(card_type));
     *     let has_bh = wants_blade_heart_prop
     *         && card_db.get_card(cid).is_some_and(|c| c.has_blade_heart());
     *     let bh_reject = wants_blade_heart_prop
     *         && ((negate && has_bh) || (!negate && !has_bh));
     *     if !type_ok || bh_reject { return false; }
     *
     * `bh_reject` is a PER-CARD rejection inside the filter, not a negation of
     * the count — which is why card.rs:2013-2022 does NOT flip `passed` when
     * wants_blade_heart_prop is set:
     *     let result = if wants_blade_heart_prop { passed }   // already applied
     *               else if negate { !passed } else { passed };
     *
     * The C had only `ctype` and `group` here. `card_property` and `negation`
     * were dropped, so for a moved-card condition carrying
     * card_property: has_blade_heart + negation (PL!N-pb1-009-R ab#0,
     * 「このターン、ブレードハートを持たないメンバーカードが自分の
     * ライブカード置き場から控え室に置かれている場合」) EVERY moved card passed
     * and the count came out as the raw number that moved. With a blade-heart
     * member leaving the live zone the C therefore drew a card and granted
     * heart03/05/06; Rust filters that card out, count 0 >= 1 fails, and the
     * ability stays silent.
     *
     * check_card_property is NOT the right helper here: it applies `negation`
     * to the ZONE's verdict (card.rs:3117-3124) rather than rejecting a single
     * candidate, which is the different rule. The per-card form below matches
     * card.rs:1903-1906 exactly. */
    const char *mprop = rb_cond_str(c, RB_CF_CARD_PROPERTY);
    int mneg = 0; rb_cond_bool(c, RB_CF_NEGATION, &mneg);
    for (int i = 0; i < n && filtered < max; i++) {
        int cid = ids[i];
        /* movement.rs:549-551: the anonymous energy pseudo-card passes only a
           new-format zone change on energy, and skips every id-dependent
           filter (there is no real card to decode or locate). */
        if (cid < 0) {
            const char *rt = rb_cond_str(c, RB_CF_RESOURCE_TYPE);
            int is_new_movement = rb_cond_zone_from_str(src) != RB_CORE_ZONE_PRECEDING_MOVED;
            if (is_new_movement && rt && !strcmp(rt, "energy"))
                out_ids[filtered++] = cid;
            continue;
        }
        if (ctype && !card_matches_card_type_filter(cid, ctype)) continue;
        if (group && !rb_card_matches_group_str(cid, group)) continue;
        if (mprop && !strcmp(mprop, "has_blade_heart")) {
            Card cc;
            int decoded = rb_decode_card_by_index((uint32_t)cid, &cc);
            int has_bh = decoded ? rb_card_has_blade_heart(&cc) : 0;
            if (decoded) rb_free_card(&cc);
            if ((mneg && has_bh) || (!mneg && !has_bh)) continue;
        }
        if (dst && *dst) {
            /* Rust movement.rs:596-725 (moved_card_passes): the typed movement
               fact first, then the card's current zone, then the Discard arm's
               fixture-world fallback. `is_new_movement` is Rust's
               !is_moved_source(source) (movement.rs:214). */
            int is_new_movement = rb_cond_zone_from_str(src) != RB_CORE_ZONE_PRECEDING_MOVED;
            int dest_match = moved_dest_zone_match(g, cid, rb_core_zone_from_source_str(dst),
                                                   is_new_movement);
            if (rb_debug_enabled("RB_MOVE_DEBUG"))
                RB_DEBUG_LOG( "[MOVED_FILT] cid=%d dst=%s new=%d dest_match=%d "
                        "located=%d n_batch=%d\n", cid, dst, is_new_movement,
                        dest_match, card_located_any_zone(g, cid), g->n_batch_movements);
            if (!dest_match)
                continue;
        }
        out_ids[filtered++] = cid;
    }
    *out_n = filtered;
    return filtered;
}

/* get_count_for_condition: mirror card.rs:get_count_for_condition.
   BULK PORT: card.rs functions 3822-4836
   Mirror zone_len, count_cards_with_filters, count_distinct_in_cards,
   sum_group_hearts_in_stage, sum_group_filtered_zone, count_group_cards_in_cards,
   count_for_player_target, get_count_for_condition, get_count_for_target,
   get_group_card_count, evaluate_resource_condition, and the rest.
   ══════════════════════════════════════════════════════════════════════════╁E*/

/* ── zone_len: count cards/hearts/blades in a zone ── */
static int zone_blade_total(const GameState *g, int pl) {
    const RbPlayer *P = &g->p[pl];
    int total = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++) {
        int cid = P->stage[i];
        if (cid == RB_EMPTY_SLOT) continue;
        Card cc; if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
        int blade = cc.blade;
        int mod = rb_mods_get_blade((RbMods*)&g->mods, cid);
        total += blade + mod;
        rb_free_card(&cc);
    }
    return total;
}
static int zone_len_impl(const GameState *g, int pl, const char *location) {
    const RbPlayer *P = &g->p[pl];
    if (!location || !*location) return 0;
    switch (rb_cond_zone_from_str(location)) {
        case RB_CORE_ZONE_STAGE: return zone_blade_total(g, pl);
        case RB_CORE_ZONE_HAND: return P->hand.n;
        case RB_CORE_ZONE_DECK: return P->deck.n;
        case RB_CORE_ZONE_DISCARD: case RB_CORE_ZONE_WAITROOM: return P->discard.n;
        case RB_CORE_ZONE_ENERGY: case RB_CORE_ZONE_ENERGY_ZONE: return P->energy.n;
        case RB_CORE_ZONE_LIVE_CARD_ZONE: return P->live.n;
        case RB_CORE_ZONE_SUCCESS_LIVE_ZONE: return P->success.n;
        case RB_CORE_ZONE_REVEALED_CARDS: return g->n_revealed;
        default: return 0;
    }
}

/* card.rs:3739-3742 — `normalize_name(card.name).contains(normalize_name(e))`
   OR `card.card_no.contains(e)`. `e` is compared against the card_no string
   UN-normalized, exactly as Rust does it (only the name arm normalizes). */
int card_excluded_by_character(const Card *cc, const char *name) {
    if (!cc || !name) return 0;
    char have[192], want[192];
    rb_card_normalize_name(cc->name ? cc->name : "", have, sizeof have);
    rb_card_normalize_name(name, want, sizeof want);
    if (want[0] && strstr(have, want)) return 1;
    const char *no = rb_card_string(cc->card_no_idx);
    return (no && *no && strstr(no, name)) ? 1 : 0;
}
/* ── count_group_cards_in_cards: card.rs:3713-3765, whole ──
   `group_name` is `group_names.and_then(|g| g.first())` (NULL = no filter,
   because util.rs:816 makes a NULL group match everything), `ct` is
   `get_card_type()` and `exc` is `get_exclude_characters()`. The
   `exclude_characters` arm (card.rs:3736-3750) is the one the earlier
   third-copy twin omitted, and it is a real corpus filter. */
int count_group_cards_in_cards(const int16_t *cards, int n, const char *group_name,
                                      const char *ct, const CondValue *exc) {
    int count = 0;
    for (int i = 0; i < n; i++) {
        int cid = cards[i];
        if (cid == RB_EMPTY_SLOT) continue;
        if (group_name && *group_name && !rb_card_matches_group_str(cid, group_name)) continue;
        if (ct && *ct && !card_matches_card_type_filter(cid, ct)) continue;
        if (exc && exc->tag == RB_TAG_ARRAY) {
            Card cc;
            if (rb_decode_card_by_index((uint32_t)cid, &cc)) {
                int hit = 0;
                for (uint32_t k = 0; k < exc->arr_n && !hit; k++) {
                    const char *e = (exc->arr[k].tag == RB_TAG_STR) ? exc->arr[k].s : NULL;
                    if (e && card_excluded_by_character(&cc, e)) hit = 1;
                }
                rb_free_card(&cc);
                if (hit) continue;
            }
        }
        count++;
    }
    return count;
}

static int count_success_zone_score(const GameState *g, int pl) {
    const RbPlayer *P = &g->p[pl];
    int total = 0;
    for (int i = 0; i < P->success.n; i++) {
        Card cc;
        if (!rb_decode_card_by_index((uint32_t)P->success.cards[i], &cc)) continue;
        int score = (int)cc.score + rb_mods_get_score((RbMods *)&g->mods,
                                                     P->success.cards[i]);
        rb_free_card(&cc);
        if (score < 0) score = 0;
        if (score > 255) score = 255;
        total += score;
        if (total > 255) total = 255;
    }
    return total;
}

/* ── count_for_player_target: count by comparison type ── */
static int count_for_player_target(const RbCondCtx *ctx, int pl, const char *location, const char *comparison_type, const Condition *c) {
    const GameState *g = ctx->g;
    const RbPlayer *P = &g->p[pl];
    int ctk = rb_cond_cmp_type(comparison_type);
    int lk = rb_cond_zone_from_str(location);
    if (ctk == RB_CCT_SCORE) {
        int cheer = pl == 0 ? g->player1_cheer_blade_heart_count
                            : g->player2_cheer_blade_heart_count;
        int bonus = pl == 0 ? g->mods.p1_constant_total_score_bonus
                            : g->mods.p2_constant_total_score_bonus;
        const int *stage = g->stage_hearts_valid[pl] ? g->stage_hearts[pl] : NULL;
        int success = count_success_zone_score(g, pl);

        if (lk == RB_CORE_ZONE_LIVE_CARD_ZONE)
            return rb_live_calculate_score(g, pl, cheer, stage, bonus);
        if (lk == RB_CORE_ZONE_SUCCESS_LIVE_ZONE) {
            int ref_bonus = P->success.n > 0
                ? (pl == 0 ? g->mods.p1_success_zone_score_ref_bonus
                           : g->mods.p2_success_zone_score_ref_bonus)
                : 0;
            return rb_saturate_u8(success + ref_bonus);
        }
        if (!location || !*location) {
            int live = rb_live_calculate_score(g, pl, 0, stage, 0);
            int total = live + success + cheer;
            if (bonus > 0) total += rb_saturate_u8(bonus);
            return rb_saturate_u8(total);
        }
        return 0;
    }
    if (ctk == RB_CCT_COST) {
        int total = 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++) {
            int cid = P->stage[i];
            if (cid == RB_EMPTY_SLOT) continue;
            Card cc; int c = 0;
            if (rb_decode_card_by_index((uint32_t)cid, &cc)) {
                c = cc.cost + rb_mods_get_cost((RbMods*)&g->mods, cid);
                rb_free_card(&cc);
            }
            total += c < 0 ? 0 : c;
        }
        return total;
    }
    if (ctk == RB_CCT_ENERGY) return P->energy.n;
    /* card_count.rs resolve_zone_card_count passes the condition's cost_limit /
       cost_limit_operator into matching_card_ids (card_count.rs:58-71), so each
       candidate card is filtered by cost.or(score) before counting
       (util.rs:1095-1116). The C counted the whole zone, so a score-3 live
       satisfied 「スコア2以下のライブカードがある場合」 (measured F7). */
    if (c) {
        int cl = 0;
        if (rb_cond_int(c, RB_CF_COST_LIMIT, &cl)) {
            const char *cop = rb_cond_str(c, RB_CF_COST_LIMIT_OPERATOR);
            int ids[RB_MAX_ZONE];
            int n = zone_ids(g, pl, location, ids, RB_MAX_ZONE);
            int cnt = 0;
            for (int i = 0; i < n; i++)
                if (rb_card_matches_cost_limit(ids[i], cl, cop)) cnt++;
            return cnt;
        }
    }
    return zone_len_impl(g, pl, location);
}

/* ── get_count_for_target: count for a specific target player ──
 * Mirror engine/src/ability/condition/card.rs:4410-4436
 * `get_count_for_target(&self, condition, target)`.
 *
 * TWO things that body does that the C did not, and both were live defects:
 *
 * 1. `if resource_type == Some("energy") { return player.energy_zone.cards.len() }`
 *    is the FIRST statement (card.rs:4414-4417). It is keyed on
 *    `resource_type`, NOT on `comparison_type`, and it returns the ENERGY-ZONE
 *    LENGTH. The C had no such arm: it forwarded to count_for_player_target,
 *    which only knows `comparison_type == "energy"`, so a condition carrying
 *    `resource_type: "energy"` with NO `comparison_type` and NO `location`
 *    fell through to zone_len_impl(.., NULL), which returns 0.
 *
 * 2. The player comes from the `target` ARGUMENT via
 *    `resolve_condition_player(target)` (card.rs:47-65, :4415/:4418) — the
 *    condition's own `target` field is NOT consulted here. The C called
 *    target_player_idx(actor, c), which reads `target` (falling back to
 *    `scope`) off the CONDITION, and only overrode it when the argument was
 *    literally "opponent". So a call with target == "self" on a condition
 *    whose `target` field says "opponent" counted the OPPONENT.
 *
 * Together those two are the whole of PL!S-bp6-022-L ab#0
 * 「相手のエネルギーが自分より多い場合」, whose wire fields are
 * target=opponent / resource_type=energy / operator=">" /
 * comparison_target=self (verified by decoding the card, not by reading the
 * text). Rust counts the opponent's energy as `count` and self's as the
 * threshold, so 3 > 1 passes and 2 > 2 FAILS. The C computed
 * threshold = zone_len_impl(.., NULL) = 0, so `count > 0` was true at a tie
 * and the card scored on equal energy. */
int get_count_for_target(const RbCondCtx *ctx, const Condition *c, const char *target) {
    const GameState *g = ctx->g;
    int actor = ctx->actor;
    /* card.rs:4415 / :4418 — resolve_condition_player(target): the ARGUMENT
     * decides the seat. "opponent" is the other one; anything else (including
     * "both" and NULL) is the self seat, which `actor` already is. */
    int pl = (rb_target_player_from_str(target) == RB_TARGET_OPPONENT) ? (actor ^ 1) : actor;
    const char *rt = rb_cond_str(c, RB_CF_RESOURCE_TYPE);
    if (rt && !strcmp(rt, "energy")) return g->p[pl].energy.n;
    const char *loc = rb_cond_str(c, RB_CF_LOCATION);
    const char *ct = rb_cond_str(c, RB_CF_COMPARISON_TYPE);
    return count_for_player_target(ctx, pl, loc, ct, c);
}

/* ── get_count_for_condition: main count dispatcher ──
   card.rs:3974-4198. The three sub-helpers Rust splits out of this function
   are split out here too, because each is a different QUANTITY and folding
   them into one branch is what produced the wrong answers:
     total_effective_cost            (card.rs:1101)
     heart_count_at_or_all           (card.rs:3942-3972)
     count_for_preceding_moved_score (card.rs:3902-3933) */
/* count_for_preceding_moved_score (card.rs:3902-3933) is NOT PORTED. Rust
   reads `game_state.moved_cards`; this file has TWO readers of "the cards just
   moved" - g->recently_moved (:3290) and the queue entry's moved_cards via
   rb_entry_trigger_moved_cards - and neither satisfies BOTH clauses of
   PL!S-bp3-008-R: the 2 corpus nodes flipped a live activation that
   tests/test_parity_recover_live.c pins. */
/* heart_count_at_or_all (card.rs:3942-3972): a NAMED position counts only that
   slot and an EMPTY slot counts 0, rather than falling through to the whole
   stage. `idx < 0` means "no position, or a name that is not a slot", which is
   the 「ステージの」 case and counts every member. */
static int cond_heart_group_ok(const GameState *g, const Condition *c, int cid) {
    const CondValue *gv = rb_cond_val(c, RB_CF_GROUP_NAMES);
    if (!gv) return 1;
    if (gv->tag == RB_TAG_STR) return gv->s ? rb_card_matches_group_str(cid, gv->s) : 1;
    if (gv->tag != RB_TAG_ARRAY || gv->arr_n == 0) return 1;
    for (uint32_t i = 0; i < gv->arr_n; i++)
        if (gv->arr[i].tag == RB_TAG_STR && gv->arr[i].s &&
            rb_card_matches_group_str(cid, gv->arr[i].s)) return 1;
    return 0;
}

static int cond_heart_count_at_or_all(const struct GameState *g, int pl, int col, int idx,
                                      const Condition *c) {
    (void)g;
    const RbPlayer *P = &g->p[pl];
    if (idx >= 0 && idx < RB_STAGE_SIZE) {
        int cid = P->stage[idx];
        if (cid == RB_EMPTY_SLOT) return 0;
        if (c && !cond_heart_group_ok(g, c, cid)) return 0;
        Card cc; int v = 0;
        if (rb_decode_card_by_index((uint32_t)cid, &cc)) {
            v = card_base_count_of_colour(&cc, col);
            rb_free_card(&cc);
        }
        return v;
    }
    int total = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++) {
        int cid = P->stage[i];
        if (cid == RB_EMPTY_SLOT) continue;
        if (c && !cond_heart_group_ok(g, c, cid)) continue;
        Card cc;
        if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
        total += card_base_count_of_colour(&cc, col);
        rb_free_card(&cc);
    }
    return total;
}
int get_count_for_condition(const RbCondCtx *ctx, const Condition *c) {
    const GameState *g = ctx->g;
    int actor = ctx->actor;
    const char *loc = rb_cond_str(c, RB_CF_LOCATION);
    const char *target = rb_cond_str(c, RB_CF_TARGET);
    if (!target) target = "self";
    const char *ct = rb_cond_str(c, RB_CF_COMPARISON_TYPE);
    int ct_kind = rb_cond_cmp_type(ct);
    const char *rt = rb_cond_str(c, RB_CF_RESOURCE_TYPE);
    if (ct_kind == RB_CCT_SCORE) {
        /* card.rs:3979-3988 -> card_count.rs:1352-1389
           count_for_preceding_moved_score: 「それがスコアN以上の『X』のライブカード
           の場合」 counts what the PRECEDING step moved/selected, and the count is
           the MINIMUM score over the matching cards (0 when none matched, so the
           comparison fails rather than passing empty). This was left unported,
           so PL!S-bp3-008-R's second half never activated energy
           (parity_recover_live b: energy stayed at 2). The pool precedence is
           resolve_moved_cards_source's own (movement.rs:138-184). */
        const char *msrc = rb_cond_str(c, RB_CF_SOURCE);
        if (rb_cond_zone_from_str(msrc) == RB_CORE_ZONE_PRECEDING_MOVED) {
            int moved[RB_MAX_ZONE]; int n_moved_pool = 0;
            resolve_moved_cards_source(ctx, c, moved, RB_MAX_ZONE, &n_moved_pool);
            int matched_min = -1;
            for (int i = 0; i < n_moved_pool; i++) {
                int cid = moved[i];
                if (cid < 0) continue;
                if (!cond_matches_groups_and_type(g, c, cid)) continue;
                Card cc;
                if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
                int sc = (int)cc.score;
                rb_free_card(&cc);
                if (matched_min < 0 || sc < matched_min) matched_min = sc;
            }
            if (rb_debug_enabled("RB_MOVE_DEBUG"))
                RB_DEBUG_LOG( "[SCORE_PRE_MOVED] pool_n=%d min=%d\n", n_moved_pool, matched_min);
            return matched_min < 0 ? 0 : matched_min;
        }
        int total = get_count_for_target(ctx, c, target);
        const char *scope = resolve_target_for_scope(c);
        if (scope && rb_target_player_from_str(scope) == RB_TARGET_BOTH &&
            !rb_cond_str(c, RB_CF_COMPARISON_TARGET)) {
            total += get_count_for_target(ctx, c, "opponent");
        }
        return rb_saturate_u8(total);
    }
    if (ct_kind == RB_CCT_COST) {
        /* card_count.rs:1697-1703 -> count_for_preceding_moved_cost (:1401-1428):
           a cost comparison with source=preceding_moved / previous_moved_cards
           reads the MIN effective cost among the matching moved cards (0 when
           none matched), NOT a zone sum or max. Mari bp7's 「それがコスト10以上の
           メンバーカードの場合」 uses this to grant heart02+heart05. */
        const char *msrc = rb_cond_str(c, RB_CF_SOURCE);
        if (rb_cond_zone_from_str(msrc) == RB_CORE_ZONE_PRECEDING_MOVED) {
            int moved[RB_MAX_ZONE]; int n_moved_pool = 0;
            resolve_moved_cards_source(ctx, c, moved, RB_MAX_ZONE, &n_moved_pool);
            int matched_min = -1;
            for (int i = 0; i < n_moved_pool; i++) {
                int cid = moved[i];
                if (cid < 0) continue;
                if (!cond_matches_groups_and_type(g, c, cid)) continue;
                int cost1 = cond_total_effective_cost(g, &cid, 1);
                if (matched_min < 0 || cost1 < matched_min) matched_min = cost1;
            }
            return matched_min < 0 ? 0 : matched_min;
        }
        /* card.rs:3989-4008 — an ABSENT or `revealed_cards` location sums the
           EFFECTIVE cost of the revealed cards, card_type-filtered. 10 corpus
           nodes carry location revealed_cards; the old body had only a `stage`
           arm and fell through to a plain zone LENGTH for the rest, so
           「公開したカードのコストの合計」 counted CARDS. */
        if (!loc || rb_cond_zone_from_str(loc) == RB_CORE_ZONE_REVEALED_CARDS) {
            int keep[RB_MAX_ZONE]; int nk = 0;
            const char *cardtype = rb_cond_str(c, RB_CF_CARD_TYPE);
            for (int i = 0; i < g->n_revealed && nk < RB_MAX_ZONE; i++) {
                int cid = g->revealed_cards[i];
                if (cardtype && *cardtype && !card_matches_card_type_filter(cid, cardtype)) continue;
                keep[nk++] = cid;
            }
            /* card.rs:4002-4014 -- when a preceding move_cards consumed the
               reveal (小鈴 pattern: branch 1 moves the card out of
               revealed_cards, branch 4 checks the SAME card's cost), the
               revealed pool is empty and Rust falls back to `self.moved_cards`
               (the resolver-owned per-resolution list, C: resolution_moved).
               Without it the second clause compared 0 against the chosen
               number and fired for every card. */
            if (nk == 0 && loc && rb_cond_zone_from_str(loc) == RB_CORE_ZONE_REVEALED_CARDS) {
                int n_moved = rb_resolver_moved_count(g);
                const int16_t *moved = rb_resolver_moved_cards(g, NULL);
                for (int i = 0; i < n_moved && nk < RB_MAX_ZONE; i++) {
                    int cid = moved[i];
                    if (cardtype && *cardtype && !card_matches_card_type_filter(cid, cardtype)) continue;
                    keep[nk++] = cid;
                }
            }
            return cond_total_effective_cost(g, keep, nk);
        }
        /* card.rs:4015-4048 — comparison_target "self" asks for the MAXIMUM
           matching cost so the caller can compare one member's cost against
           another's. 7 corpus nodes; the old body summed the stage for these
           too, so 「このメンバーよりコストの大きいメンバー」 compared a SUM
           against a single card. */
        const char *ctgt = rb_cond_str(c, RB_CF_COMPARISON_TARGET);
        if (rb_target_player_from_str(ctgt) == RB_TARGET_SELF) {
            int pl = resolve_target_player(actor, c);
            int ids[RB_MAX_ZONE];
            int n = zone_ids(g, pl, loc, ids, RB_MAX_ZONE);
            int excl = -1;
            int excl_flag = 0; rb_cond_bool(c, RB_CF_EXCLUDE_SELF, &excl_flag);
            if (excl_flag && g->activating_card >= 0) excl = g->activating_card;
            int max_cost = 0;
            for (int i = 0; i < n; i++) {
                if (ids[i] == RB_EMPTY_SLOT || ids[i] == excl) continue;
                if (!cond_matches_groups_and_type(g, c, ids[i])) continue;
                Card cc;
                if (!rb_decode_card_by_index((uint32_t)ids[i], &cc)) continue;
                int printed = cc.cost;
                rb_free_card(&cc);
                int v = rb_effective_stat((uint8_t)printed,
                                          (int16_t)rb_mods_get_cost((RbMods *)&g->mods, ids[i]));
                if (v > max_cost) max_cost = v;
            }
            return max_cost;
        }
        /* card.rs:4053-4086 — every other named location SUMS, filtered by
           group_names (`.any()`, not `.first()`) and card_type. */
        int pl = target_player_idx(actor, c);
        if (rb_target_player_from_str(target) == RB_TARGET_OPPONENT) pl = actor ^ 1;
        {
            const RbPlayer *P = &g->p[pl];
            int keep[RB_MAX_ZONE]; int nk = 0;
            if (!loc || rb_cond_zone_from_str(loc) == RB_CORE_ZONE_STAGE) {
                for (int i = 0; i < RB_STAGE_SIZE; i++) {
                    int cid = P->stage[i];
                    if (cid == RB_EMPTY_SLOT) continue;
                    if (!cond_matches_groups_and_type(g, c, cid)) continue;
                    keep[nk++] = cid;
                }
            } else {
                int ids[RB_MAX_ZONE];
                int n = zone_ids(g, pl, loc, ids, RB_MAX_ZONE);
                for (int i = 0; i < n; i++) {
                    if (ids[i] == RB_EMPTY_SLOT) continue;
                    if (!cond_matches_groups_and_type(g, c, ids[i])) continue;
                    keep[nk++] = ids[i];
                }
            }
            return cond_total_effective_cost(g, keep, nk);
        }
    }
    if (rt && !strcmp(rt, "hand_count")) {
        int pl = target_player_idx(actor, c);
        if (rb_target_player_from_str(target) == RB_TARGET_OPPONENT) pl = actor ^ 1;
        return g->p[pl].hand.n;
    }
    if (rt && strncmp(rt, "heart", 5) == 0) {
        int pl = target_player_idx(actor, c);
        if (rb_target_player_from_str(target) == RB_TARGET_OPPONENT) pl = actor ^ 1;
        char clean[16]; int k = 0;
        for (const char *s = rt; *s && k < 15; s++) if (*s != '_') clean[k++] = *s;
        clean[k] = 0;
        int col = rb_parse_heart_color(clean);
        int idx = stage_index_of_position(rb_cond_str(c, RB_CF_POSITION));
        return cond_heart_count_at_or_all(g, pl, col, idx, c);
    }
    if (rt && !strcmp(rt, "surplus_heart")) return count_surplus_heart(ctx, c, target);
    if (rt && !strcmp(rt, "energy")) {
        int pl = target_player_idx(actor, c);
        if (rb_target_player_from_str(target) == RB_TARGET_OPPONENT) pl = actor ^ 1;
        return g->p[pl].energy.n;
    }
    if (loc) {
        int pl = target_player_idx(actor, c);
        if (rb_target_player_from_str(target) == RB_TARGET_OPPONENT) pl = actor ^ 1;
        /* card_count.rs:1651-1679 -- a comparison condition that names
           `characters` against a location counts the MATCHING cards, not the
           raw zone length, and prefers the cards the preceding effect moved
           ("これにより「桜内梨子」か「渡辺曜」を手札に加えた場合"). Without
           this, any non-empty hand satisfied count>=1 and PL!S-bp7-001-R
           granted +2 blade for a recovered 高坂穂乃果. */
        const CondValue *chars = rb_cond_val(c, RB_CF_CHARACTERS);
        if (chars && chars->tag == RB_TAG_ARRAY && chars->arr_n > 0) {
            const char *names[16]; int n_names = 0;
            for (uint32_t k = 0; k < chars->arr_n && n_names < 16; k++)
                if (chars->arr[k].tag == RB_TAG_STR && chars->arr[k].s)
                    names[n_names++] = chars->arr[k].s;
            int ids[RB_MAX_ZONE]; int n = 0;
            int n_moved = rb_resolver_moved_count(g);
            const int16_t *moved = rb_resolver_moved_cards(g, NULL);
            if (n_moved > 0) {
                for (int i = 0; i < n_moved && i < RB_MAX_ZONE; i++)
                    ids[n++] = moved[i];
            } else {
                n = zone_ids(g, pl, loc, ids, RB_MAX_ZONE);
            }
            int matching = 0;
            for (int i = 0; i < n; i++)
                if (rb_card_matches_characters(ids[i], names, n_names)) matching++;
            if (rb_debug_enabled("RB_MOVE_DEBUG"))
                RB_DEBUG_LOG( "[CHAR_COUNT] loc='%s' nmoved=%d n=%d matching=%d names0='%s'\n",
                        loc, n_moved, n, matching, n_names ? names[0] : "-");
            return matching;
        }
        /* Through count_for_player_target so the condition's cost_limit is
           applied (card_count.rs:58-71) -- this branch used to return the raw
           zone length, which made F7's score-3 live satisfy score<=2. */
        return count_for_player_target(ctx, pl, loc, NULL, c);
    }
    /* card.rs:4156-4170 — with no location, a non-empty revealed set is the
       FALLBACK source and its effective costs are the count. 597 corpus nodes
       carry no location at all and the old body answered 0 for every one. */
    if (g->n_revealed > 0) return cond_total_effective_cost(g, g->revealed_cards, g->n_revealed);
    return 0;
}

/* ── sum_group_hearts_in_stage: card.rs:3667-3688 ──
   BASE heart count only (Rust reads `card.base_heart`, with no fallback to
   need_heart), summed over the stage cards the group filter admits.
   `group_name == NULL` is Rust's `None`, which util.rs:816 makes match all. */
static int sum_group_hearts_in_stage(const struct GameState *g, int pl, const char *group_name) {
    const RbPlayer *P = &g->p[pl];
    int total = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++) {
        int cid = P->stage[i];
        if (cid == RB_EMPTY_SLOT) continue;
        if (group_name && *group_name && !rb_card_matches_group_str(cid, group_name)) continue;
        Card cc; if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
        int base = 0;
        for (int h = 0; h < cc.num_base && h < cc.n_hearts; h++) base += cc.heart_count[h];
        rb_free_card(&cc);
        total += base;
    }
    return total;
}
/* ── sum_group_filtered_zone: card.rs:3693-3711 ──
   One per-card value over a zone list, gated on card_type then group. The two
   call sites (card.rs:4346 / :4357) differ only in the value: NEED heart count
   for the live-card zone, printed score for the success-live zone. */
enum { ZV_NEED_HEARTS = 0, ZV_SCORE = 1 };
static int sum_group_filtered_zone(const int16_t *cards, int n, const char *ct,
                                   const char *group_name, int value_kind) {
    int total = 0;
    for (int i = 0; i < n; i++) {
        int cid = cards[i];
        if (cid == RB_EMPTY_SLOT) continue;
        if (ct && *ct && !card_matches_card_type_filter(cid, ct)) continue;
        if (group_name && *group_name && !rb_card_matches_group_str(cid, group_name)) continue;
        Card cc; if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
        if (value_kind == ZV_SCORE) {
            total += cc.score;
        } else {
            int from = cc.num_base + cc.num_blade;
            for (int h = from; h < from + cc.num_need && h < cc.n_hearts; h++)
                total += cc.heart_count[h];
        }
        rb_free_card(&cc);
    }
    return total;
}
/* Mirror Condition::filter_subset + matching_card_ids' card_property/negation
   re-application (core/card/condition.rs:1436-1463, ability/condition/
   card_count.rs:1005-1032). Used by get_group_card_count's preceding-moved
   arm, whose earlier count_group_cards_in_cards twin only checked group,
   card_type and exclude_characters: it silently ignored cost_limit,
   cost_limit_operator and card_property, so 「それらの中にコスト9以上の
   ブレードハートを持たない『虹ヶ咲』のメンバーカードがある場合」
   (PL!N-bp8-030-L Stay ab#1) scored +1 off ANY moved 虹ヶ咲 member. */
static void cond_group_moved_build_filter(const Condition *c, const char *ct,
                                          const char *group_name, RbCardFilter *f) {
    memset(f, 0, sizeof *f);
    const char *fct = ct ? ct : rb_cond_str(c, RB_CF_CARD_TYPE);
    if (fct && *fct) snprintf(f->card_type, sizeof f->card_type, "%s", fct);
    if (group_name && *group_name) {
        snprintf(f->group, sizeof f->group, "%s", group_name);
        f->has_group = 1;
    }
    int cl = 0;
    if (rb_cond_int(c, RB_CF_COST_LIMIT, &cl)) {
        f->has_cost_limit = 1;
        f->cost_limit = cl;
        const char *cop = rb_cond_str(c, RB_CF_COST_LIMIT_OPERATOR);
        if (!cop) cop = rb_cond_str(c, RB_CF_OPERATOR);
        if (cop && *cop) snprintf(f->cost_op, sizeof f->cost_op, "%s", cop);
    }
    /* Condition::filter_subset carries these four CSV-joined list fields. */
    const char *keys[4] = { "characters", "exclude_characters",
                            "exclude_group_names", "card_names" };
    char *dst[4] = { f->characters, f->exclude_characters,
                     f->exclude_group_names, NULL };
    for (int k = 0; k < 4; k++) {
        const CondValue *v = find_val(c, keys[k]);
        if (!v || v->tag != RB_TAG_ARRAY || v->arr_n == 0) continue;
        if (k == 3) {
            uint32_t j = 0;
            for (uint32_t i = 0; i < v->arr_n && j < 8; i++)
                if (v->arr[i].tag == RB_TAG_STR && v->arr[i].s && *v->arr[i].s)
                    snprintf(f->name_fragments[j++], sizeof f->name_fragments[0], "%s", v->arr[i].s);
            f->n_name_fragments = (int)j;
        } else {
            size_t off = 0, cap = (k < 2) ? sizeof f->characters : sizeof f->exclude_group_names;
            char *buf = dst[k];
            for (uint32_t i = 0; i < v->arr_n && off + 1 < cap; i++) {
                if (v->arr[i].tag != RB_TAG_STR || !v->arr[i].s || !*v->arr[i].s) continue;
                if (off) buf[off++] = ',';
                for (const char *s = v->arr[i].s; *s && off + 1 < cap; s++) buf[off++] = *s;
            }
            buf[off] = '\0';
            if (k == 0) f->has_characters = (off > 0);
            if (k == 1) f->has_exclude_characters = (off > 0);
        }
    }
    const char *cp = rb_cond_str(c, RB_CF_CARD_PROPERTY);
    if (cp && *cp) {
        snprintf(f->card_property, sizeof f->card_property, "%s", cp);
        int neg = 0;
        if (rb_cond_bool(c, RB_CF_NEGATION, &neg)) f->negation = neg;
    }
}

/* ── get_group_card_count: card.rs:4333-4433, whole ──
   The card set this produces is NOT this branch's `zone_ids` scan, and that is
   the whole reason the count could not be bolted on before: it has an
   aggregate arm, a preceding-moved arm, a multi-`locations` arm, a
   `position`-conditional stage default and an `exclude_characters` filter,
   none of which the branch-local scan had. `self.moved_cards` is always empty
   in the C (there is no ConditionContext to carry it), so the moved-source
   fallback at card.rs:4375-4384 is the only arm that can run. */
int get_group_card_count(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    const char *target = rb_cond_str(c, RB_CF_TARGET); if (!target) target = "self";
    int pl = target_player_idx(actor, c);
    /* `group_names.and_then(|g| g.first())`: an ABSENT or EMPTY list is None,
       which filters nothing. cond_first_group_name already collapses both. */
    const char *group_name = cond_first_group_name(c);
    const char *ct = rb_cond_str(c, RB_CF_CARD_TYPE);
    const CondValue *exc = rb_cond_val(c, RB_CF_EXCLUDE_CHARACTERS);
    const char *agg = rb_cond_str(c, RB_CF_AGGREGATE);

    if (agg && !strcmp(agg, "total")) {
        const char *loc = rb_cond_str(c, RB_CF_LOCATION); if (!loc) loc = "";
        const RbPlayer *P = &g->p[pl];
        switch (zone_kind(loc)) {
            case ZK_STAGE:        return sum_group_hearts_in_stage(g, pl, group_name);
            case ZK_LIVE:         return sum_group_filtered_zone(P->live.cards, P->live.n,
                                                    ct, group_name, ZV_NEED_HEARTS);
            case ZK_SUCCESS_LIVE: return sum_group_filtered_zone(P->success.cards, P->success.n,
                                                    ct, group_name, ZV_SCORE);
            default:              return 0;
        }
    }

    /* card.rs:4371-4386 — the moved-source path replaces the zone entirely.
       `super::is_moved_source` accepts BOTH spellings, which is why this test
       is written out rather than compared against one literal. */
    const char *src = rb_cond_str(c, RB_CF_SOURCE);
    if (rb_cond_zone_from_str(src) == RB_CORE_ZONE_PRECEDING_MOVED) {
        int moved[RB_MAX_ZONE]; int n = 0;
        int ec = 0;
        const int16_t *ev = rb_entry_trigger_moved_cards(g, &ec);
        if (ev && ec > 0 && g->n_recently_moved == 0) {
            for (int i = 0; i < ec && i < RB_MAX_ZONE; i++) moved[n++] = ev[i];
        } else {
            for (int i = 0; i < g->n_recently_moved && i < RB_MAX_ZONE; i++)
                moved[n++] = g->recently_moved[i];
        }
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(RbCardFilter, f);
        RbCardFilter *fp = f;
#else
        RbCardFilter f_local;
        RbCardFilter *fp = &f_local;
#endif
        if (!fp) return 0;
        cond_group_moved_build_filter(c, ct, group_name, fp);
        (void)exc;
        return rb_count_matching_filter(fp, moved, n);
    }

    /* card.rs:4390-4399 — two or more `locations` are summed zone by zone. */
    const CondValue *locs = rb_cond_val(c, RB_CF_LOCATIONS);
    if (locs && locs->tag == RB_TAG_ARRAY && locs->arr_n >= 2) {
        int total = 0;
        int ids[RB_MAX_ZONE];
        int16_t ids16[RB_MAX_ZONE];
        for (uint32_t i = 0; i < locs->arr_n; i++) {
            const char *l = (locs->arr[i].tag == RB_TAG_STR) ? locs->arr[i].s : NULL;
            if (!l) continue;
            int n = zone_ids(g, pl, l, ids, RB_MAX_ZONE);
            for (int k = 0; k < n; k++) ids16[k] = (int16_t)ids[k];
            total += count_group_cards_in_cards(ids16, n, group_name, ct, exc);
        }
        return total;
    }

    /* card.rs:4401-4408 — an absent/empty location becomes "stage" ONLY when
       `position` is set (「センターエリアにμ'sのメンバーがいる場合」 infers
       the zone from the position). */
    const char *loc = rb_cond_str(c, RB_CF_LOCATION); if (!loc) loc = "";
    if (!*loc && rb_cond_str(c, RB_CF_POSITION)) loc = "stage";
    const RbPlayer *P = &g->p[pl];
    switch (zone_kind(loc)) {
        case ZK_STAGE:        return count_group_cards_in_cards(P->stage, RB_STAGE_SIZE,
                                                    group_name, ct, exc);
        case ZK_HAND:         return count_group_cards_in_cards(P->hand.cards, P->hand.n,
                                                    group_name, ct, exc);
        case ZK_DISCARD:
        case ZK_WAITROOM:     return count_group_cards_in_cards(P->discard.cards, P->discard.n,
                                                    group_name, ct, exc);
        case ZK_LIVE:         return count_group_cards_in_cards(P->live.cards, P->live.n,
                                                    group_name, ct, exc);
        case ZK_SUCCESS_LIVE: return count_group_cards_in_cards(P->success.cards, P->success.n,
                                                    group_name, ct, exc);
        case ZK_ENERGY:       return count_group_cards_in_cards(P->energy.cards, P->energy.n,
                                                    group_name, ct, exc);
        default:              return 0;
    }
}

/* ── evaluate_resource_condition: resource counting conditions ── */
/* Mirror Card::total_hearts (core/card.rs:4453-4461): base_heart.values_sum()
   when the card prints base hearts, else need_heart.values_sum(). A card that
   prints neither contributes 0 — the previous port returned -1 here and every
   aggregate added it unchecked, so one heartless member made the running total
   go DOWN. Rust cannot express that state at all, because total_hearts() is a
   u8 that returns 0. */
/* Rule 2.9 / 2.11: a member's hearts are its printed heart icons, a live
   card's are its need hearts -- the two sums this chooses between. */
static int card_total_hearts(const Card *cc) {
    if (cc->num_base > 0) {
        int t = 0;
        for (int i = 0; i < cc->num_base && i < cc->n_hearts; i++) t += cc->heart_count[i];
        return t;
    }
    int t = 0;
    int from = cc->num_base + cc->num_blade;
    for (int i = from; i < from + cc->num_need && i < cc->n_hearts; i++) t += cc->heart_count[i];
    return t;
}
/* get_card_total_hearts DELETED. Its only caller was eval_group_aggregate,
   itself a third copy of card.rs:409 check_aggregate_total that read two
   fields the wire never carries; the shared twin replaced both. The
   colour-restricted per-card sum it did now lives, in the form Rust actually
   uses, inside check_aggregate_total_at (card.rs:474-505) and
   sum_group_hearts_in_stage (card.rs:3667-3688). */

/* Rule 8.3.16.1: surplus is what remains of the owned hearts once every live
   card's need hearts are satisfied; 8.3.16.1.1 treats the wildcard as any
   colour, 8.3.16.1.2 spends the hearts that satisfy each live. */
static int count_surplus_heart(const RbCondCtx *ctx, const Condition *c, const char *target) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int pl = target_player_idx(actor, c);
    if (rb_target_player_from_str(target) == RB_TARGET_OPPONENT) pl = actor ^ 1;
    /* card_count.rs:1788-1834, IN ORDER:
         1. delta=true reads the count LOST by the preceding action,
         2. after live clearance the stored snapshot count is preferred over a
            runtime recalculation (it includes yell ALL hearts filling gaps),
         3. only then the fallback loop below.
       The C had only (3), so a surplus-gated ability never fired even when the
       live-clearance snapshot said the surplus was there
       (parity_search_reorder rt/surplus1_*: no look prompt at all). */
    if (cond_truthy_field(c, "delta"))
        return g->last_surplus_loss_count[pl];
    /* card_count.rs:1826-1842 -- when the clause names heart_colors (Q174:
       La Bella Patria's 「heart04が1個以上余っている…」), the count is the
       PER-COLOUR surplus from the performance snapshot, not the scalar total.
       ALL hearts are consumed filling deficits and do not contribute to a
       coloured surplus, so the scalar is a different quantity. */
    const CondValue *hc = rb_cond_val(c, RB_CF_HEART_COLORS);
    int n_hc = (hc && hc->tag == RB_TAG_ARRAY) ? (int)hc->arr_n : 0;
    if (g->live_surplus_ready_this_turn) {
        if (n_hc > 0) {
            /* card_count.rs:1831: newest snapshot for this player in the
               current turn; the list is the whole game's history. */
            for (int si = g->n_snapshots - 1; si >= 0; si--) {
                if (g->snapshots[si].player != pl ||
                    g->snapshots[si].turn != g->turn)
                    continue;
                int total = 0;
                for (int k = 0; k < n_hc; k++) {
                    if (hc->arr[k].tag != RB_TAG_STR || !hc->arr[k].s) continue;
                    int col = rb_parse_heart_color(hc->arr[k].s);
                    if (col >= 0 && col < 8) total += g->snapshots[si].surplus_per_color[col];
                }
                return total;
            }
        }
        int snap = (pl == 0) ? g->self_live_surplus_count
                             : g->opponent_live_surplus_count;
        if (rb_debug_enabled("RB_MOVE_DEBUG"))
            RB_DEBUG_LOG( "[SURPLUS] pl=%d snapshot=%d (ready)\n", pl, snap);
        return snap;
    }
    const RbPlayer *P = &g->p[pl];
    /* card_count.rs:1861-1895 -- the fallback supports colour-specific surplus
       too: per colour, max(0, member base hearts - live/success need hearts). */
    if (n_hc > 0) {
        int total = 0;
        for (int k = 0; k < n_hc; k++) {
            if (hc->arr[k].tag != RB_TAG_STR || !hc->arr[k].s) continue;
            int col = rb_parse_heart_color(hc->arr[k].s);
            int member = 0, needed = 0;
            for (int i = 0; i < RB_STAGE_SIZE; i++) {
                int cid = P->stage[i];
                if (cid == RB_EMPTY_SLOT) continue;
                Card cc;
                if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
                for (int h = 0; h < cc.num_base && h < cc.n_hearts; h++)
                    if ((int)cc.heart_color[h] == col) member += cc.heart_count[h];
                rb_free_card(&cc);
            }
            int zones_n[2] = { P->live.n, P->success.n };
            const int16_t *zones_c[2] = { P->live.cards, P->success.cards };
            for (int z = 0; z < 2; z++) {
                for (int i = 0; i < zones_n[z]; i++) {
                    Card cc;
                    if (!rb_decode_card_by_index((uint32_t)zones_c[z][i], &cc)) continue;
                    int from = cc.num_base + cc.num_blade;
                    for (int h = from; h < from + cc.num_need && h < cc.n_hearts; h++)
                        if ((int)cc.heart_color[h] == col) needed += cc.heart_count[h];
                    rb_free_card(&cc);
                }
            }
            total += (member > needed) ? (member - needed) : 0;
        }
        return total;
    }
    int member = 0, need = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++) {
        int cid = P->stage[i];
        if (cid == RB_EMPTY_SLOT) continue;
        Card cc; if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
        member += card_total_hearts(&cc);
        rb_free_card(&cc);
    }
    for (int i = 0; i < P->live.n; i++) {
        Card cc; if (!rb_decode_card_by_index((uint32_t)P->live.cards[i], &cc)) continue;
        need += card_total_hearts(&cc);
        rb_free_card(&cc);
    }
    for (int i = 0; i < P->success.n; i++) {
        Card cc; if (!rb_decode_card_by_index((uint32_t)P->success.cards[i], &cc)) continue;
        need += card_total_hearts(&cc);
        rb_free_card(&cc);
    }
    int diff = member - need;
    if (rb_debug_enabled("RB_MOVE_DEBUG"))
        RB_DEBUG_LOG( "[SURPLUS] pl=%d member=%d need=%d diff=%d\n",
                pl, member, need, diff);
    return diff < 0 ? 0 : diff;
}

/* ── evaluate_resource_condition: card.rs:4438-4505, whole ──
   Reached from condition.rs:484-489 route_resource_condition ONLY when the
   condition carries a `resource_type`; the alias with no resource_type is a
   card_blade_condition and is NOT this evaluator.
   The match has exactly two arms. Everything else — including the
   hand_count / deck_count / discard_count / live_count / success_count
   spellings this body used to answer with a real zone length — is card.rs:4503
   `_ => 0`, i.e. a ZERO that is then compared, so it fails every positive
   threshold. `compare_counts` is util.rs:2210, so an operator Rust does not
   know resolves to MET; the old body defaulted an absent operator to ">=" and
   then hand-rolled the five comparisons with `>=` as the terminal default. */
static int eval_resource_count(const RbCondCtx *ctx, const Condition *c) {
    const GameState *g = ctx->g;
    int actor = ctx->actor;
    const char *rt = rb_cond_str(c, RB_CF_RESOURCE_TYPE);
    if (!rt) return eval_card_blade(ctx, c);
    int pl = target_player_idx(actor, c);
    const RbPlayer *P = &g->p[pl];
    const char *loc = rb_cond_str(c, RB_CF_LOCATION); if (!loc) loc = "stage";
    const char *op = rb_cond_str(c, RB_CF_OPERATOR);
    int threshold = 1; rb_cond_int(c, RB_CF_COUNT, &threshold);
    int count = 0;
    if (!strcmp(rt, "blade")) {
        /* card.rs:4449-4473 — STAGE only, and `Zone::from_str` gates it, so a
           location naming any other zone contributes nothing at all. Each card
           is `effective_stat(printed blade, blade modifier total)`. */
        if (zone_kind(loc) == ZK_STAGE)
            for (int i = 0; i < RB_STAGE_SIZE; i++) {
                int cid = P->stage[i];
                if (cid == RB_EMPTY_SLOT) continue;
                count += effective_blade(g, cid);
            }
    } else if (!strcmp(rt, "surplus_heart")) {
        /* card.rs:4478-4485 — `delta: true` reads the count saved before the
           preceding step zeroed the surplus, and returns from INSIDE the match,
           so the operator and threshold are compared against that saved figure
           rather than a freshly computed one. */
        if (cond_truthy_field(c, "delta"))
            return compare_counts_op(op, g->last_surplus_loss_count[pl], threshold);
        /* card.rs:4487-4501 — stage `total_hearts()` (base when the card prints
           base hearts, otherwise need) minus the same figure over the live and
           success zones, saturating at zero. The old body summed every printed
           heart section on both sides, which is a different quantity. */
        int heart_total = 0, need = 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++) {
            int cid = P->stage[i];
            if (cid == RB_EMPTY_SLOT) continue;
            Card cc; if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
            heart_total += card_total_hearts(&cc);
            rb_free_card(&cc);
        }
        for (int i = 0; i < P->live.n; i++) {
            Card cc;
            if (rb_decode_card_by_index((uint32_t)P->live.cards[i], &cc)) {
                need += card_total_hearts(&cc);
                rb_free_card(&cc);
            }
        }
        for (int i = 0; i < P->success.n; i++) {
            Card cc;
            if (rb_decode_card_by_index((uint32_t)P->success.cards[i], &cc)) {
                need += card_total_hearts(&cc);
                rb_free_card(&cc);
            }
        }
        count = heart_total - need;
        if (count < 0) count = 0;
    }
    return compare_counts_op(op, count, threshold);
}

/* ── evaluate_card_blade_condition (card.rs:2601) ──
   The subject is the SELECTION (source "selected_cards", the default) or the
   cards that moved this batch (source "preceding_moved"). An empty selection IS
   the self-reference 「このメンバーが持つブレードの数がN以上」 and falls back to
   the ACTIVATING card; no activating card means false. The previous body
   summed the blade of every card in `location` (default stage) instead, which
   is a different set entirely. ── */
static int eval_card_blade(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    (void)actor;
    int ids[RB_MAX_RECENTLY_MOVED]; int n = 0;
    const char *src = rb_cond_str(c, RB_CF_SOURCE);
    if (src && !strcmp(src, "preceding_moved")) {
        for (int i = 0; i < g->n_recently_moved; i++) ids[n++] = g->recently_moved[i];
    } else {
        for (int i = 0; i < g->n_selected_cards; i++) ids[n++] = g->selected_cards[i];
    }
    if (n == 0) {
        if (g->activating_card < 0) return 0;      /* Rust: None => return false */
        ids[n++] = g->activating_card;
    }
    int total = 0;
    for (int i = 0; i < n; i++) total += effective_blade(g, ids[i]);
    int needed = 1;
    if (!rb_cond_int(c, RB_CF_COUNT, &needed)) needed = 1;    /* Rust unwrap_or(1) */
    /* Mirror card_count.rs:940: saturating u8 blade total through
       util::compare_counts (generated operator vocabulary + shared core). */
    const char *op = rb_cond_str(c, RB_CF_OPERATOR);
    int total_u8 = total < 0 ? 0 : total > 255 ? 255 : total;
    return compare_counts_op(op, total_u8, needed);
}





