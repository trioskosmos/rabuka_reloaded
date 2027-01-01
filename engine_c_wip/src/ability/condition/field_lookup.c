/* field_lookup.c — condition field lookup, comparison/zone predicates and
 * zone card-count helpers. Split out of src/ability/condition.c
 * (mega-file split, R3); mirrors condition.rs / card_count.rs helpers.
 */

#include "rabuka_internal.h"
#include "../condition_internal.h"
#include <string.h>
#include <stdlib.h>
#include <stdio.h>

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
        case RB_CORE_ZONE_REVEALED_CARDS: return g->revealed.n;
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
/* Exact upper bound on zone_ids() output for a named location, so callers can
   allocate auto-freed scratch with zero slack and no RB_MAX_ZONE truncation. */
int zone_ids_cap(const struct GameState *g, int pl, const char *loc) {
    if (!g || !loc || pl < 0 || pl > 1) return 0;
    const RbPlayer *P = &g->p[pl];
    switch (rb_core_zone_from_str(loc)) {
        case RB_CORE_ZONE_STAGE: return RB_STAGE_SIZE;
        case RB_CORE_ZONE_HAND: return P->hand.n;
        case RB_CORE_ZONE_ENERGY_DECK: return P->energy_deck.n;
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
        case RB_CORE_ZONE_UNDER_MEMBER: {
            int total = 0;
            for (int s = 0; s < RB_STAGE_SIZE; s++) total += P->under_cards[s].n;
            return total;
        }
        case RB_CORE_ZONE_REVEALED_CARDS: return g->revealed.n;
        case RB_CORE_ZONE_RESOLUTION: return g->resolution.n;
        case RB_CORE_ZONE_RECENTLY_MOVED:
        case RB_CORE_ZONE_PRECEDING_MOVED:
        case RB_CORE_ZONE_THOSE_CARDS:
        case RB_CORE_ZONE_SELECTED_CARDS: return g->recently_moved.n;
        default: return 0;
    }
}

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
            for (int i=0;i<P->hand.n;i++) RB_ZPUSH(P->hand.v[i]);
            break;
        case RB_CORE_ZONE_ENERGY_DECK:
            /* Rust Zone::from_str("energy_deck") is the ENERGY deck, a different
               bag from the main deck (Player.energy_deck). Folding it into
               P->deck made every "the card is in the energy deck" check read the
               wrong zone (measured: parity_jidou_watch2 A2's energy-return leg). */
            for (int i=0;i<P->energy_deck.n;i++) RB_ZPUSH(P->energy_deck.v[i]);
            break;
        case RB_CORE_ZONE_DECK:
        case RB_CORE_ZONE_DECK_TOP:
        case RB_CORE_ZONE_DECK_BOTTOM:
            for (int i=0;i<P->deck.n;i++) RB_ZPUSH(P->deck.v[i]);
            break;
        case RB_CORE_ZONE_DISCARD:
        case RB_CORE_ZONE_WAITROOM:
            for (int i=0;i<P->discard.n;i++) RB_ZPUSH(P->discard.v[i]);
            break;
        case RB_CORE_ZONE_ENERGY:
        case RB_CORE_ZONE_ENERGY_ZONE:
            for (int i=0;i<P->energy.n;i++) RB_ZPUSH(P->energy.v[i]);
            break;
        case RB_CORE_ZONE_LIVE_CARD_ZONE:
            for (int i=0;i<P->live.n;i++) RB_ZPUSH(P->live.v[i]);
            break;
        case RB_CORE_ZONE_SUCCESS_ZONE:
        case RB_CORE_ZONE_SUCCESS_LIVE_ZONE:
            for (int i=0;i<P->success.n;i++) RB_ZPUSH(P->success.v[i]);
            break;
        case RB_CORE_ZONE_UNDER_MEMBER:
            for (int s=0;s<RB_STAGE_SIZE;s++)
                for (int i=0;i<P->under_cards[s].n;i++) RB_ZPUSH(P->under_cards[s].v[i]);
            break;
        case RB_CORE_ZONE_REVEALED_CARDS:
            for (int i=0;i<g->revealed.n;i++) RB_ZPUSH(g->revealed.v[i].card);
            break;
        case RB_CORE_ZONE_RESOLUTION:
            for (int i=0;i<g->resolution.n;i++) RB_ZPUSH(g->resolution.v[i]);
            break;
        case RB_CORE_ZONE_RECENTLY_MOVED:
        case RB_CORE_ZONE_PRECEDING_MOVED:
        case RB_CORE_ZONE_THOSE_CARDS:
        case RB_CORE_ZONE_SELECTED_CARDS:
            for (int i=0;i<g->recently_moved.n;i++) RB_ZPUSH(g->recently_moved.v[i]);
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
    for (int i = 0; i < g->revealed.n && n < max; i++) {
        int cid = g->revealed.v[i].card;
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
            for (int q = 0; q < nreq; q++) if (req[q] == RB_WIRE_HEART_ORANGE) { wanted = 1; break; }
            /* seen[] is indexed by the card-blob colour byte; Orange's wire
               value is 11 and RB_MAX_HEARTS is 8, so a granted orange can
               never occupy a seen[] slot (nor can a printed one — the blob
               stores 11). Rust's `seen` is a HeartColor set, unbounded. */
            if (wanted) { distinct++; }
        }
        rb_free_card(&cc);
    }
    return distinct;
}
