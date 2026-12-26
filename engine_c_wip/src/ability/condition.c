#include "rabuka.h"
#include <string.h>
#include <stdlib.h>
#include <stdio.h>

/* Forward declarations */
static const CondValue *find_val(const Condition *c, const char *key);
static int eval_all_members(const RbCondCtx *ctx, const Condition *c,
                            const char *loc, int infer_from_text,
                            int empty_group_list_fails, int rust_zones_only);
static int eval_card_blade(const RbCondCtx *ctx, const Condition *c);
static int count_surplus_heart(const RbCondCtx *ctx, const Condition *c, const char *target);
static int eval_resource_count(const RbCondCtx *ctx, const Condition *c);
static int comparison_target_count(const RbCondCtx *ctx, const Condition *c, const char *ctype);
static int get_count_for_target(const RbCondCtx *ctx, const Condition *c, const char *target);
static int get_count_for_condition(const RbCondCtx *ctx, const Condition *c);
static int card_excluded_by_character(const Card *cc, const char *name);
static int resolve_moved_cards_source(const RbCondCtx *ctx, const Condition *c,
                                      int *out_ids, int max, int *out_n);
static int check_card_property(const RbCondCtx *ctx, const Condition *c, const char *loc);
static int cond_check_original_blade_filter(const struct GameState *g, const Condition *c, int cid);
static int cond_card_is_member(const Card *cc);
static int cond_check_original_heart_filter(const struct GameState *g, const Condition *c, int cid);
static int cond_heart_type_all_per_card(const struct GameState *g, const Condition *c, int cid);
static int eval_ability_filter_with_card_check(const RbCondCtx *ctx,
                                              const Condition *c, const char *filter);
static int check_distinct_names(const RbCondCtx *ctx, const Condition *c, const char *loc);
static int cond_distinct_is_set(const Condition *c);
static int eval_multi_location(const RbCondCtx *ctx, const Condition *c);
/* Defined further down; declared here because eval_location (Rust
   card.rs:evaluate_location_condition) calls it in the middle of its chain. */
int rb_check_heart_colors(const struct GameState *g, int actor, const Condition *c);
/* Rust entry.conditional_choice home (rules.c); declared here like the twin
   above because condition.c reads it from several evaluators. */
const char *rb_rules_get_conditional_choice(GameState *g);
/* Cluster D. Defined further down, called by the comparison/location twins
   above: card_total_hearts (card.rs:4453-4461), cond_group_names (the
   `group_names.first()` reader), compare_counts_op (util.rs:2210) and
   cond_truthy_field (`all.unwrap_or(false)` over any decoder tag). */
static int card_total_hearts(const Card *cc);
static const CondValue *cond_group_names(const Condition *c);
static int compare_counts_op(const char *op, int actual, int expected);
static int cond_truthy_field(const Condition *c, const char *key);
/* Cluster D helpers, all defined at the foot of this file with the rest of the
   card.rs twins and called from the evaluators above. */
static int cond_no_excess_heart_flag(const struct GameState *g, int pl);
static int resolve_target_player(int actor, const Condition *c);
static int cond_card_printed_cost(const struct GameState *g, int cid);
static int baton_touch_count_for(const struct GameState *g, int pl);
static int cond_matches_groups_and_type(const struct GameState *g, const Condition *c, int cid);
static int cond_heart_count_at_or_all(const struct GameState *g, int pl, int col, int idx);
static int cond_total_effective_cost(const struct GameState *g, const int *ids, int n);
int rb_check_heart_type_all(const struct GameState *g, int actor, const Condition *c, int negation);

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
static int cond_heart_colors(const Condition *c, int *out, int max) {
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
static int card_base_has_colour(const Card *cc, int colour) {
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
#include <stdlib.h>

/* ── field lookup helpers ── */
static const CondValue *find_val(const Condition *c, const char *key) {
    for (uint32_t i = 0; i < c->n_fields; i++) if (!strcmp(c->fields[i].key, key)) return &c->fields[i].v;
    return NULL;
}
/* R2c: fixed-key lookups throughout this file now use the O(1) typed readers
   rb_cond_{str,int,bool,obj,val}(c, RB_CF_*) from card.c. Only the three
   variable-key sites below still use this linear fallback. */
/* Per-card "moved this turn" gate  Emirrors GameState::has_card_moved_this_turn. */
static int card_moved_this_turn(const GameState *g, int cid) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return 0;
    return rb_moved_this_turn_get(g, cid);
}
static int eval_operator(int actual, const char *op, int threshold) {
    /* R2d-3: typed Operator parse (core/card/condition.rs:267). */
    switch (rb_operator_from_str(op)) {
        case RB_OP_GE:  return actual >= threshold;
        case RB_OP_GT:  return actual >  threshold;
        case RB_OP_LTE: return actual <= threshold;
        case RB_OP_LT:  return actual <  threshold;
        case RB_OP_EQ:  return actual == threshold;
        default: break;
    }
    /* Legacy condition-only aliases outside Rust's Operator::from_str. */
    if (op && !strcmp(op, "eq")) return actual == threshold;
    if (op && (!strcmp(op, "!=") || !strcmp(op, "ne"))) return actual != threshold;
    return actual >= threshold;
}

static int target_player_idx(int actor, const Condition *c) {
    const char *t = rb_cond_str(c, RB_CF_TARGET);
    if (!t) t = rb_cond_str(c, RB_CF_SCOPE);
    if (t && !strcmp(t, "opponent")) return actor ^ 1;
    if (t && (!strcmp(t, "both") || !strcmp(t, "either"))) return actor; /* self pass; both handled by caller */
    return actor;
}

/* Rule 4: each name below is one of the game's areas -- stage/member area
   4.4-4.5 (under-cards 4.5.5), live card zone 4.6, energy zone 4.7, main deck
   4.8, energy deck 4.9, success live card zone 4.10, hand 4.11, waitroom
   4.12, resolution zone 4.14. */
static int count_in_zone(const struct GameState *g, int pl, const char *loc) {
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
        default: break;
    }
    /* Legacy condition-only spellings outside Rust's ZoneId table. */
    if (!strcmp(loc, "live")) return P->live.n;
    if (!strcmp(loc, "success")) return P->success.n;
    return 0;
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
static int zone_ids(const struct GameState *g, int pl, const char *loc, int *out, int max) {
    if (!loc || !out || max <= 0) return 0;
    const RbPlayer *P = &g->p[pl];
    int n = 0;
#define RB_ZPUSH(id) do { int _z=(id); if (n < max && _z != RB_EMPTY_SLOT) out[n++] = _z; } while (0)
    /* R2d-3: one typed ZoneId parse + switch (Rust core/types.rs:810). */
    switch (rb_core_zone_from_str(loc)) {
        case RB_CORE_ZONE_STAGE:
            for (int i=0;i<RB_STAGE_SIZE;i++) RB_ZPUSH(P->stage[i]);
            break;
        case RB_CORE_ZONE_STAGE_CENTER:
            RB_ZPUSH(P->stage[1]);
            break;
        case RB_CORE_ZONE_STAGE_LEFT:
            RB_ZPUSH(P->stage[0]);
            break;
        case RB_CORE_ZONE_STAGE_RIGHT:
            RB_ZPUSH(P->stage[2]);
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
        default:
            /* Legacy condition-only spellings outside Rust's ZoneId table. */
            if (!strcmp(loc, "live")) {
                for (int i=0;i<P->live.n;i++) RB_ZPUSH(P->live.cards[i]);
            } else if (!strcmp(loc, "success")) {
                for (int i=0;i<P->success.n;i++) RB_ZPUSH(P->success.cards[i]);
            }
            break;
    }
    /* Unknown / non-zone marker strings resolve to the empty slice, exactly as
       Rust's `None => &[]` / `_ => &[]` arms do. */
#undef RB_ZPUSH
    return n;
}
/* Mirror ability/enums.rs:Zone::from_str — the EXACT accepted spellings, and
   only the seven variants get_group_card_count (card.rs:4409-4432) matches on.
   The shared zone_ids() resolver deliberately accepts MORE spellings than
   Rust does ("live", "success", "main_deck", "center"/"left"/"right" as a
   whole zone), so routing a group count through it resolves zones Rust's
   `None` arm sends to 0. That gap is one of the three differences that made
   the earlier attempts at this count regress. Returns ZK_NONE for `None`. */
enum { ZK_NONE = 0, ZK_STAGE, ZK_HAND, ZK_DISCARD, ZK_WAITROOM,
       ZK_LIVE, ZK_SUCCESS_LIVE, ZK_ENERGY };
static int zone_kind(const char *loc) {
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
static int count_distinct_in_zone(const struct GameState *g, int pl, const char *loc) {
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
static int blade_grant_orange(const struct GameState *g, int pl, int cid, const Card *cc) {
    if (!g || pl < 0 || pl > 1) return 0;
    if (!g->mods.orange_blade_grant[pl]) return 0;
    if (cc->num_blade > 0) return 0;
    if (rb_card_is_live(cid) || rb_card_is_energy(cid)) return 0;
    return cc->cost <= 4;
}
static int count_distinct_heart_types_req(const struct GameState *g, int pl, const char *loc,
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
    if (!strcmp(loc, "revealed_cards") && nreq == 0) {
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
static int count_revealed_blade_holders(const struct GameState *g, int pl,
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
static int orientation_matches_state(const struct GameState *g, int pl, int slot, const char *state);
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
static int zone_count_filtered_ex(const struct GameState *g, int pl, const char *loc, const char *card_type, const char *group, int exclude_cid, int has_cost_limit, int cost_limit, const char *cost_op, const char *state, const Condition *cond){
    int cond_has_chars = 0;
    int cond_has_names = 0;
    if (cond) {
        const CondValue *chv = rb_cond_val(cond, RB_CF_CARD_NAMES);
        cond_has_names = chv && chv->tag == RB_TAG_ARRAY && chv->arr_n > 0;
        chv = rb_cond_val(cond, RB_CF_CHARACTERS);
        cond_has_chars = chv && chv->tag == RB_TAG_ARRAY && chv->arr_n > 0;
    }
    if(!card_type && !group && exclude_cid < 0 && !has_cost_limit && !state && !cond_has_chars && !cond_has_names) return count_in_zone(g,pl,loc);
    /* filter: live_card vs member_card vs energy_card (+ optional group_names,
       + CardFilter.exclude_self). Mirror card.rs:evaluate_location_condition's
       `count_side` closure  Eit filters util::zone_cards(player, location) for
       EVERY zone, so the zone list comes from the shared zone_ids() resolver
       (no per-zone opt-out). */
    int ids[RB_MAX_ZONE];
    int n = zone_ids(g, pl, loc, ids, RB_MAX_ZONE);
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
            if(!strcmp(card_type,"live_card") && is_live) match=1;
            else if(!strcmp(card_type,"member_card") && is_member) match=1;
            else if(!strcmp(card_type,"energy_card") && is_energy) match=1;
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
static int eval_condition_inner_host(const RbCondCtx *ctx, const Condition *c);
/* Defined below (condition.c:~1000) but read by eval_location's
 * `activated_this_turn` arm, which Rust places before every other location
 * predicate (ability/condition/card.rs:2482). */
static int cond_truthy_field(const Condition *c, const char *key);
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
static int check_aggregate_total_at(const RbCondCtx *ctx, const Condition *c,
                                    const char *loc_override);
/* comparison.rs:409 evaluate_all_cost_comparison_condition. */
static int eval_all_cost_comparison(const RbCondCtx *ctx, const Condition *c);
/* util.rs:2210 compare_counts. Declared up here because eval_score
   (state.rs:1150) needs it too and the definition sits far below. */
static int compare_counts_op(const char *op, int actual, int expected);
static int stage_index_of_position(const char *pos);

/* Mirror engine/src/ability/condition/card.rs:resolve_target_for_scope  E   target=="self" with scope=="both" widens the scope to both players. */
static const char *resolve_target_for_scope(const Condition *c) {
    const char *target = rb_cond_str(c, RB_CF_TARGET);
    if (!target) target = "self";
    const char *scope = rb_cond_str(c, RB_CF_SCOPE);
    if (!strcmp(target, "self") && scope && !strcmp(scope, "both")) return "both";
    return target;
}

/* Mirror engine/src/ability/condition/card.rs:evaluate_check_self_condition.
   `check_self` conditions (parser emits them for 「このカードが控え室にある、E   style gates) test whether the ACTIVATING card itself sits in the location
   instead of counting matching cards there.
   Returns -1 (Rust `None`) when the condition is not a check_self condition or
   lacks a resolvable location, so callers fall through to normal evaluation.
   Negation is NOT applied here  Ecallers own negation semantics. */
static int eval_check_self(const RbCondCtx *ctx, const Condition *c) {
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
    if (!strcmp(scope, "both")) {
        for (int p = 0; p < 2 && !present; p++) {
            int n = zone_ids(g, p, loc, ids, RB_MAX_ZONE);
            for (int i = 0; i < n; i++) if (ids[i] == host_cid) { present = 1; break; }
        }
    } else {
        int pl = (!strcmp(scope, "opponent")) ? (actor ^ 1) : actor;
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
            if (getenv("RB_MOVE_DEBUG"))
                fprintf(stderr, "[COMPOUND_DISTINCT] nchild=%u verdict=%d\n",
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
        if (getenv("RB_MOVE_DEBUG")) {
            const Condition *dbg_c = (cv->tag == RB_TAG_OBJVAR || cv->tag == RB_TAG_OBJECT) ? cv->cond : NULL;
            fprintf(stderr, "[COMPOUND_CHILD] i=%u tag=%u cond=%p", i,
                    (unsigned)cv->tag, (void *)dbg_c);
            if (dbg_c)
                for (uint32_t f = 0; f < dbg_c->n_fields; f++)
                    fprintf(stderr, " %s", dbg_c->fields[f].key);
            fprintf(stderr, "\n");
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
static int resource_both_hand_or_energy(const struct GameState *g,
                                        const Condition *c) {
    (void)g;
    const char *rt = rb_cond_str(c, RB_CF_RESOURCE_TYPE);
    if (!rt || (strcmp(rt, "hand_count") && strcmp(rt, "energy"))) return 0;
    const char *tgt = rb_cond_str(c, RB_CF_TARGET);
    const char *scope = rb_cond_str(c, RB_CF_SCOPE);
    return (tgt && !strcmp(tgt, "both")) || (scope && !strcmp(scope, "both"));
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
static int eval_heart_greater_than_all(const RbCondCtx *ctx,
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

static int eval_location(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int host_cid = ctx->host_cid;
    /* Rust evaluates check_self FIRST and short-circuits on it. */
    int cs = eval_check_self(ctx, c);
    if (cs >= 0) return cs;
    const char *movement_source = rb_cond_str(c, RB_CF_SOURCE);
    const char *movement_destination = rb_cond_str(c, RB_CF_DESTINATION);
    int old_movement = movement_source &&
        (!strcmp(movement_source, "preceding_moved") ||
         !strcmp(movement_source, "previous_moved_cards"));
    int new_movement = movement_destination && !old_movement;
    if (old_movement || new_movement) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, moved_ids, RB_MAX_ZONE);
        if (!moved_ids) return 0;
#else
        int moved_ids[RB_MAX_ZONE];
#endif
        int moved_n = 0;
        resolve_moved_cards_source(ctx, c, moved_ids, RB_MAX_ZONE, &moved_n);
        /* card_count.rs:1568-1590 (get_count_for_condition moved arm):
           count MATCHING moved cards -- card_type (and heart_colors)
           filter, not the raw moved total. The unfiltered count made
           kosuzu's "all 3 milled are members" gate pass with a live card
           among the three (3 moved == count 3). */
        const char *mct = rb_cond_str(c, RB_CF_CARD_TYPE);
        /* movement.rs:227-229 / :552-553 — moved_card_passes filters the moved
           pool by group_names[0] (group_names.first()). Fanfare PL!HS-bp6-031-L
           asks 「これにより『みらくらぱーく！』のカードを15枚以上デッキの下に
           置いた場合」: without this filter C counted all 19 waitroom cards
           (14 みらくら + 5 fillers) and granted 3 blades on the 14<15 gate. */
        const char *mgroup = NULL;
        const CondValue *mgv = rb_cond_val(c, RB_CF_GROUP_NAMES);
        if (mgv && mgv->tag == RB_TAG_ARRAY && mgv->arr_n > 0 &&
            mgv->arr[0].tag == RB_TAG_STR) mgroup = mgv->arr[0].s;
        if (!mgroup) mgroup = rb_cond_str(c, RB_CF_GROUP);
        int mhc[RB_MAX_HEARTS]; int nmhc = cond_heart_colors(c, mhc, RB_MAX_HEARTS);
        const CondValue *mchv = rb_cond_val(c, RB_CF_CHARACTERS);
        const char *mnames[16]; int n_mnames = 0;
        if (mchv && mchv->tag == RB_TAG_ARRAY)
            for (uint32_t k = 0; k < mchv->arr_n && n_mnames < 16; k++)
                if (mchv->arr[k].tag == RB_TAG_STR && mchv->arr[k].s)
                    mnames[n_mnames++] = mchv->arr[k].s;
        /* movement.rs:195-202, 559-581 — `moved_card_passes` applies
           card_property (HasBladeHeart / NoBladeHeart) and printed cost_limit
           (default ">=") per candidate. Without these, STAY ab#1's
           「それらの中にコスト9以上のブレードハートを持たない『虹ヶ咲』の
           メンバーカードがある場合」 matched ANY moved 虹ヶ咲 member. */
        const char *mprop = rb_cond_str(c, RB_CF_CARD_PROPERTY);
        int mneg = 0; rb_cond_bool(c, RB_CF_NEGATION, &mneg);
        int wants_bh = mprop && !strcmp(mprop, "has_blade_heart");
        int wants_no_bh = mprop && !strcmp(mprop, "no_blade_heart");
        int mcl = 0, has_mcl = rb_cond_int(c, RB_CF_COST_LIMIT, &mcl);
        const char *mclop = rb_cond_str(c, RB_CF_COST_LIMIT_OPERATOR);
        if (!mclop) mclop = ">=";
        int matched = 0;
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, matched_ids, RB_MAX_ZONE);
        if (!matched_ids) return 0;
#else
        int matched_ids[RB_MAX_ZONE];
#endif
        int matched_n = 0;
        for (int i = 0; i < moved_n; i++) {
            int cid = moved_ids[i];
            /* The anonymous energy pseudo-card already passed the moved-source
               filter (movement.rs:549-551); it carries no card to type/heart
               check, so it counts as one matching moved card. */
            if (cid < 0) { matched++; continue; }
            if (mct && *mct && !card_matches_card_type_filter(cid, mct)) continue;
            if (mgroup && *mgroup && !rb_card_matches_group_str(cid, mgroup)) continue;
            if ((mprop && *mprop) || has_mcl) {
                Card cc;
                const Card *pc = rb_decode_card_by_index((uint32_t)cid, &cc) ? &cc : NULL;
                int ok = 1;
                if (mprop && *mprop)
                    ok = rb_check_card_property(mprop, wants_no_bh ? 0 : mneg, pc);
                if (ok && has_mcl) {
                    /* movement.rs:570-578 — printed DB cost, NOT modified cost. */
                    int printed = pc ? pc->cost : 0;
                    ok = rb_compare_counts(mclop, printed, mcl);
                }
                if (pc) rb_free_card(&cc);
                if (!ok) continue;
            }
            if (nmhc > 0) {
                /* heart filter via per-colour membership on the printed set */
                Card cc;
                if (rb_decode_card_by_index((uint32_t)cid, &cc)) {
                    int hit = 0;
                    for (int h = 0; h < cc.n_hearts && !hit; h++)
                        for (int q = 0; q < nmhc; q++)
                            if ((int)cc.heart_color[h] == mhc[q] && cc.heart_count[h] > 0) { hit = 1; break; }
                    rb_free_card(&cc);
                    if (!hit) continue;
                }
            }
            if (n_mnames > 0 && !rb_card_matches_characters(cid, mnames, n_mnames)) continue;
            matched++;
            if (matched_n < RB_MAX_ZONE) matched_ids[matched_n++] = cid;
        }
        /* movement.rs:250-267 -- unit:"types" counts DISTINCT blade-heart
           COLOURS among the moved member cards (「…の中に2種類以上のブレード
           ハートの色がある場合」), never the card count. The card count made
           three copies of one colour read as 3 types, and a card with no blade
           heart still contribute one. */
        const char *munit = rb_cond_str(c, RB_CF_UNIT);
        if (munit && !strcmp(munit, "types")) {
            int seen[RB_MAX_HEARTS] = {0};
            int distinct = 0;
            for (int i = 0; i < matched_n; i++) {
                Card cc;
                if (!rb_decode_card_by_index((uint32_t)matched_ids[i], &cc)) continue;
                for (int h = cc.num_base; h < cc.num_base + cc.num_blade && h < cc.n_hearts; h++) {
                    int col = (int)cc.heart_color[h];
                    if (col < 0 || col >= RB_MAX_HEARTS) continue;
                    if (!seen[col]) { seen[col] = 1; distinct++; }
                }
                rb_free_card(&cc);
            }
            matched = distinct;
        }
        int threshold = 1;
        rb_cond_int(c, RB_CF_COUNT, &threshold);
        if (getenv("RB_COND_DEBUG"))
            fprintf(stderr, "[MOVED_COUNT] moved_n=%d matched=%d ct=%s op=%s thr=%d ids=[%d %d %d %d %d]\n",
                    moved_n, matched, mct ? mct : "(null)",
                    rb_cond_str(c, RB_CF_OPERATOR) ? rb_cond_str(c, RB_CF_OPERATOR) : "(null)", threshold,
                    moved_n > 0 ? moved_ids[0] : -1, moved_n > 1 ? moved_ids[1] : -1,
                    moved_n > 2 ? moved_ids[2] : -1, moved_n > 3 ? moved_ids[3] : -1,
                    moved_n > 4 ? moved_ids[4] : -1);
        return eval_operator(matched, rb_cond_str(c, RB_CF_OPERATOR), threshold);
    }
    int has_count = 0; int cnt_thr = 1;
    int tmp;
    has_count = rb_cond_int(c, RB_CF_COUNT, &tmp); if (has_count) cnt_thr = tmp;
    /* distinct flag  Eif true, count distinct card names not total cards */
    int distinct=0; rb_cond_bool(c, RB_CF_DISTINCT, &distinct);
    if(!distinct){
        const CondValue *dv=rb_cond_val(c, RB_CF_DISTINCT);
        if(dv && dv->tag==RB_TAG_OBJVAR && dv->cond){
            for(uint32_t i=0;i<dv->cond->n_fields;i++) if(!strcmp(dv->cond->fields[i].key,"distinct") && dv->cond->fields[i].v.tag==RB_TAG_TRUE) distinct=1;
        }
    }
    /* location field may be in 'location' or 'locations' arr */
    const char *loc = rb_cond_str(c, RB_CF_LOCATION);
    if (!loc) {
        const CondValue *lv = rb_cond_val(c, RB_CF_LOCATIONS);
        if (lv && lv->tag == RB_TAG_ARRAY && lv->arr_n>0 && lv->arr[0].tag==RB_TAG_STR) loc = lv->arr[0].s;
    }
    if (!loc) loc = "stage";
    /* engine/src/ability/condition/location.rs:952-976 -- comparison_type
       "equality" with BOTH position and position_compare is the CROSS-POSITION
       comparison: the two named areas' printed costs are compared with the
       operator, and require_position_cards makes an EMPTY named area fail
       (:960-966 「右サイドエリアと左サイドエリアにいるメンバーのコストが同じ場合」).
       The C had no such arm, so the condition fell through to the generic zone
       count and answered ">= 1 member on stage": PL!S-bp5-002-R＋ triggered for
       left-empty / right-empty / both-empty / different costs alike. */
    {
        const char *eq_ctype = rb_cond_str(c, RB_CF_COMPARISON_TYPE);
        const char *pos_a = rb_cond_str(c, RB_CF_POSITION);
        const char *pos_b = rb_cond_str(c, RB_CF_POSITION_COMPARE);
        if (eq_ctype && !strcmp(eq_ctype, "equality") && pos_a && pos_b) {
            int pl = resolve_target_player(actor, c);
            int cid_a = rb_card_at_position(g, pl, pos_a);
            int cid_b = rb_card_at_position(g, pl, pos_b);
            if (cond_truthy_field(c, "require_position_cards") &&
                (cid_a < 0 || cid_b < 0))
                return 0;
            int cost_a = cid_a >= 0 ? cond_card_printed_cost(g, cid_a) : 0;
            int cost_b = cid_b >= 0 ? cond_card_printed_cost(g, cid_b) : 0;
            const char *eq_op = rb_cond_str(c, RB_CF_OPERATOR);
            return compare_counts_op(eq_op ? eq_op : "=", cost_a, cost_b);
        }
    }
    /* ── card.rs:2482-2508 — `activated_this_turn` (per-turn ACTIVATION
     * history, not current state).
     *
     * Rust, inside evaluate_card_count_condition, AFTER the check_self
     * early return (:2465-2467) and BEFORE `location` is read at all:
     *
     *     if condition.get_activated_this_turn() == Some(true) {
     *         let n = gs.cards_activated_this_turn.iter().filter(|cid| {
     *             card_db.get_card(*cid).is_some_and(|card| {
     *                 if card_type == "member_card" && !card.is_member() {
     *                     return false;
     *                 }
     *                 group_names.is_none_or(|gs| gs.is_empty()
     *                     || gs.iter().any(|g| card_matches_group_str(card_db, *cid, Some(g))))
     *             })
     *         }).count();
     *         return n >= count as usize;
     *     }
     *
     * Three facts make this arm, not a fall-through, the correct wiring:
     *
     *  1. The subject is `GameState::cards_activated_this_turn`
     *     (core/game_state/mod.rs:165), a per-CARD `SmallVec<[i16;8]>` of the
     *     members switched OUT of wait this turn. It is NOT the stage and NOT
     *     `stage_arrived`. Without the arm the condition fell through to the
     *     `loc` scan below, so 「このターンにウェイトから/glay activated」 —
     *     PL!-pb2-040-L — degenerated into "some member is in wait now", a
     *     DIFFERENT set: a member activated this turn is no longer in wait,
     *     so the fall-through answered false for every card that had actually
     *     activated and true for cards that had not.
     *
     *  2. `card_type` is compared to the literal "member_card" and gates on
     *     `card.is_member()`. Any OTHER card_type value does NOT filter — the
     *     Rust `if` is not a match — so `card_type == "live_card"` counts every
     *     activated card. Reproduced literally rather than "improved".
     *
     *  3. `group_names` is `Option<&[String]>`, and `is_none_or` treats BOTH
     *     absent and EMPTY as "no group constraint". The C reads the ARRAY, so
     *     absent => NULL (pass) and empty => n_groups 0 (pass); the
     *     `gv->arr_n == 0` test below is what makes the empty case match.
     *
     * Placement is Rust's: after the `loc` DEFAULT is computed (so the rest of
     * this function still sees a usable `loc`) but BEFORE every arm that could
     * return — check_heart_type_all (:532), check_heart_colors (:533),
     * check_card_property (:534) and check_aggregate_total (:535). Rust reads
     * no location and runs none of those predicates on this path, and it
     * RETURNS, so the negation fold in eval_condition_inner_host applies to
     * the `n >= count` verdict exactly as it does to any other early return
     * here. */
    {
        int att = 0;
        if (cond_truthy_field(c, "activated_this_turn")) att = 1;
        if (att) {
            const char *act_ct = rb_cond_str(c, RB_CF_CARD_TYPE);
            const CondValue *agn = rb_cond_val(c, RB_CF_GROUP_NAMES);
            int filter_by_member = (act_ct && !strcmp(act_ct, "member_card"));
            int n = 0;
            for (int i = 0; i < g->n_cards_activated_this_turn; i++) {
                int cid = g->cards_activated_this_turn[i];
                Card ac;
                if (cid < 0 || !rb_decode_card_by_index((uint32_t)cid, &ac)) continue;
                int is_member = !rb_card_is_live(cid) && !rb_card_is_energy(cid);
                rb_free_card(&ac);
                if (filter_by_member && !is_member) continue;
                if (agn && agn->tag == RB_TAG_ARRAY && agn->arr_n > 0) {
                    int any = 0;
                    for (uint32_t k = 0; k < agn->arr_n && !any; k++) {
                        const char *grp = (agn->arr[k].tag == RB_TAG_STR) ? agn->arr[k].s : NULL;
                        if (grp && *grp && rb_card_matches_group_str(cid, grp)) any = 1;
                    }
                    if (!any) continue;
                }
                n++;
            }
            int thr = 1;
            rb_cond_int(c, RB_CF_COUNT, &thr);
            if (getenv("RB_MOVE_DEBUG"))
                fprintf(stderr, "[COND_ACT_THIS_TURN] hist=%d member_only=%d n=%d thr=%d res=%d\n",
                        g->n_cards_activated_this_turn, filter_by_member, n, thr, n >= thr);
            return n >= thr;
        }
    }
    /* location.rs:769-782 -- the 「〜がすべて『X』」 marker is also emitted on a
       LOCATION branch (PL!-pb2-037-L's Printemps leg), and Rust honours it here
       as well as in the Group evaluator. Without this the marker was silently
       dropped on that variant and 「すべて」 degraded to "at least one", so a
       reveal of one Printemps plus one BiBi member wrongly qualified.
       Only the FIELD is honoured (Rust get_all_members), not the 「のみ」 text
       heuristic the Group caller adds, and only over Rust's four zones. */
    if (rb_cond_str(c, RB_CF_LOCATION)) {
        int am = eval_all_members(ctx, c, loc, 0, 0, 1);
        if (am >= 0) return am;
    }
    int yell_trigger = 0;
    rb_cond_bool(c, RB_CF_YELL_TRIGGER, &yell_trigger);
    int yell_negation = 0;
    rb_cond_bool(c, RB_CF_NEGATION, &yell_negation);
    if (yell_trigger)
        fprintf(stderr, "[YELL_COND] host=%d loc=%s occurred=%d revealed=%d property=%s negation=%d\n",
                host_cid, loc, g->yell_occurred, g->n_revealed,
                rb_cond_str(c, RB_CF_CARD_PROPERTY) ? rb_cond_str(c, RB_CF_CARD_PROPERTY) : "-",
                yell_negation);
    if (yell_trigger && !g->yell_occurred) return 0;
    /* Rust card.rs:evaluate_location_condition runs its predicate chain in a
       fixed order (card.rs:758-789) and RETURNS FALSE at the first failure:
         check_heart_type_all -> check_heart_colors -> check_card_property
         -> check_baton_touch -> check_aggregate_total -> check_ability_filter
         -> check_distinct_names -> check_no_excess_heart
       Two of those are wired here. check_heart_colors used to be defined but
       never called, which is what let PL!N-bp5-026-L's six-colour gate
       degenerate into "is any member on stage". Both are given the RAW
       `location` string (not the "stage" default above) because that is what
       Rust passes: `get_location().unwrap_or("")` at card.rs:747, and both
       predicates short-circuit to true on a zone that is not the stage.

       check_aggregate_total is the third, and the one this file's
       eval_condition_inner_host short-circuit at card.rs:510-521 deliberately
       SKIPS for a stage condition: that guard only fires for a zone that is
       not the stage, so the stage arm of check_aggregate_total (card.rs:538-593
       — the 「ハートの総数がN以上」 sum and the BLADE total) was unreachable and a
       stage aggregate-total condition fell through to a plain card COUNT.
       parity_blades2 F (q148, PL!-bp3-023-L:
       location stage / card_type member_card / aggregate total / count 10 / >=)
       measured that as "0 proves the aggregate never reaches blade at all".
       Rust returns `Some(res)` and therefore DECIDES the condition, so the
       verdict is returned here too — after card_property, before the counting
       arms below, matching card.rs:804-807. loc_raw, not the "stage" default,
       because `get_location().unwrap_or("")` is what card.rs:735-747 passes. */
    /* card.rs:788 — check_heart_type_all is the FIRST predicate of the chain,
       ahead of check_heart_colors. It carries its own `negation` handling
       (predicates.rs:41-60) and condition.rs:648 exempts exactly this shape
       from the outer fold, so the two cancel. It was defined, exported and
       never called, which is why the negated 「そのメンバーがハートを持たない
       場合」 (card 1239) never ran at all. */
    { int ht_neg = 0; rb_cond_bool(c, RB_CF_NEGATION, &ht_neg);
      if (!rb_check_heart_type_all(g, actor, c, ht_neg)) return 0; }
    if (!rb_check_heart_colors(g, actor, c)) return 0;
    if (rb_cond_str(c, RB_CF_CARD_PROPERTY)) {
        /* Rust treats card_property as ONE term of CardFilter::matches inside
           the count (location.rs:1525-1559 filter chain), never as the whole
           verdict. Returning the predicate here made any count look satisfied
           whenever ANY card in the zone carried the property: ONE scoring μ's
           card satisfied 「2枚以上」 (parity_zone_source A; the alternative
           branch then overwrote the +1 with +2). */
        const char *prop = rb_cond_str(c, RB_CF_CARD_PROPERTY);
        int pneg = 0; rb_cond_bool(c, RB_CF_NEGATION, &pneg);
        const char *pct = rb_cond_str(c, RB_CF_CARD_TYPE);
        const char *pgrp = rb_cond_str(c, RB_CF_GROUP);
        const CondValue *pgv = rb_cond_val(c, RB_CF_GROUP_NAMES);
        if (pgv && pgv->tag == RB_TAG_ARRAY && pgv->arr_n > 0 && pgv->arr[0].tag == RB_TAG_STR)
            pgrp = pgv->arr[0].s;
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, pids, RB_MAX_ZONE);
        if (!pids) return 0;
#else
        int pids[RB_MAX_ZONE];
#endif
        int pn = zone_ids(g, target_player_idx(actor, c), loc, pids, RB_MAX_ZONE);
        int plcl = 0, has_plcl = rb_cond_int(c, RB_CF_COST_LIMIT, &plcl);
        const char *plcop = rb_cond_str(c, RB_CF_COST_LIMIT_OPERATOR);
        const char *pchars = rb_cond_str(c, RB_CF_CHARACTERS);
        int pmatch = 0;
        /* location.rs:69-76 -- for the revealed pool the stage-wide blade
           colour override is the fallback for a card without its own. Rust
           cheer.rs:33-44: first non-empty stage slot that carries one. */
        int stage_override = -1;
        if (!strcmp(loc, "revealed_cards")) {
            const RbPlayer *SP = &g->p[target_player_idx(actor, c)];
            for (int q = 0; q < RB_STAGE_SIZE; q++) {
                int scid = SP->stage[q];
                if (scid == RB_EMPTY_SLOT) continue;
                int ov = rb_mods_get_blade_type((RbMods *)&g->mods, scid);
                if (ov >= 0) { stage_override = ov; break; }
            }
        }
        if (getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[CARD_PROP] loc=%s n=%d ct=%s grp=%s prop=%s neg=%d\n",
                    loc ? loc : "-", pn, pct ? pct : "-", pgrp ? pgrp : "-",
                    prop ? prop : "-", pneg);
        for (int pi = 0; pi < pn; pi++) {
            int pcid = pids[pi];
            if (pct && !card_matches_card_type_filter(pcid, pct)) continue;
            if (pgrp && !rb_card_matches_group_str(pcid, pgrp)) continue;
            if (has_plcl) {
                int peff = rb_effective_stat((uint8_t)cond_card_printed_cost(g, pcid),
                                             (int16_t)rb_mods_get_cost((RbMods *)&g->mods, pcid));
                if (!compare_counts_op(plcop, peff, plcl)) continue;
            }
            if (pchars && *pchars) {
                const char *pnm[1] = { pchars };
                if (!rb_card_matches_characters(pcid, pnm, 1)) continue;
            }
            /* The same per-candidate conjunction check_card_property applies
               (card.rs:234-237): original_value/blade_limit, original heart
               total and heart_type all reject the candidate. */
            if (!cond_check_original_blade_filter(g, c, pcid) ||
                !cond_check_original_heart_filter(g, c, pcid) ||
                !cond_heart_type_all_per_card(g, c, pcid)) continue;
            Card pcc;
            const Card *pcard = rb_decode_card_by_index((uint32_t)pcid, &pcc) ? &pcc : NULL;
            int pok = rb_check_card_property(prop, pneg, pcard);
            /* location.rs:127-147 -- has_all_blade ALSO requires the effective
               blade colour not to be a concrete recolour (Q192: ALL heart is
               not ALL blade). Per-card override first, then the stage-wide one. */
            if (pok && prop && !strcmp(prop, "has_all_blade") &&
                !strcmp(loc, "revealed_cards")) {
                int ov = rb_mods_get_blade_type((RbMods *)&g->mods, pcid);
                if (ov < 0) ov = stage_override;
                if (ov >= RB_HEART_RED && ov <= RB_HEART_ORANGE) pok = 0;
            }
            if (pcard) rb_free_card(&pcc);
            if (pok) pmatch++;
        }
        if (has_count) {
            /* The counted form: card_property is ONE filter term, so the count
               is the number of candidates that pass it (parity_zone_source A).
               NEGATION is a per-candidate term too (card.rs / location.rs:1525-
               1559 filter chain: HasBladeHeart + negation accepts a card
               WITHOUT a blade heart), so it must not fall back to the
               whole-zone predicate: that answered "no card carries it" and
               turned ONE no-blade member into a satisfied 「2枚以上」. */
            const char *pop = rb_cond_str(c, RB_CF_OPERATOR);
            int passed = eval_operator(pmatch, pop, cnt_thr);
            RbAbDebug pdbg;
            rb_abdebug_init(&pdbg);
            rb_abdebug_condition(&pdbg, c, pmatch, cnt_thr, passed);
            return passed;
        }
        /* Existence form (and every negated form) is Rust's whole-zone
           predicate, check_card_property: SOME card matches a positive clause,
           NO card matches a negated one, and an empty check set answers true. */
        return check_card_property(ctx, c, loc);
    }
    { int agg_res = rb_check_aggregate_total(g, actor, c);
      if (agg_res >= 0) return agg_res; }
    /* location.rs:784-810 routes EVERY two-zone `locations` condition through
       evaluate_multi_location_condition (after the target both/either special
       cases), not only the distinct ones. The C had the distinct arm only (in
       the comparison evaluator), so a plain 「ライブカード置き場か成功ライブ
       カード置き場にあり」 (any_location + self_target) was evaluated against
       locations[0] alone. */
    {
        int any_location_field = 0;
        rb_cond_bool(c, RB_CF_ANY_LOCATION, &any_location_field);
        const CondValue *locs = rb_cond_val(c, RB_CF_LOCATIONS);
        /* location.rs:784-810 routes EVERY condition naming two or more
           locations to evaluate_multi_location_condition (after the
           both/either special cases); the C required `any_location`, so a
           plain multi-zone distinct-name clause was evaluated against
           locations[0] alone. */
        if (locs && locs->tag == RB_TAG_ARRAY && locs->arr_n >= 2)
            return eval_multi_location(ctx, c);
        if (any_location_field && locs && locs->tag == RB_TAG_ARRAY && locs->arr_n > 0)
            return eval_multi_location(ctx, c);
    }
    int pl = target_player_idx(actor, c);
    /* card_count.rs:520-543 -- the CROSS-POSITION pair requirement. When
       `position` AND `position_compare` are both set each named area must hold
       a member matching the per-card filters (blade_limit, by EQUALITY:
       `c.blade == lim`, the operator is not read here). Before this arm the C
       ignored both fields in the count path (they only reached check_self),
       so 「右サイドエリアと左サイドエリアに、元々持つブレードの数が2つの
       メンバーがいるかぎり」 counted any 2 stage members: PL!-bp6-009-R's
       +1 fired with a 3-blade member beside Niko and vanished when the board
       was exactly right. */
    {
        const char *pos_pair = rb_cond_str(c, RB_CF_POSITION);
        const char *pos_cmp = rb_cond_str(c, RB_CF_POSITION_COMPARE);
        if (pos_pair && pos_cmp) {
            int i1 = stage_index_of_position(pos_pair);
            int i2 = stage_index_of_position(pos_cmp);
            if (i1 < 0 || i2 < 0) return 0;
            for (int slot = 0; slot < 2; slot++) {
                int cid = g->p[pl].stage[slot ? i2 : i1];
                if (cid == RB_EMPTY_SLOT) return 0;
                Card cc;
                if (!rb_decode_card_by_index((uint32_t)cid, &cc)) return 0;
                int is_member = cond_card_is_member(&cc);
                int blade = cc.blade;
                rb_free_card(&cc);
                if (!is_member) return 0;
                int lim = 0;
                if (rb_cond_int(c, RB_CF_BLADE_LIMIT, &lim) && blade != lim) return 0;
            }
            return 1;
        }
    }
    const char *ctype = rb_cond_str(c, RB_CF_CARD_TYPE);
    const char *state = rb_cond_str(c, RB_CF_STATE);
    const char *temporal = rb_cond_str(c, RB_CF_TEMPORAL);
    /* Rule 10.2.2.1: a refresh happens when the main deck is empty and the
       waitroom holds cards; deck_refreshed_this_turn records it for the turn. */
    if (temporal && !strcmp(temporal, "this_turn") &&
        (!strcmp(loc, "deck") || !strcmp(loc, "main_deck")))
        return g->p[pl].deck_refreshed_this_turn;
    /* group_names / group filter (mirrors Rust CardFilter.group_names substring match) */
    const char *group = rb_cond_str(c, RB_CF_GROUP);
    const CondValue *gv = rb_cond_val(c, RB_CF_GROUP_NAMES);
    if (gv && gv->tag == RB_TAG_ARRAY && gv->arr_n>0 && gv->arr[0].tag==RB_TAG_STR) group = gv->arr[0].s;
    /* group_reference=="same_group_name" overrides the filter group with the
       ACTIVATING card's own group (card.rs: `group_override`).
       card.rs:872-880 takes `c.group` — the SERIES-DERIVED group, not the
       unit. The C used to read the RAW `group` record index here, which is the
       empty string for all 2,639 cards, so the guard below never fired and
       every 「同じグループ名のメンバー」 filter degraded into "no filter at
       all": PL!S-PR-040-PR (国木田花丸, series ラブライブ！サンシャイン!!
       → group "Aqours") granted heart01/heart04 off three revealed μ's
       members. rb_card_group_name() is the same derivation card_binary.rs
       :153-174 performs. */
    const char *gref = rb_cond_str(c, RB_CF_GROUP_REFERENCE);
    int have_hostc = 0;
    if (gref && !strcmp(gref, "same_group_name") && host_cid >= 0) {
        const char *hg = rb_card_group_name(host_cid);
        if (hg && *hg) group = hg;
        have_hostc = 1;
    }
    /* exclude_self: drop the activating card from the match set.
     *
     * Rust `filter.exclude_self = self.activating_card_id`
     * (ability/condition/card.rs:988), and `activating_card_id` is built as
     * `game_state.activating_card` (ability/condition.rs:94) — it is NEVER the
     * host card. The C read `host_cid`, which is the CALLER's card: for
     * `rb_condition_allows(g, actor, effect, host_cid)` the host is whatever
     * card the ability is attached to, and for `rb_eval_condition` it is -1.
     * Those three differ whenever the condition is evaluated for a card other
     * than the activating one (every constant scan re-points `activating_card`
     * at the constant's own host before evaluating, so the two usually agree
     * there) — but a live-card condition read off a stage member's ability
     * while a DIFFERENT card is activating excluded the wrong card, so
     * 「自分以外のメンバー」 counted the activating card in and excluded the
     * card the ability actually belongs to.
     *
     * `host_cid` is retained as the FALLBACK for the shapes where Rust has no
     * activating card at all (g->activating_card < 0): excluding nothing is the
     * faithful answer there, and the old host-based behaviour was the only
     * thing keeping `exclude_self` from degenerating into a no-op on the
     * constant-scan path where neither is set. */
    int excl = 0; rb_cond_bool(c, RB_CF_EXCLUDE_SELF, &excl);
    int exclude_cid = -1;
    if (excl) {
        if (g->activating_card >= 0)      exclude_cid = g->activating_card;
        else if (host_cid >= 0)           exclude_cid = host_cid;
    }
    /* `unit: "types"` counts DISTINCT heart colours, not cards. Rust gates this
       on the stage specifically (card.rs:2440-2441), and only when NO card_type
       or group filter is present — the filter arms above take precedence there
       too, because Rust resolves those through resolve_zone_card_count. */
    const char *unit = rb_cond_str(c, RB_CF_UNIT);
    /* card_count.rs:100-176 handles `unit: types` for the revealed pool as
       well as the stage; the C only did the stage, so Q271's
       card_count{unit:"types", location:"revealed_cards"} fell through to the
       plain card count and three blade-only lives read as "3 types". */
    int unit_is_types = (unit && !strcmp(unit, "types")) &&
                        (!strcmp(loc, "stage") || !strcmp(loc, "revealed_cards"));
    /* card_count.rs:139: a named heart colour + heart_source "blade" in the
       revealed pool counts blade-heart HOLDERS (see the helper). */
    const char *heart_source = rb_cond_str(c, RB_CF_HEART_SOURCE);
    int heart_source_blade = (heart_source && !strcmp(heart_source, "blade"));
    int hc_probe[RB_MAX_HEARTS];
    int n_hc_probe = cond_heart_colors(c, hc_probe, RB_MAX_HEARTS);
    int actual = 0;
    /* cost_limit / cost_limit_operator filter every counted card
       (card_count.rs:58-71 -> matching_card_ids -> util.rs:1095-1116). */
    int cost_limit = 0;
    int has_cost_limit = rb_cond_int(c, RB_CF_COST_LIMIT, &cost_limit);
    const char *cost_op = has_cost_limit ? rb_cond_str(c, RB_CF_COST_LIMIT_OPERATOR) : NULL;
    /* card_count.rs:590-622 member_has_resource_under: count occupied stage
       slots whose under-cards include the wanted card type. The C had NO
       handling at all, so the clause fell through to the plain stage count --
       PL!N-bp5-013-N's 0-energy control arm still granted heart01 because any
       stage member satisfied "count >= 1". resource_type defaults to
       energy_card; live_card is the only other arm Rust maps. */
    int member_has_under = 0; rb_cond_bool(c, RB_CF_MEMBER_HAS_RESOURCE_UNDER, &member_has_under);
    int baton_filter = 0; rb_cond_bool(c, RB_CF_BATON_TOUCH_TRIGGER, &baton_filter);
    if (member_has_under) {
        const char *rt = rb_cond_str(c, RB_CF_RESOURCE_TYPE);
        const char *want = (rt && !strcmp(rt, "live_card")) ? "live_card" : "energy_card";
        int n = 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++) {
            if (g->p[pl].stage[i] == RB_EMPTY_SLOT) continue;
            for (int k = 0; k < g->p[pl].under_cards[i].n; k++)
                if (card_matches_card_type_filter(g->p[pl].under_cards[i].cards[k], want)) {
                    n++;
                    break;
                }
        }
        actual = n;
    } else if (baton_filter && !strcmp(loc, "stage")) {
        int min_baton = 0;
        rb_cond_int(c, RB_CF_MIN_BATON_TOUCH_COUNT, &min_baton);
        int baton_count = pl ? g->baton_touch_count_p2 : g->baton_touch_count_p1;
        if (baton_count < min_baton) {
            actual = 0;
        } else {
            for (int i = 0; i < RB_STAGE_SIZE; i++) {
                int cid = g->p[pl].stage[i];
                if (cid == RB_EMPTY_SLOT || cid == exclude_cid) continue;
                int arrived = 0;
                for (int j = 0; j < g->n_baton_touch_arriving_card_ids; j++) {
                    if (g->baton_touch_arriving_card_ids[j] == cid) {
                        arrived = 1;
                        break;
                    }
                }
                if (!arrived) continue;
                if (ctype && !card_matches_card_type_filter(cid, ctype)) continue;
                if (group && !rb_card_matches_group_str(cid, group)) continue;
                actual++;
            }
        }
    }
    else if (resource_both_hand_or_energy(g, c))
        actual = !strcmp(rb_cond_str(c, RB_CF_RESOURCE_TYPE), "hand_count")
                     ? g->p[0].hand.n + g->p[1].hand.n
                     : g->p[0].energy.n + g->p[1].energy.n;
    else if (unit_is_types) actual = count_distinct_heart_types_req(g, pl, loc, c);
    else if (!strcmp(loc ? loc : "", "revealed_cards") && heart_source_blade && n_hc_probe > 0)
        actual = count_revealed_blade_holders(g, pl, c);
    else if (ctype || group) actual = zone_count_filtered_ex(g, pl, loc, ctype, group, exclude_cid, has_cost_limit, cost_limit, cost_op, state, c);
    else if (distinct) actual = count_distinct_in_zone(g, pl, loc);
    else if (exclude_cid >= 0) actual = zone_count_filtered_ex(g, pl, loc, NULL, NULL, exclude_cid, has_cost_limit, cost_limit, cost_op, state, c);
    else if (!strcmp(loc ? loc : "", "empty_area")) actual = count_in_zone(g, pl, loc);
    else if (has_cost_limit) actual = zone_count_filtered_ex(g, pl, loc, NULL, NULL, -1, has_cost_limit, cost_limit, cost_op, state, c);
    else {
        /* A characters list or card_names is a per-card filter even with no
           other term (location.rs:1128-1135, filter.rs:518-520), so it must
           not fall into the raw count. */
        const CondValue *chv = rb_cond_val(c, RB_CF_CHARACTERS);
        const CondValue *cnm = rb_cond_val(c, RB_CF_CARD_NAMES);
        if ((chv && chv->tag == RB_TAG_ARRAY && chv->arr_n > 0) ||
            (cnm && cnm->tag == RB_TAG_ARRAY && cnm->arr_n > 0)) {
            actual = zone_count_filtered_ex(g, pl, loc, NULL, NULL, -1, 0, 0, NULL, NULL, c);
        } else {
        /* Unfiltered count still honours count_as_multiple weights
           (card_count.rs:41-52 routes every path through count_zone_filtered). */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, wids, RB_MAX_ZONE);
        if (!wids) return 0;
#else
        int wids[RB_MAX_ZONE];
#endif
        int wn = zone_ids(g, pl, loc, wids, RB_MAX_ZONE);
        if (wn > 0) {
            actual = 0;
            for (int wi = 0; wi < wn; wi++)
                actual += (int)rb_mods_count_as_multiple_weight(g, wids[wi], -1);
        } else actual = count_in_zone(g, pl, loc);
        }
    }
    (void)have_hostc;
    /* 「自分か相手のステージ」: target="either"/"both" must scan BOTH seats.
       target_player_idx collapses either to the actor ("both handled by
       caller"), and no caller handled it, so a cost-13+ member on the
       OPPONENT stage never satisfied PL!S-PR-029-PR's constant.
       Rust: either compares the two sides per side (location.rs:1142-1160);
       both CONCATENATES both seats' zone cards and counts them ONCE
       (location.rs:1048-1055), which for a per-card filter is the SUM -- the
       old `min` required EACH side to reach the threshold and made
       「6 members across both stages」 fail at 3+3. */
    {
        const char *tgt = rb_cond_str(c, RB_CF_TARGET);
        if (tgt && (!strcmp(tgt, "either") || !strcmp(tgt, "both")) &&
            !resource_both_hand_or_energy(g, c)) {
            /* location.rs:977-981 -- target both + comparison_type equality
               compares the two seats' counts with the given operator, instead
               of counting them as one pool. PL!N-bp5-007: "both success counts
               are 0" is EQUAL and must pass. */
            const char *ctcy = rb_cond_str(c, RB_CF_COMPARISON_TYPE);
            if (!strcmp(tgt, "both") && ctcy && !strcmp(ctcy, "equality"))
                return eval_operator(get_count_for_target(ctx, c, "self"),
                                     rb_cond_str(c, RB_CF_OPERATOR),
                                     get_count_for_target(ctx, c, "opponent"));
            int a0 = zone_count_filtered_ex(g, 0, loc, ctype, group, exclude_cid,
                                            has_cost_limit, cost_limit, cost_op, state, c);
            int a1 = zone_count_filtered_ex(g, 1, loc, ctype, group, exclude_cid,
                                            has_cost_limit, cost_limit, cost_op, state, c);
            if (!strcmp(tgt, "either")) actual = (a0 > a1) ? a0 : a1;
            else                        actual = a0 + a1;
        }
    }

    /* location.rs:983-1015 -- reference_card equality. The zone count is
       matched by CARD NAME against the previously selected card, then compared
       with the condition's count (default 1). The C carried `reference_card`
       in the decoded tree but had no arm reading it, so
       「それと同じカード名のカードが自分の成功ライブカード置き場にある場合」
       degenerated into a plain existence count and passed for ANY live card
       (parity_characterization_extra §E mifune_different_name: heart04 was
       granted with a different-name card in the success zone). Rust's
       `chosen` constituent-name path (Q359) has no C record, so this is the
       full-name_key fallback arm (location.rs:1002-1006). */
    {
        const char *ref  = rb_cond_str(c, RB_CF_REFERENCE_CARD);
        const char *ctcy = rb_cond_str(c, RB_CF_COMPARISON_TYPE);
        if (ref && !strcmp(ref, "previous_selected") &&
            ctcy && !strcmp(ctcy, "equality")) {
            if (g->n_selected_cards <= 0) return 0;
            int sel = g->selected_cards[g->n_selected_cards - 1];
            uint16_t want_name;
            Card sc;
            memset(&sc, 0, sizeof sc);
            if (!rb_decode_card_by_index((uint32_t)sel, &sc)) return 0;
            want_name = sc.name_idx;
            rb_free_card(&sc);
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
            if (!ids) return 0;
#else
            int ids[RB_MAX_ZONE];
#endif
            int n_ids = zone_ids(g, pl, loc, ids, RB_MAX_ZONE);
            int matching = 0;
            for (int i = 0; i < n_ids; i++) {
                Card cc;
                memset(&cc, 0, sizeof cc);
                if (!rb_decode_card_by_index((uint32_t)ids[i], &cc)) continue;
                if (cc.name_idx == want_name) matching++;
                rb_free_card(&cc);
            }
            int required = 1;
            rb_cond_int(c, RB_CF_COUNT, &required);
            return matching >= required;
        }
    }

    /* Rust card.rs:782-785 — check_distinct_names runs AFTER the zone filters
       and BEFORE the count comparison, and a failure returns false outright.
       Same raw-location argument as above. */
    if (!check_distinct_names(ctx, c, rb_cond_str(c, RB_CF_LOCATION))) return 0;

    /* location.rs:934-941 -- all=true with NO operator and NO count on the
       stage is the heart superlative (「ほかのすべてのメンバーより多くの
       ハートを持つ」), not a plain existence count. The generic tail answered
       "some other member exists", which made the PL!N-bp5-002-R constant fire
       iff anyone else was staged (and never when alone). */
    {
        const char *raw_loc = rb_cond_str(c, RB_CF_LOCATION);
        if (cond_truthy_field(c, "all") && !rb_cond_str(c, RB_CF_OPERATOR) && !has_count &&
            raw_loc && !strcmp(raw_loc, "stage")) {
            const char *tt = rb_cond_str(c, RB_CF_TARGET);
            const char *sc = rb_cond_str(c, RB_CF_SCOPE);
            int is_both = (tt && !strcmp(tt, "both")) ||
                          ((!tt || !strcmp(tt, "self")) && sc && !strcmp(sc, "both"));
            return eval_heart_greater_than_all(ctx, c, is_both);
        }
    }

    /* location.rs:1164-1200 -- for the revealed pool, the named heart colours
       must be COLLECTIVELY present across the cards that pass the filter
       (card_type + group_names + characters), not merely "some revealed card
       exists". The C had only the stage form of this predicate
       (rb_check_heart_colors, which returns true for any non-stage location),
       so VIVID WORLD's 「エールにより公開された自分の『虹ヶ咲』のメンバー
       カードが持つハートの中に heart01..heart06 がある場合」 scored off a
       subset missing heart06, and off a non-虹ヶ咲 card supplying it. */
    if (!strcmp(loc, "revealed_cards") && !has_count &&
        !(unit && !strcmp(unit, "types")) &&
        !(rb_cond_str(c, RB_CF_HEART_SOURCE) && !strcmp(rb_cond_str(c, RB_CF_HEART_SOURCE), "blade"))) {
        int hc[RB_MAX_HEARTS];
        int nhc = cond_heart_colors(c, hc, RB_MAX_HEARTS);
        int has00 = 0;
        for (int k = 0; k < nhc; k++) if (hc[k] == RB_HEART_PINK) has00 = 1;
        if (nhc > 0 && !has00) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, rids, RB_MAX_ZONE);
            if (!rids) return 0;
#else
            int rids[RB_MAX_ZONE];
#endif
            int rn = zone_ids(g, pl, loc, rids, RB_MAX_ZONE);
            const CondValue *rchv = rb_cond_val(c, RB_CF_CHARACTERS);
            const char *rnames[16]; int rn_names = 0;
            if (rchv && rchv->tag == RB_TAG_ARRAY)
                for (uint32_t k = 0; k < rchv->arr_n && rn_names < 16; k++)
                    if (rchv->arr[k].tag == RB_TAG_STR && rchv->arr[k].s)
                        rnames[rn_names++] = rchv->arr[k].s;
            for (int k = 0; k < nhc; k++) {
                int found = 0;
                for (int i = 0; i < rn && !found; i++) {
                    int cid = rids[i];
                    if (cid < 0) continue;
                    if (ctype && !card_matches_card_type_filter(cid, ctype)) continue;
                    if (group && !rb_card_matches_group_str(cid, group)) continue;
                    if (rn_names > 0 && !rb_card_matches_characters(cid, rnames, rn_names)) continue;
                    Card cc;
                    if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
                    if (card_base_has_colour(&cc, hc[k])) found = 1;
                    rb_free_card(&cc);
                }
                if (!found) return 0;
            }
        }
    }

    /* 'all' flag means require all slots filled etc. For now treat as count check */
    if (has_count) {
        /* location.rs:1098-1106 / predicates.rs:167-174 member_count_operator:
           when original_value=true WITHOUT a blade_limit, the condition
           operator belongs to the PER-CARD heart comparison applied by
           cond_check_original_heart_filter; the outer member-count clause is a
           plain existence/count threshold -> ">=". Reusing ">" for the outer
           count demanded N+1 boosted members instead of N. */
        const char *op = rb_cond_str(c, RB_CF_OPERATOR);
        if (cond_truthy_field(c, "original_value") && !rb_cond_val(c, RB_CF_BLADE_LIMIT))
            op = ">=";
        else if (!op)
            op = (cnt_thr == 0) ? "==" : ">=";
        if (getenv("RB_MOVE_DEBUG") && resource_both_hand_or_energy(g, c))
            fprintf(stderr, "[RES_BOTH] actual=%d op='%s' thr=%d\n",
                    actual, op ? op : "(null)", cnt_thr);
        /* card_count.rs:751-777 evaluate_card_count_comparison_target: when
           `comparison_target` names the other seat the threshold is THAT seat's
           count PLUS `count` -- 「自分のエネルギーが相手より2枚以上多い」 is
           self >= opp + 2, not self >= 2. The offset applies only when the two
           seats actually differ (ct=opponent, or ct=self with target=opponent);
           a same-seat pair like PL!S-PR-040-PR's target=self /
           comparison_target=self is the plain threshold (:793-798). */
        const char *cmp_tgt = rb_cond_str(c, RB_CF_COMPARISON_TARGET);
        const char *cnt_tgt = rb_cond_str(c, RB_CF_TARGET);
        if (!cnt_tgt) cnt_tgt = "self";
        int seats_differ = cmp_tgt &&
            (!strcmp(cmp_tgt, "opponent") ||
             (!strcmp(cmp_tgt, "self") && !strcmp(cnt_tgt, "opponent")));
        int rhs = cnt_thr;
        if (seats_differ)
            rhs = comparison_target_count(ctx, c, ctype) + cnt_thr;
        int passed = eval_operator(actual, op, rhs);
        /* card_count.rs:663-712 -- `same_name: true` requires, ON TOP of the
           count threshold, that at least two counted cards share a constituent
           name. The C had no same_name arm at all, so エターナライズ's 虹ヶ咲
           pair with two DIFFERENT names still got the heart00 -3 reduction
           (int_extra B_t4/B_t7). */
        if (passed && cond_truthy_field(c, "same_name")) {
            int base_pl = target_player_idx(actor, c);
            const char *tgt2 = rb_cond_str(c, RB_CF_TARGET);
            int scan_both = tgt2 && !strcmp(tgt2, "both");
            const char *st = rb_cond_str(c, RB_CF_STATE);
            uint32_t seen[18]; int nseen = 0; int dup = 0;
            for (int s = 0; s < RB_STAGE_SIZE * 2 && !dup; s++) {
                int sl = s % RB_STAGE_SIZE;
                int sp = (s < RB_STAGE_SIZE) ? base_pl : (1 - base_pl);
                if (s >= RB_STAGE_SIZE && !scan_both) break;
                int cid = g->p[sp].stage[sl];
                if (cid == RB_EMPTY_SLOT) continue;
                if (st && *st && !rb_orientation_matches_state(
                        rb_mods_get_orientation((RbMods *)&g->mods, cid), st))
                    continue;
                char names[192];
                int ncnt = rb_card_get_card_names(cid, names, sizeof names);
                const char *nm = names;
                for (int k = 0; k < ncnt; k++) {
                    uint32_t h = 2166136261u;
                    for (const unsigned char *p = (const unsigned char *)nm; *p; p++)
                        h = (h ^ (uint32_t)*p) * 16777619u;
                    for (int q = 0; q < nseen; q++)
                        if (seen[q] == h) { dup = 1; break; }
                    if (dup) break;
                    if (nseen < 18) seen[nseen++] = h;
                    nm += strlen(nm) + 1;
                }
            }
            if (!dup) passed = 0;
        }
        if (cond_truthy_field(c, "original_value") && getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[ORIG_LOC] host=%d actual=%d op='%s' thr=%d passed=%d ct='%s' loc='%s' stage=[%d %d %d]\n",
                    host_cid, actual, op ? op : ">=", cnt_thr, passed,
                    ctype ? ctype : "-", loc ? loc : "-",
                    g->p[target_player_idx(actor, c)].stage[0],
                    g->p[target_player_idx(actor, c)].stage[1],
                    g->p[target_player_idx(actor, c)].stage[2]);
        /* condition/card.rs:2594-2595 — `dbg.condition(condition, actual, count,
           passed)`, at the single convergence point of Rust's
           evaluate_card_count_condition. This function IS that twin (it also
           carries Rust's check_self early return at :2400-2402 and the
           `count = get_count().unwrap_or(1)` default at :2409), so the call
           lands on the same verdict Rust reports. */
        RbAbDebug dbg;
        rb_abdebug_init(&dbg);
        rb_abdebug_condition(&dbg, c, actual, cnt_thr, passed);
        return passed;
    }
    /* no count: just existence */
    return actual > 0;
}

/* ══ D4: the branches evaluate_comparison_condition returns EARLY on, in Rust's
 * order (comparison.rs:41-95). Each was absent, so every one of these clauses
 * fell through to the numeric path at comparison.rs:97 and was answered by
 * `compare_counts` on a count that means something else. Corpus reach is on
 * each comment; all counts are nodes over 2116 card-ability pairs.
 * ═══════════════════════════════════════════════════════════════════════════ */

/* paid_cost_this_turn (comparison.rs:60-70). 1 node: card 449 ab#0, 南ことり.
   The clause is about the PAYER, so membership is tested on the ACTIVATING card
   and not on anything scanned off the board. */
/* Rule 9.6.2.3: a played card's or ability's cost is determined and paid
   (9.6.2.3.1 for a member); this flag records that payment per card. */
static int eval_paid_cost_this_turn(const struct GameState *g, int host_cid) {
    int payer = g->activating_card;
    if (payer < 0) {
        int cur = rb_queue_current_entry(g);
        if (cur >= 0) payer = g->queue.entries[cur].card_id;
    }
    int paid = 0;
    if (payer >= 0 && payer < RB_MAX_CARD_IDS && g->cards_paid_cost_this_turn[payer]) paid = 1;
    return paid ? 1 : 0;
}
/* energy_relative (comparison.rs:170-187). 2 nodes: card 1853 ab#0. Counts how
   far AHEAD the opponent is, floored at zero, then compares with count/op. */
/* Rule 4.7.4: "energy" means the cards in the energy zone, so each side of
   this comparison is that zone's length. */
static int eval_relative_energy(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int me = resolve_target_player(actor, c);
    int opp = me ^ 1;
    int mine = g->p[me].energy.n;
    int theirs = g->p[opp].energy.n;
    int ahead = theirs - mine;
    if (ahead < 0) ahead = 0;
    if (ahead > 255) ahead = 255;
    int n = 0; rb_cond_int(c, RB_CF_COUNT, &n);
    const char *op = rb_cond_str(c, RB_CF_OPERATOR);
    return compare_counts_op(op ? op : ">=", ahead, n);
}
/* cost + location "activating_card" (comparison.rs:189-206 via :74-80). 3 nodes:
   cards 705-707. Rust reads `game_state.activating_card`, NOT the activating
   CARD ID, and compares the EFFECTIVE cost. */
static int eval_activating_cost(const struct GameState *g, const Condition *c, int act) {
    Card cc;
    int printed = 0;
    if (rb_decode_card_by_index((uint32_t)act, &cc)) { printed = cc.cost; rb_free_card(&cc); }
    int eff = rb_effective_stat((uint8_t)printed, (int16_t)rb_mods_get_cost((RbMods *)&g->mods, act));
    int thr = 0; rb_cond_int(c, RB_CF_COUNT, &thr);
    const char *op = rb_cond_str(c, RB_CF_OPERATOR);
    return compare_counts_op(op ? op : ">=", eff, thr);
}
/* original_value + comparison_type "score" (comparison.rs:208-226 via :81-85).
   2 nodes: cards 2469-2470. "my live card whose CURRENT score exceeds its
   PRINTED one" - a `.any()`, over the LIVE zone only (SuccessLiveZone and every
   other zone answer false, `_ => Vec::new()`). */
static int eval_original_score(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int pl = resolve_target_player(actor, c);
    const char *loc = rb_cond_str(c, RB_CF_LOCATION);
    const RbPlayer *P = &g->p[pl];
    int only_success = loc && (!strcmp(loc, "success_live_card_zone") || !strcmp(loc, "success"));
    int only_live    = loc && (!strcmp(loc, "live_card_zone") || !strcmp(loc, "live"));
    const char *op = rb_cond_str(c, RB_CF_OPERATOR);
    for (int zone = 0; zone < 2; zone++) {
        /* comparison.rs:208-226 builds the zone list FROM the location: a
           LiveCardZone condition scans the live zone ONLY and a SuccessLiveZone
           one scans the success zone only. The guards were inverted (they
           skipped the zone the location named and scanned the other), so a
           live-zone score comparison always read an empty success zone and
           answered false. */
        if (zone == 0 && only_success) continue;
        if (zone == 1 && only_live) continue;
        const RbBag *b = (zone == 0) ? &P->live : &P->success;
        for (int i = 0; i < b->n; i++) {
            Card cc; int original = 0;
            if (!rb_decode_card_by_index((uint32_t)b->cards[i], &cc)) continue;
            original = cc.score;
            rb_free_card(&cc);
            int cur = rb_effective_stat((uint8_t)original,
                                        (int16_t)rb_mods_get_score((RbMods *)&g->mods, b->cards[i]));
            if (getenv("RB_MOVE_DEBUG"))
                fprintf(stderr, "[ORIG_SCORE] cid=%d printed=%d cur=%d op='%s' pass=%d zone=%d\n",
                        b->cards[i], original, cur, op ? op : "(null)",
                        compare_counts_op(op, cur, original), zone);
            if (compare_counts_op(op, cur, original)) return 1;
        }
    }
    return 0;
}
/* evaluate_front_comparison (comparison.rs:406-433, reached from :86-89).
   2 nodes: cards 844-845 ab#1. The subject is the activating card's own FRONT
   AREA on the OPPONENT's stage, and the comparison is opponent-front-cost vs
   self-cost. The C hardcoded stage[1] and the printed cost, which is a
   different slot and a different quantity. */
static int eval_front_comparison(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    (void)actor;
    int act = g->activating_card;
    if (act < 0) return 0;
    /* comparison.rs:412 `gs.resolve_target_player("self")` - the MASTER side is
       always the acting player, NOT the condition's `target`, which is
       "opponent" in both corpus clauses (cards 844-845). */
    const RbPlayer *me = &g->p[actor];
    int idx = -1;
    for (int i = 0; i < RB_STAGE_SIZE; i++) if (me->stage[i] == act) { idx = i; break; }
    if (idx < 0) return 0;
    /* util::pos_to_area(idx).front_area().to_index(): Rule 4.5.7
       (core/zones.rs:224-232) -- left faces the opponent's RIGHT, center faces
       center, right faces the opponent's LEFT. STAGE_SIZE is 3, so the front
       area is the MIRRORED slot (2 - idx). The old line mapped left->left and
       right->right, i.e. it read the opponent's SAME slot. */
    int front = (RB_STAGE_SIZE - 1) - idx;
    int front_id = g->p[actor ^ 1].stage[front];
    if (front_id == RB_EMPTY_SLOT) return 0;
    Card cc;
    int master_cost = 0, front_cost = 0;
    char act_no[64] = "-", front_no[64] = "-";
    if (rb_decode_card_by_index((uint32_t)act, &cc)) {
        master_cost = cc.cost;
        snprintf(act_no, sizeof act_no, "%s", rb_card_string(cc.card_no_idx));
        rb_free_card(&cc);
    }
    if (rb_decode_card_by_index((uint32_t)front_id, &cc)) {
        front_cost = cc.cost;
        snprintf(front_no, sizeof front_no, "%s", rb_card_string(cc.card_no_idx));
        rb_free_card(&cc);
    }
    master_cost = rb_effective_stat((uint8_t)master_cost, (int16_t)rb_mods_get_cost((RbMods *)&g->mods, act));
    front_cost  = rb_effective_stat((uint8_t)front_cost,  (int16_t)rb_mods_get_cost((RbMods *)&g->mods, front_id));
    if (getenv("RB_COND_DEBUG"))
        fprintf(stderr, "[FRONT_CMP] act=%d(%s) idx=%d front=%d front_id=%d(%s) master_cost=%d front_cost=%d op=%s\n",
                act, act_no, idx, front, front_id, front_no, master_cost, front_cost,
                rb_cond_str(c, RB_CF_OPERATOR) ? rb_cond_str(c, RB_CF_OPERATOR) : "(null)");
    return compare_counts_op(rb_cond_str(c, RB_CF_OPERATOR), front_cost, master_cost);
}
/* evaluate_position_cost (comparison.rs:228-256), the arm the C had only half of.
   PRINTED cost of the card in the named slot (not the effective one - the C
   added the modifier), against `count` when comparison_target is not opponent.
   0 corpus nodes reach this shape today (the two 「正面」 clauses go through
   position "front"), so it is ported for shape-completeness and measured
   inert rather than claimed as a corpus fix. */
static int eval_position_cost_count(const RbCondCtx *ctx,
                                   const Condition *c, const char *position) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int pl = resolve_target_player(actor, c);
    int cid = rb_card_at_position(g, pl, position);
    if (cid < 0) return 0;
    if (!cond_matches_groups_and_type(g, c, cid)) return 0;
    int card_cost = cond_card_printed_cost(g, cid);
    int thr = 0; rb_cond_int(c, RB_CF_COUNT, &thr);
    const char *op = rb_cond_str(c, RB_CF_OPERATOR);
    return compare_counts_op(op ? op : ">=", card_cost, thr);
}
/* total_effective_cost (card.rs:1101) + sum_condition_costs (comparison.rs:390-404). */
static int cond_card_printed_cost(const struct GameState *g, int cid) {
    Card cc; int printed = 0;
    if (cid >= 0 && rb_decode_card_by_index((uint32_t)cid, &cc)) { printed = cc.cost; rb_free_card(&cc); }
    return printed;
}
static int cond_total_effective_cost(const struct GameState *g, const int *ids, int n) {
    int total = 0;
    for (int i = 0; i < n; i++) {
        if (ids[i] == RB_EMPTY_SLOT) continue;
        int v = rb_effective_stat((uint8_t)cond_card_printed_cost(g, ids[i]),
                                  (int16_t)rb_mods_get_cost((RbMods *)&g->mods, ids[i]));
        total += v > 0 ? v : 0;
    }
    return total > 255 ? 255 : total;
}
/* matches_condition_groups_and_type (predicates.rs:131-152) */
static int cond_matches_groups_and_type(const struct GameState *g, const Condition *c, int cid) {
    const CondValue *gn = cond_group_names(c);
    if (gn && gn->arr_n > 0) {
        int hit = 0;
        for (uint32_t i = 0; i < gn->arr_n && !hit; i++) {
            const char *t = (gn->arr[i].tag == RB_TAG_STR) ? gn->arr[i].s : NULL;
            if (t && rb_card_matches_group_str(cid, t)) hit = 1;
        }
        if (!hit) return 0;
    }
    const char *ct = rb_cond_str(c, RB_CF_CARD_TYPE);
    if (ct && *ct && !card_matches_card_type_filter(cid, ct)) return 0;
    return 1;
}
/* evaluate_cost_total (comparison.rs:341-388). 22 nodes / 13 pairs. The absent
   arm meant every 「コストの合計がN」 fell into the plain numeric path, which
   counts CARDS. `cost_total_operator` is absent from the corpus (0 nodes), so
   the operator always comes from `operator`, and the DEFAULT is "=" - not the
   ">=" compare_counts would have used. */
static int eval_cost_total(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int threshold = 0; rb_cond_int(c, RB_CF_COST_TOTAL, &threshold);
    const char *op = rb_cond_str(c, RB_CF_COST_TOTAL_OPERATOR);
    if (!op) op = rb_cond_str(c, RB_CF_OPERATOR);
    if (!op) op = "=";
    const char *src = rb_cond_str(c, RB_CF_SOURCE);
    const char *loc = rb_cond_str(c, RB_CF_LOCATION);
    int sum = 0;
    if ((src && (!strcmp(src, "preceding_moved") || !strcmp(src, "previous_moved_cards"))) || !loc) {
        /* comparison.rs:349-353 — `self.moved_cards`, read through this file's
           own reader for that key (resolve_moved_cards_source, condition.c:3290).
           The C carries that list in TWO fields: `those_cards` is the batch the
           immediately preceding move action left (execute_move_cards assigns it
           in cost.c), while `recently_moved` is the broader movement record that
           the queue drain RESETS at the start of every entry pass
           (ability_queue.c:1567). Reading recently_moved alone lost the cost's
           batch on the re-entry after an optional-cost answer, so
           「コストの合計が8」 saw 0 paid cards (parity_sequential D1). Rust's
           selection.moved_cards survives that round-trip; those_cards is its C
           twin, so prefer it and keep recently_moved as the fallback. */
        int moved[RB_MAX_ZONE]; int n = 0;
        if (g->n_those_cards > 0) {
            for (int i = 0; i < g->n_those_cards && i < RB_MAX_ZONE; i++)
                moved[n++] = g->those_cards[i];
        } else {
            for (int i = 0; i < g->n_recently_moved && i < RB_MAX_ZONE; i++)
                moved[n++] = g->recently_moved[i];
        }
        int keep[RB_MAX_ZONE]; int nk = 0;
        for (int i = 0; i < n; i++)
            if (cond_matches_groups_and_type(g, c, moved[i])) keep[nk++] = moved[i];
        sum = cond_total_effective_cost(g, keep, nk);
    } else {
        int pl = resolve_target_player(actor, c);
        const RbPlayer *P = &g->p[pl];
        int ids[RB_MAX_ZONE]; int n = 0;
        switch (zone_kind(loc)) {
            case ZK_STAGE:    n = RB_STAGE_SIZE;
                              for (int i = 0; i < n; i++) ids[i] = P->stage[i]; break;
            case ZK_HAND:     n = P->hand.n;
                              for (int i = 0; i < n; i++) ids[i] = P->hand.cards[i]; break;
            case ZK_DISCARD:
            case ZK_WAITROOM: n = P->discard.n;
                              for (int i = 0; i < n; i++) ids[i] = P->discard.cards[i]; break;
            /* comparison.rs:378-386 — every OTHER named location falls to
               `sum_condition_costs(condition, revealed_cards)`, so a
               revealed_cards clause sums the revealed set rather than 0. */
            default:
                n = g->n_revealed;
                for (int i = 0; i < n && i < RB_MAX_ZONE; i++) ids[i] = g->revealed_cards[i];
                break;
        }
        int keep[RB_MAX_ZONE]; int nk = 0;
        for (int i = 0; i < n; i++)
            if (ids[i] != RB_EMPTY_SLOT && cond_matches_groups_and_type(g, c, ids[i])) keep[nk++] = ids[i];
        sum = cond_total_effective_cost(g, keep, nk);
    }
    if (sum > 255) sum = 255;
    return compare_counts_op(op, sum, threshold);
}

/* ── evaluate_highest_cost_on_stage_condition (comparison.rs:458-477) ──
   The C hardcoded `stage[1]` and the PRINTED cost, so 「センターエリアにいる
   メンバーが最も大きいコストを持つ場合」 (cards 2104-2105, 2 nodes) was asked
   about the centre whether or not the condition names the centre, and ignored
   every cost modifier. Rust: the named position, the resolved target's player,
   the EFFECTIVE cost of that one card, and `.all()` over the OTHER members. */
static int eval_highest_cost(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    const char *pos = rb_cond_str(c, RB_CF_POSITION);
    if (!pos) return 0;
    int pl = resolve_target_player(actor, c);
    int cid = rb_card_at_position(g, pl, pos);
    if (cid < 0) return 0;
    const char *op = rb_cond_str(c, RB_CF_OPERATOR);
    if (!op) op = ">";
    const RbPlayer *P = &g->p[pl];
    int pos_cost = rb_effective_stat((uint8_t)cond_card_printed_cost(g, cid),
                                     (int16_t)rb_mods_get_cost((RbMods *)&g->mods, cid));
    for (int i = 0; i < RB_STAGE_SIZE; i++) {
        int other = P->stage[i];
        if (other == RB_EMPTY_SLOT || other == cid) continue;
        int oc = rb_effective_stat((uint8_t)cond_card_printed_cost(g, other),
                                   (int16_t)rb_mods_get_cost((RbMods *)&g->mods, other));
        if (!compare_counts_op(op, pos_cost, oc)) return 0;
    }
    return 1;
}

/* Mirror engine/src/ability/condition/card.rs:evaluate_position_condition.
   target defaults to "self"; resolve to a player; check that the player's
   stage slot for the given position is occupied. */
static int resolve_target_player(int actor, const Condition *c) {
    const char *t = rb_cond_str(c, RB_CF_TARGET);
    if (t && !strcmp(t, "opponent")) return 1 - actor;
    return actor; /* "self" or default */
}
static int eval_position(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int pl = resolve_target_player(actor, c);
    const RbPlayer *P = &g->p[pl];
    const char *pos = rb_cond_str(c, RB_CF_POSITION);
    if (!pos) return 1;
    if (!strcmp(pos, "center"))    return P->stage[1] != RB_EMPTY_SLOT;
    if (!strcmp(pos, "left_side")) return P->stage[0] != RB_EMPTY_SLOT;
    if (!strcmp(pos, "right_side"))return P->stage[2] != RB_EMPTY_SLOT;
    if (!strcmp(pos, "any"))
        return P->stage[0] != RB_EMPTY_SLOT || P->stage[1] != RB_EMPTY_SLOT || P->stage[2] != RB_EMPTY_SLOT;
    return 1;
}

/* ── both_condition (variant 2 alias) ──
   Mirror engine/src/ability/condition/card.rs:evaluate_both_condition.
    `values` is a list of card scores; the candidate pool is selected BY
    LOCATION (SuccessLiveZone ↁEsuccess only, LiveCardZone ↁElive only, anything
    else ↁEsuccess ⧺ live) and every listed score must be present. Dispatched
    from eval_comparison_inner when no comparison_type=="score" is present
    (variant 2 shared with comparison_condition). */
/* Rule 2.10: a live card's score is the value it contributes when its live
   succeeds; `values` lists score values that must all be present. */
static int eval_both_condition(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    const CondValue *vv = rb_cond_val(c, RB_CF_VALUES);
    if (!vv || vv->tag != RB_TAG_ARRAY || vv->arr_n == 0) return 0;
    int pl = target_player_idx(actor, c);
    const RbPlayer *P = &g->p[pl];
    const char *loc = rb_cond_str(c, RB_CF_LOCATION);
    int ids[RB_MAX_ZONE]; int n = 0;
    int only_success = loc && (!strcmp(loc, "success_live_zone") || !strcmp(loc, "success_live_card_zone"));
    int only_live    = loc && !strcmp(loc, "live_card_zone");
    if (!only_live)    for (int j = 0; j < P->success.n && n < RB_MAX_ZONE; j++) ids[n++] = P->success.cards[j];
    if (!only_success) for (int j = 0; j < P->live.n    && n < RB_MAX_ZONE; j++) ids[n++] = P->live.cards[j];
    for (uint32_t i = 0; i < vv->arr_n; i++) {
        int want = (vv->arr[i].tag == RB_TAG_I64) ? (int)vv->arr[i].i
                 : (vv->arr[i].tag == RB_TAG_STR && vv->arr[i].s) ? atoi(vv->arr[i].s) : 0;
        int found = 0;
        for (int j = 0; j < n && !found; j++) {
            Card cc; if (rb_decode_card_by_index((uint32_t)ids[j], &cc)) {
                if (cc.score == want) found = 1; rb_free_card(&cc);
            }
        }
        if (!found) return 0;
    }
    return 1;
}

/* Rust condition.rs:27-33 — a condition that names neither a location nor a
   card_type defaults its threshold to 0, not 1. */
static int comparison_default_count(const Condition *c) {
    return (rb_cond_str(c, RB_CF_LOCATION) || rb_cond_str(c, RB_CF_CARD_TYPE)) ? 1 : 0;
}
/* Rust comparison.rs:276-284 — with comparison_target "self" and a cost/score
   comparison, the threshold is the ACTIVATING card's own printed cost (or
   score), because the clause reads "more than this member". Falls back to the
   plain target count when there is no activating card, or it is not on the
   named player's stage. */
static int comparison_self_count(const RbCondCtx *ctx,
                                 const Condition *c, const char *ctype) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    const char *target = rb_cond_str(c, RB_CF_TARGET);
    if (!target) target = "self";
    int pl = target_player_idx(actor, c);
    if (target && !strcmp(target, "opponent")) pl = actor ^ 1;
    int act = g->activating_card;
    if (act < 0) return get_count_for_target(ctx, c, target);
    int on_stage = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++) if (g->p[pl].stage[i] == act) { on_stage = 1; break; }
    if (!on_stage) return get_count_for_target(ctx, c, target);
    Card cc;
    if (!rb_decode_card_by_index((uint32_t)act, &cc)) return get_count_for_target(ctx, c, target);
    int base = (ctype && !strcmp(ctype, "score")) ? cc.score : cc.cost;
    rb_free_card(&cc);
    if (ctype && !strcmp(ctype, "cost")) {
        int delta = rb_mods_get_cost((RbMods *)&g->mods, act);
        int v = base - delta;
        return v < 0 ? 0 : (v > 255 ? 255 : v);
    }
    return base;
}
/* Truthiness of a condition field, whatever tag the decoder chose for it.
 * vm.c writes a JSON `true` as RB_TAG_BOOL, but `all` is read with
 * `all.unwrap_or(false)` in Rust (condition.rs:463) and a producer that
 * encoded it as an integer or a string would otherwise make get_bool fail and
 * the shape silently route to the wrong evaluator. */
static int cond_truthy_field(const Condition *c, const char *key) {
    const CondValue *v = find_val(c, key);
    if (!v) return 0;
    switch (v->tag) {
        case RB_TAG_TRUE:  return 1;
        case RB_TAG_FALSE: return 0;
        case RB_TAG_I64:   return v->i ? 1 : 0;
        case RB_TAG_STR:   return (v->s && (!strcmp(v->s, "true") || !strcmp(v->s, "1"))) ? 1 : 0;
        default:           return 0;
    }
}
/* Rust comparison.rs:232-263. */
static int comparison_target_count(const RbCondCtx *ctx, const Condition *c,
                                   const char *ctype) {
    const struct GameState *g = ctx->g;
    const char *ct = rb_cond_str(c, RB_CF_COMPARISON_TARGET);
    int count = 0;
    if (ct) {
        if (!strcmp(ct, "opponent")) return get_count_for_target(ctx, c, "opponent");
        if (!strcmp(ct, "self") && ctype &&
            (!strcmp(ctype, "cost") || !strcmp(ctype, "score")))
            return comparison_self_count(ctx, c, ctype);
        if (rb_cond_str(c, RB_CF_RESOURCE_TYPE)) return get_count_for_target(ctx, c, ct);
        return rb_cond_int(c, RB_CF_COUNT, &count) ? count : comparison_default_count(c);
    }
    if (ctype && !strcmp(ctype, "cost")) {
        int lim = 0;
        if (rb_cond_int(c, RB_CF_COST_LIMIT, &lim)) return lim;
        if (rb_cond_int(c, RB_CF_COUNT, &count)) return count;
        /* comparison.rs:512-518 -- `cost_limit.or(count).or(entry_choice)`:
           the last term is the entry's conditional_choice, i.e. the number the
           player just chose at a select_number prompt. */
        {
            extern const char *rb_rules_get_conditional_choice(GameState *g);
            const char *cc = rb_rules_get_conditional_choice((struct GameState *)g);
            if (cc && *cc) return atoi(cc);
        }
        return 0;
    }
    if (ctype && !strcmp(ctype, "score")) return rb_cond_int(c, RB_CF_COUNT, &count) ? count : 0;
    if (rb_cond_int(c, RB_CF_COUNT, &count)) return count;
    return comparison_default_count(c);
}
/* Rust util/utility.rs:compare_counts -> compare_with_operator: default ">=",
   u8 operands, unknown operator fails CLOSED (false). */
static int cond_ref_compare(int actual, const char *op, int expected) {
    uint8_t a = (uint8_t)(actual < 0 ? 0 : actual > 255 ? 255 : actual);
    uint8_t e = (uint8_t)(expected < 0 ? 0 : expected > 255 ? 255 : expected);
    if (!op) op = ">=";
    if (!strcmp(op, ">=")) return a >= e;
    if (!strcmp(op, ">"))  return a >  e;
    if (!strcmp(op, "<=")) return a <= e;
    if (!strcmp(op, "<"))  return a <  e;
    if (!strcmp(op, "=") || !strcmp(op, "==") || !strcmp(op, "exact")) return a == e;
    if (!strcmp(op, "!=")) return a != e;
    if (!strcmp(op, "any")) return a >= e;
    return 0;
}
static int eval_comparison_inner(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int host_cid = ctx->host_cid;
    /* Rust evaluates check_self FIRST and short-circuits on it
       (card.rs:evaluate_comparison_condition line 1). */
    { int cs = eval_check_self(ctx, c); if (cs >= 0) return cs; }
    const char *loc = rb_cond_str(c, RB_CF_LOCATION);
    const char *agg = rb_cond_str(c, RB_CF_AGGREGATE);
    const char *ctype = rb_cond_str(c, RB_CF_COMPARISON_TYPE);
    const char *comparison_target = rb_cond_str(c, RB_CF_COMPARISON_TARGET);
    const char *position = rb_cond_str(c, RB_CF_POSITION);
    const char *ref_card = rb_cond_str(c, RB_CF_REFERENCE_CARD);
    /* comparison.rs:219-245 name + reference_card "previous_selected"
       (PL!S-pb2-003 Kanan). Reads RbResolverState.selection.chosen_names via
       Rust's PreviousSelected::last_with_chosen lockstep guard (resolver.rs:267-272),
       falling back to constituent-set intersection of picked vs moved names.
       Early return: negation is folded by the outer post-dispatch guard. */
    if (ctype && !strcmp(ctype, "name") && ref_card && !strcmp(ref_card, "previous_selected")) {
        int sel = (g->n_selected_cards > 0) ? g->selected_cards[g->n_selected_cards - 1] : -1;
        int mov = (g->n_resolution_moved > 0) ? g->resolution_moved[g->n_resolution_moved - 1]
                : ((g->n_recently_moved > 0) ? g->recently_moved[g->n_recently_moved - 1] : -1);
        if (sel < 0 || mov < 0) return 0;
        const char *chosen = NULL;
        {
            RbResolverState *res = rb_cur_resolver((GameState *)g);
            if (res && res->selection.n_chosen_names > 0 &&
                res->selection.n_chosen_names == g->n_selected_cards) {
                chosen = res->selection.chosen_names[res->selection.n_chosen_names - 1];
            }
        }
        char bn[192];
        int nb = rb_card_get_card_names(mov, bn, sizeof bn);
        if (chosen && chosen[0]) {
            const char *pb = bn;
            for (int j = 0; j < nb; j++, pb += strlen(pb) + 1)
                if (!strcmp(pb, chosen)) return 1;
            return 0;
        }
        char an[192];
        int na = rb_card_get_card_names(sel, an, sizeof an);
        if (na <= 0 || nb <= 0) return 0;
        const char *pa = an;
        for (int i = 0; i < na; i++, pa += strlen(pa) + 1) {
            const char *pb = bn;
            for (int j = 0; j < nb; j++, pb += strlen(pb) + 1)
                if (!strcmp(pa, pb)) return 1;
        }
        return 0;
    }
    /* classify_comparison (comparison.rs:51-62): SelectedVsSelfProperty and
       SelectedCostBound precede PaidCostThisTurn and GenericNumeric. */
    if (ref_card && !strcmp(ref_card, "previous_selected") &&
        comparison_target && !strcmp(comparison_target, "self") &&
        ctype && (!strcmp(ctype, "hearts") || !strcmp(ctype, "cost") || !strcmp(ctype, "blade"))) {
        int sel = (g->n_selected_cards > 0) ? g->selected_cards[g->n_selected_cards - 1] : -1;
        int self_id = g->activating_card;
        if (sel < 0 || self_id < 0) return 0;
        Card scc, mcc;
        if (!rb_decode_card_by_index((uint32_t)sel, &scc)) return 0;
        if (!rb_decode_card_by_index((uint32_t)self_id, &mcc)) { rb_free_card(&scc); return 0; }
        int r = 0;
        const char *op = rb_cond_str(c, RB_CF_OPERATOR);
        if (!strcmp(ctype, "hearts")) {
            int theirs[RB_MAX_HEARTS], n_th = 0;
            for (int i = 0; i < scc.num_base && i < scc.n_hearts; i++)
                if (scc.heart_count[i] > 0 && n_th < RB_MAX_HEARTS)
                    theirs[n_th++] = (int)scc.heart_color[i];
            if (n_th > 0) {
                for (int j = 0; j < mcc.num_base && j < mcc.n_hearts && !r; j++)
                    if (mcc.heart_count[j] > 0)
                        for (int t = 0; t < n_th; t++)
                            if (theirs[t] == (int)mcc.heart_color[j]) { r = 1; break; }
            }
        } else if (!strcmp(ctype, "cost")) {
            r = cond_ref_compare(scc.cost, op, mcc.cost);
        } else {
            r = cond_ref_compare(scc.blade, op, mcc.blade);
        }
        rb_free_card(&scc); rb_free_card(&mcc);
        return r;
    }
    if (ref_card && !strcmp(ref_card, "previous_selected") &&
        ctype && !strcmp(ctype, "cost") &&
        (!comparison_target || strcmp(comparison_target, "self") != 0)) {
        int sel = (g->n_selected_cards > 0) ? g->selected_cards[g->n_selected_cards - 1] : -1;
        if (sel < 0) return 0;
        Card scc;
        if (!rb_decode_card_by_index((uint32_t)sel, &scc)) return 0;
        rb_free_card(&scc);
        int v = rb_effective_stat((uint8_t)cond_card_printed_cost(g, sel),
                                  (int16_t)rb_mods_get_cost((RbMods *)&g->mods, sel));
        if (v < 0) v = 0;
        if (v > 255) v = 255;
        int want = 0; rb_cond_int(c, RB_CF_COUNT, &want);
        return cond_ref_compare(v, rb_cond_str(c, RB_CF_OPERATOR), want);
    }
    /* ── D4: Rust's EARLY RETURNS, in Rust's order (comparison.rs:60-95). Each
       one RETURNS, so none of them folds `negation` itself - the outer
       post-dispatch guard is the single negation for all of them. ── */
    /* :60-70 paid_cost_this_turn. 1 node (card 449). Placed FIRST, ahead of
       every numeric path, exactly as Rust places it: with no comparison_type
       and no bound, the numeric path would answer `cost >= 0`, true for every
       card every turn. */
    if (cond_truthy_field(c, "paid_cost_this_turn")) {
        int need = 1; rb_cond_int(c, RB_CF_COUNT, &need);
        if (need < 1) need = 1;
        return eval_paid_cost_this_turn(g, host_cid) >= need;
    }
    /* :71-73 energy_relative. 2 nodes (card 1853). */
    if (ctype && !strcmp(ctype, "energy_relative"))
        return eval_relative_energy(ctx, c);
    /* :74-80 comparison_type "cost" + location "activating_card". 3 nodes
       (cards 705-707). `game_state.activating_card` is the CARD, not the
       activating id, so a missing activating card falls through to the numeric
       path in Rust - which is what the `if` below reproduces. */
    if (ctype && !strcmp(ctype, "cost") && loc && !strcmp(loc, "activating_card")) {
        if (g->activating_card >= 0)
            return eval_activating_cost(g, c, g->activating_card);
    }
    /* :81-85 original_value + comparison_type "score". 2 nodes (2469-2470). */
    if (cond_truthy_field(c, "original_value") && ctype && !strcmp(ctype, "score"))
        return eval_original_score(ctx, c);
    /* :86-89 position == "front". 2 nodes (844-845 ab#1). */
    if (position && !strcmp(position, "front"))
        return eval_front_comparison(ctx, c);
    /* card_count.rs:1542-1577 -- 「それらがすべて同じユニット名を持つカードの
       場合」 (PL!S-pb2-020-N): the compared quantity is the number of DISTINCT
       unit names among the PRECEDING step's moved cards; a unitless card counts
       as its own name, so any unitless card breaks the all-same verdict. It is
       compared against `count` (1) with `=`. The C had no same_unit_name arm at
       all, so the condition always fell through to a numeric path over an empty
       selection and the heart choice never appeared. `those_cards` is the batch
       the immediately preceding move left; `recently_moved` is the fallback
       (same preference as eval_cost_total above, parity_sequential D1). */
    if (cond_truthy_field(c, "same_unit_name")) {
        const char *msrc = rb_cond_str(c, RB_CF_SOURCE);
        if (msrc && (!strcmp(msrc, "preceding_moved") ||
                     !strcmp(msrc, "previous_moved_cards"))) {
            int moved[RB_MAX_ZONE];
            int n = 0;
            if (g->n_those_cards > 0) {
                for (int i = 0; i < g->n_those_cards && i < RB_MAX_ZONE; i++)
                    moved[n++] = g->those_cards[i];
            } else {
                for (int i = 0; i < g->n_recently_moved && i < RB_MAX_ZONE; i++)
                    moved[n++] = g->recently_moved[i];
            }
            const char *units[RB_MAX_ZONE];
            int n_units = 0;
            int unitless = 0;
            for (int i = 0; i < n; i++) {
                if (moved[i] == RB_EMPTY_SLOT) continue;
                const char *u = rb_card_unit_name(moved[i]);
                if (!u || !*u) { unitless++; continue; }
                int dup = 0;
                for (int j = 0; j < n_units; j++)
                    if (!strcmp(units[j], u)) { dup = 1; break; }
                if (!dup && n_units < RB_MAX_ZONE) units[n_units++] = u;
            }
            int distinct = n_units + unitless;
            int want = 1;
            rb_cond_int(c, RB_CF_COUNT, &want);
            const char *op = rb_cond_str(c, RB_CF_OPERATOR);
            if (!op) op = "=";
            return eval_operator(distinct, op, want);
        }
    }
    /* :90-94 position + comparison_type "cost" -> evaluate_position_cost. The
       opponent branch below IS that evaluator for comparison_target
       "opponent"; Rust also has a plain-count branch (comparison.rs:246-255)
       whose THRESHOLD is `count` and whose subject is the PRINTED cost, which
       the old body got wrong twice - it summed a modifier into the cost and
       hardcoded max_other as the threshold. */
    if (position && ctype && !strcmp(ctype, "cost") && !comparison_target)
        return eval_position_cost_count(ctx, c, position);
    /* condition.rs:456-464 is_all_cost_comparison: comparison_type "cost", no
     * position / count / values, comparison_target absent or "self", and
     * all == true. Rust routes that to evaluate_all_cost_comparison_condition
     * (comparison.rs:409), which compares the SELF stage's costs against the
     * OPPONENT's maximum. The condition carried `location: "ステージ"` (a
     * display string, not a zone name), so with no dispatch arm it fell
     * through to the eval_location tail, resolved zero cards, and answered
     * false unconditionally -- PL!S-bp5-016-N could never trigger. */
    { int all_flag = cond_truthy_field(c, "all");
      if (all_flag && ctype && !strcmp(ctype, "cost") &&
          !position && !rb_cond_str(c, RB_CF_COUNT) &&
          !(rb_cond_val(c, RB_CF_VALUES) && rb_cond_val(c, RB_CF_VALUES)->tag == RB_TAG_ARRAY &&
            rb_cond_val(c, RB_CF_VALUES)->arr_n > 0) &&
          (!comparison_target || !strcmp(comparison_target, "self")))
          return eval_all_cost_comparison(ctx, c);
    }
    if (ctype && !strcmp(ctype, "cost") && position &&
        comparison_target && !strcmp(comparison_target, "opponent")) {
        /* comparison.rs:459-491 evaluate_position_cost, ported exactly:
           the self card must exist; group_names (ANY of the list) and
           card_type filter the SELF card only; both costs are PRINTED
           (base) costs -- no modifiers -- and the opponent's is read
           unconditionally at the same position (0 when absent); the
           operator defaults to ">=". The old body added cost modifiers
           through `rb_mods_get_cost((RbMods *)g, ...)` -- `mods` is not at
           offset 0 of GameState, so that was an out-of-object read -- and it
           filtered the opponent's card too. */
        int self_player = target_player_idx(actor, c);
        int self_id = rb_card_at_position(g, self_player, position);
        if (self_id == RB_EMPTY_SLOT) return 0;
        const CondValue *groups = rb_cond_val(c, RB_CF_GROUP_NAMES);
        if (groups && groups->tag == RB_TAG_ARRAY && groups->arr_n > 0) {
            int any = 0;
            for (uint32_t gi = 0; gi < groups->arr_n; gi++)
                if (groups->arr[gi].tag == RB_TAG_STR &&
                    rb_card_matches_group_str(self_id, groups->arr[gi].s)) { any = 1; break; }
            if (!any) return 0;
        }
        const char *card_type = rb_cond_str(c, RB_CF_CARD_TYPE);
        if (card_type && !card_matches_card_type_filter(self_id, card_type)) return 0;
        Card cc;
        int self_cost = 0;
        if (rb_decode_card_by_index((uint32_t)self_id, &cc)) {
            self_cost = (int)cc.cost;
            rb_free_card(&cc);
        }
        int opponent_cost = 0;
        int opponent_id = rb_card_at_position(g, self_player ^ 1, position);
        if (opponent_id != RB_EMPTY_SLOT &&
            rb_decode_card_by_index((uint32_t)opponent_id, &cc)) {
            opponent_cost = (int)cc.cost;
            rb_free_card(&cc);
        }
        const char *op = rb_cond_str(c, RB_CF_OPERATOR);
        int verdict = eval_operator(self_cost, op ? op : ">=", opponent_cost);
        if (rb_ability_debug_enabled())
            fprintf(stderr, "[POS_COST] actor=%d self_pl=%d self=%d cost=%d opp=%d cost=%d op=%s -> %d\n",
                    actor, self_player, self_id, self_cost, opponent_id, opponent_cost,
                    op ? op : ">=", verdict);
        return verdict;
    }
    /* both_condition: values = required scores that must ALL be present among the
       player's success/live cards. It shares variant 2 with comparison_condition
       but carries NO comparison_type=="score", so route it here. Mirrors
       card.rs:evaluate_both_condition. */
    const CondValue *bvals = rb_cond_val(c, RB_CF_VALUES);
    /* mod.rs:301-304 is_both_condition: values present AND NO operator. The C
       guard omitted the operator test, so a cost-total comparison carrying
       `values` (Chisato PL!SP-bp1-003-P: operator "=", values 10/20/30/40/50,
       comparison_type cost) was routed here instead of the numeric membership
       test and could never match. */
    if (bvals && bvals->tag == RB_TAG_ARRAY && bvals->arr_n > 0 &&
        !(ctype && !strcmp(ctype, "score")) && !rb_cond_str(c, RB_CF_OPERATOR))
        return eval_both_condition(ctx, c);
    /* hanayo: location=success_live_card_zone, card_type=live_card, count=6, operator=>=, comparison_type=score, aggregate=total
       ↁEsum of card scores in zone, not count. Mirrors engine/src/ability/condition/card.rs evaluate_comparison. */
    /* comparison.rs:302-359 -- the score comparison's LEFT operand is
       get_count_for_condition (my total) and the RIGHT is
       comparison_target_count (the named seat's total). The location branch
       below only covers a NAMED location; with none (「ライブの合計スコアが
       相手より高い場合」, the shape with no dispatch arm of its own) the C
       skipped both and answered from a count of 0. */
    if (!loc && agg && !strcmp(agg, "total") && ctype && !strcmp(ctype, "score")) {
        const char *tgt = rb_cond_str(c, RB_CF_TARGET);
        int left = get_count_for_target(ctx, c, tgt ? tgt : "self");
        int right = comparison_target_count(ctx, c, ctype);
        const char *op = rb_cond_str(c, RB_CF_OPERATOR);
        if (getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[CMP_TOTAL] left=%d op=%s right=%d\n",
                    left, op ? op : ">=", right);
        return eval_operator(left, op ? op : ">=", right);
    }
    if (loc && agg && !strcmp(agg,"total") && ctype && !strcmp(ctype,"score")) {
        int pl = target_player_idx(actor, c);
        const RbPlayer *P=&g->p[pl];
        const char *ct = rb_cond_str(c, RB_CF_CARD_TYPE);
        /* card_count.rs:1449-1478: a score-total comparison whose target
           resolves to "both" aggregates BOTH seats, because
           resolve_condition_player("both") deliberately collapses to self and
           the opponent's lives would otherwise be silently dropped from the
           sum. Only the literal-threshold shape does this -- when
           comparison_target is set, the right side already supplies the
           opponent's total and the left must stay mine alone
           (PL!S-pb1-022-L 「スコアが相手と等しい場合」). */
        const char *ctgt = rb_cond_str(c, RB_CF_TARGET);
        const char *cscope = rb_cond_str(c, RB_CF_SCOPE);
        const char *ctgt_eff = ctgt ? ctgt : "self";
        /* card.rs:82-89 resolve_target_for_scope: "both" only when the target
           IS "both", or it defaults to self AND the scope is "both". */
        int both = !rb_cond_str(c, RB_CF_COMPARISON_TARGET) &&
                   (!strcmp(ctgt_eff,"both") ||
                    (!strcmp(ctgt_eff,"self") &&
                     cscope && !strcmp(cscope,"both")));
        int sum=0;
        if(!strcmp(loc,"success")||!strcmp(loc,"success_zone")||!strcmp(loc,"success_live_zone")||!strcmp(loc,"success_live_card_zone")){
            for(int q=0;q<(both?2:1);q++){
                const RbPlayer *PQ=&g->p[both ? (pl ^ q) : pl];
                for(int i=0;i<PQ->success.n;i++){
                    if(ct && !card_matches_card_type_filter(PQ->success.cards[i], ct)) continue;
                    Card cc; if(!rb_decode_card_by_index((uint32_t)PQ->success.cards[i],&cc)) continue;
                    sum += cc.score;
                    rb_free_card(&cc);
                }
                /* card_count.rs:1284-1302 -- ver.1.09 / PL!-bp8-013-N: while
                   the seat's 常時 reference bonus is active AND its success
                   zone holds at least one card, the referenced total is +2
                   (「自分の成功ライブカード置き場にカードがあるかぎり、その
                   合計の値を＋２する」). It re-prices the REFERENCE only; the
                   live total is untouched. */
                if (PQ->success.n > 0)
                    sum += (PQ == &g->p[0])
                               ? g->mods.p1_success_zone_score_ref_bonus
                               : g->mods.p2_success_zone_score_ref_bonus;
            }
        } else if(!strcmp(loc,"hand")){
            for(int i=0;i<P->hand.n;i++){
                if(ct && !card_matches_card_type_filter(P->hand.cards[i], ct)) continue;
                Card cc; if(!rb_decode_card_by_index((uint32_t)P->hand.cards[i],&cc)) continue;
                sum += cc.score;
                rb_free_card(&cc);
            }
        } else if(!strcmp(loc,"live")||!strcmp(loc,"live_card_zone")||
                  !strcmp(loc,"live_zone")||!strcmp(loc,"stage")){
            /* count_for_player_target's score arm (card.rs:4410-4436 via
               comparison.rs): the live zone's scored cards are SUMMED, not
               counted. Without this a 「ライブカード置き場のスコアの合計が8以上」
               condition counted 3 cards against a threshold of 8 and could
               never pass (measured: PL!-PR-020-PR's Honoka threshold). */
            const RbBag *bag = !strcmp(loc,"stage") ? NULL : &P->live;
            if (bag) {
                for(int i=0;i<bag->n;i++){
                    if(ct && !card_matches_card_type_filter(bag->cards[i], ct)) continue;
                    Card cc; if(!rb_decode_card_by_index((uint32_t)bag->cards[i],&cc)) continue;
                    sum += cc.score;
                    rb_free_card(&cc);
                }
            } else {
                sum = count_in_zone(g,pl,loc);
            }
        } else {
            /* fallback: count */
            sum = count_in_zone(g,pl,loc);
        }
        int thr=0; rb_cond_int(c, RB_CF_COUNT, &thr);
        const char *op=rb_cond_str(c, RB_CF_OPERATOR);
        /* comparison.rs:355-359: the LEFT operand is this player's total and the
           RIGHT one comes from comparison_target_count(), not the literal
           `count`. PL!S-pb1-022-L 「自分と相手のライブの合計スコアが同じ場合」 is
           exactly this shape: without the arm the right side was the absent
           count (0) and a tied 2-vs-2 live never activated its restriction.
           card_count.rs:1457-1478 says the same for the left side: it must stay
           MINE alone when comparison_target is set. */
        if (comparison_target)
            return eval_operator(sum, op, comparison_target_count(ctx, c, ctype));
        return eval_operator(sum, op, thr);
    }
    const char *resource = rb_cond_str(c, RB_CF_RESOURCE_TYPE);
    if (resource && strncmp(resource, "heart", 5) == 0) {
        int color = atoi(resource[5] == '_' ? resource + 6 : resource + 5);
        const char *heart_pos = rb_cond_str(c, RB_CF_POSITION);
        int pos_idx = stage_index_of_position(heart_pos);
        int start = pos_idx >= 0 ? pos_idx : 0;
        int end = pos_idx >= 0 ? pos_idx + 1 : RB_STAGE_SIZE;
        int actual = 0;
        const RbPlayer *P = &g->p[target_player_idx(actor, c)];
        for (int i = start; i < end; i++) {
            int cid = P->stage[i];
            if (cid == RB_EMPTY_SLOT) continue;
            Card cc;
            if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
            for (int h = 0; h < cc.n_hearts && h < cc.num_base; h++)
                if ((int)cc.heart_color[h] == color) actual += cc.heart_count[h];
            rb_free_card(&cc);
        }
        int threshold = 0;
        rb_cond_int(c, RB_CF_COUNT, &threshold);
        const char *operator = rb_cond_str(c, RB_CF_OPERATOR);
        return eval_operator(actual, operator ? operator : ">=", threshold);
    }
    /* is_highest_cost_on_stage (condition.rs:447-452): position set, and NO
       count / position_compare / comparison_target. The old gate hardcoded
       `position == "center"` as well, so a clause naming any other slot never
       reached the evaluator at all. */
    if (position && !rb_cond_val(c, RB_CF_COUNT) && !rb_cond_val(c, RB_CF_POSITION_COMPARE) &&
        !rb_cond_val(c, RB_CF_COMPARISON_TARGET)) {
        return eval_highest_cost(ctx, c);
    }
    /* Rust condition.rs:458-470 (route_location_condition): a distinct
       condition that names a `locations` ARRAY is the combined-zone
       evaluator, not the single-zone one. Without this, eval_location only
       ever looked at locations[0]. */
    if (cond_distinct_is_set(c)) {
        const CondValue *locs = rb_cond_val(c, RB_CF_LOCATIONS);
        if (locs && locs->tag == RB_TAG_ARRAY && locs->arr_n > 0)
            return eval_multi_location(ctx, c);
    }
    const CondValue *vv = rb_cond_val(c, RB_CF_VALUES);
    int has_values = (vv && vv->tag == RB_TAG_ARRAY && vv->arr_n > 0);
    /* D4 cost_total (comparison.rs:139-141). Placed where Rust returns: AFTER
       the `values` membership tail, which therefore WINS for the 6 corpus
       nodes that carry both (cards 2031-2034: revealed_cards + values +
       cost_total) - Rust never reaches evaluate_cost_total for those. */
    if (rb_cond_val(c, RB_CF_COST_TOTAL) && !has_values)
        return eval_cost_total(ctx, c);
    /* comparison_target clauses never take the location route: Rust's
       numeric tail compares get_count_for_condition (self side) against
       comparison_target_count (the named seat), while eval_location would
       count the named zone for the condition's own target against the
       literal `count` field -- Tang's 「相手より(エネルギー)多い」 (7v7)
       passed as 7 > 1.

       A `resource_type` clause never takes it either: Rust's
       get_count_for_condition answers resource_type FIRST (card_count.rs:
       1436-1541) and hand_count/energy are plain zone lengths that IGNORE
       `location` and `card_type` -- hand_count is `p.hand.len()`. Routing
       PL!S-bp2-007-R＋'s 「手札が7枚以下の場合」 through eval_location applied
       the clause's `card_type: live_card` to the HAND and counted 0, so the
       <= 7 gate was satisfied at any hand size (measured: 8 hand cards still
       drew). */
    if (loc && !has_values && !(ctype && !strcmp(ctype, "cost")) && !comparison_target &&
        !rb_cond_val(c, RB_CF_CHARACTERS) && !rb_cond_str(c, RB_CF_RESOURCE_TYPE))
        return eval_location(ctx, c);
    /* `comparison_type: "cost"` deliberately does NOT take the eval_location
       route above. Rust's evaluate_comparison_condition has no
       evaluate_location_condition delegation anywhere in it: a cost clause
       always reaches `get_count_for_condition` (the EFFECTIVE-COST SUM) and then
       compare_counts. Routing it through eval_location made the C COUNT CARDS,
       which is why 「自分のステージにコスト13以上のメンバーがいる」 (cards 77-80,
       count 13 / >=) answered "1 card is not >= 13" and could never pass.
       comparison.rs:47-157 + card.rs:3974-4198. */
    int cnt = get_count_for_condition(ctx, c);
    if (getenv("RB_MOVE_DEBUG") && !(ctype && !strcmp(ctype, "cost")))
        fprintf(stderr, "[CMP_NUM] cnt=%d op=%s thr=%d loc=%s ct=%s agg=%s",
                cnt, rb_cond_str(c, RB_CF_OPERATOR) ? rb_cond_str(c, RB_CF_OPERATOR) : ">=",
                comparison_target_count(ctx, c, ctype),
                loc ? loc : "-", ctype ? ctype : "-", agg ? agg : "-");
    if (getenv("RB_MOVE_DEBUG") && ctype && !strcmp(ctype, "cost"))
        fprintf(stderr, "[CMP_COST] cnt=%d op=%s thr=%d loc=%s ct=%s answer=%s\n",
                cnt, rb_cond_str(c, RB_CF_OPERATOR) ? rb_cond_str(c, RB_CF_OPERATOR) : ">=",
                comparison_target_count(ctx, c, ctype),
                loc ? loc : "-", rb_cond_str(c, RB_CF_CARD_TYPE) ? rb_cond_str(c, RB_CF_CARD_TYPE) : "-",
                rb_rules_get_conditional_choice((GameState *)g)
                    ? rb_rules_get_conditional_choice((GameState *)g) : "-");
    if (vv && vv->tag == RB_TAG_ARRAY) {
        /* Rust comparison.rs:110-136: `values` is a MEMBERSHIP test, not a
           threshold. For comparison_type "score" it asks whether any live or
           success card carries one of the listed scores; otherwise it asks
           whether the computed count is one of the listed values. */
        if (ctype && !strcmp(ctype, "score")) {
            int pl = target_player_idx(actor, c);
            const RbPlayer *P = &g->p[pl];
            /* comparison.rs:322-333: the pool is the zone the condition NAMES
               (success_live_card_zone or live_card_zone); an unknown location
               yields an empty pool (fail closed). The C scanned success AND
               live, so the live card under test satisfied its own condition
               (saikou: a score-2 card in the success zone still got +1 because
               the score-1 live card itself was in the live zone). */
            const RbBag *bag = NULL;
            if (loc && (!strcmp(loc, "success_live_card_zone") ||
                        !strcmp(loc, "success_live_zone")))
                bag = &P->success;
            else if (loc && (!strcmp(loc, "live_card_zone") ||
                             !strcmp(loc, "live_zone")))
                bag = &P->live;
            if (!bag) return 0;
            for (int i = 0; i < bag->n; i++) {
                Card cc;
                if (!rb_decode_card_by_index((uint32_t)bag->cards[i], &cc)) continue;
                int s = cc.score;
                rb_free_card(&cc);
                for (uint32_t k = 0; k < vv->arr_n; k++) {
                    int want = (vv->arr[k].tag == RB_TAG_I64) ? (int)vv->arr[k].i
                             : (vv->arr[k].tag == RB_TAG_STR && vv->arr[k].s) ? atoi(vv->arr[k].s) : -1;
                    if (want == s) return 1;
                }
            }
            return 0;
        }
        for (uint32_t k = 0; k < vv->arr_n; k++) {
            int want = (vv->arr[k].tag == RB_TAG_I64) ? (int)vv->arr[k].i
                     : (vv->arr[k].tag == RB_TAG_STR && vv->arr[k].s) ? atoi(vv->arr[k].s) : -1;
            if (want == cnt) return 1;
        }
        if (getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[CMP_VALUES] cnt=%d n=%u ct=%s loc=%s -> no match\n",
                    cnt, (unsigned)vv->arr_n, ctype ? ctype : "-", loc ? loc : "-");
        return 0;
    }
    int res = eval_operator(cnt, rb_cond_str(c, RB_CF_OPERATOR),
                            comparison_target_count(ctx, c, ctype));
    if (cond_truthy_field(c, "original_value") && getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[ORIG_CMP] cnt=%d op='%s' thr=%d res=%d ct='%s' loc='%s' grp='%s' host=%d\n",
                cnt, rb_cond_str(c, RB_CF_OPERATOR) ? rb_cond_str(c, RB_CF_OPERATOR) : ">=",
                comparison_target_count(ctx, c, ctype), res,
                ctype ? ctype : "-", loc ? loc : "-",
                rb_cond_str(c, RB_CF_GROUP) ? rb_cond_str(c, RB_CF_GROUP) : "-", host_cid);
    /* comparison.rs:143-152 — the revealed_cards post-check. A card_type'd
       comparison over revealed cards that PASSED with a count of zero is
       forced to false while anything is actually revealed: "the revealed set
       has no card of this type" is not the same as "the threshold was met by
       an empty set". 6 corpus nodes carry card_type + revealed_cards. */
    if (res && rb_cond_str(c, RB_CF_CARD_TYPE) && loc && !strcmp(loc, "revealed_cards") &&
        g->n_revealed > 0 && cnt == 0)
        res = 0;
    /* comparison.rs:153-157 — Rust's OWN second negation, on top of the outer
       post-dispatch guard at condition.rs:643-656. A Comparison condition
       carries no exemption there, so the two cancel: Rust's answer for a
       negated numeric comparison is the UN-negated comparison. The C folded it
       once and therefore answered the opposite for exactly the 3 corpus nodes
       that reach this tail (cards 1212-1214 ab#0, 「自分が余剰ハートを持たない場合」).
       Both halves are reproduced: negated here, negated again on return. */
    if (cond_truthy_field(c, "negation")) res = !res;
    return res;
}
/* ── movement (variant 3) ── */

/* Mirror util.rs's group_names read: the wire field is an ARRAY, and Rust's
   `get_group_names()` therefore yields None for a condition that carries none.
   The C used get_str(), which returns NULL for an array — so the filter was
   silently absent rather than merely empty. */
static const CondValue *cond_group_names(const Condition *c) {
    const CondValue *v = rb_cond_val(c, RB_CF_GROUP_NAMES);
    if (!v || v->tag != RB_TAG_ARRAY || v->arr_n == 0) return NULL;
    for (uint32_t i = 0; i < v->arr_n; i++)
        if (v->arr[i].tag == RB_TAG_STR && v->arr[i].s) return v;
    return NULL;
}
static int cond_group_names_match(int card_id, const CondValue *gn) {
    if (!gn || card_id < 0) return 0;
    for (uint32_t i = 0; i < gn->arr_n; i++) {
        const char *t = (gn->arr[i].tag == RB_TAG_STR) ? gn->arr[i].s : NULL;
        if (t && rb_card_matches_group_str(card_id, t)) return 1;
    }
    return 0;
}

/* state.rs:157-162 / :120-125 — which condition supplies the group filter for
   the nested has_moved gate: the NESTED one when it carries a `group_names` key
   at all, otherwise the OUTER one.
     nested_condition.get_group_names().map(|g| g.to_vec())
         .or_else(|| condition.get_group_names().map(|g| g.to_vec()))
   `Option<&[String]>` makes "key absent" and "key present but empty" DIFFERENT,
   so the presence test goes through find_val rather than cond_group_names()
   (which collapses both to NULL). */
static const Condition *cond_group_filter_source(const Condition *nested,
                                                  const Condition *outer) {
    if (rb_cond_val(nested, RB_CF_GROUP_NAMES)) return nested;
    return outer;
}

/* state.rs:142 — `groups.as_ref().is_none_or(|g| g.iter().any(|name|
   card_matches_group_str(db, card_id, Some(name))))`: no list filters nothing,
   a list (even an EMPTY one, where `any` is false) must match. The old body of
   the has_moved branch read the list with get_str(), which always yields NULL for
   the RB_TAG_ARRAY that vm.c stores — so the filter could never reject anything. */
static int cond_group_filter_ok(int card_id, const Condition *src) {
    const CondValue *gn = rb_cond_val(src, RB_CF_GROUP_NAMES);
    if (!gn) return 1;
    if (gn->tag != RB_TAG_ARRAY) return 1;
    for (uint32_t i = 0; i < gn->arr_n; i++) {
        const char *t = (gn->arr[i].tag == RB_TAG_STR) ? gn->arr[i].s : NULL;
        if (t && rb_card_matches_group_str(card_id, t)) return 1;
    }
    return 0;
}

/* state.rs:696-707 — which card a baton-touch condition's group/cost filter
   describes. `location` decides: if SELF is in the discard/waitroom then SELF is
   the replaced member and the filter names the ARRIVING member; otherwise SELF
   is arriving and the filter names the REPLACED member. */
static int baton_touch_check_card(const struct GameState *g, const char *location) {
    int loc_discard = location && (!strcmp(location, "discard") || !strcmp(location, "waitroom"));
    return loc_discard ? g->baton_touch_arriving_card_id
                       : g->baton_touch_replaced_member_id;
}

/* ── movement:"position_change" — the READER g->position_change_events never had.
 *
 * Rust ability/condition/state.rs:869-908 (inside evaluate_movement_condition):
 *
 *     "position_change" => {
 *         let pce_match = self.position_event_matches_filters(
 *             &self.game_state.position_change_events, condition);
 *         let tm_match = if !pce_match && self.activating_card_id.is_some() {
 *             let entry_snapshot = self.game_state.entry_trigger_moved_cards();
 *             let in_current_batch = |cid: i16| {
 *                 cid == self.activating_card_id.unwrap_or(-1)
 *                     && (self.moved_cards.contains(&cid)
 *                         || entry_snapshot.as_ref().is_some_and(|v| v.contains(&cid))
 *                         || self.game_state.recently_moved_cards.as_ref()
 *                                .is_some_and(|v| v.contains(&cid)))
 *             };
 *             self.game_state.turn_area_movements.iter().any(|m| {
 *                 self.activating_card_id == Some(m.moved_card_id)
 *                     && m.effect_only
 *                     && in_current_batch(m.moved_card_id)
 *             })
 *         } else { false };
 *         (pce_match || tm_match) && self.moved_cards_match_cost_limit(condition)
 *     }
 *
 * BEFORE THIS, `g->position_change_events[]` had exactly ONE reference in the
 * whole C tree — the reset at src/core/game_state_abilities.c:589. Its writer
 * (rb_record_stage_position_swap, src/core/modifiers.c:1033-1050) had landed, so
 * the array was filled every area change and read by nobody: an event log with
 * no consumer. Rust reads it in THREE places (state.rs:871, :938, :1162) and
 * two of the three need only `moved_card_id`. This function is the first of the
 * three.
 *
 * REACHABILITY, measured with the engine's own decoder over the shipped bytecode
 * (tools/census_fx.c, 2116 card-ability pairs, 0 decode fallbacks):
 * `movement:"position_change"` is carried by **26 condition nodes on 26 distinct
 * card-ability pairs** — 21 with `self_target`, 3 with `group_names`,
 * 4 naming a `position`, 2 with `area_direction:"from"`, 0 negated. The C
 * previously answered all 26 with `g->n_recently_moved > 0`, which is a
 * different predicate entirely. */
static const char *const RB_POS_NAMES[RB_STAGE_SIZE] = {
    "left_side", "center", "right_side"
};

/* state.rs:524-568 `position_event_matches_filters`. Rust takes `events` as a
   parameter so the same filter can be pointed at any event list; the C has one
   list and inlines it. `RbPositionChangeEvent.card_id` is Rust's
   `moved_card_id` and `.position` is Rust's `new_position` (modifiers.c:1038
   writes `target_index` for the source event, :1046+ writes `source_index` for
   the target event — exactly modifiers.rs:1822/:1833 inverted per side). */
static int position_event_matches_filters(const struct GameState *g,
                                          const Condition *c) {
    if (g->n_position_change_events <= 0) return 0;   /* state.rs:529-531 */
    const char *ad = rb_cond_str(c, RB_CF_AREA_DIRECTION);    /* state.rs:534 */
    int is_from = (ad && !strcmp(ad, "from"));
    int self_target = 0; rb_cond_bool(c, RB_CF_SELF_TARGET, &self_target);   /* :536 */
    const CondValue *gn = rb_cond_val(c, RB_CF_GROUP_NAMES);               /* :541 */
    const char *req_pos = rb_cond_str(c, RB_CF_POSITION);                    /* :554 */
    if (req_pos && !*req_pos) req_pos = NULL;
    for (int i = 0; i < g->n_position_change_events; i++) {
        const RbPositionChangeEvent *e = &g->position_change_events[i];
        if (self_target && g->activating_card != e->card_id) continue;  /* :536-540 */
        if (gn && gn->tag == RB_TAG_ARRAY && gn->arr_n > 0) {         /* :541-553 */
            int any = 0;
            for (uint32_t k = 0; k < gn->arr_n && !any; k++) {
                const char *gname = (gn->arr[k].tag == RB_TAG_STR) ? gn->arr[k].s : NULL;
                if (gname && *gname &&
                    rb_card_matches_group_str(e->card_id, gname)) any = 1;
            }
            if (!any) continue;
        }
        if (req_pos) {                                              /* :554-565 */
            /* state.rs:555-559 -- `area_direction:"from"` compares the event's
               OLD position and everything else its NEW one. The field the first
               half needs is RbPositionChangeEvent.old_position, which
               rb_record_stage_swap now writes (modifiers.rs:1821 / :1832). */
            int check_pos = is_from ? e->old_position : e->position;
            if (check_pos < 0 || check_pos >= (int)(sizeof(RB_POS_NAMES) /
                                                    sizeof(RB_POS_NAMES[0])) ||
                strcmp(RB_POS_NAMES[check_pos], req_pos)) continue;
        }
        if (getenv("RB_COND_DEBUG"))
            fprintf(stderr, "[PCE_MATCH] i=%d card=%d new=%d old=%d self_t=%d -> match\n",
                    i, e->card_id, e->position, e->old_position, self_target);
        return 1;                                                    /* :566 */
    }
    if (getenv("RB_COND_DEBUG"))
        fprintf(stderr, "[PCE_MATCH] no match: n=%d self_t=%d req_pos=%s gn=%s act=%d\n",
                g->n_position_change_events, self_target, req_pos ? req_pos : "-",
                (gn && gn->tag == RB_TAG_ARRAY) ? "array" : "-", g->activating_card);
    return 0;
}

/* state.rs:574-591 `moved_cards_match_cost_limit`. `Some(recently_moved_cards)`
   is the C's `g->recently_moved[]` (rb_record_card_movement appends to both,
   modifiers.c:756). Returns TRUE for a condition with no `cost_limit`, which is
   MEASURED rather than assumed: `cost_limit` appears on **0 of the 26**
   `movement:"position_change"` nodes and **0 of the 18** `movement:"moves"`
   nodes (tools/census_fx.c section E), so this conjunct cannot change any
   corpus verdict today — it is ported so the reader is whole, not because it
   fires. */
static int moved_cards_match_cost_limit(const struct GameState *g,
                                        const Condition *c) {
    int lim;
    if (!rb_cond_int(c, RB_CF_COST_LIMIT, &lim)) return 1;            /* state.rs:575-577 */
    const char *op = rb_cond_str(c, RB_CF_COST_LIMIT_OPERATOR);    /* :578-581 */
    if (!op) op = ">=";
    if (g->n_recently_moved <= 0) return 0;                /* :582-584 */
    for (int i = 0; i < g->n_recently_moved; i++)           /* :585-590 */
        if (rb_card_matches_cost_limit(g->recently_moved[i], lim, op)) return 1;
    return 0;
}

/* state.rs:988-995 `is_watched_placement` — the destination gate a
   `movement:"moves"` energy watcher applies to ONE batch_movements entry.
   Rust compares `m.dest_zone` as a String; the C stores the same field as an
   RbZoneId (rabuka.h:1476), so the comparison goes through the canonical zone
   table with rb_zone_equivalent (core/data.c:1029) — the same idiom the
   destination filter at condition.c:3573 already uses. An unrecognised
   want_dest can never equal a real zone, so it must resolve to "no match"
   rather than letting RB_ZONEID_UNKNOWN match everything. */
static int moves_watched_placement(const RbBatchMovement *m,
                                   const char *want_dest, RbZoneId want_zone) {
    /* Rule 7.5.2: during the energy phase the turn player moves the top card
       of the energy deck into the energy zone -- the arrival these watchers
       filter. */
    int dz_ok;
    if (want_dest[0]) {
        dz_ok = (want_zone != RB_ZONEID_UNKNOWN) &&
                rb_zone_equivalent((RbZoneId)m->dest_zone, want_zone);
    } else {
        /* A bare 「置き場に置かれた」 watches ONLY energy arrivals. Rust tests
           the two SPELLINGS "energy" / "energy_zone" as a STRING disjunction
           (movement.rs:1404-1406):
               m.dest_zone == "energy" || m.dest_zone == "energy_zone"
           The C stores dest_zone as an RbZoneId, and RB_ZONEID_ENERGY and
           RB_ZONEID_ENERGY_ZONE are distinct enum values naming the same
           physical zone (data.c rb_zone_equivalent declares exactly that pair),
           so the comparison goes through the equivalence: a raw `==` against
           either spelling drops events recorded with the other. */
        dz_ok = rb_zone_equivalent((RbZoneId)m->dest_zone, RB_ZONEID_ENERGY);
    }
    return dz_ok && m->effect_only;
}

/* state.rs:1012-1035 `dest_ok` — the destination re-check inside energy_ok. NOTE
   this one does NOT require effect_only (unlike moves_watched_placement), and
   Rust writes the zone as a bare `(energy || energy_zone || under_member) &&
   == want_dest`. The set-membership conjunct is implied by the equality that
   follows it, so only the equality is load-bearing; it is kept explicit here so
   the shape still matches the Rust if the set is ever widened. */
static int moves_dest_ok(const RbBatchMovement *m, const char *want_dest, RbZoneId want_zone) {
    if (!want_dest[0]) return 1;                  /* state.rs:1012-1014 */
    if (want_zone == RB_ZONEID_UNKNOWN) return 0;
    RbZoneId d = (RbZoneId)m->dest_zone;
    /* movement.rs:1447-1452 tests the string set
       energy || energy_zone || under_member, then equality with want_dest. */
    int in_set = (d == RB_ZONEID_ENERGY ||
                  rb_zone_equivalent(d, RB_ZONEID_ENERGY_ZONE) ||
                  d == RB_ZONEID_UNDER_MEMBER);
    return in_set && rb_zone_equivalent(d, want_zone);
}

static int eval_movement(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int host_cid = ctx->host_cid;
    const char *mv = rb_cond_str(c, RB_CF_MOVEMENT);
    if (!mv) mv = rb_cond_str(c, RB_CF_SOURCE); /* some use source */
    /* Inline (enqueue-time) evaluation has NO queue entry, so g->activating_card
       is a leftover (measured 0). The host card the caller names IS the card
       whose ability is being evaluated, which is what Rust's activating_card_id
       holds during resolution. Rust checks conditions only with the resolver
       attached, so this restores the same identity without inventing one. */
    int act_cid = g->activating_card;
    if (g->queue.n_entries == 0 && host_cid >= 0) act_cid = host_cid;

    /* movement=="position_change" — state.rs:869-908. Dispatched FIRST, before
       the baton_touch group gate below, because Rust's `match movement` has
       `"position_change"` as its own arm and the baton_touch group filter is
       inside the baton_touch arm only. The old body had NO arm for this value,
       so all 26 corpus nodes fell through to `return has_any ? 1 : 0`. */
    if (mv && !strcmp(mv, "position_change")) {
        int pce_match = position_event_matches_filters(g, c);        /* :870-873 */
        int tm_match = 0;
        if (!pce_match && act_cid >= 0) {                 /* :874-906 */
            int ec = 0;
            const int16_t *ev = rb_entry_trigger_moved_cards(g, &ec);   /* :881 */
            int in_batch = 0;
            for (int i = 0; i < g->n_turn_area_movements && !in_batch; i++) {
                const RbBatchMovement *m = &g->turn_area_movements[i];
                if (m->moved_card_id != act_cid) continue;  /* :900 */
                if (!m->effect_only) continue;                       /* :901 */
                /* in_current_batch: the ACTIVATING card must be in this
                   batch's moved set. The C has one such set, not three, so the
                   three Rust disjuncts collapse onto the C's own
                   rb_entry_trigger_moved_cards / recently_moved pair — the same
                   pair every other "the cards just moved" reader in this file
                   uses (condition.c:3290-3301, :3727-3732). */
                for (int q = 0; q < ec; q++)
                    if (ev[q] == m->moved_card_id) { in_batch = 1; break; }
                if (in_batch) break;
                for (int q = 0; q < g->n_recently_moved; q++)
                    if (g->recently_moved[q] == m->moved_card_id) { in_batch = 1; break; }
            }
            tm_match = in_batch;
        }
        return (pce_match || tm_match) && moved_cards_match_cost_limit(g, c);  /* :907 */
    }

    /* movement=="moved" — state.rs:865-868 routes this value to
     * `evaluate_has_moved` (:1140-1178), which is the SECOND of the three
     * `position_change_events` readers:
     *
     *     moved_cards_match_cost_limit(condition, gs)
     *         && current_entry()
     *               .and_then(|e| e.triggering_member_id)
     *               .or(self.activating_card)
     *               .is_some_and(|cid| gs.position_change_events.iter()
     *                                 .any(|event| event.moved_card_id == cid))
     *
     * `moved_card_id` is `event.card_id` -- C's RbPositionChangeEvent
     * (rabuka.h:1478-1494). It is a MEMBERSHIP test on one card id, not a filter:
     * no position, no group, no self_target, and NO `area_direction`. That is
     * deliberately narrower than the `position_change` arm above, which is why it
     * needs its own case rather than falling into `has_any`.
     *
     * Before this the C had no arm for the value, so `movement:"moved"` fell
     * through to `return has_any ? 1 : 0` -- true whenever ANY card had moved
     * recently, false whenever none had. Corpus reachability, measured on
     * cards/abilities.json: exactly **1** of the 46 `dynamic_count` nodes and 9 of
     * the movement-condition nodes carry it ("moves" 8, "moved" 1), so this is a
     * narrow fix.
     *
     * `triggering_member_id` is read from the current queue entry
     * (RbQueueEntry.triggering_member_id, rabuka.h:1029); -1 is Rust's `None`,
     * which is also what `queue_mint_dummy_entry` sets
     * (ability_queue.c:485), so a minted dummy correctly falls through to
     * `activating_card` exactly as Rust's `.or(...)` does. */
    if (mv && !strcmp(mv, "moved")) {
        int cid = -1;
        if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
            cid = g->queue.entries[g->queue.cur].triggering_member_id;
        if (cid < 0) cid = g->activating_card;                   /* .or(activating) */
        int hit = 0;
        for (int i = 0; i < g->n_position_change_events; i++)    /* :1162 */
            if (g->position_change_events[i].card_id == cid) { hit = 1; break; }
        return hit && moved_cards_match_cost_limit(g, c);       /* :1164 */
    }

    /* movement=="live_success" -- movement.rs:1319
       `"live_success" => self.game_state.live_success_triggered_this_turn`.
       The C has no global determination flag; live_success[pl] is the per-seat
       record the determination writes (live.c:822/943/1965) and the same
       signal RB_COND_OPPONENT_LIVE_SUCCESS reads for the other seat. Without
       this arm the value fell to the has_any tail below, which asks about
       recently_moved cards and never about a succeeded live (measured:
       parity_int_gaps c1's live-success arm failed while the area-move arm of
       the same OR condition passed). */
    if (mv && !strcmp(mv, "live_success"))
        return g->live_success[target_player_idx(actor, c)] ? 1 : 0;

    /* movement=="baton_touch" routes to state.rs::evaluate_baton_touch_condition,
       whose group_names gate is the discriminator on PL!SP-bp4-005-R＋ (Ren):
       「『Liella!』のメンバーからバトンタッチして登場しており」. Applied HERE, in
       addition to whatever has_any resolves to, so the existing (looser)
       recently-moved behaviour is preserved for every condition that does not
       name a group. */
    const CondValue *bt_groups = cond_group_names(c);
    if (mv && !strcmp(mv, "baton_touch")) {
        /* movement.rs:706-710 -- `if baton_touch_count == 0 return false`.
           Without this a plain play with NO baton touch still satisfied Q229
           (measured I4: the ability drew 3). */
        if (baton_touch_count_for(g, target_player_idx(actor, c)) == 0) return 0;
        const Condition *bt_te = rb_cond_obj(c, RB_CF_TRIGGER_EVENT);
        /* movement.rs:1238-1241 -- `location` is the condition field OR the
           trigger_event fallback (`.or_else(|| te.location)`). The C read only
           the top-level field, so PL!-pb2-009-PP (location lives in
           trigger_event=discard) checked the REPLACED member instead of the
           arriving one and a cost-9 non-μ's baton touch passed the gate. */
        const char *bt_loc = rb_cond_str(c, RB_CF_LOCATION);
        if (!bt_loc && bt_te) bt_loc = rb_cond_str(bt_te, RB_CF_LOCATION);
        /* movement.rs:1001-1012 -- discard/waitroom means SELF was replaced, so
           group/cost describe the ARRIVING member; otherwise they describe the
           REPLACED one. */
        int check_id = baton_touch_check_card(g, bt_loc);
        if (bt_groups) {
            if (check_id < 0) return 0;               /* state.rs:722 -- no such card → fail */
            if (!cond_group_names_match(check_id, bt_groups)) {
                if (getenv("RB_MOVE_DEBUG")) {
                    fprintf(stderr, "[BT_ARM] group gate FAILED for %d; want '%s' (card unit '%s' group '%s')\n",
                            check_id, bt_groups, rb_card_unit_name(check_id),
                            rb_card_group_name(check_id));
                }
                return 0;  /* state.rs:718 */
            }
        }
        /* movement.rs:1107-1131 -- cost_limit applies to the SAME card, with
           the operator defaulting to ">=" and the EFFECTIVE cost compared
           (Q304/Q319: a 常時 ability may have shifted it). */
        int bt_cost_limit = 0;
        if (rb_cond_int(c, RB_CF_COST_LIMIT, &bt_cost_limit)) {
            if (check_id < 0) return 0;
            const char *cl_op = rb_cond_str(c, RB_CF_COST_LIMIT_OPERATOR);
            if (!cl_op || !*cl_op) cl_op = ">=";
            int eff = rb_effective_stat((uint8_t)cond_card_printed_cost(g, check_id),
                                        (int16_t)rb_mods_get_cost((RbMods *)&g->mods, check_id));
            if (getenv("RB_MOVE_DEBUG"))
                fprintf(stderr, "[BT_ARM] check=%d eff_cost=%d op=%s limit=%d\n",
                        check_id, eff, cl_op, bt_cost_limit);
            if (!compare_counts_op(cl_op, eff, bt_cost_limit)) return 0;
        }
        /* movement.rs:1132-1146 -- card_property, evaluated on the SAME card
           with negation as an XOR: `if negation == has_prop return false`.
           The C had no property gate here at all, so a baton-touch condition
           naming a property passed on any card. */
        const char *bt_prop = rb_cond_str(c, RB_CF_CARD_PROPERTY);
        if (bt_prop && check_id >= 0 && !strcmp(bt_prop, "has_blade_heart")) {
            Card cc;
            int bt_decoded = rb_decode_card_by_index((uint32_t)check_id, &cc);
            int bt_has_bh = bt_decoded ? rb_card_has_blade_heart(&cc) : 0;
            if (bt_decoded) rb_free_card(&cc);
            int bt_neg = 0; rb_cond_bool(c, RB_CF_NEGATION, &bt_neg);
            if (bt_neg == bt_has_bh) return 0;
        }
        /* movement.rs:1031-1074 -- ability_filter + card_type, applied to the
           SAME card as group_names (the replaced member when self is arriving).
           PL!S-bp5-001-R＋ 「能力を持たないメンバーからバトンタッチして登場した
           場合」 is the shape: without this filter the draw fired on ANY baton
           touch, including one that replaced an abled member. */
        {
            const char *bt_af = rb_cond_str(c, RB_CF_ABILITY_FILTER);
            const char *bt_ct = rb_cond_str(c, RB_CF_CARD_TYPE);
            if (bt_af || bt_ct) {
                if (check_id < 0) return 0;          /* movement.rs:1071-1073 */
                int na = rb_card_num_abilities((uint32_t)check_id);
                if (bt_af) {
                    if (!strcmp(bt_af, "no_ability")) {
                        if (na != 0) return 0;       /* movement.rs:1037-1041 */
                    } else if (!strcmp(bt_af, "has_ability")) {
                        if (na == 0) return 0;       /* movement.rs:1042-1045 */
                    } else {
                        return 0;                   /* :1046-1051 fail closed */
                    }
                }
                if (bt_ct) {
                    int ok = 0;
                    if (!strcmp(bt_ct, "member_card") || !strcmp(bt_ct, "member"))
                        ok = rb_card_is_member(check_id);
                    else if (!strcmp(bt_ct, "live_card"))
                        ok = rb_card_is_live(check_id);
                    if (!ok) return 0;               /* movement.rs:1054-1070 */
                }
            }
        }
        /* movement.rs:1075-1088 -- the baton-touch SOURCE character. Field
           first, trigger_event fallback. Rust tests
           `card.name_key.contains(source_name)` on the REPLACED member; the C
           name matcher is the normalized containment of util.rs::card_matches_
           characters (util.c:762-776), so it is the same question. PL!N-pb1-022-
           P＋ 「「三船栞子」からバトンタッチして登場した場合」 is the shape: the
           arm had no source gate, so replacing ANY member fired it. */
        {
            const char *bt_source = rb_cond_str(c, RB_CF_BATON_TOUCH_SOURCE);
            if (!bt_source && bt_te) bt_source = rb_cond_str(bt_te, RB_CF_SOURCE_CHARACTER);
            if (bt_source && *bt_source) {
                if (check_id < 0) return 0;           /* movement.rs:1085-1087 */
                if (!rb_card_matches_characters(check_id, &bt_source, 1)) return 0;
            }
            /* movement.rs:1089-1106 -- 「「X」以外の…からバトンタッチ」: the
               REPLACED member must NOT be X. */
            const CondValue *bt_exc = rb_cond_val(c, RB_CF_EXCLUDE_CHARACTERS);
            if (bt_exc && bt_exc->tag == RB_TAG_ARRAY) {
                for (uint32_t k = 0; k < bt_exc->arr_n; k++) {
                    const char *ex = bt_exc->arr[k].tag == RB_TAG_STR ? bt_exc->arr[k].s : NULL;
                    if (ex && rb_card_matches_characters(check_id, &ex, 1)) return 0;
                }
            }
        }
        /* movement.rs:1176-1199 (has_cost_comparison): compare the REPLACED
           member's cost against the ACTIVATING card's PRINTED cost. `relative_to`
           is not consulted -- Rust always uses the activating card. The old arm
           ignored this entirely, so an EQUAL-cost baton touch fired Q229
           (measured I3: got 6 expected 3). */
        const Condition *bt_cc = bt_te ? rb_cond_obj(bt_te, RB_CF_COST_COMPARISON) : NULL;
        const char *bt_ctype = rb_cond_str(c, RB_CF_COMPARISON_TYPE);
        if ((bt_ctype && !strcmp(bt_ctype, "cost")) || bt_cc) {
            int replaced_cost = g->baton_touch_replaced_member_cost;
            int act = g->activating_card;
            if (replaced_cost >= 0 && act >= 0) {
                int current_cost = cond_card_printed_cost(g, act);
                const char *bt_op = rb_cond_str(c, RB_CF_OPERATOR);
                if (!bt_op && bt_cc) bt_op = rb_cond_str(bt_cc, RB_CF_OPERATOR);
                if (!compare_counts_op(bt_op, replaced_cost, current_cost)) return 0;
            }
        }
        /* movement.rs:1171 -- the baton_touch arm ends with `true`. The C had no
           return here, so the verdict fell through to the generic
           `has_any = n_recently_moved > 0` tail: at ENQUEUE time the batch was
           non-empty (verdict 1) but at EXECUTION time recently_moved is already
           cleared (verdict 0), and rb_execute_effect_ex's top-level condition
           gate then silently skipped the whole sequential (trigger_paths
           Miyamiya: energy +2 and the draw never ran). Every gate above has
           already returned 0 on failure, so reaching here means the arm
           matched. */
        return 1;
    }

    /* movement=="moves" — condition/state.rs:917-1103. The C had NO arm for this
       value at all, so all 8 corpus `movement:"moves"` nodes fell through to
       `return has_any ? 1 : 0` below.
       MEASURED here over cards/abilities.json (own count, not inherited):
       8 nodes; energy_placed 5, self_effect_only 3, watches_area_move 2,
       destination 1, cost_limit 0. CRUCIALLY every one of those flags lives in
       the NESTED `trigger_event` object, not at the condition's top level — so a
       top-level-only read silently drops all of them and the arm degenerates to
       this_card_moved. That nested object is exactly Rust's `te`
       (state.rs:856, :920/:922/:984/:1084) and the C already carries it as a
       nested Condition (vm.c:1644 cond_add_cond "trigger_event"; fetched with
       get_cond, condition.c:127). */
    if (mv && !strcmp(mv, "moves")) {
        const Condition *te = rb_cond_obj(c, RB_CF_TRIGGER_EVENT);
        /* Rust `player` is the resolved condition player (state.rs:861-862
           resolve_condition_player(target)), NOT the raw actor. */
        const int pl = target_player_idx(actor, c);

        /* movement.rs:1174-1233 evaluate_revealed_card_moved -- PL!HS-bp8-018-L
           Holiday∞Holiday is the ONE corpus condition with location
           "revealed_cards": the subject is a card revealed by THIS player's
           yell, not the live card carrying the ability, so the generic
           this_card_moved path below can never match it. Rust takes this
           dedicated branch FIRST, before reading self_effect_only. */
        {
            const char *rloc = rb_cond_str(c, RB_CF_LOCATION);
            if (!rloc && te) rloc = rb_cond_str(te, RB_CF_LOCATION);
            if (rloc && !strcmp(rloc, "revealed_cards")) {
                if (g->n_revealed == 0) return 0;          /* :1189-1192 */
                int verdict = 0;
                for (int src = 0; src < 2 && !verdict; src++) {
                    const RbBatchMovement *arr =
                        src == 0 ? g->batch_movements : g->turn_area_movements;
                    int n = src == 0 ? g->n_batch_movements : g->n_turn_area_movements;
                    for (int i = 0; i < n && !verdict; i++) {
                        const RbBatchMovement *m = &arr[i];
                        if (!m->effect_only) continue;             /* :1204 */
                        if (m->source_zone == m->dest_zone) continue; /* :1205 */
                        int is_revealed = 0;
                        for (int k = 0; k < g->n_revealed; k++)
                            if (g->revealed_cards[k] == m->moved_card_id) { is_revealed = 1; break; }
                        if (!is_revealed) continue;                /* :1206 */
                        if (m->cause_player_id != pl) continue;    /* :1207 */
                        /* in_current_batch (:1193-1202). */
                        int in_batch = 0;
                        for (int k = 0; k < g->n_recently_moved && !in_batch; k++)
                            if (g->recently_moved[k] == m->moved_card_id) in_batch = 1;
                        int ec = 0;
                        const int16_t *ev = rb_entry_trigger_moved_cards(g, &ec);
                        for (int k = 0; k < ec && !in_batch; k++)
                            if (ev[k] == m->moved_card_id) in_batch = 1;
                        if (!in_batch) continue;                   /* :1208 */
                        verdict = 1;
                    }
                }
                if (getenv("RB_MOVE_DEBUG"))
                    fprintf(stderr, "[REVEALED_MOVE] pl=%d revealed=%d verdict=%d "
                            "n_batch=%d n_turn=%d\n", pl, g->n_revealed, verdict,
                            g->n_batch_movements, g->n_turn_area_movements);
                return verdict;                                   /* :1222 */
            }
        }

        /* state.rs:918-923 — condition first, trigger_effect as the fallback.
           -1 is Rust's None; 0/1 are a present true/false. */
        int self_effect_only = -1, energy_placed = -1, watches_area_move = 0;
        int t = 0;
        if (rb_cond_bool(c, RB_CF_SELF_EFFECT_ONLY, &t))                             self_effect_only = t;
        else if (te && rb_cond_bool(te, RB_CF_SELF_EFFECT_ONLY, &t))                  self_effect_only = t;
        if (rb_cond_bool(c, RB_CF_ENERGY_PLACED, &t))                                 energy_placed = t;
        else if (te && rb_cond_bool(te, RB_CF_ENERGY_PLACED, &t))                     energy_placed = t;
        if (rb_cond_bool(c, RB_CF_WATCHES_AREA_MOVE, &t))                             watches_area_move = t;
        else if (te && rb_cond_bool(te, RB_CF_WATCHES_AREA_MOVE, &t))                 watches_area_move = t;

        /* state.rs:979-982 — destination, condition first then te, "" if neither. */
        const char *want_dest = rb_cond_str(c, RB_CF_DESTINATION);
        if (!want_dest && te) want_dest = rb_cond_str(te, RB_CF_DESTINATION);
        if (!want_dest) want_dest = "";
        const RbZoneId want_zone = rb_zone_id_from_str(want_dest);

        /* state.rs:935-961 `this_card_moved`:
             in_pce || (in_tam && in_current_batch) || in_trigger_batch        */
        int this_card_moved = 0;
        /* act_cid, not the raw field: an inline enqueue-time scan has NO queue
           entry, so g->activating_card is a leftover (measured 0) -- the same
           convention the position_change arm above uses. */
        if (act_cid >= 0) {
            const int cid = act_cid;
            for (int i = 0; i < g->n_position_change_events; i++)   /* :936-940 in_pce */
                if (g->position_change_events[i].card_id == cid) { this_card_moved = 1; break; }
            if (!this_card_moved) {
                int in_tam = 0;
                for (int i = 0; i < g->n_turn_area_movements; i++)  /* :941-945 */
                    if (g->turn_area_movements[i].moved_card_id == cid) { in_tam = 1; break; }
                if (in_tam) {
                    /* in_current_batch (:946-951). Rust's `self.moved_cards` is the
                       evaluator's borrowed effect slice (ability/condition.rs:59)
                       and the C has no counterpart field. The already-landed
                       `position_change` arm above (condition.c:1446-1457) collapses
                       the same three Rust disjuncts onto the C's own
                       entry-trigger / recently_moved pair, so this arm follows that
                       established convention rather than inventing a second one. */
                    int ec = 0;
                    const int16_t *ev = rb_entry_trigger_moved_cards(g, &ec);
                    for (int q = 0; q < ec; q++)
                        if (ev[q] == cid) { this_card_moved = 1; break; }
                    for (int q = 0; q < g->n_recently_moved && !this_card_moved; q++)
                        if (g->recently_moved[q] == cid) this_card_moved = 1;
                }
            }
            /* in_trigger_batch (:956-959). Deferred cross-seat resolutions run AFTER
               the movement batch is cleared, so the enqueue-time snapshot of the
               triggering batch is the durable record that THIS card's move caused
               this very trigger. */
            if (!this_card_moved) {
                int ec = 0;
                const int16_t *ev = rb_entry_trigger_moved_cards(g, &ec);
                for (int q = 0; q < ec; q++)
                    if (ev[q] == cid) { this_card_moved = 1; break; }
            }
        }

        /* state.rs:962-976 `area_ok`. A DIFFERENT card moving does not satisfy
           「このメンバーがエリアを移動する」 — Rust's explicit `false` arm, so the
           self_effect_only shortcut is gated on this_card_moved, NOT on its own. */
        int area_ok = 0;
        if (getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[AREA_CHECK] act=%d this_moved=%d n_pce=%d n_tam=%d self_only=%d\n",
                    act_cid, this_card_moved, g->n_position_change_events,
                    g->n_turn_area_movements, self_effect_only);
        if (this_card_moved) {
            if (self_effect_only < 0) {
                area_ok = 1;                       /* is_none_or -> vacuously true */
            } else {
                /* :969-975. Rust's `area_by` is last_area_move_by_player, which is
                   the LAST turn_area_movements entry's cause_player_id
                   (core/game_state/mod.rs:1005-1008); the C stores cause_player_id
                   as a player index, so the identity test is an index equality
                   against the resolved condition player. */
                int area_by = -1, area_id = rb_entry_snapshot_last_area_move_card_id(g);
                if (g->n_turn_area_movements > 0) {
                    const RbBatchMovement *last = &g->turn_area_movements[g->n_turn_area_movements - 1];
                    if (area_id < 0) area_id = last->moved_card_id;
                    area_by = last->cause_player_id;
                }
                area_ok = (area_id >= 0) && (area_by == pl);
            }
        }

        /* state.rs:977 `let energy_ok = energy_placed.is_none_or(|_| { ... })`.
           is_none_or is vacuously TRUE when the flag is absent, which is why
           energy_ok starts at 1 and is only recomputed when the flag is present. */
        int energy_ok = 1;
        if (energy_placed >= 0) {
            energy_ok = 0;
            int energy_player = -1, seen_placement = 0;
            /* :1002-1009 live_has / energy_val. Rust ORs a per-entry
               snapshot_movements scan with this live scan; RbQueueEntry
               (rabuka.h:1001-1041) carries trigger_moved_cards but NO movement
               snapshot, so only the live half is representable here and energy_val
               is evaluated over the live batch alone. */
            for (int i = g->n_batch_movements - 1; i >= 0; i--) {
                const RbBatchMovement *m = &g->batch_movements[i];
                if (!moves_watched_placement(m, want_dest, want_zone)) continue;
                energy_ok = 1;
                if (!seen_placement) {             /* :1047-1057: MOST RECENT wins,
                                                    so a mixed batch whose latest
                                                    placement is opponent-caused
                                                    must not satisfy the flag. */
                    energy_player = m->cause_player_id;
                    seen_placement = 1;
                }
            }
            /* :1060 `energy_val && dest_ok && player_ok` */
            if (energy_ok) {
                int dest_ok = 0;
                for (int i = 0; i < g->n_batch_movements && !dest_ok; i++)
                    if (moves_dest_ok(&g->batch_movements[i], want_dest, want_zone)) dest_ok = 1;
                energy_ok = dest_ok;
            }
            /* :1058-1059 player_ok — note the `unwrap_or(false)`, so an ABSENT
               self_effect_only is already true here; only a present TRUE one
               constrains the placer. */
            /* Rust `!self_effect_only.unwrap_or(false)`: an ABSENT flag is
               false. The C spells absent as -1, which is TRUTHY in C, so the
               old `if (self_effect_only)` applied the placer filter to every
               watcher that never asked for it. */
            if (energy_ok && self_effect_only > 0) energy_ok = (energy_player == pl);
            /* Permanent diagnostic, same shape as Rust's [ENERGY_PLACED_VERDICT]
               (ability/condition/movement.rs:1483-1493). */
            if (getenv("RB_MOVE_DEBUG"))
                fprintf(stderr, "[ENERGY_PLACED_VERDICT] dest='%s' n_batch=%d "
                        "energy_player=%d pl=%d self_only=%d verdict=%d\n",
                        want_dest, g->n_batch_movements, energy_player, pl,
                        self_effect_only, energy_ok);
        }

        /* state.rs:1085-1089 the disambiguation, then the four-way verdict.
           watches_area_move separates pure-energy texts (Ren bp7-005 ab#1, no move
           language) from 〜か compounds (Sumire bp5-004 ab#0, either disjunct).

           ON THE PEER PATCH'S TAUTOLOGY: it wrote
               (energy_placed.is_none() && (self_effect_only.is_some() || 1))
           where Rust (state.rs:1086-1088) writes
               energy_placed.is_none() && (self_effect_only.is_some()
                                           || condition.get_movement().unwrap_or("") == "moves")
           The `|| 1` IS a tautology, but Rust's own disjunct it replaced is ALSO
           constant-true: the arm is only ever entered through
           `match condition.get_movement() { "moves" => ... }` (state.rs:864-917),
           so `get_movement() == "moves"` cannot be false here. The peer line was
           therefore VALUE-CORRECT and merely redundant — not a bug. It is written
           here in the reduced, non-tautological form `energy_placed.is_none()`,
           with the reason recorded so the dropped disjunct is not re-added. */
        int has_area_check  = watches_area_move || (energy_placed < 0);
        int has_energy_check = (energy_placed >= 0);
        if (getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[MOVES_INPUT] mv=%s act=%d energy_placed=%d self_only=%d "
                    "watches_area=%d area_ok=%d n_batch=%d n_recent=%d\n",
                    mv, act_cid, energy_placed, self_effect_only, watches_area_move,
                    area_ok, g->n_batch_movements, g->n_recently_moved);
        if (!has_area_check && !has_energy_check)      return 1;   /* :1094-1095 */
        if (has_area_check && has_energy_check)        return (area_ok || energy_ok); /* :1096 */
        if (has_area_check)                            return area_ok;             /* :1098 */
        return energy_ok;                                                    /* :1100 */
    }

    int has_any = g->n_recently_moved > 0;
    /* If condition specifies a card filter (e.g. group), check if any recently
       moved matches. The group goes through rb_card_matches_group_str, the
       canonical unit-first / series-derived matcher: the raw `group` record
       index this used to read is "" for all 2,639 cards, so the test rejected
       every card unconditionally. */
    if (has_any) {
        const char *group = NULL;
        const CondValue *gn = cond_group_names(c);
        if (gn) group = gn->arr[0].s;
        const char *ctype = rb_cond_str(c, RB_CF_CARD_TYPE);
        if (group || ctype) {
            has_any = 0;
            for(int i=0;i<g->n_recently_moved;i++){
                int cid=g->recently_moved[i];
                if(ctype && !card_matches_card_type_filter(cid, ctype)) continue;
                if(group && !rb_card_matches_group_str(cid, group)) continue;
                has_any=1; break;
            }
        }
    }
    if (mv && (!strcmp(mv,"has_moved") || !strcmp(mv,"hasMoved") || !strcmp(mv,"has_moved_stage"))) {
        return has_any ? 1 : 0;
    }
    /* movement.rs:1315-1318 — standalone "not_moved"/"notmoved" is the
       PER-CARD "this activating card has not moved this turn" test, NOT the
       global recently_moved ring. PL!N-pb1-004-R ab#0 (常時: 「このターンに
       このメンバーが移動していないかぎり、ブレード2を得る」) was denied its
       2 blades on deployment because ANY card moving (even the opponent's)
       flipped has_any and made this arm false. The C twin of
       has_card_moved_this_turn is card_moved_this_turn(g, act_cid), with
       Rust's None => true when there is no activating card. */
    if (mv && (!strcmp(mv,"not_moved") || !strcmp(mv,"notMoved") || !strcmp(mv,"notmoved")))
        return (act_cid < 0) ? 1 : !card_moved_this_turn(g, act_cid);
    return has_any ? 1 : 0;
}

/* ── stage_members_share_heart_colour (Rust variant 20) ── */
/* condition.rs:790-861 evaluate_stage_members_share_heart_colour -- collect
   the STAGE members matching `target` and `group_names`, require `count` of
   them (「3人以上おり、かつ」 rides on the same set), then intersect their
   PRINTED base-heart colour sets; an empty stage or an empty intersection
   fails. Base hearts, not current: the clause is about the members
   themselves, and modifiers belong to the effects this gate checks. */
static int eval_stage_members_share_heart_colour(const RbCondCtx *ctx,
                                                 const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int pl = target_player_idx(actor, c);
    const RbPlayer *P = &g->p[pl];
    const CondValue *gv = rb_cond_val(c, RB_CF_GROUP_NAMES);
    int ids[RB_STAGE_SIZE]; int n = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++) {
        int cid = P->stage[i];
        if (cid == RB_EMPTY_SLOT) continue;
        Card cc;
        if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
        int is_member = cond_card_is_member(&cc);
        rb_free_card(&cc);
        if (!is_member) continue;
        if (gv && gv->tag == RB_TAG_ARRAY && gv->arr_n > 0) {
            int hit = 0;
            for (uint32_t k = 0; k < gv->arr_n && !hit; k++)
                if (gv->arr[k].tag == RB_TAG_STR && gv->arr[k].s &&
                    rb_card_matches_group_str(cid, gv->arr[k].s)) hit = 1;
            if (!hit) continue;
        }
        ids[n++] = cid;
    }
    if (n == 0) return 0;
    int need = 0;
    if (rb_cond_int(c, RB_CF_COUNT, &need) && n < need) return 0;
    unsigned shared = 0xFFu;   /* colours 0..7 */
    for (int i = 0; i < n; i++) {
        Card cc;
        if (!rb_decode_card_by_index((uint32_t)ids[i], &cc)) return 0;
        unsigned mask = 0;
        for (int col = 0; col < 8; col++)
            if (card_base_has_colour(&cc, col)) mask |= 1u << col;
        rb_free_card(&cc);
        shared &= mask;
        if (!shared) return 0;
    }
    return shared != 0;
}

/* ── group (variant 4) ── */
/* card.rs:4333 get_group_card_count. Defined at the bottom of this file with
   the rest of the card.rs count twins; declared here because
   evaluate_group_condition's tail (card.rs:1660) calls it. */
static int get_group_card_count(const RbCondCtx *ctx, const Condition *c);
static int count_group_cards_in_cards(const int16_t *cards, int n, const char *group_name,
                                      const char *ct, const CondValue *exc);
static int eval_group_multi(const RbCondCtx *ctx, const Condition *c);

/* location.rs:1437-1547 evaluate_all_members_condition -- 「〜がすべて『X』」 is
   emitted on whichever variant matches where the text looks, so the marker is
   NOT a property of either variant: PL!-pb2-037-L's three-way
   「すべて『Printemps』か、すべて『lily white』か、すべて『BiBi』」 lands two
   branches on Group and one on Location. Handling it in only one of them made
   the same 「すべて」 mean two different things inside a single `or`.
   Returns -1 when the marker is absent, so the caller falls through to its
   ordinary path; otherwise 0/1.
   `infer_from_text` is the Group caller's extra: it also treats 「のみの場合」
   text as the marker (Rust only reads the field).
   `empty_group_list_fails` preserves the Group caller's historical answer for
   a marker with no group list; the Location caller follows Rust, where an
   empty group list makes matches() true for every card.
   `rust_zones_only` restricts the zone set to Rust's four enumerated zones
   (Stage / LiveCardZone / SuccessLiveZone / RevealedCards); any other zone
   falls through, as Rust's `_ => return None` does. */
static int eval_all_members(const RbCondCtx *ctx, const Condition *c,
                            const char *loc, int infer_from_text,
                            int empty_group_list_fails, int rust_zones_only)
{
    const GameState *g = ctx->g;
    int actor = ctx->actor;
    int all_members_val = 0;
    int all_members = rb_cond_int(c, RB_CF_ALL_MEMBERS, &all_members_val) ? all_members_val : 0;
    const char *condition_text = rb_cond_str(c, RB_CF_TEXT);
    if (!all_members && infer_from_text && condition_text &&
        strstr(condition_text, "のみの場合"))
        all_members = 1;
    if (!all_members) return -1;
    if (rust_zones_only &&
        (!loc || (strcmp(loc, "stage") && strcmp(loc, "live_card_zone") &&
                  strcmp(loc, "success_live_card_zone") &&
                  strcmp(loc, "revealed_cards"))))
        return -1;
    const CondValue *gv = rb_cond_val(c, RB_CF_GROUP_NAMES);
    if ((!gv || gv->tag != RB_TAG_ARRAY || gv->arr_n == 0) && empty_group_list_fails) {
        /* no group list with all_members: ambiguous -> treat as no-match */
        return 0;
    }
    int pl = target_player_idx(actor, c);
    int ids[RB_MAX_ZONE]; int n = zone_ids(g, pl, loc, ids, RB_MAX_ZONE);
    /* location.rs:1518-1527 -- in the revealed pool `card_type` selects
       which cards the 「すべて」 is about (a revealed live card must not
       count against a group every revealed member satisfies). */
    if (!strcmp(loc, "revealed_cards")) {
        const char *rct = rb_cond_str(c, RB_CF_CARD_TYPE);
        if (rct && *rct) {
            int w = 0;
            for (int i = 0; i < n; i++)
                if (card_matches_card_type_filter(ids[i], rct)) ids[w++] = ids[i];
            n = w;
        }
    }
    /* location.rs:1474-1481 -- an explicit `count` with no operator is an
       EQUALITY on the number of cards in the zone: 「2人の…のみ」 means
       exactly two. Without it one member and three members both passed. */
    int want_n = 0, has_want = rb_cond_int(c, RB_CF_COUNT, &want_n);
    if (has_want && !rb_cond_str(c, RB_CF_OPERATOR) && n != want_n) {
        fprintf(stderr, "[ALL_MEMBERS] n=%d != count=%d\n", n, want_n);
        return 0;
    }
    /* VACUOUS TRUTH over an empty pool when no exact count governs
       (location.rs:1532-1536). */
    fprintf(stderr, "[ALL_MEMBERS] n=%d groups=%u\n", n,
            gv && gv->tag == RB_TAG_ARRAY ? (unsigned)gv->arr_n : 0u);
    for (int i = 0; i < n; i++) {
        int matched = 0;
        if (!gv || gv->tag != RB_TAG_ARRAY || gv->arr_n == 0) {
            matched = 1;   /* location.rs:1453-1455 `groups.is_empty() || …` */
        } else {
            for (uint32_t gi = 0; gi < gv->arr_n; gi++) {
                const char *t = (gv->arr[gi].tag == RB_TAG_STR) ? gv->arr[gi].s : NULL;
                if (t && rb_card_matches_group_str(ids[i], t)) { matched = 1; break; }
            }
        }
        fprintf(stderr, "[ALL_MEMBERS] cid=%d matched=%d\n", ids[i], matched);
        if (!matched) return 0;
    }
    return 1;
}

static int eval_group(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    const char *loc = rb_cond_str(c, RB_CF_LOCATION);
    if (!loc) loc = "stage";
    int pl = target_player_idx(actor, c);
    /* all_members branch: "…のみがいめE  Eevery card in the zone must belong
       to ONE of the listed groups (e.g. 『Aqours』か『SaintSnow、E. */
    { int am = eval_all_members(ctx, c, loc, 1, 1, 0);
      if (am >= 0) return am; }
    /* card.rs:1532-1562 — the `all_areas` arm, which sits BETWEEN all_members
       and the aggregate arm and was missing entirely. It is a per-SLOT
       conjunction over the RAW three-slot stage array, so an EMPTY slot fails
       it (`card_id != -1` is part of the conjunction) — 「すべてのエリアに
       μ'sのメンバーがいる」 requires all three areas filled. The group list is
       an OR; `exclude_characters` uses the same normalize-name / card_no test
       as count_group_cards_in_cards. */
    /* Rule 4.5.2: a player has three member areas, so "all areas" is a
       three-slot conjunction. */
    if (cond_truthy_field(c, "all_areas") && zone_kind(loc) == ZK_STAGE) {
        const CondValue *ag = rb_cond_val(c, RB_CF_GROUP_NAMES);
        const char *act = rb_cond_str(c, RB_CF_CARD_TYPE);
        const CondValue *aexc = rb_cond_val(c, RB_CF_EXCLUDE_CHARACTERS);
        for (int i = 0; i < RB_STAGE_SIZE; i++) {
            int cid = g->p[pl].stage[i];
            if (cid == RB_EMPTY_SLOT) return 0;
            if (ag && ag->tag == RB_TAG_ARRAY && ag->arr_n > 0) {
                int hit = 0;
                for (uint32_t gi = 0; gi < ag->arr_n && !hit; gi++) {
                    const char *t = (ag->arr[gi].tag == RB_TAG_STR) ? ag->arr[gi].s : NULL;
                    if (t && rb_card_matches_group_str(cid, t)) hit = 1;
                }
                if (!hit) return 0;
            }
            if (act && *act && !card_matches_card_type_filter(cid, act)) return 0;
            if (aexc && aexc->tag == RB_TAG_ARRAY) {
                Card cc;
                if (rb_decode_card_by_index((uint32_t)cid, &cc)) {
                    int hit = 0;
                    for (uint32_t gi = 0; gi < aexc->arr_n && !hit; gi++) {
                        const char *t = (aexc->arr[gi].tag == RB_TAG_STR) ? aexc->arr[gi].s : NULL;
                        if (t && card_excluded_by_character(&cc, t)) hit = 1;
                    }
                    rb_free_card(&cc);
                    if (hit) return 0;
                }
            }
        }
        return 1;
    }
    /* Aggregate total check. Rust card.rs:1565 calls the SAME
       check_aggregate_total every other evaluator does, with the group's own
       raw location — this branch used to carry a third copy of it
       (eval_group_aggregate) that read `aggregate_total` /
       `aggregate_total_operator`, two fields the wire never carries, so its
       threshold and operator were always the fallbacks. Deleted; the shared
       twin is the call. */
    { int agg = rb_check_aggregate_total(g, actor, c); if (agg >= 0) return agg; }
    /* Heart colors check: collective cards cover all required colors.
       Rust card.rs:1525-1559 counts the DISTINCT required colours actually
       printed across the zone's cards (group- and card_type-filtered) and
       requires present >= required_colors.len(). The port used
       `atoi(hc->arr[k].s)`, which turns "heart01" into 0, so every entry
       compared against Heart00. */
    const CondValue *hc = rb_cond_val(c, RB_CF_HEART_COLORS);
    if (hc && hc->tag == RB_TAG_ARRAY && hc->arr_n > 0) {
        int req[RB_MAX_HEARTS];
        int nreq = cond_heart_colors(c, req, RB_MAX_HEARTS);
        if (nreq > 0) {
            int ids[RB_MAX_ZONE]; int n = 0;
            if (!strcmp(loc, "revealed_cards")) { n = g->n_revealed; for (int i=0;i<n;i++) ids[i]=g->revealed_cards[i]; }
            else n = zone_ids(g, pl, loc, ids, RB_MAX_ZONE);
            if (n == 0) return 0;
            const CondValue *gnc = rb_cond_val(c, RB_CF_GROUP_NAMES);
            const char *gn0 = (gnc && gnc->tag == RB_TAG_ARRAY && gnc->arr_n > 0 &&
                               gnc->arr[0].tag == RB_TAG_STR) ? gnc->arr[0].s : NULL;
            const char *ctc = rb_cond_str(c, RB_CF_CARD_TYPE);
            int is_blade = 0;
            { const char *hs = rb_cond_str(c, RB_CF_HEART_SOURCE); is_blade = (hs && !strcmp(hs, "blade")); }
            int present[RB_MAX_HEARTS]; int npres = 0;
            for (int i = 0; i < n; i++) {
                if (ids[i] < 0) continue;
                if (gn0 && !rb_card_matches_group_str(ids[i], gn0)) continue;
                if (ctc && !card_matches_card_type_filter(ids[i], ctc)) continue;
                Card cc;
                if (!rb_decode_card_by_index((uint32_t)ids[i], &cc)) continue;
                int from = is_blade ? cc.num_base : 0;
                int to   = is_blade ? (cc.num_base + cc.num_blade) : cc.num_base;
                for (int h = from; h < to && h < cc.n_hearts; h++) {
                    int col = (int)cc.heart_color[h];
                    int wanted = 0;
                    for (int q = 0; q < nreq; q++) if (req[q] == col) { wanted = 1; break; }
                    if (!wanted) continue;
                    int already = 0;
                    for (int q = 0; q < npres; q++) if (present[q] == col) { already = 1; break; }
                    if (!already) present[npres++] = col;
                }
                if (is_blade && blade_grant_orange(g, pl, ids[i], &cc)) {
                    int wanted = 0, already = 0;
                    for (int q = 0; q < nreq; q++) if (req[q] == RB_HEART_ORANGE) { wanted = 1; break; }
                    for (int q = 0; q < npres; q++) if (present[q] == RB_HEART_ORANGE) { already = 1; break; }
                    if (wanted && !already && npres < RB_MAX_HEARTS) present[npres++] = RB_HEART_ORANGE;
                }
                rb_free_card(&cc);
            }
            return npres >= nreq;
        }
    }
    /* Multiple group_names: each group must have >= count members */
    { int multi = eval_group_multi(ctx, c); if (multi >= 0) return multi; }
    /* Temporal this_turn + self_target + group_names + card_type=="member_card".
       Rust ability/condition/card.rs:1632-1658 — the ONLY reader of
       RbBatchMovement.cause_card_id in the whole Rust tree:

         if condition.get_temporal() == Some("this_turn")
             && condition.get_self_target().unwrap_or(false)
             && condition.get_group_names().is_some_and(|g| !g.is_empty())
             && condition.get_card_type().map(|ct| ct.as_str()) == Some("member_card")
         {
             if let Some(activating_card_id) = self.activating_card_id {
                 let target = condition.get_target().unwrap_or("self");
                 let player = self.resolve_condition_player(target);
                 let groups = condition.get_group_names().unwrap();
                 return self.game_state.turn_area_movements.iter().any(|m| {
                     m.moved_card_id == activating_card_id
                         && m.effect_only
                         && m.cause_player_id == player.id
                         && m.cause_card_id.is_some_and(|cause_cid| {
                             groups.iter().any(|g|
                                 card_matches_group_str(card_db, cause_cid, Some(g)))
                         })
                 });
             }
             return false;
         }

       The body this replaces was wrong on FIVE counts, not merely missing:
         1. it scanned the MOVED-CARDS set (`rb_entry_trigger_moved_cards`, else
            `g->recently_moved`) instead of `g->turn_area_movements`;
         2. it never tested `m.moved_card_id == activating_card`;
         3. it never tested `m.effect_only`;
         4. it never tested `m.cause_player_id == <resolved seat>`;
         5. it matched the group against the MOVED card using `group_names[0]`,
            where Rust matches the whole list with `.any()` against the CAUSING
            card (`m.cause_card_id`);
       and its gate was a strict SUPERSET of Rust's: it accepted an ABSENT
       `card_type`, which Rust's `== Some("member_card")` rejects.

       Measured over the shipped bytecode with the engine's own decoder
       (tools/census_fx.c, 2116 card-ability pairs): this arm is reachable at
       exactly 2 condition nodes — card 2467 and 2468 ab#0, both
       「このターン、自分の『Liella!』のカードの効果によってこのメンバーがエリアを移動していた場合」 —
       and BOTH carry `card_type:"member_card"` and a ONE-element
       `group_names:["Liella!"]`, so counts 5 (the `.any()`) and the gate
       superset are invisible on the corpus while 1-4 are not. The `.first()`
       narrowing is therefore latent rather than currently wrong, and is ported
       anyway because Rust's `.any()` is the rule.

       `cause_card_id`'s WRITER is `rb_record_card_movement` (src/core/modifiers.c
       :752, `event.cause_card_id = g->activating_card`, twin of
       game_state/modifiers.rs:1843/1851). `cause_player_id` is that function's
       `causer`, which the C uses as a SEAT (it is compared to a seat at
       condition.c:3316 and produced from `rb_queue_current_entry(g)` at
       modifiers.c:1019), so the seat-for-seat compare below is the faithful
       shape of Rust's `player.id` compare. */
    const char *temporal = rb_cond_str(c, RB_CF_TEMPORAL);
    int self_target = 0; rb_cond_bool(c, RB_CF_SELF_TARGET, &self_target);
    const CondValue *gn = rb_cond_val(c, RB_CF_GROUP_NAMES);
    const char *ct_arm = rb_cond_str(c, RB_CF_CARD_TYPE);
    if (temporal && !strcmp(temporal, "this_turn") && self_target &&
        ct_arm && !strcmp(ct_arm, "member_card") &&
        gn && gn->tag == RB_TAG_ARRAY && gn->arr_n > 0) {
        if (g->activating_card < 0) return 0;   /* card.rs:1637 + :1657 */
        int pl_arm = target_player_idx(actor, c);
        if (getenv("RB_MOVE_DEBUG")) {
            fprintf(stderr, "[TURN_AREA] act=%d n=%d seat=%d:", g->activating_card,
                    g->n_turn_area_movements, pl_arm);
            for (int i = 0; i < g->n_turn_area_movements; i++)
                fprintf(stderr, " #%d{moved=%d eff=%d cp=%d cc=%d}", i,
                        g->turn_area_movements[i].moved_card_id,
                        g->turn_area_movements[i].effect_only,
                        g->turn_area_movements[i].cause_player_id,
                        g->turn_area_movements[i].cause_card_id);
            fprintf(stderr, "\n");
        }
        for (int i = 0; i < g->n_turn_area_movements; i++) {
            const RbBatchMovement *m = &g->turn_area_movements[i];
            if (m->moved_card_id != g->activating_card) continue;  /* :1643 */
            if (!m->effect_only) continue;                          /* :1644 */
            if (m->cause_player_id != pl_arm) continue;             /* :1645 */
            if (m->cause_card_id < 0) continue;   /* is_some_and, :1646 */
            for (uint32_t k = 0; k < gn->arr_n; k++) {  /* .any(), :1647 */
                const char *grp = (gn->arr[k].tag == RB_TAG_STR) ? gn->arr[k].s : NULL;
                if (grp && *grp &&
                    rb_card_matches_group_str(m->cause_card_id, grp)) return 1;
            }
        }
        return 0;                              /* card.rs:1655 */
    }
    /* card.rs:1660-1672 — the shared tail of evaluate_group_condition is a COUNT
       comparison, not a presence test:
         let mut count = self.get_group_card_count(condition);
         if condition.get_exclude_self().unwrap_or(false) {
             if let Some(aid) = self.activating_card_id {
                 let player = self.resolve_condition_player(target);
                 if player.stage.stage.contains(&aid) { count = count.saturating_sub(1); }
             }
         }
         let target_count = condition.get_count().unwrap_or(1);
         let operator = condition.get_operator().or(Some(">="));
         compare_counts(operator, count, target_count)
       The presence loop this replaces answered "any 1 member", so
       「『Aqours』のメンバーが2人以上のとき」 (count 2, operator >=) was satisfied by
       a single member.

       The count comes from the get_group_card_count twin, ported whole at the
       bottom of this file. Two earlier attempts failed for the same reason and
       the reason is now gone rather than worked around: the count's card set is
       NOT this branch's `zone_ids` scan. The twin carries the moved-source arm
       (card.rs:4371-4386, which six negated corpus group_conditions use), the
       multi-`locations` arm (card.rs:4390-4399), the `exclude_characters` filter
       (card.rs:3736-3750), and the `position`-conditional stage default
       (card.rs:4404-4408) that Rust applies ONLY when `position` is set where
       this branch's `loc` defaulted to "stage" unconditionally. `loc` is
       therefore no longer consulted here at all — the branch reads its own
       `location` only for the all_members / heart_colors arms above.

       `compare_counts_op` is util.rs:2210: an operator Rust does not know
       resolves to MET, not to a `>=` comparison, so it is deliberately not
       eval_operator (whose terminal default is `actual >= threshold`). */
    int count = get_group_card_count(ctx, c);
    if (cond_truthy_field(c, "exclude_self") && g->activating_card >= 0) {
        const char *ctarget = rb_cond_str(c, RB_CF_TARGET); if (!ctarget) ctarget = "self";
        int cpl = target_player_idx(actor, c);
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (g->p[cpl].stage[i] == g->activating_card) { if (count > 0) count--; break; }
        (void)ctarget;
    }
    int target_count = 1; rb_cond_int(c, RB_CF_COUNT, &target_count);
    const char *gop = rb_cond_str(c, RB_CF_OPERATOR); if (!gop) gop = ">=";
    return compare_counts_op(gop, count, target_count);
}

/* Mirror evaluate_group_condition: multiple group_names branch.
   card.rs:1606-1631. Each listed group must have at least `count` members in
   the zone. The zone is `get_location().unwrap_or("")` matched through
   Zone::from_str with `_ => return false` — NOT defaulted to the stage, and an
   unrecognised zone FAILS the condition rather than falling through. Each
   group is counted on its own through count_group_cards_in_cards with a
   single-element slice, so `card_type` and `exclude_characters` apply here too
   (the previous body applied neither). */
/* Rule 2.4.3.1: 『』 in card text names cards of that group -- each listed
   group is counted on its own here. */
static int eval_group_multi(const RbCondCtx *ctx, const Condition *c) {
    const GameState *g = ctx->g;
    int actor = ctx->actor;
    const CondValue *gv = rb_cond_val(c, RB_CF_GROUP_NAMES);
    if (!gv || gv->tag != RB_TAG_ARRAY || gv->arr_n <= 1) return -1;
    const char *agg = rb_cond_str(c, RB_CF_AGGREGATE);
    if (agg && !strcmp(agg, "total")) return -1; /* handled by the aggregate arm */
    int target_count = 1; rb_cond_int(c, RB_CF_COUNT, &target_count);
    int pl = target_player_idx(actor, c);
    const char *ct = rb_cond_str(c, RB_CF_CARD_TYPE);
    const CondValue *exc = rb_cond_val(c, RB_CF_EXCLUDE_CHARACTERS);
    const char *loc = rb_cond_str(c, RB_CF_LOCATION); if (!loc) loc = "";
    const RbPlayer *P = &g->p[pl];
    const int16_t *cards; int n;
    switch (zone_kind(loc)) {
        case ZK_STAGE:        cards = P->stage;         n = RB_STAGE_SIZE; break;
        case ZK_HAND:         cards = P->hand.cards;    n = P->hand.n;      break;
        case ZK_DISCARD:
        case ZK_WAITROOM:     cards = P->discard.cards; n = P->discard.n;   break;
        case ZK_LIVE:         cards = P->live.cards;    n = P->live.n;      break;
        case ZK_SUCCESS_LIVE: cards = P->success.cards; n = P->success.n;   break;
        case ZK_ENERGY:       cards = P->energy.cards;  n = P->energy.n;    break;
        default:              return 0;   /* card.rs:1619 `_ => return false` */
    }
    for (uint32_t gi = 0; gi < gv->arr_n; gi++) {
        const char *t = (gv->arr[gi].tag == RB_TAG_STR) ? gv->arr[gi].s : NULL;
        if (!t) continue;
        if (count_group_cards_in_cards(cards, n, t, ct, exc) < target_count) return 0;
    }
    return 1;
}

/* Mirror engine/src/ability/condition/card.rs::evaluate_appearance_condition_inner
   + evaluate_appearance_stage. Handles:
     • baton_touch_trigger (get_baton_touch_count + min_baton_touch_count)
     • presence/absence (不在) routing by location (stage/hand/discard/other)
     • self-trigger guard: when there are no card-targeting filters, the ability
       only fires if the ACTIVATING card (host_cid) actually appeared this turn
       and is on stage
     • all_areas, cost_limit, card_type, group_names/characters (+verify an
       appeared card matches), exclude_self, activation_position, position. */
static int card_appeared_this_turn(const GameState *g, int cid) {
    if (cid < 0) return 0;
    for (int i = 0; i < g->n_cards_appeared_this_turn; i++)
        if (g->cards_appeared_this_turn[i] == cid) return 1;
    return 0;
}
/* Mirror appearance.rs:81-96 `appeared_in_current_batch`: did `cid` appear in
   the CURRENT movement batch? An appearance is a discrete event, so the
   current event is the identity, never "appeared at some point this turn".
   Sources, in Rust's order:
     1. the live batch signals: recently_appeared_cards (C g->recently_appeared),
        moved_cards (C g->those_cards, the scan's published batch) and
        recently_moved_cards (C g->recently_moved);
     2. the enqueue-time appearance snapshot (C entry.trigger_appeared_cards,
        filled by rb_build_ability_queue_entry).
   The turn-scoped has_card_appeared_this_turn fallback is deliberately NOT
   here: appearance.rs:76-80 removed it because it let a self-scoped 自動
   re-fire on a LATER, unrelated appearance in the same turn (きな子 gained
   ブレード when a DIFFERENT きな子 debuted). */
static int appeared_in_current_batch(const GameState *g, int cid) {
    if (cid < 0) return 0;
    for (int i = 0; i < g->n_recently_appeared; i++)
        if (g->recently_appeared[i] == cid) return 1;
    for (int i = 0; i < g->n_those_cards; i++)
        if (g->those_cards[i] == cid) return 1;
    for (int i = 0; i < g->n_recently_moved; i++)
        if (g->recently_moved[i] == cid) return 1;
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
        const RbQueueEntry *e = &g->queue.entries[g->queue.cur];
        for (int i = 0; i < e->n_trigger_appeared_cards; i++)
            if (e->trigger_appeared_cards[i] == cid) return 1;
    }
    return 0;
}
static int baton_touch_count_for(const GameState *g, int pl) {
    return pl ? g->baton_touch_count_p2 : g->baton_touch_count_p1;
}
/* ── positions_characters ──
   Mirror engine/src/ability/condition/card.rs:2680-2734
   (stage_satisfies_positioned_characters).

   The field is a LIST of {character, position} pairs, and the Rust loop is an
   all-entries-must-hold conjunction: every named position must hold the named
   card, and the first entry that fails rejects the whole condition. Reading
   it as "any entry matches" would accept PL!HS-bp2-026-L with only one of its
   three characters in the right slot, which is the passing-for-the-wrong-reason
   failure this port has to avoid. The C decoder (vm.c, "positions_characters")
   flattens each object into the string {"position":"<p>","character":"<c>"},
   so the two halves are pulled back out of that text here. */
static int pos_char_field(const char *entry, const char *key, char *out, size_t out_sz) {
    if (!entry || !key || !out || out_sz == 0) return 0;
    char pat[32];
    snprintf(pat, sizeof(pat), "\"%s\":\"", key);
    const char *p = strstr(entry, pat);
    if (!p) return 0;
    p += strlen(pat);
    size_t w = 0;
    while (*p && *p != '"') {
        if (w + 1 < out_sz) out[w++] = *p;
        p++;
    }
    out[w] = '\0';
    return (*p == '"');
}

/* Rule 2.3.2.2: a name written in 「」 means a card whose card name CONTAINS
   it -- the normalized containment compare below is that rule. */
static int stage_satisfies_positioned_characters(const struct GameState *g, int pl,
                                                 const Condition *c) {
    const CondValue *pc = rb_cond_val(c, RB_CF_POSITIONS_CHARACTERS);
    /* Rust: `let Some(pos_chars) = ... else { return true }`. */
    if (!pc) return 1;
    if (pc->tag != RB_TAG_ARRAY || !pc->arr || pc->arr_n == 0) return 1;
    const RbPlayer *P = &g->p[pl];
    for (uint32_t i = 0; i < pc->arr_n; i++) {
        /* A malformed entry (not a string, or an empty one) is a requirement
           the evaluator cannot check, so it is NOT a requirement it may treat
           as met: the condition is rejected rather than the entry skipped.
           Skipping would make the whole gate vacuous and award the effect for
           the wrong reason. Rust cannot produce this state because
           Vec<PositionCharacter> always has both fields. */
        if (pc->arr[i].tag != RB_TAG_STR || !pc->arr[i].s) return 0;
        char pos[64]; char want_raw[192];
        if (!pos_char_field(pc->arr[i].s, "position", pos, sizeof(pos))) return 0;
        if (!pos_char_field(pc->arr[i].s, "character", want_raw, sizeof(want_raw))) return 0;
        int idx = stage_index_of_position(pos);
        /* Unknown spelling, or an index past the stage: both are Rust's
           `player.stage.stage.get(pos_idx)` returning None. */
        if (idx < 0 || idx >= RB_STAGE_SIZE) return 0;
        int cid = P->stage[idx];
        if (cid == RB_EMPTY_SLOT) return 0;          /* 「<pos>にカードなし」 */
        Card cc;
        if (!rb_decode_card_by_index((uint32_t)cid, &cc)) return 0;
        char have[192]; char want[192];
        rb_card_normalize_name(cc.name ? cc.name : "", have, sizeof(have));
        rb_free_card(&cc);
        rb_card_normalize_name(want_raw, want, sizeof(want));
        /* Rust compares normalize_name(card.name).contains(&normalize_name(pc.character)) */
        if (!strstr(have, want)) return 0;
    }
    return 1;
}

static int eval_appearance_stage(const RbCondCtx *ctx,
                                  const Condition *c, int pl) {
    const struct GameState *g = ctx->g;
    int host_cid = ctx->host_cid;
    const RbPlayer *P = &g->p[pl];
    int ids[RB_STAGE_SIZE]; int n = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++) if (P->stage[i] != RB_EMPTY_SLOT) ids[n++] = P->stage[i];
    if (n == 0) return 0;

    int has_group = 0; const CondValue *gv = rb_cond_val(c, RB_CF_GROUP_NAMES);
    if (gv && gv->tag == RB_TAG_ARRAY && gv->arr_n > 0) has_group = 1;
    int has_chars = 0; const CondValue *chars = rb_cond_val(c, RB_CF_CHARACTERS);
    if (chars && chars->tag == RB_TAG_ARRAY && chars->arr_n > 0) has_chars = 1;
    int has_cost_limit = 0; rb_cond_int(c, RB_CF_COST_LIMIT, &has_cost_limit);
    int has_card_type = 0; const char *ct = rb_cond_str(c, RB_CF_CARD_TYPE); if (ct) has_card_type = 1;
    int has_card_filters = has_group || has_chars || has_cost_limit || has_card_type;

    /* Rule 9.6.2.3.3.1: sending a member to the waitroom to reduce a member's
       play cost is a baton touch, and causes the baton-touch event. */
    int baton_trigger = 0; rb_cond_bool(c, RB_CF_BATON_TOUCH_TRIGGER, &baton_trigger);

    /* Self-trigger guard: no card filters ↁEonly "this member appeared". */
    if (!baton_trigger && !has_card_filters) {
        if (host_cid < 0) return 0;
        int on_stage = 0;
        for (int i = 0; i < n; i++) if (ids[i] == host_cid) { on_stage = 1; break; }
        if (!on_stage || !appeared_in_current_batch(g, host_cid)) return 0;
    }

    /* exclude_self with cost_limit/card_type: require ANOTHER appeared card matches. */
    int excl = 0; rb_cond_bool(c, RB_CF_EXCLUDE_SELF, &excl);
    if (!baton_trigger && excl && (has_cost_limit || has_card_type) &&
        g->n_cards_appeared_this_turn > 0) {
        int other = 0;
        for (int i = 0; i < n; i++) {
            int cid = ids[i];
            if (host_cid >= 0 && cid == host_cid) continue;
            if (card_appeared_this_turn(g, cid)) { other = 1; break; }
        }
        if (!other) return 0;
    }

    int all_areas = 0; rb_cond_bool(c, RB_CF_ALL_AREAS, &all_areas);
    if (all_areas && n != RB_STAGE_SIZE) return 0;

    /* cost_limit (e.g. コスチE0のメンバ�E) */
    if (has_cost_limit) {
        const char *op = rb_cond_str(c, RB_CF_OPERATOR); if (!op) op = "=";
        int cost_match = 0;
        for (int i = 0; i < n; i++) {
            Card cc; if (!rb_decode_card_by_index((uint32_t)ids[i], &cc)) continue;
            int cost = (int)cc.cost;
            rb_free_card(&cc);
            if (eval_operator(cost, op, has_cost_limit)) { cost_match = 1; break; }
        }
        if (!cost_match) return 0;
    }

    /* card_type (member_card / live_card / energy_card) */
    if (has_card_type) {
        int type_match = 0;
        for (int i = 0; i < n; i++) if (rb_card_matches_type(ids[i], ct)) { type_match = 1; break; }
        if (!type_match) return 0;
    }

    /* group_names / characters  Eany (or all if all_areas) stage card matches. */
    if (has_group || has_chars) {
        int any_match = 0, all_match = 1;
        for (int i = 0; i < n; i++) {
            int matched = 0;
            if (has_group)
                for (uint32_t gi = 0; gi < gv->arr_n && !matched; gi++)
                    if (gv->arr[gi].tag == RB_TAG_STR && gv->arr[gi].s &&
                        rb_card_matches_group_str(ids[i], gv->arr[gi].s)) matched = 1;
            if (has_chars && !matched)
                for (uint32_t gi = 0; gi < chars->arr_n && !matched; gi++)
                    if (chars->arr[gi].tag == RB_TAG_STR && chars->arr[gi].s &&
                        rb_card_matches_group_str(ids[i], chars->arr[gi].s)) matched = 1;
            if (matched) any_match = 1; else all_match = 0;
        }
        if (all_areas ? !all_match : !any_match) return 0;
        /* Verify an APPEARED card matches the group (appearance trigger should only
           fire when a card that actually appeared this turn matches). */
        if (!baton_trigger && g->n_cards_appeared_this_turn > 0) {
            int appeared_match = 0;
            for (int i = 0; i < n; i++) {
                int cid = ids[i];
                if (!card_appeared_this_turn(g, cid)) continue;
                int matched = 0;
                if (has_group)
                    for (uint32_t gi = 0; gi < gv->arr_n && !matched; gi++)
                        if (gv->arr[gi].tag == RB_TAG_STR && gv->arr[gi].s &&
                            rb_card_matches_group_str(cid, gv->arr[gi].s)) matched = 1;
                if (has_chars && !matched)
                    for (uint32_t gi = 0; gi < chars->arr_n && !matched; gi++)
                        if (chars->arr[gi].tag == RB_TAG_STR && chars->arr[gi].s &&
                            rb_card_matches_group_str(cid, chars->arr[gi].s)) matched = 1;
                if (matched) { appeared_match = 1; break; }
            }
            if (!appeared_match) return 0;
        }
    }

    /* activation_position: the activating card itself must be at the position. */
    const char *actpos = rb_cond_str(c, RB_CF_ACTIVATION_POSITION);
    if (actpos && host_cid >= 0) {
        int passes = 0;
        char buf[64]; strncpy(buf, actpos, sizeof(buf) - 1); buf[sizeof(buf) - 1] = '\0';
        char *t = strtok(buf, ",");
        while (t) {
            int idx = rb_activation_position_index(t);
            if (idx >= 0 && idx < RB_STAGE_SIZE && idx < 3 && P->stage[idx] == host_cid) { passes = 1; break; }
            t = strtok(NULL, ",");
        }
        if (!passes) return 0;
    }

    /* position (without position_compare): the activating card must be there. */
    const char *pos = rb_cond_str(c, RB_CF_POSITION);
    const char *poscmp = rb_cond_str(c, RB_CF_POSITION_COMPARE);
    if (pos && !poscmp && host_cid >= 0) {
        int idx = stage_index_of_position(pos);
        if (idx < 0) return 0;
        if (idx >= RB_STAGE_SIZE || P->stage[idx] != host_cid) return 0;
    }

    /* positions_characters: every 「<name>@<position>」 entry must name the card
       actually standing in that slot. Rust card.rs:2986 calls this right after
       the `position` gate and before the `characters` gate. */
    if (!stage_satisfies_positioned_characters(g, pl, c)) return 0;

    /* appearance_source: 「控え室から登場している場合」. Rust
       appearance.rs:578-612 runs this BEFORE both branches and tests EVERY
       stage card that arrived, not just the activating card: for a watcher
       (自動 -- 中須かすみ 「自分の控え室からメンバーが登場したとき」) the
       activating card never moved, so reading its source always failed and
       the draw never fired. The C kept the old no-characters gate and the
       host-only read; both are corrected here. */
    {
        const char *expected = rb_cond_str(c, RB_CF_APPEARANCE_SOURCE);
        if (expected) {
            int ok = 0;
            for (int i = 0; i < n && !ok; i++)
                ok = rb_appearance_source_matches(g, ids[i], expected);
            if (!ok) return 0;
        }
    }
    /* appearance.rs:631-639 + stage_satisfies_card_property (:379-403): when the
       stage is occupied and no `characters` filter took the other branch, the
       condition's card_property is a gate over the cards moved THIS resolution
       (`self.moved_cards`, the C's resolution_moved accumulator), with the
       condition's negation XORed onto the verdict:
           negated != has_prop  => satisfied.
       The C had no card_property check here at all, so 「これにより登場した
       メンバーがブレードハートを持つ場合」 (近江彼方 PL!N-bp4-006-R ab#0) was true
       even when the deployed member had NO blade heart -- measured: the
       change_state followup waited Kanata for PL!N-bp1-004-R, and Rust
       deployed_member_blade_heart_wait_test.rs:103-121 expects her ACTIVE.
       Rust returns TRUE when nothing moved, so the gate is skipped then. */
    if (!has_chars) {
        const char *prop = rb_cond_str(c, RB_CF_CARD_PROPERTY);
        if (prop && g->n_resolution_moved > 0) {
            int neg = 0; rb_cond_bool(c, RB_CF_NEGATION, &neg);
            int has_prop = 0;
            for (int i = 0; i < g->n_resolution_moved && !has_prop; i++) {
                Card cc;
                if (!rb_decode_card_by_index((uint32_t)g->resolution_moved[i], &cc)) continue;
                if (!strcmp(prop, "has_blade_heart"))            has_prop = rb_card_has_blade_heart(&cc);
                else if (!strcmp(prop, "no_blade_heart"))        has_prop = !rb_card_has_blade_heart(&cc);
                else if (!strcmp(prop, "has_score_icon"))        has_prop = rb_card_has_score_icon(&cc);
                else if (!strcmp(prop, "has_all_blade"))         has_prop = rb_card_has_all_blade(&cc);
                else if (!strcmp(prop, "has_draw_icon"))         has_prop = rb_card_has_draw_icon(&cc);
                /* has_colourless_blade_heart: the C Card API has no helper yet
                   (rabuka.h:3587-3588 records it as a separate gap). */
                rb_free_card(&cc);
            }
            if (getenv("RB_MOVE_DEBUG"))
                fprintf(stderr, "[APPEAR_PROP] prop=%s neg=%d n_moved=%d has=%d\n",
                        prop, neg, g->n_resolution_moved, has_prop);
            if (neg == has_prop) return 0;
        }
    }
    return 1;
}

/* ── appearance (variant 5) ── */
static int eval_appearance(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int ap = 0; rb_cond_bool(c, RB_CF_APPEARANCE, &ap);   /* unwrap_or(false) */
    int baton_trigger = 0; rb_cond_bool(c, RB_CF_BATON_TOUCH_TRIGGER, &baton_trigger);
    int pl = target_player_idx(actor, c);
    const RbPlayer *P = &g->p[pl];

    if (baton_trigger) {
        int bt = baton_touch_count_for(g, pl);
        if (bt == 0) return 0;
        int minc = 0; if (rb_cond_int(c, RB_CF_MIN_BATON_TOUCH_COUNT, &minc) && minc > 0 && bt < minc) return 0;
        /* baton appearances legitimately trigger on the activating card; presence is
           checked by the stage/character filter below when present. */
        if (!ap) return 1;
    }

    if (!baton_trigger && !ap) {
        /* 不在 (absence) condition. */
        const char *loc = rb_cond_str(c, RB_CF_LOCATION);
        if (!loc || !strcmp(loc, "stage")) {
            for (int i = 0; i < RB_STAGE_SIZE; i++) if (P->stage[i] != RB_EMPTY_SLOT) return 0;
            return 1;
        }
        if (!strcmp(loc, "hand"))    return P->hand.n == 0;
        if (!strcmp(loc, "discard") || !strcmp(loc, "waitroom")) return P->discard.n == 0;
        return 1;   /* other zones: absence is accepted */
    }

    /* appearance present condition. */
    const char *loc = rb_cond_str(c, RB_CF_LOCATION);
    if (!loc || !strcmp(loc, "stage")) return eval_appearance_stage(ctx, c, pl);
    if (!strcmp(loc, "hand"))    return P->hand.n > 0;
    if (!strcmp(loc, "discard") || !strcmp(loc, "waitroom")) return P->discard.n > 0;
    return 1;   /* other zones: presence accepted */
}

/* ── temporal (variant 6) ──
   Mirror engine/src/ability/condition/state.rs:evaluate_temporal_condition.
   Supports turn_number (+operator), `temporal` scope strings ("this_turn",
   "live_end", "during_live", "before_live", "first_turn") and the `phase`
   gate. Sub-checks that need unimplemented state (has_card_moved_this_turn,
   debut_count_this_turn, nested conditions) degrade gracefully. */
/* The "live window": the two live-card-set phases, the two performances, and
   the victory determination that closes them.

   This is the C twin of `Phase::is_live_phase()` (engine/src/core/types.rs:187),
   and it is the SINGLE definition of that set, exactly as Rust's is. Rust's
   doc comment on that method is the reason the shape matters:

     "It used to be written out in full in six places in the engine — and,
      worse, hand-NEGATED in a fifth shape at ability/condition/state.rs
      (`before_live`, as five separate `!matches!` clauses). Add a sixth live
      phase and the positive sites get updated while the negation silently
      keeps the old answer, so `before_live` starts returning the wrong thing
      with no compiler error. Nothing enforced agreement between them.
      Use this for both polarities — `p.is_live_phase()` and
      `!p.is_live_phase()` — never by re-listing the variants."

   The C list is written POSITIVELY over the five phases Rust names, which is
   what keeps it a definition rather than an exclusion list, and the `before_live`
   negation below calls THIS function for its negative polarity instead of
   re-listing the variants. All five values are now genuinely STORED by
   phase.c:131/:151/:172/:1158/:1165, so all five are reachable. */
/* Rule 8.2-8.4: the live window spans the live card set phases, both
   performance phases and the victory determination phase. */
static int phase_in_live(const struct GameState *g) {
    switch (g->phase) {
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
static int eval_temporal(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int host_cid = ctx->host_cid;
    if (rb_ability_debug_enabled())
        fprintf(stderr, "[COND_TEMPORAL_START] actor=%d host=%d temporal=%s phase=%s\n", actor, host_cid,
                rb_cond_str(c, RB_CF_TEMPORAL) ? rb_cond_str(c, RB_CF_TEMPORAL) : "-",
                rb_cond_str(c, RB_CF_PHASE) ? rb_cond_str(c, RB_CF_PHASE) : "-");
    int tn=0;
    if (rb_cond_int(c, RB_CF_TURN_NUMBER, &tn)) {
        /* Rust state.rs:344-347:
               let turn_ok = match condition.get_turn_number() {
                   Some(tn) => self.game_state.turn_number == tn,
                   None => true,
               };
           Equality, and the `operator` field is NOT consulted — 「Nターン目」
           is turn N exactly, never "turn N or later". Running this through
           eval_operator gave the missing-operator default ">=", so
           PL!N-bp4-029-L (Rise Up High!) was satisfied from turn N onward. */
        if (g->turn != tn) return 0;
    }
    /* phase gate */
    const char *phase = rb_cond_str(c, RB_CF_PHASE);
    if (phase) {
        if (!strcmp(phase,"main") || !strcmp(phase,"main_phase")) return g->phase==RB_PHASE_MAIN;
        if (!strcmp(phase,"active")) return g->phase==RB_PHASE_ACTIVE;
        if (!strcmp(phase,"live") || !strcmp(phase,"live_phase") ||
            !strcmp(phase,"live_card_set")||!strcmp(phase,"live_performance")||!strcmp(phase,"live_victory"))
            return phase_in_live(g);
    }
    /* temporal scope strings */
    const char *temp = rb_cond_str(c, RB_CF_TEMPORAL);
    if (temp) {
        if (!strcmp(temp,"live_end"))  return g->phase==RB_PHASE_VICTORY;
        if (!strcmp(temp,"during_live")||!strcmp(temp,"this_live")) {
            if (!phase_in_live(g)) return 0;
            /* state.rs:205-242: build the zone list from `locations`, else
             * `location`, else (when heart_colors is set) the live card zone.
             * When that list touches the live or success live zone AND the
             * condition is aggregate:"total" over named heart colours, Rust
             * delegates to check_aggregate_total and returns its verdict.
             * PL!N-pb1-007-P＋, PL!N-pb1-038-L, PL!N-pb1-039-L and
             * PL!S-bp6-010-N are all this shape; before this arm the temporal
             * evaluator returned a bare phase_in_live() and ignored every
             * heart, count and group field on the condition. */
            const CondValue *locs = rb_cond_val(c, RB_CF_LOCATIONS);
            const char *loc1 = rb_cond_str(c, RB_CF_LOCATION);
            int touches_live = 0;
            if (locs && locs->tag == RB_TAG_ARRAY && locs->arr_n > 0) {
                for (uint32_t i = 0; i < locs->arr_n; i++)
                    if (locs->arr[i].tag == RB_TAG_STR && locs->arr[i].s &&
                        (!strcmp(locs->arr[i].s, "live_card_zone") ||
                         !strcmp(locs->arr[i].s, "success_live_card_zone")))
                        touches_live = 1;
            } else if (loc1) {
                if (!strcmp(loc1, "live_card_zone") || !strcmp(loc1, "success_live_card_zone"))
                    touches_live = 1;
            } else if (rb_cond_val(c, RB_CF_HEART_COLORS)) {
                touches_live = 1;   /* default zone is live_card_zone */
            }
            if (touches_live) {
                const char *agg = rb_cond_str(c, RB_CF_AGGREGATE);
                if (agg && !strcmp(agg, "total") && rb_cond_val(c, RB_CF_HEART_COLORS)) {
                    int res = check_aggregate_total_at(ctx, c,
                                                      loc1 ? loc1 : "live_card_zone");
                    return res < 0 ? 0 : res;   /* state.rs:239 unwrap_or(false) */
                }
            }
            return 1;
        }
        if (!strcmp(temp,"before_live"))
            /* state.rs:341 — "before_live" => !current_phase.is_live_phase().
               Calls phase_in_live() for the NEGATIVE polarity instead of
               re-listing the phases. The previous body inlined
               `!(LIVE_SET || PERFORMANCE || VICTORY)`, which is precisely the
               fifth hand-negated shape types.rs:174-186 warns about: it kept
               answering while the two *_SECOND phases were unstored, so it
               agreed with the positive sites by accident and would have
               disagreed the moment phase.c began storing them. One predicate,
               both polarities, cannot drift. */
            return !phase_in_live(g);
        if (!strcmp(temp,"first_turn")) return g->turn==1;
        if (!strcmp(temp,"this_turn")) {
            /* Mirror state.rs::evaluate_temporal_condition "this_turn" branch. */
            int count = -1; int has_count = rb_cond_int(c, RB_CF_COUNT, &count);
            const char *loc = rb_cond_str(c, RB_CF_LOCATION);
            const char *ctype = rb_cond_str(c, RB_CF_CARD_TYPE);
            const char *tgt = rb_cond_str(c, RB_CF_TARGET);
            int who = (tgt && !strcmp(tgt,"opponent")) ? (actor^1) : actor;
            if (loc && (!strcmp(loc,"deck") || !strcmp(loc,"main_deck")))
                return g->p[who].deck_refreshed_this_turn;
            if (has_count && (!loc || !strcmp(loc,"stage")) &&
                (!ctype || !strcmp(ctype,"member_card"))) {
                const char *group = rb_cond_str(c, RB_CF_GROUP_NAMES);
                const CondValue *gnv = rb_cond_val(c, RB_CF_GROUP_NAMES);
                int has_group_arr = gnv && gnv->tag == RB_TAG_ARRAY && gnv->arr_n > 0;
                if ((group && *group) || has_group_arr) {
                    int matching = 0;
                    for (int q=0; q<RB_STAGE_SIZE; q++) {
                        int cid = g->p[who].stage[q];
                        if (cid < 0) continue;
                        /* group_names decodes as an ARRAY here (probe of
                           PL!N-bp1-006-R＋: arr_n=1 ['虹ヶ咲']); get_str
                           returns NULL for an array, so the old read fell
                           through to debut_count and the condition was false
                           even though the member appeared. */
                        if (group && *group) {
                            if (!rb_card_matches_group_str(cid, group)) continue;
                        } else if (!cond_group_names_match(cid, gnv)) continue;
                        if (card_moved_this_turn(g, cid)) matching++;
                    }
                    return matching >= count;
                }
                return g->debut_count_this_turn[who] >= count;
            }
            /* no explicit count: fall back to temporal_scope year or a nested condition. */
            const char *scope = rb_cond_str(c, RB_CF_TEMPORAL_SCOPE);
            if (scope) return atoi(scope) == g->turn;
            const Condition *nested = rb_cond_obj(c, RB_CF_CONDITION);
            if (nested) {
                /* NotMoved/HasMoved nested conditions gate on this-turn movement.
                   Faithful to state.rs:evaluate_temporal_condition  Ethe checks
                   are keyed on the ACTIVATING card (host_cid), with the
                   position / position-change / activating-card fallback chain. */
                const char *mv = rb_cond_str(nested, RB_CF_MOVEMENT);
                if (mv && (!strcmp(mv,"not_moved")||!strcmp(mv,"notMoved"))) {
                    /* Rust: Some(cid) => !has_card_moved_this_turn(cid); None => true. */
                    if (host_cid < 0) return 1;
                    return !card_moved_this_turn(g, host_cid);
                }
                if (mv && (!strcmp(mv,"has_moved")||!strcmp(mv,"hasMoved"))) {
                    /* state.rs:94-115 — Rust picks the card this clause is ABOUT
                     * in exactly two steps, and only if the FIRST misses:
                     *   (1) the live queue entry's `triggering_member_id`
                     *       (`.and_then(|e| e.triggering_member_id)`);
                     *   (2) otherwise the member CURRENTLY standing in the
                     *       position the OUTER condition names
                     *       (`util::stage_position_index(pos_str)`, and only
                     *        when that slot actually holds a card).
                     * Anything else leaves `check_card = None`. */
                    int check_card = -1;
                    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                        check_card = g->queue.entries[g->queue.cur].triggering_member_id;
                    if (check_card < 0) {
                        const char *pos_str = rb_cond_str(c, RB_CF_POSITION);
                        if (pos_str) {
                            int idx = stage_index_of_position(pos_str);
                            if (idx >= 0 && idx < 3 && g->p[who].stage[idx] != RB_EMPTY_SLOT)
                                check_card = g->p[who].stage[idx];
                        }
                    }
                    /* state.rs:116-127 — the group filter is the NESTED
                     * condition's group_names, falling back to the OUTER one
                     * (`nested_condition.get_group_names().map(|g| g.to_vec())
                     *   .or_else(|| condition.get_group_names().map(..))`). */
                    const Condition *gsrc = cond_group_filter_source(nested, c);
                    if (check_card >= 0) {
                        /* state.rs:128-141 — BOTH halves must hold. The body
                         * this replaces returned `card_moved_this_turn` from the
                         * position branch with NO group test at all, so
                         * 「『Liella!』のメンバーが移動したとき」 was satisfied by
                         * a member of any group (parity_integration: a NON-Liella
                         * member moved -> got -2, expected 0). */
                        return cond_group_filter_ok(check_card, gsrc)
                               && card_moved_this_turn(g, check_card);
                    }
                    if (rb_cond_str(c, RB_CF_POSITION)) {
                        /* state.rs:142-150 — a position WAS named but its slot is
                         * empty, so nobody satisfies 「<position>にいる」. Answering
                         * here instead of widening to a whole-stage scan is what
                         * lets this clause FAIL as well as pass. */
                        return 0;
                    }
                    /* state.rs:121-128 — nested value wins over the outer one
                       even when it is explicitly false. Booleans are tagged
                       RB_TAG_TRUE/RB_TAG_FALSE, so get_bool (not get_str). */
                    int ns_v = 0, os_v = 0, ne_v = 0, oe_v = 0;
                    int has_ns = rb_cond_bool(nested, RB_CF_SELF_TARGET, &ns_v);
                    int has_os = rb_cond_bool(c, RB_CF_SELF_TARGET, &os_v);
                    int has_ne = rb_cond_bool(nested, RB_CF_EXCLUDE_SELF, &ne_v);
                    int has_oe = rb_cond_bool(c, RB_CF_EXCLUDE_SELF, &oe_v);
                    int nested_self = has_ns ? ns_v : os_v;
                    int nested_excl = has_ne ? ne_v : oe_v;
                    /* state.rs:167-183 — 「このメンバーが…移動」: the subject is
                       the activating member itself (or the queue's triggering
                       member), NEVER any other stage member. */
                    if (nested_self) {
                        int subject = -1;
                        if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                            subject = g->queue.entries[g->queue.cur].triggering_member_id;
                        if (subject < 0) subject = host_cid;
                        if (subject < 0) return 0;
                        return card_moved_this_turn(g, subject);
                    }
                    /* state.rs:184-211 — 「ほかのメンバーが…移動」: any OTHER
                       stage member of the resolved player that moved this turn
                       and passes the nested-then-outer group filter. */
                    if (nested_excl) {
                        for (int q = 0; q < RB_STAGE_SIZE; q++) {
                            int cid = g->p[who].stage[q];
                            if (cid < 0 || cid == host_cid) continue;
                            if (!card_moved_this_turn(g, cid)) continue;
                            if (cond_group_filter_ok(cid, gsrc)) return 1;
                        }
                        return 0;
                    }
                    if (g->position_change_occurred_this_turn) {
                        /* state.rs:151-176 — any own-stage member that moved this
                         * turn AND passes the nested-then-outer group filter. */
                        for (int q = 0; q < RB_STAGE_SIZE; q++) {
                            int cid = g->p[who].stage[q];
                            if (cid < 0) continue;
                            if (!card_moved_this_turn(g, cid)) continue;
                            if (cond_group_filter_ok(cid, gsrc)) return 1;
                        }
                        return 0;
                    }
                    /* state.rs:177-181 */
                    if (host_cid >= 0) return card_moved_this_turn(g, host_cid);
                    return 0;
                }
                int nested_result = eval_condition_inner_host(ctx, nested);
                if (rb_ability_debug_enabled())
                    fprintf(stderr, "[COND_TEMPORAL] nested=%d host=%d actor=%d\n", nested_result, host_cid, actor);
                return nested_result;
            }
            if (rb_ability_debug_enabled())
                fprintf(stderr, "[COND_TEMPORAL] no_gate host=%d actor=%d\n", host_cid, actor);
            return 1; /* Rust default when nothing gates */
        }
    }
    return 1;
}

/* ── state (variant 7) ──
   Mirror engine/src/ability/condition/state.rs:evaluate_state_condition +
   evaluate_energy_state_condition. Covers the `state_condition`,
   `energy_state_condition` and `state_change_condition` aliases (all share
   the State variant discriminant). resource_type=="energy" or the
   `energy_state` field gate on active/wait energy counts; otherwise the
   member orientation (stage_wait flag + orientation modifier) is matched. */
static int state_idx(const char *s){
    if(!s) return 0;
    if(!strcmp(s,"wait")||!strcmp(s,"WAIT_JA")) return 1;
    return 0; /* active / none */
}
/* state_change_condition: a member transitioned from_state -> to_state this turn.
   Mirrors state.rs:evaluate_state_change_condition (primary recently_state_changed
   path; turn-scoped fallbacks approximated by the per-turn tracking set in
   rb_effect_change_state). */
/* Rule 5.2: activating or waiting a card is the specific action behind a
   from_state -> to_state transition; 4.3.2 defines the two states. */
static int eval_state_change(const RbCondCtx *ctx, const Condition *c, const char *from, const char *to) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int fi = state_idx(from), ti = state_idx(to);
    int pl = target_player_idx(actor, c);
    const RbPlayer *P = &g->p[pl];
    if (fi==1 && ti==0) {
        int cnt=1; rb_cond_int(c, RB_CF_COUNT, &cnt);
        const char *op=rb_cond_str(c, RB_CF_OPERATOR);
        if(op && !strcmp(op,">=")) return g->last_wait_to_active_count >= cnt;
        if(op && !strcmp(op,">"))  return g->last_wait_to_active_count >  cnt;
        if(op && !strcmp(op,"=") ) return g->last_wait_to_active_count == cnt;
    }
    /* state.rs:718-772 -- the cause filters apply to the PRIMARY window scan,
       not only to the turn-scoped fallback: `self_effect_only` rejects a
       recorded cause player that is not the watcher's own, and
       `cause_group_names` filters the CAUSE card. The C per-card
       state_change_from/to mirror carries no cause, so the attributed row
       [cause_card, target, from, to] is the cause carrier (the same row the
       fallback below reads). */
    int p_self_only = 0;
    {
        const Condition *te0 = rb_cond_obj(c, RB_CF_TRIGGER_EVENT);
        if (!rb_cond_bool(c, RB_CF_SELF_EFFECT_ONLY, &p_self_only) && te0)
            rb_cond_bool(te0, RB_CF_SELF_EFFECT_ONLY, &p_self_only);
    }
    const CondValue *p_cause_gnv = rb_cond_obj(c, RB_CF_TRIGGER_EVENT)
                                       ? rb_cond_val(rb_cond_obj(c, RB_CF_TRIGGER_EVENT), RB_CF_CAUSE_GROUP_NAMES)
                                       : NULL;
    if (!p_cause_gnv) p_cause_gnv = rb_cond_val(c, RB_CF_CAUSE_GROUP_NAMES);
    int p_has_cause_group = p_cause_gnv && p_cause_gnv->tag == RB_TAG_ARRAY &&
                            p_cause_gnv->arr_n > 0;
    for(int i=0;i<RB_STAGE_SIZE;i++){
        int cid=P->stage[i];
        if(cid==RB_EMPTY_SLOT) continue;
        if(rb_state_change_get_from(g, cid)!=fi || rb_state_change_get_to(g, cid)!=ti) continue;
        /* The stage holds members only, so a condition that names another
           card_type can never be satisfied here. Rust's turn-scoped fallback
           applies exactly this kind filter (state.rs:836-846) and the Q203
           ruling depends on it: activating ONLY a member must not count as
           "energy activated" (int_extra B_t11). The C's per-card
           state_change_from/to arrays are turn-scoped and are NOT the Rust
           recently_state_changed WINDOW (state.rs:691-703 reads the window,
           which is cleared after each resolution, queue.rs:150/321), so
           without the kind filter a long-past member transition satisfied an
           energy_card clause. */
        const char *want_kind = rb_cond_str(c, RB_CF_CARD_TYPE);
        if (want_kind && *want_kind) {
            int kind_ok;
            if (!strcmp(want_kind, "energy_card")) kind_ok = rb_card_is_energy(cid);
            else if (!strcmp(want_kind, "member_card"))
                kind_ok = !rb_card_is_live(cid) && !rb_card_is_energy(cid);
            else if (!strcmp(want_kind, "live_card")) kind_ok = rb_card_is_live(cid);
            else kind_ok = 1;
            if (!kind_ok) continue;
        }
        /* state.rs:774-787 -- the cost_limit gate applies to EACH transitioned
           participant before it is accepted. `c.cost.unwrap_or(0)`, the
           operator defaults to "<=", and compare_counts is the shared table. */
        int cl = -1;
        if(rb_cond_int(c, RB_CF_COST_LIMIT, &cl) && cl >= 0){
            Card cc; int card_cost = 0;
            if(rb_decode_card_by_index((uint32_t)cid,&cc)){ card_cost=(int)cc.cost; rb_free_card(&cc); }
            const char *op = rb_cond_str(c, RB_CF_COST_LIMIT_OPERATOR);
            if(!rb_compare_counts(op, card_cost, cl)) continue;
        }
        /* state.rs:791-801 -- group_names filters the transitioned card itself. */
        const char *gn = rb_cond_str(c, RB_CF_GROUP_NAMES);
        if(gn && *gn && !rb_card_matches_group_str(cid, gn)) continue;
        if (p_self_only || p_has_cause_group) {
            int self_pl = g->activating_card >= 0
                              ? rb_owner_of_card(g, g->activating_card) : actor;
            char cf = (fi == 1) ? 'w' : 'a';
            char ct = (ti == 1) ? 'w' : 'a';
            int cause_ok = 0;
            for (int r = 0; r < g->n_turn_state_changes && !cause_ok; r++) {
                if (g->turn_state_changes[r][1] != cid) continue;
                if (g->turn_state_changes[r][2] != cf ||
                    g->turn_state_changes[r][3] != ct) continue;
                int src = g->turn_state_changes[r][0];
                if (p_self_only && (src < 0 || rb_owner_of_card(g, src) != self_pl))
                    continue;
                if (p_has_cause_group) {
                    int src_ok = 0;
                    for (uint32_t k = 0; k < p_cause_gnv->arr_n && !src_ok; k++)
                        if (p_cause_gnv->arr[k].tag == RB_TAG_STR && p_cause_gnv->arr[k].s &&
                            src >= 0 &&
                            rb_card_matches_group_str(src, p_cause_gnv->arr[k].s))
                            src_ok = 1;
                    if (!src_ok) continue;
                }
                cause_ok = 1;
            }
            if (!cause_ok) continue;
        }
        return 1;
    }
    /* state.rs:831-886 -- the attributed fallback over the turn-scoped window
       (the C fold of Rust `turn_state_changes`, each row
       [cause_card, target_card, from, to]). Rust runs it for
       `temporal: this_turn`, and the same scan is the only faithful way to
       honour the cause-scoped fields 「自分のカードの効果によって」
       (self_effect_only, :722/:746-754) and 「自分の『X』のカードの効果によって」
       (cause_group_names, :727/:755-771) -- the per-card stage scan above has no
       cause at all. PL!-pb2-015-P＋ is exactly that shape: a BiBi-caused wait of
       an opponent member must open her choice, a non-BiBi cause must not. */
    {
        const Condition *te = rb_cond_obj(c, RB_CF_TRIGGER_EVENT);
        const char *temporal = rb_cond_str(c, RB_CF_TEMPORAL);
        int self_only = 0;
        if (!rb_cond_bool(c, RB_CF_SELF_EFFECT_ONLY, &self_only) && te)
            rb_cond_bool(te, RB_CF_SELF_EFFECT_ONLY, &self_only);
        /* cause_group_names is the CAUSE filter and lives on trigger_event;
           group_names is the TRANSITIONED card's filter (state.rs:727 vs :791).
           The old code read group_names as if it were the cause's, and that
           legacy reading is preserved verbatim for temporal-only cards below. */
        const CondValue *cause_gnv = te ? rb_cond_val(te, RB_CF_CAUSE_GROUP_NAMES) : NULL;
        if (!cause_gnv) cause_gnv = rb_cond_val(c, RB_CF_CAUSE_GROUP_NAMES);
        int has_cause_group = cause_gnv && cause_gnv->tag == RB_TAG_ARRAY &&
                              cause_gnv->arr_n > 0;
        int cause_scoped = self_only || has_cause_group;
        if ((temporal && !strcmp(temporal, "this_turn")) || cause_scoped) {
            const char *want_kind = rb_cond_str(c, RB_CF_CARD_TYPE);
            const CondValue *gnv = rb_cond_val(c, RB_CF_GROUP_NAMES);
            int groups_nonempty = gnv && gnv->tag == RB_TAG_ARRAY && gnv->arr_n > 0;
            int self_pl = g->activating_card >= 0 ? rb_owner_of_card(g, g->activating_card)
                                                  : actor;
            char cf = (fi == 1) ? 'w' : 'a';
            char ct = (ti == 1) ? 'w' : 'a';
            for (int i = 0; i < g->n_turn_state_changes; i++) {
                int src = g->turn_state_changes[i][0];
                int cid = g->turn_state_changes[i][1];
                if (getenv("RB_MOVE_DEBUG"))
                    fprintf(stderr, "[STATE_CHANGE_COND] row=%d src=%d cid=%d %c->%c want='%s' self_only=%d\n",
                            i, src, cid, g->turn_state_changes[i][2], g->turn_state_changes[i][3],
                            want_kind ? want_kind : "-", self_only);
                if (g->turn_state_changes[i][2] != cf ||
                    g->turn_state_changes[i][3] != ct) continue;
                int owned = 0;
                for (int q = 0; q < RB_STAGE_SIZE; q++) if (P->stage[q] == cid) owned = 1;
                for (int q = 0; q < P->energy.n; q++) if (P->energy.cards[q] == cid) owned = 1;
                for (int q = 0; q < P->hand.n; q++) if (P->hand.cards[q] == cid) owned = 1;
                if (!owned) continue;
                if (want_kind && *want_kind) {
                    int kind_ok;
                    if (!strcmp(want_kind, "energy_card")) kind_ok = rb_card_is_energy(cid);
                    else if (!strcmp(want_kind, "member_card"))
                        kind_ok = !rb_card_is_live(cid) && !rb_card_is_energy(cid);
                    else if (!strcmp(want_kind, "live_card")) kind_ok = rb_card_is_live(cid);
                    else kind_ok = 1;
                    if (!kind_ok) continue;
                }
                /* state.rs:746-754 -- the cause must be the watcher's own card.
                   An unknown owner ("") does NOT satisfy the requirement. */
                if (cause_scoped) {
                    if (self_only && (src < 0 || rb_owner_of_card(g, src) != self_pl))
                        continue;
                    /* state.rs:774-787 -- cost_limit applies to EACH transitioned
                       participant before it is accepted (the window scan's own
                       gate; the temporal-only legacy path below stays as it was). */
                    int cl = -1;
                    if (rb_cond_int(c, RB_CF_COST_LIMIT, &cl) && cl >= 0) {
                        Card cc; int card_cost = 0;
                        if (rb_decode_card_by_index((uint32_t)cid, &cc)) {
                            card_cost = (int)cc.cost;
                            rb_free_card(&cc);
                        }
                        const char *cl_op = rb_cond_str(c, RB_CF_COST_LIMIT_OPERATOR);
                        if (!rb_compare_counts(cl_op, card_cost, cl)) continue;
                    }
                    if (groups_nonempty) {
                        int tgt_ok = 0;
                        for (uint32_t k = 0; k < gnv->arr_n && !tgt_ok; k++)
                            if (gnv->arr[k].tag == RB_TAG_STR && gnv->arr[k].s &&
                                rb_card_matches_group_str(cid, gnv->arr[k].s))
                                tgt_ok = 1;
                        if (!tgt_ok) continue;
                    }
                    if (has_cause_group) {
                        int src_ok = 0;
                        for (uint32_t k = 0; k < cause_gnv->arr_n && !src_ok; k++)
                            if (cause_gnv->arr[k].tag == RB_TAG_STR && cause_gnv->arr[k].s &&
                                src >= 0 &&
                                rb_card_matches_group_str(src, cause_gnv->arr[k].s))
                                src_ok = 1;
                        if (!src_ok) continue;
                    }
                } else if (groups_nonempty) {
                    /* The ORIGINAL temporal-only reading, unchanged: the
                       top-level group_names filters the CAUSE card. */
                    int src_ok = 0;
                    for (uint32_t k = 0; k < gnv->arr_n && !src_ok; k++)
                        if (gnv->arr[k].tag == RB_TAG_STR && gnv->arr[k].s &&
                            src >= 0 && rb_card_matches_group_str(src, gnv->arr[k].s))
                            src_ok = 1;
                    if (!src_ok) continue;
                }
                if (getenv("RB_MOVE_DEBUG"))
                    fprintf(stderr, "[STATE_CHANGE_COND] MATCH src=%d cid=%d %c->%c kind=%s\n",
                            src, cid, cf, ct, want_kind ? want_kind : "-");
                return 1;
            }
            if (getenv("RB_MOVE_DEBUG"))
                fprintf(stderr, "[STATE_CHANGE_COND] no match rows=%d %c->%c kind=%s groups=%d cause_scoped=%d\n",
                        g->n_turn_state_changes, cf, ct,
                        want_kind ? want_kind : "-", groups_nonempty, cause_scoped);
        }
    }
    return 0;
}
/* Mirror engine/src/ability/util.rs:orientation_matches_state  Ea card whose
   current orientation modifier is `orientation` matches `state`; a card with NO
   modifier is treated as active (the default orientation).
   The C engine additionally keeps the per-slot `stage_wait` flag, so a member
   with no explicit orientation modifier falls back to that flag (the two are
   the same fact in Rust, where wait state IS the orientation modifier). */
/* Rule 4.3.2: a card in a state-bearing zone is either active (4.3.2.1) or
   wait (4.3.2.2) -- member areas 4.5.4, energy zone 4.7.3. */
static int orientation_matches_state(const struct GameState *g, int pl, int slot, const char *state) {
    if (!state) return 0;
    const char *om = rb_mods_get_orientation((RbMods*)&g->mods, g->p[pl].stage[slot]);
    if (om && *om) return !strcmp(om, state);
    return !strcmp(state, g->p[pl].stage_wait[slot] ? "wait" : "active");
}
static int eval_state(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int host_cid = ctx->host_cid;
    const char *from = rb_cond_str(c, RB_CF_FROM_STATE);
    const char *to   = rb_cond_str(c, RB_CF_TO_STATE);
    if (from && to) return eval_state_change(ctx, c, from, to);
    /* The corpus carries the from/to pair INSIDE `trigger_event` on some
       state_change_conditions (PL!-pb1-015-P＋); Rust's parser flattens it into
       the typed Condition, the C decoder keeps it as a nested Condition
       (vm.c:1644 cond_add_cond "trigger_event"). Without this read the pair is
       invisible and the evaluator falls through to an unrelated branch that
       answered TRUE. */
    {
        const Condition *te = rb_cond_obj(c, RB_CF_TRIGGER_EVENT);
        if (te) {
            const char *tf = rb_cond_str(te, RB_CF_FROM_STATE);
            const char *tt = rb_cond_str(te, RB_CF_TO_STATE);
            if (tf && tt) return eval_state_change(ctx, c, tf, tt);
        }
    }
    const char *res = rb_cond_str(c, RB_CF_RESOURCE_TYPE);
    const char *es  = rb_cond_str(c, RB_CF_ENERGY_STATE);
    const char *st  = rb_cond_str(c, RB_CF_STATE);
    int pl = target_player_idx(actor, c);
    const RbPlayer *P = &g->p[pl];

    /* Rule 4.7.3: energy-zone cards carry the active/wait placement state. */
    /* energy_state_condition: "active" when active energy count > 0.
       (abilities emit "state":"active" in some dumps; accept both.) */
    if (es && !strcmp(es, "active")) return P->energy_active > 0;
    if (res && !strcmp(res, "energy")) {
        if (!st) st = "active";
        int is_all = 0; rb_cond_bool(c, RB_CF_ALL, &is_all);
        if (!strcmp(st, "active")) {
            if (is_all) return P->energy.n > 0 && P->energy_active == P->energy.n;
            return P->energy_active > 0;
        }
        if (!strcmp(st, "wait")) {
            if (is_all) return P->energy_active == 0;
            return P->energy_active < P->energy.n;
        }
        return 1;
    }

    /* member active/wait state  Efaithful port of
       state.rs:evaluate_state_condition's non-energy branch. */
    if (st && (!strcmp(st, "active") || !strcmp(st, "wait"))) {
        int occupied = 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++) if (P->stage[i] != RB_EMPTY_SLOT) occupied++;
        if (occupied == 0) return 0;   /* Rust: stage_cards.is_empty() => false */
        /* 「このメンバ�Eが…、Eself-state text must NOT be widened by the parser's
           default card_type=member_card, otherwise every waited member on stage
           would satisfy every copy of the card (the two-copy bug). */
        const char *text = rb_cond_str(c, RB_CF_TEXT);
        const char *cs   = rb_cond_str(c, RB_CF_CHECK_SELF);
        int is_self_text = text && strstr(text, "SELF_TEXT") != NULL;
        /* state.rs:548-552 -- `is_self = self_target || check_self`, and when it
           is true `has_filter` is FORCED false ("Force self-branch for この
           メンバー self-state regardless of generic card_type"). The parser's
           default card_type=member_card must not widen a self-state clause into
           "ANY waited member on stage" (the two-copy bug). */
        int self_target = 0; rb_cond_bool(c, RB_CF_SELF_TARGET, &self_target);
        int check_self = 0;
        if (cs) check_self = (!strcmp(cs, "true") || !strcmp(cs, "1"));
        rb_cond_bool(c, RB_CF_CHECK_SELF, &check_self);
        int is_self = self_target || check_self || (is_self_text && !cs);
        const char *ctype = rb_cond_str(c, RB_CF_CARD_TYPE);
        const char *group = rb_cond_str(c, RB_CF_GROUP_NAMES);
        const CondValue *chars = rb_cond_val(c, RB_CF_CHARACTERS);
        int has_filter;
        if (is_self) has_filter = 0;
        else has_filter = (group != NULL) || (ctype != NULL) ||
                          (chars && chars->tag == RB_TAG_ARRAY && chars->arr_n > 0);
        if (has_filter) {
            for (int i = 0; i < RB_STAGE_SIZE; i++) {
                int cid = P->stage[i];
                if (cid == RB_EMPTY_SLOT) continue;
                if (!orientation_matches_state(g, pl, i, st)) continue;
                if (ctype && !card_matches_card_type_filter(cid, ctype)) continue;
                if (group && !rb_card_matches_group_str(cid, group)) continue;
                if (chars && chars->tag == RB_TAG_ARRAY && chars->arr_n > 0) {
                    int ok = 0;
                    for (uint32_t k = 0; k < chars->arr_n && !ok; k++)
                        if (chars->arr[k].tag == RB_TAG_STR && chars->arr[k].s &&
                            rb_card_matches_group_str(cid, chars->arr[k].s)) ok = 1;
                    if (!ok) continue;
                }
                return 1;
            }
            return 0;
        }
        /* Self branch: the ACTIVATING card must be on this stage AND match the
           requested orientation (Rust `self.activating_card_id.is_some_and(...)`). */
        if (host_cid < 0) return 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (P->stage[i] == host_cid) return orientation_matches_state(g, pl, i, st);
        return 0;
    }
    return 1;
}

/* ── resource / card_blade (variant 8) ──
   Mirror engine/src/ability/condition/card.rs:evaluate_resource_condition
   and evaluate_card_blade_condition. resource_type "blade" sums each
   staged member's effective blade (printed + modifier); "surplus_heart"
   is stage total_hearts minus live-card need hearts. The CardBlade
   condition (selected_cards) falls back to the staged members when no
   movement snapshot exists (C tracks recently_moved as the selection set). */
static int effective_blade(const struct GameState *g, int cid) {
    Card c; if (!rb_decode_card_by_index((uint32_t)cid, &c)) return 0;
    int b = (int)c.blade + rb_mods_get_blade((RbMods*)&g->mods, cid);
    rb_free_card(&c);
    if (b < 0) b = 0;
    if (b > 255) b = 255;
    return b;
}
/* Collect effective cost (base + cost modifier, saturating u8) of each
   occupied stage member for `pl`. Returns the occupied count (0..STAGE_SIZE).
   Mirror engine/src/ability/condition/card.rs get_stage_costs closure. */
static int collect_stage_costs(const struct GameState *g, int pl, int out[RB_STAGE_SIZE]) {
    const RbPlayer *P = &g->p[pl];
    int n = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++) {
        int cid = P->stage[i];
        if (cid == RB_EMPTY_SLOT) continue;
        Card cc; if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
        int base = (int)cc.cost;
        rb_free_card(&cc);
        int eff = rb_saturate_u8(base + rb_mods_get_cost((RbMods*)&g->mods, cid));
        out[n++] = eff;
    }
    return n;
}

/* Map a stage position string to its stage index (mirror util::card_at_position). */
/* Rule 4.5.2.1: the three member areas are left side, center, right side, in
   that physical order (4.5.2.2). */
static int stage_index_of_position(const char *pos) {
    if (!pos) return -1;
    if (!strcmp(pos, "center"))    return 1;
    if (!strcmp(pos, "left_side")) return 0;
    if (!strcmp(pos, "right_side"))return 2;
    return -1;
}

/* Rule 8.3.16.1.2: once a live's need hearts are met, the matching hearts are
   spent from the owned hearts; "no excess" records nothing was left over. */
static int eval_no_excess(const RbCondCtx *ctx, const Condition *c){
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    /* evaluate_no_excess_heart_condition (state.rs:1386-1389) is a THIN call to
       no_excess_heart_flag (state.rs:15-22): resolve the target player, ask
       whether it is the first attacker, and read ONE of two per-turn booleans.
       The previous body walked the score snapshots backwards and answered
       "the most recent successful snapshot for this player had surplus == 0",
       which is a different question: it ignored WHICH player was first
       attacker, it read a snapshot instead of the turn's flag, and a later
       unsuccessful live for the same player left the older successful snapshot
       deciding. A10 put both fields on GameState; `self_...` has exactly one
       writer (src/turn/live.c:1048) and `opponent_live_...` has none, so the
       second arm reads a cleared field - see the cluster-D report. */
    (void)c;
    return cond_no_excess_heart_flag(g, target_player_idx(actor, c));
}

/* Read a string-array field (e.g. ability_filter_triggers / any_of). */
static const CondValue *get_arr(const Condition *c, const char *key) {
    const CondValue *v = find_val(c, key);
    if (!v || v->tag != RB_TAG_ARRAY) return NULL;
    return v;
}
/* card.rs:3327-3346 ability_filter_scope, defined below next to its
   _with_card_check consumer. Declared here because variant 9's dispatch
   evaluator needs it too. */
static const int16_t *ability_filter_scope(const struct GameState *g, int pl, const char *loc,
                                       int *out_n);

/* ── ability_filter (variant 9) ──
   Mirror engine/src/ability/condition/ability_filter.rs:66-140
   (evaluate_ability_filter_condition). The scanned set is ability_filter_scope's
   FIVE zones, not the shared zone resolver's: a location outside them falls
   back to the activating card, while a known-but-EMPTY zone stays empty.

   The previous body scanned zone_ids() and, on an empty result, substituted the
   HOST card for every filter -- so `no_ability_type` on an empty live zone read
   the host's own (non-live) abilities, found it lacked ライブ開始時/ライブ成功時,
   and answered TRUE. That is why PL!-bp4-002-R＋ granted heart06x2 with no live
   card at all (parity_rules ability_filter_case). */
static int eval_ability_filter(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    const char *filter = rb_cond_str(c, RB_CF_ABILITY_FILTER);
    if (!filter) filter = "no_ability";
    const char *loc = rb_cond_str(c, RB_CF_LOCATION);
    if (!loc) loc = "stage";
    int pl = target_player_idx(actor, c);

    int n = 0;
    const int16_t *ids = ability_filter_scope(g, pl, loc, &n);
    /* card.rs:83-85 `let Some(card_ids) = ... else { return true }`. */
    if (!ids && n == 0) return 1;

    /* card.rs:87-103 has_ability. With an activating card, only ITS ability
       list is asked; otherwise the scanned zone decides, and an empty zone is
       FALSE (card.rs:94-96). */
    int has_ability = 0;
    if (g->activating_card >= 0) {
        has_ability = rb_card_num_abilities((uint32_t)g->activating_card) > 0;
    } else {
        if (n == 0) return 0;
        for (int i = 0; i < n; i++)
            if (ids[i] != RB_EMPTY_SLOT && rb_card_num_abilities((uint32_t)ids[i]) > 0) {
                has_ability = 1;
                break;
            }
    }

    if (!strcmp(filter, "has_ability")) return has_ability;
    if (!strcmp(filter, "no_ability"))  return !has_ability;
    /* Rule 11.5-11.12: trigger tokens name the keyword events -- 登場 (11.5),
       ライブ開始時 (11.6), ライブ成功時 (11.7), センター (11.8), 左サイド
       (11.9), 右サイド (11.10), ポジションチェンジ (11.11),
       フォーメーションチェンジ (11.12). */
    if (!strcmp(filter, "no_ability_type")) {
        /* card.rs:108-132: SOME card in the scanned zone lacks every listed
           trigger type. Uses starts_with per ability (card.rs:127), not a
           substring over the joined trigger string. */
        const CondValue *tv = get_arr(c, "ability_filter_triggers");
        if (!tv || tv->arr_n == 0) return 0;
        if (n == 0) return 0;
        for (int i = 0; i < n; i++) {
            int cid = ids[i];
            if (cid == RB_EMPTY_SLOT) continue;
            int excluded_match = 0;
            int na = rb_card_num_abilities((uint32_t)cid);
            for (int a = 0; a < na && !excluded_match; a++) {
                Ability ab;
                if (!rb_decode_card_ability((uint32_t)cid, a, &ab)) continue;
                if (ab.triggers) {
                    for (uint32_t t = 0; t < tv->arr_n && !excluded_match; t++) {
                        const char *et = tv->arr[t].tag == RB_TAG_STR ? tv->arr[t].s : NULL;
                        if (et && *et && !strncmp(ab.triggers, et, strlen(et)))
                            excluded_match = 1;
                    }
                }
                rb_free_ability(&ab);
            }
            if (!excluded_match) return 1;
        }
        return 0;
    }
    /* card.rs:133-138: unhandled variant fails closed. */
    return 0;
}

/* ── any_of (variant 18) ──
   Mirror engine/src/ability/condition/compound.rs:any_of_matches. The
   condition carries an `any_of` string-array; each entry names a probe. */
static int any_of_matches(const struct GameState *g, const char *ct) {
    if (!strcmp(ct, "has_member")) {
        for (int i=0;i<RB_STAGE_SIZE;i++) if (g->p[g->active].stage[i]!=RB_EMPTY_SLOT) return 1;
        return 0;
    }
    if (!strcmp(ct, "has_energy")) return g->p[g->active].energy.n > 0;
    if (!strcmp(ct, "has_hand"))   return g->p[g->active].hand.n > 0;
    if (!strcmp(ct, "has_live_card")) return g->p[g->active].live.n > 0;
    if (!strcmp(ct, "has_blade_heart")) {
        for (int i=0;i<RB_STAGE_SIZE;i++) {
            int cid=g->p[g->active].stage[i]; if (cid==RB_EMPTY_SLOT) continue;
            Card c; if(!rb_decode_card_by_index((uint32_t)cid,&c)) continue;
            int hb = c.has_special; /* proxy: blade heart ≁Especial/blade heart flag */
            rb_free_card(&c);
            if (hb) return 1;
        }
        return 0;
    }
    if (!strcmp(ct, "is_active_phase")) return g->phase==RB_PHASE_ACTIVE;
    if (!strcmp(ct, "is_main_phase"))   return g->phase==RB_PHASE_MAIN;
    return 0;
}
static int eval_any_of(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    (void)actor;
    const CondValue *av = get_arr(c, "any_of");
    if (!av) return 1;
    for (uint32_t i=0;i<av->arr_n;i++) {
        if (av->arr[i].tag==RB_TAG_STR && av->arr[i].s && any_of_matches(g, av->arr[i].s))
            return 1;
    }
    return 0;
}
/* ── score_threshold (10) ── */
/* Rule 8.3.13: after cheer the turn player checks the blade hearts of every
   card in the resolution zone (8.3.13.1 draws one per icon); the
   cheer-blade-heart total compared here is that count. */
static int eval_score(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    /* Mirror state.rs:1150-1161 evaluate_score_threshold_condition. The
     * quantity it compares is the CHEER-BLADE HEART TOTAL for the resolved
     * player (player1/2_cheer_blade_heart_count), NOT the player's live
     * score. Reading g->p[pl].score here compared a completely unrelated
     * figure against `count`, so every score_threshold_condition gate was
     * measuring the wrong thing. PL!SP-pb2-048-L (ディストーション) is the
     * only corpus card in this shape.
     * Rust: count.unwrap_or(1) and compare_counts(operator, ...), so an
     * absent count is 1 and an unrecognised operator resolves to met. */
    const char *op = rb_cond_str(c, RB_CF_OPERATOR);
    int thr = 1;
    if (!rb_cond_int(c, RB_CF_COUNT, &thr)) thr = 1;
    int pl = target_player_idx(actor, c);
    int cheer = pl == 0 ? g->player1_cheer_blade_heart_count
                        : g->player2_cheer_blade_heart_count;
    return compare_counts_op(op, cheer, thr);
}
/* ── choice/position etc ── */
static int eval_choice(const RbCondCtx *ctx, const Condition *c) {
    /* Choice conditions are interactive; headless eval treats them as
       satisfiable. If a nested "condition" field is present, gate on it. */
    for (uint32_t i = 0; i < c->n_fields; i++) {
        const CondField *f = &c->fields[i];
        if (f->v.tag == RB_TAG_OBJVAR && f->v.cond && f->key && !strcmp(f->key, "condition"))
            return eval_condition_inner_host(ctx, f->v.cond);
    }
    return 1;
}

/* Complex condition (variant 12)  ERust ANDs a nested `cause` (and `effect`)
   condition. The decoder stores nested conditions as RB_TAG_OBJVAR CondValues,
   so we evaluate every nested sub-condition with AND (OR when the field is an
   array keyed "or"/"any_of"). Mirrors state.rs:evaluate_complex_condition.
   The activating card (host_cid) is forwarded because Rust reuses the same
   ConditionEvaluator for every nested condition. */
static int eval_complex(const RbCondCtx *ctx, const Condition *c) {
    for (uint32_t i = 0; i < c->n_fields; i++) {
        const CondField *f = &c->fields[i];
        if (f->v.tag == RB_TAG_OBJVAR && f->v.cond) {
            if (!eval_condition_inner_host(ctx, f->v.cond)) return 0;
        } else if (f->v.tag == RB_TAG_ARRAY) {
            int combine_or = (f->key && (!strcmp(f->key, "or") ||
                                         !strcmp(f->key, "any_of") ||
                                         !strcmp(f->key, "any")));
            int any = 0, all = 1;
            for (uint32_t j = 0; j < f->v.arr_n; j++) {
                CondValue *e = &f->v.arr[j];
                if (e->tag == RB_TAG_OBJVAR && e->cond) {
                    if (eval_condition_inner_host(ctx, e->cond)) any = 1; else all = 0;
                }
            }
            if (combine_or) { if (!any) return 0; }
            else if (!all) return 0;
        }
    }
    return 1;
}


static int eval_opponent_choice(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    (void)actor;
    (void)c;
    return g && !g->opponent_choice_declined;
}

static int eval_condition_inner_host(const RbCondCtx *ctx, const Condition *c) {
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
        if(dp&&!strcmp(dp,"center")) fprintf(stderr,"[cond] v=%d pos=center loc=%s cmptype=%s target=%s ctgt=%s checkself=%s\n",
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
            !(loc0 && (!strcmp(loc0, "stage") || !strcmp(loc0, "ステージ")))) {
            int agg_res = rb_check_aggregate_total(g, actor, c);
            if (agg_res >= 0) return negation ? !agg_res : agg_res;
        }
    }
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[COND_DISPATCH] host=%d variant=%d\n", host_cid, c->variant);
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
            fprintf(stderr, "[OPP_LIVE_SUCCESS_EVAL] host=%d owner=%d actor=%d opponent=%d won=%d no_excess_requested=%d result=%d\n",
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
                     g->queue.last_action_result == 1) ? 1 : 0;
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
                     || (is_plain_location && rb_cond_str(c, RB_CF_LOCATION) &&
                         !strcmp(rb_cond_str(c, RB_CF_LOCATION), "revealed_cards") && g->n_revealed == 0);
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
int rb_eval_condition(const struct GameState *g, int actor, const Condition *c) {
    RbCondCtx ctx = { g, actor, -1, 0, NULL, 0, NULL, 0, NULL, 0 };
    return rb_cond_eval(&ctx, c);
}
int rb_eval_condition_for_host(const struct GameState *g, int actor, int host_cid, const Condition *c) {
    RbCondCtx ctx = { g, actor, host_cid, 0, NULL, 0, NULL, 0, NULL, 0 };
    return rb_cond_eval(&ctx, c);
}
/* The same evaluation with skip_phase_gate = true. Used only by the
   constant-ability scans (see the depth counter above). */
int rb_eval_condition_for_host_skip_phase(const struct GameState *g, int actor, int host_cid, const Condition *c) {
    RbCondCtx ctx = { g, actor, host_cid, 1, NULL, 0, NULL, 0, NULL, 0 };
    return rb_cond_eval(&ctx, c);
}

/* ── ConditionContext::allows (condition.rs) ──
   Returns true if the effect's condition (if any) evaluates to true.
   Mirrors: effect.condition.as_ref().map_or(true, |c| self.evaluate_condition(c)) ── */
int rb_condition_allows(const struct GameState *g, int actor, const AbilityEffect *effect, int host_cid) {
    if (!effect || !effect->has_condition || !effect->condition) return 1;
    /* Preserve the ambient skip_phase_gate of an enclosing constant scan. */
    RbCondCtx ctx = { g, actor, host_cid,
                      rb_cond_skip_phase_gate_depth > 0,
                      NULL, 0, NULL, 0, NULL, 0 };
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
static int cond_heart_type_all_per_card(const struct GameState *g, const Condition *c, int cid) {
    const char *ht = rb_cond_str(c, RB_CF_HEART_TYPE);
    if (!ht || strcmp(ht, "all")) return 1;
    int negate = cond_truthy_field(c, "negation");
    return cond_card_has_all_heart(g, cid) != negate;
}
/* Card::is_member (card.rs:4298-4300). The C folds CardType into the low two
   bits of type_flags at decode time (core/card.c:101), and 0 is member_card. */
/* Rule 2.2.2: every card is live, member or energy -- member is the
   neither-live-nor-energy type this predicate tests. */
static int cond_card_is_member(const Card *cc) { return (cc->type_flags & 3u) == 0u; }

/* check_original_blade_filter (card.rs:1236-1272). `blade_limit` +
   `blade_limit_operator` are the 9-pair corpus shape (card.rs:1244-1253); the
   count/operator arm below it only runs for a NON-member. */
static int cond_check_original_blade_filter(const struct GameState *g, const Condition *c, int cid) {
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
static int cond_check_original_heart_filter(const struct GameState *g, const Condition *c, int cid) {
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
static int cond_no_excess_heart_flag(const struct GameState *g, int pl) {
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
    if (loc && strcmp(loc, "stage")) return 1;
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
    if (!loc || strcmp(loc, "stage")) return 1;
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
/* compare_counts(util.rs:2210): compare_with_operator(op.unwrap_or(">="), ...)
 * .unwrap_or(true). An operator Rust does not know resolves to MET, not to a
 * ">=" comparison, so this deliberately does NOT reuse eval_operator (whose
 * terminal default is `actual >= threshold`, condition.c:132). */
static int compare_counts_op(const char *op, int actual, int expected) {
    if (!op) return actual >= expected;
    if (!strcmp(op, ">=")) return actual >= expected;
    if (!strcmp(op, ">"))  return actual >  expected;
    if (!strcmp(op, "<=")) return actual <= expected;
    if (!strcmp(op, "<"))  return actual <  expected;
    if (!strcmp(op, "=") || !strcmp(op, "==") || !strcmp(op, "exact"))
        return actual == expected;
    if (!strcmp(op, "!=")) return actual != expected;
    return 1;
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
static int check_aggregate_total_at(const RbCondCtx *ctx, const Condition *c,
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
    if (nc > 0) {
        if (loc && (!strcmp(loc, "stage") || !strcmp(loc, "ステージ"))) {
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
            if (getenv("RB_MOVE_DEBUG")) {
                for (int q = 0; q < RB_STAGE_SIZE; q++) {
                    int cid = P->stage[q];
                    if (cid == RB_EMPTY_SLOT) continue;
                    Card cc; int ok = rb_decode_card_by_index((uint32_t)cid, &cc);
                    fprintf(stderr, "[AGG_WHY] q=%d cid=%d no=%s elig=%d dec=%d base=%d mod=%d col=%d ct=%s grp=%s\n",
                            q, cid, ok ? rb_card_string(cc.card_no_idx) : "?", cond_card_eligible(cid, ct, grp), ok,
                            ok ? card_base_count_of_colour(&cc, cols[0]) : -1,
                            rb_mods_get_heart((RbMods *)&g->mods, cid, cols[0]), cols[0],
                            ct ? ct : "-", grp ? grp : "-");
                    if (ok) rb_free_card(&cc);
                }
            }
        } else if (loc && (!strcmp(loc, "live_card_zone") || !strcmp(loc, "live") ||
                           !strcmp(loc, "success_live_card_zone") || !strcmp(loc, "success_live_zone"))) {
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
        if (getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[AGG_TOTAL] nc=%d total=%d op=%s thr=%d loc=%s ct=%s grp=%s\n",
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
     * `those_cards` is the C relay for the resolver's selection.moved_cards. */
    if (loc && (!strcmp(loc, "deck") || !strcmp(loc, "deck_bottom") ||
                !strcmp(loc, "デッキ")) && g->n_those_cards > 0) {
        int total = 0;
        for (int i = 0; i < g->n_those_cards; i++) {
            int cid = g->those_cards[i];
            Card cc;
            if (cid < 0 || !rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
            for (int h = 0; h < cc.num_base && h < cc.n_hearts; h++)
                total += cc.heart_count[h];
            rb_free_card(&cc);
        }
        if (getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[HEART_TOTAL_MOVED] n=%d total=%d op=%s thr=%d\n",
                    g->n_those_cards, total, op ? op : "-", thr);
        return compare_counts_op(op, total, thr);
    }
    /* card.rs:537-546: no heart_colors on the stage + a group list + members
     * means sum the base heart COUNT of each matching member. */
    if (loc && (!strcmp(loc, "stage") || !strcmp(loc, "ステージ")) && grp && !strcmp(ct, "member_card")) {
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
    if (loc && (!strcmp(loc, "stage") || !strcmp(loc, "ステージ"))) {
        const char *tgt = rb_cond_str(c, RB_CF_TARGET);
        if (!tgt || strcmp(tgt, "both")) {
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
        const char *pt = rb_cond_str(c, RB_CF_PHASE_TARGET);
        if (pt && !strcmp(pt, "self")) return actor == g->active;
        if (pt && !strcmp(pt, "opponent")) return actor != g->active;
        return 1;
    }
    if (!strcmp(phase, "active") || !strcmp(phase, "active_phase")) {
        if (g->phase != RB_PHASE_ACTIVE) return 0;
        const char *pt = rb_cond_str(c, RB_CF_PHASE_TARGET);
        if (pt && !strcmp(pt, "self")) return actor == g->active;
        if (pt && !strcmp(pt, "opponent")) return actor != g->active;
        return 1;
    }
    if (!strcmp(phase, "live") || !strcmp(phase, "live_phase") ||
        !strcmp(phase, "live_card_set") || !strcmp(phase, "live_performance") || !strcmp(phase, "live_victory")) {
        if (!phase_in_live(g)) return 0;
        const char *pt = rb_cond_str(c, RB_CF_PHASE_TARGET);
        if (pt && !strcmp(pt, "self")) return actor == g->active;
        if (pt && !strcmp(pt, "opponent")) return actor != g->active;
        return 1;
    }
    return 1;
}

/* evaluate_all_cost_comparison_condition: mirror card.rs:evaluate_all_cost_comparison_condition.
   At least one of self's stage members has effective cost satisfying operator against max opponent cost. */
static int eval_all_cost_comparison(const RbCondCtx *ctx, const Condition *c) {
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
static int check_card_property(const RbCondCtx *ctx, const Condition *c, const char *loc) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    const char *prop = rb_cond_str(c, RB_CF_CARD_PROPERTY);
    if (!prop) return 1;
    int pl = target_player_idx(actor, c);
    int neg = 0; rb_cond_bool(c, RB_CF_NEGATION, &neg);
    int yell_trigger = 0; rb_cond_bool(c, RB_CF_YELL_TRIGGER, &yell_trigger);
    int ids[RB_MAX_ZONE]; int n = 0;
    if (!strcmp(loc, "revealed_cards")) {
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
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[CHK_PROP] prop=%s loc=%s pl=%d neg=%d n=%d first=%d ct=%s grp=%s cl=%d\n",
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
                   && !strcmp(loc, "revealed_cards"))
                      ? (cc.num_blade > 0)
                      : rb_check_card_property(prop, 0, &cc);
        if (!strcmp(prop, "has_blade_heart") && yell_trigger)
            fprintf(stderr, "[YELL_PROPERTY] id=%d no=%s num_blade=%d base=%d hearts=%d has=%d\n",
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
        if (getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[CHK_PROP_CARD] id=%d has=%d other=%d\n", ids[i], has, other);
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
static const int16_t *ability_filter_scope(const struct GameState *g, int pl, const char *loc,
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
                Ability ab;
                if (!rb_decode_card_ability((uint32_t)cid, a, &ab)) continue;
                if (ab.triggers && etv && etv->tag == RB_TAG_ARRAY) {
                    for (uint32_t gi = 0; gi < etv->arr_n && !excluded_match; gi++) {
                        const char *et = (etv->arr[gi].tag == RB_TAG_STR) ? etv->arr[gi].s : NULL;
                        if (et && *et && !strncmp(ab.triggers, et, strlen(et))) excluded_match = 1;
                    }
                }
                rb_free_ability(&ab);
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
static int cond_distinct_is_set(const Condition *c) {
    const CondValue *dv = rb_cond_val(c, RB_CF_DISTINCT);
    if (!dv) return 0;
    if (dv->tag == RB_TAG_TRUE)  return 1;
    if (dv->tag == RB_TAG_FALSE) return 0;
    if (dv->tag == RB_TAG_STR)   return dv->s && *dv->s && strcmp(dv->s, "false") != 0;
    if (dv->tag == RB_TAG_OBJVAR && dv->cond) {
        const CondValue *inner = rb_cond_val(dv->cond, RB_CF_DISTINCT);
        if (inner && inner->tag == RB_TAG_TRUE) return 1;
    }
    return 0;
}
static int check_distinct_names(const RbCondCtx *ctx, const Condition *c, const char *loc) {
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
    if (!strcmp(loc, "stage")) n = zone_ids(g, pl, "stage", ids, RB_MAX_ZONE);
    else if (!strcmp(loc, "hand")) n = zone_ids(g, pl, "hand", ids, RB_MAX_ZONE);
    else if (!strcmp(loc, "discard") || !strcmp(loc, "waitroom")) n = zone_ids(g, pl, "discard", ids, RB_MAX_ZONE);
    else if (!strcmp(loc, "energy") || !strcmp(loc, "energy_zone")) n = zone_ids(g, pl, "energy", ids, RB_MAX_ZONE);
    else if (!strcmp(loc, "live_card_zone") || !strcmp(loc, "live")) n = zone_ids(g, pl, "live_card_zone", ids, RB_MAX_ZONE);
    else if (!strcmp(loc, "success_live_zone") || !strcmp(loc, "success_live_card_zone") ||
             !strcmp(loc, "success_zone") || !strcmp(loc, "success")) n = zone_ids(g, pl, "success", ids, RB_MAX_ZONE);
    else if (!strcmp(loc, "revealed_cards")) { n = g->n_revealed; for (int i = 0; i < n; i++) ids[i] = g->revealed_cards[i]; }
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
    if (!strcmp(dtype, "cost")) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, seen, 256);
        if (!seen) return 1;
#else
        int seen[256] = {0};
#endif
        int nd = 0;
        for (int i = 0; i < n; i++) {
            if (group && !rb_card_matches_group_str(ids[i], group)) continue;
            Card cc; if (!rb_decode_card_by_index((uint32_t)ids[i], &cc)) continue;
            int cost = rb_saturate_u8((int)cc.cost + rb_mods_get_cost((RbMods*)&g->mods, ids[i]));
            rb_free_card(&cc);
            if (!seen[cost]) { seen[cost] = 1; nd++; }
        }
        if (has_thr) return eval_operator(nd, rb_cond_str(c, RB_CF_OPERATOR), thr);
        return nd == n;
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
        int nseen = 0;
        for (int i = 0; i < n; i++) {
            if (ids[i] < 0) continue;
            if (group && !rb_card_matches_group_str(ids[i], group)) continue;
            const char *gn = rb_card_group_name(ids[i]);
            if (!gn || !*gn) continue;
            int dup = 0;
            for (int k = 0; k < nseen; k++) if (!strcmp(seen[k], gn)) { dup = 1; break; }
            if (!dup && nseen < 64) seen[nseen++] = gn;
        }
        if (has_thr) return eval_operator(nseen, rb_cond_str(c, RB_CF_OPERATOR), thr);
        return nseen == n;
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
static int eval_multi_location(const RbCondCtx *ctx, const Condition *c) {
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
            int nb = 0;
            /* Batch precedence as in any_moved_card_in_zone: the ctx batch
               (those_cards, published by the scan) first, then the entry's
               enqueue snapshot, then the live global batch; a missing batch
               means "nothing moved" = FALSE. */
            if (g->n_those_cards > 0) {
                nb = g->n_those_cards;
                for (int i = 0; i < nb && i < RB_MAX_ZONE; i++)
                    batch_ids[i] = g->those_cards[i];
            } else {
                int ec = 0;
                const int16_t *ev = rb_entry_trigger_moved_cards(g, &ec);
                if (ev && ec > 0) {
                    nb = ec;
                    for (int i = 0; i < nb && i < RB_MAX_ZONE; i++)
                        batch_ids[i] = ev[i];
                } else if (g->n_recently_moved > 0) {
                    nb = g->n_recently_moved;
                    for (int i = 0; i < nb && i < RB_MAX_ZONE; i++)
                        batch_ids[i] = g->recently_moved[i];
                } else {
                    return 0;
                }
            }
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
            if (getenv("RB_MOVE_DEBUG"))
                fprintf(stderr, "[MULTI_ANY] cid=%d act=%d host=%d locs=%u\n",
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
                                 RbZoneId destination, int is_new_movement) {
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
                rb_zone_equivalent((RbZoneId)m->dest_zone, destination))
                return 1;
        }
    }
    switch (destination) {
        case RB_ZONEID_DISCARD:
        case RB_ZONEID_WAITROOM: {
            for (int pl = 0; pl < 2; pl++)
                for (int i = 0; i < g->p[pl].discard.n; i++)
                    if (g->p[pl].discard.cards[i] == cid) return 1;
            return !is_new_movement && card_located_any_zone(g, cid) == 0 &&
                   g->n_batch_movements == 0;
        }
        case RB_ZONEID_STAGE:
            for (int pl = 0; pl < 2; pl++)
                for (int i = 0; i < RB_STAGE_SIZE; i++)
                    if (g->p[pl].stage[i] == cid) return 1;
            return 0;
        case RB_ZONEID_HAND:
            for (int pl = 0; pl < 2; pl++)
                for (int i = 0; i < g->p[pl].hand.n; i++)
                    if (g->p[pl].hand.cards[i] == cid) return 1;
            return 0;
        case RB_ZONEID_ENERGY:
        case RB_ZONEID_ENERGY_ZONE:
            for (int pl = 0; pl < 2; pl++)
                for (int i = 0; i < g->p[pl].energy.n; i++)
                    if (g->p[pl].energy.cards[i] == cid) return 1;
            return 0;
        case RB_ZONEID_DECK:
        case RB_ZONEID_DECK_TOP:
        case RB_ZONEID_DECK_BOTTOM:
            for (int pl = 0; pl < 2; pl++)
                for (int i = 0; i < g->p[pl].deck.n; i++)
                    if (g->p[pl].deck.cards[i] == cid) return 1;
            return 0;
        case RB_ZONEID_LIVE_CARD_ZONE:
            for (int pl = 0; pl < 2; pl++)
                for (int i = 0; i < g->p[pl].live.n; i++)
                    if (g->p[pl].live.cards[i] == cid) return 1;
            return 0;
        case RB_ZONEID_SUCCESS_LIVE_ZONE:
            for (int pl = 0; pl < 2; pl++)
                for (int i = 0; i < g->p[pl].success.n; i++)
                    if (g->p[pl].success.cards[i] == cid) return 1;
            return 0;
        case RB_ZONEID_ENERGY_DECK:
            for (int pl = 0; pl < 2; pl++)
                for (int i = 0; i < g->p[pl].energy_deck.n; i++)
                    if (g->p[pl].energy_deck.cards[i] == cid) return 1;
            return 0;
        case RB_ZONEID_UNDER_MEMBER:
            for (int pl = 0; pl < 2; pl++)
                for (int a = 0; a < RB_STAGE_SIZE; a++)
                    for (int i = 0; i < g->p[pl].under_cards[a].n; i++)
                        if (g->p[pl].under_cards[a].cards[i] == cid) return 1;
            return 0;
        default:
            return 0;
    }
}

/* resolve_moved_cards_source: mirror card.rs:resolve_moved_cards_source.
   Resolves the set of card IDs that satisfy a moved-card condition (preceding_moved or zone transition). */
static int resolve_moved_cards_source(const RbCondCtx *ctx, const Condition *c,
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
    if (src && !strcmp(src, "those_cards")) {
        /* Mirror card.rs: source="those_cards" �� self.those_cards (cards moved by
            the immediately preceding move_cards action). */
        n = g->n_those_cards;
        for (int i = 0; i < n && i < RB_MAX_ZONE; i++) ids[i] = g->those_cards[i];
    } else if (src && (!strcmp(src, "preceding_moved") || !strcmp(src, "previous_moved_cards"))) {
        /* Prefer the current entry's trigger snapshot (the moved set the
           entry was queued WITH), exactly as get_group_card_count's moved
           arm does below: the global recently_moved is cleared by the
           drain after the causing ability resolves, so a queued watcher
           evaluating its condition at execution time would read 0. */
        int ec = 0;
        const int16_t *ev = rb_entry_trigger_moved_cards(g, &ec);
        if (g->n_resolution_moved > 0) {
            /* movement.rs:149-184 -- the Selection relay comes FIRST: the cards
               THIS resolution moved. Without it a debut that played its own
               card counted that placement (q242e read 20 for 19 members). */
            n = g->n_resolution_moved;
            for (int i = 0; i < n && i < RB_MAX_ZONE; i++) ids[i] = g->resolution_moved[i];
        } else if (ev && ec > 0) {
            n = ec;
            for (int i = 0; i < n && i < RB_MAX_ZONE; i++) ids[i] = ev[i];
        } else {
            n = g->n_recently_moved;
            for (int i = 0; i < n && i < RB_MAX_ZONE; i++) ids[i] = g->recently_moved[i];
        }
    } else if (dst && *dst) {
        /* movement.rs:149-184 MovedPoolEvidence order: the selection relay
           first, then the entry's enqueue snapshot, then the live global
           batch. The snapshot arm was missing here, so a watcher whose
           causing ability had already drained read an empty global set
           (measured: recover_live m, [MOVED_COUNT] moved_n=0). */
        int trigger_ids[RB_MAX_RECENTLY_MOVED];
        int trigger_n = 0;
        if (g->n_those_cards > 0) {
            trigger_n = g->n_those_cards;
            for (int i = 0; i < trigger_n && i < RB_MAX_RECENTLY_MOVED; i++)
                trigger_ids[i] = g->those_cards[i];
        } else {
            int ec = 0;
            const int16_t *ev = rb_entry_trigger_moved_cards(g, &ec);
            if (ev && ec > 0) {
                trigger_n = ec;
                for (int i = 0; i < trigger_n && i < RB_MAX_RECENTLY_MOVED; i++)
                    trigger_ids[i] = ev[i];
            } else {
                trigger_n = g->n_recently_moved;
                for (int i = 0; i < trigger_n && i < RB_MAX_RECENTLY_MOVED; i++)
                    trigger_ids[i] = g->recently_moved[i];
            }
        }
        int target_pl = pl;
        RbZoneId destination = rb_zone_id_from_str(dst);
        if (g->n_batch_movements > 0) {
            for (int i = 0; i < trigger_n && n < max; i++) {
                int cid = trigger_ids[i];
                int in_event_cards = 0;
                for (int j = 0; j < trigger_n; j++)
                    if (trigger_ids[j] == cid) { in_event_cards = 1; break; }
                if (!in_event_cards) continue;
                for (int j = 0; j < g->n_batch_movements; j++) {
                    const RbBatchMovement *movement = &g->batch_movements[j];
                    if (movement->moved_card_id != cid ||
                        (src && *src && !rb_zone_matches_source(movement->source_zone, src)) ||
                        movement->cause_player_id != target_pl ||
                        !rb_zone_equivalent(movement->dest_zone, destination)) continue;
                    ids[n++] = cid;
                    break;
                }
            }
        } else {
            for (int i = 0; i < trigger_n && n < max; i++) ids[n++] = trigger_ids[i];
        }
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
            if (getenv("RB_MOVE_DEBUG"))
                fprintf(stderr, "[RESTRICT_SELF] act=%d moved=%d kept=%d\n", act, n, w);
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
            int is_new_movement = !(src && (!strcmp(src, "preceding_moved") ||
                                            !strcmp(src, "previous_moved_cards")));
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
            int is_new_movement = !(src && (!strcmp(src, "preceding_moved") ||
                                            !strcmp(src, "previous_moved_cards")));
            int dest_match = moved_dest_zone_match(g, cid, rb_zone_id_from_str(dst),
                                                   is_new_movement);
            if (getenv("RB_MOVE_DEBUG"))
                fprintf(stderr, "[MOVED_FILT] cid=%d dst=%s new=%d dest_match=%d "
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
    if (!strcmp(location, "stage")) return zone_blade_total(g, pl);
    if (!strcmp(location, "hand")) return P->hand.n;
    if (!strcmp(location, "deck") || !strcmp(location, "main_deck")) return P->deck.n;
    if (!strcmp(location, "discard") || !strcmp(location, "waitroom")) return P->discard.n;
    if (!strcmp(location, "energy") || !strcmp(location, "energy_zone")) return P->energy.n;
    if (!strcmp(location, "live") || !strcmp(location, "live_card_zone")) return P->live.n;
    if (!strcmp(location, "success") || !strcmp(location, "success_live_card_zone")) return P->success.n;
    if (!strcmp(location, "revealed") || !strcmp(location, "revealed_cards")) return g->n_revealed;
    return 0;
}

/* card.rs:3739-3742 — `normalize_name(card.name).contains(normalize_name(e))`
   OR `card.card_no.contains(e)`. `e` is compared against the card_no string
   UN-normalized, exactly as Rust does it (only the name arm normalizes). */
static int card_excluded_by_character(const Card *cc, const char *name) {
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
static int count_group_cards_in_cards(const int16_t *cards, int n, const char *group_name,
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

/* ── count_for_player_target: count by comparison type ── */
static int count_for_player_target(const RbCondCtx *ctx, int pl, const char *location, const char *comparison_type, const Condition *c) {
    const GameState *g = ctx->g;
    const RbPlayer *P = &g->p[pl];
    if (comparison_type && !strcmp(comparison_type, "score")) {
        int total = 0;
        if (!location || !strcmp(location, "live_card_zone") || !strcmp(location, "live")) {
            for (int i = 0; i < P->live.n; i++) {
                Card cc; int s = 0;
                if (rb_decode_card_by_index((uint32_t)P->live.cards[i], &cc)) {
                    s = cc.score + rb_mods_get_score((RbMods*)&g->mods, P->live.cards[i]);
                    rb_free_card(&cc);
                }
                total += s < 0 ? 0 : s;
            }
        }
        if (!location || !strcmp(location, "success_live_card_zone") || !strcmp(location, "success")) {
            for (int i = 0; i < P->success.n; i++) {
                Card cc; int s = 0;
                if (rb_decode_card_by_index((uint32_t)P->success.cards[i], &cc)) {
                    s = cc.score + rb_mods_get_score((RbMods*)&g->mods, P->success.cards[i]);
                    rb_free_card(&cc);
                }
                total += s < 0 ? 0 : s;
            }
        }
        int bonus = pl == 0
                  ? g->mods.p1_constant_total_score_bonus
                  : g->mods.p2_constant_total_score_bonus;
        if (bonus > 0) total += bonus;
        return total;
    }
    if (comparison_type && !strcmp(comparison_type, "cost")) {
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
    if (comparison_type && !strcmp(comparison_type, "energy")) return P->energy.n;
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
static int get_count_for_target(const RbCondCtx *ctx, const Condition *c, const char *target) {
    const GameState *g = ctx->g;
    int actor = ctx->actor;
    /* card.rs:4415 / :4418 — resolve_condition_player(target): the ARGUMENT
     * decides the seat. "opponent" is the other one; anything else (including
     * "both" and NULL) is the self seat, which `actor` already is. */
    int pl = (target && !strcmp(target, "opponent")) ? (actor ^ 1) : actor;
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
   tests/test_parity_recover_live.c pins. BLOCKED-ON the moved-cards reader. */
/* heart_count_at_or_all (card.rs:3942-3972): a NAMED position counts only that
   slot and an EMPTY slot counts 0, rather than falling through to the whole
   stage. `idx < 0` means "no position, or a name that is not a slot", which is
   the 「ステージの」 case and counts every member. */
static int cond_heart_count_at_or_all(const struct GameState *g, int pl, int col, int idx) {
    const RbPlayer *P = &g->p[pl];
    if (idx >= 0 && idx < RB_STAGE_SIZE) {
        int cid = P->stage[idx];
        if (cid == RB_EMPTY_SLOT) return 0;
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
        Card cc;
        if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
        total += card_base_count_of_colour(&cc, col);
        rb_free_card(&cc);
    }
    return total;
}
static int get_count_for_condition(const RbCondCtx *ctx, const Condition *c) {
    const GameState *g = ctx->g;
    int actor = ctx->actor;
    const char *loc = rb_cond_str(c, RB_CF_LOCATION);
    const char *target = rb_cond_str(c, RB_CF_TARGET);
    if (!target) target = "self";
    const char *ct = rb_cond_str(c, RB_CF_COMPARISON_TYPE);
    const char *rt = rb_cond_str(c, RB_CF_RESOURCE_TYPE);
    if (ct && !strcmp(ct, "score")) {
        /* card.rs:3979-3988 -> card_count.rs:1352-1389
           count_for_preceding_moved_score: 「それがスコアN以上の『X』のライブカード
           の場合」 counts what the PRECEDING step moved/selected, and the count is
           the MINIMUM score over the matching cards (0 when none matched, so the
           comparison fails rather than passing empty). This was left unported,
           so PL!S-bp3-008-R's second half never activated energy
           (parity_recover_live b: energy stayed at 2). The pool precedence is
           resolve_moved_cards_source's own (movement.rs:138-184). */
        const char *msrc = rb_cond_str(c, RB_CF_SOURCE);
        if (msrc && (!strcmp(msrc, "preceding_moved") || !strcmp(msrc, "previous_moved_cards"))) {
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
            if (getenv("RB_MOVE_DEBUG"))
                fprintf(stderr, "[SCORE_PRE_MOVED] pool_n=%d min=%d\n", n_moved_pool, matched_min);
            return matched_min < 0 ? 0 : matched_min;
        }
        return get_count_for_target(ctx, c, target);
    }
    if (ct && !strcmp(ct, "cost")) {
        /* card_count.rs:1697-1703 -> count_for_preceding_moved_cost (:1401-1428):
           a cost comparison with source=preceding_moved / previous_moved_cards
           reads the MIN effective cost among the matching moved cards (0 when
           none matched), NOT a zone sum or max. Mari bp7's 「それがコスト10以上の
           メンバーカードの場合」 uses this to grant heart02+heart05. */
        const char *msrc = rb_cond_str(c, RB_CF_SOURCE);
        if (msrc && (!strcmp(msrc, "preceding_moved") ||
                     !strcmp(msrc, "previous_moved_cards"))) {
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
        if (!loc || !strcmp(loc, "revealed_cards")) {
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
            if (nk == 0 && loc && !strcmp(loc, "revealed_cards")) {
                for (int i = 0; i < g->n_resolution_moved && nk < RB_MAX_ZONE; i++) {
                    int cid = g->resolution_moved[i];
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
        if (ctgt && !strcmp(ctgt, "self")) {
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
        if (target && !strcmp(target, "opponent")) pl = actor ^ 1;
        {
            const RbPlayer *P = &g->p[pl];
            int keep[RB_MAX_ZONE]; int nk = 0;
            if (!loc || !strcmp(loc, "stage")) {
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
        if (target && !strcmp(target, "opponent")) pl = actor ^ 1;
        return g->p[pl].hand.n;
    }
    if (rt && strncmp(rt, "heart", 5) == 0) {
        int pl = target_player_idx(actor, c);
        if (target && !strcmp(target, "opponent")) pl = actor ^ 1;
        char clean[16]; int k = 0;
        for (const char *s = rt; *s && k < 15; s++) if (*s != '_') clean[k++] = *s;
        clean[k] = 0;
        int col = rb_parse_heart_color(clean);
        int idx = stage_index_of_position(rb_cond_str(c, RB_CF_POSITION));
        return cond_heart_count_at_or_all(g, pl, col, idx);
    }
    if (rt && !strcmp(rt, "surplus_heart")) return count_surplus_heart(ctx, c, target);
    if (rt && !strcmp(rt, "energy")) {
        int pl = target_player_idx(actor, c);
        if (target && !strcmp(target, "opponent")) pl = actor ^ 1;
        return g->p[pl].energy.n;
    }
    if (loc) {
        int pl = target_player_idx(actor, c);
        if (target && !strcmp(target, "opponent")) pl = actor ^ 1;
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
            if (g->n_resolution_moved > 0) {
                for (int i = 0; i < g->n_resolution_moved && i < RB_MAX_ZONE; i++)
                    ids[n++] = g->resolution_moved[i];
            } else {
                n = zone_ids(g, pl, loc, ids, RB_MAX_ZONE);
            }
            int matching = 0;
            for (int i = 0; i < n; i++)
                if (rb_card_matches_characters(ids[i], names, n_names)) matching++;
            if (getenv("RB_MOVE_DEBUG"))
                fprintf(stderr, "[CHAR_COUNT] loc='%s' nmoved=%d n=%d matching=%d names0='%s'\n",
                        loc, g->n_resolution_moved, n, matching, n_names ? names[0] : "-");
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
static int get_group_card_count(const RbCondCtx *ctx, const Condition *c) {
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
    if (src && (!strcmp(src, "preceding_moved") || !strcmp(src, "previous_moved_cards"))) {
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
    if (target && !strcmp(target, "opponent")) pl = actor ^ 1;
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
            for (int si = 0; si < g->n_snapshots; si++) {
                if (g->snapshots[si].player != pl) continue;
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
        if (getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[SURPLUS] pl=%d snapshot=%d (ready)\n", pl, snap);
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
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[SURPLUS] pl=%d member=%d need=%d diff=%d\n",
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
    const char *op = rb_cond_str(c, RB_CF_OPERATOR);
    if (!op) op = ">=";
    if (!strcmp(op, ">=")) return total >= needed;
    if (!strcmp(op, ">"))  return total > needed;
    if (!strcmp(op, "<=")) return total <= needed;
    if (!strcmp(op, "<"))  return total < needed;
    if (!strcmp(op, "==")) return total == needed;
    return total >= needed;
}





/* ── Flat ISA native condition evaluator (docs/FLAT_VM_ISA.md §8) ─────────
 *
 * Restricted RB_COND_LOCATION (variant 1) slice admitted by
 * cards/compile_flat_isa.py::cond1_ok. Calls the SAME numeric count helpers as
 * eval_location — zone_count_filtered_ex, count_in_zone, eval_operator —
 * with NO Condition struct reconstructed and NO rb_eval_condition_for_host.
 * `target_ord` uses RB_ISA_T_* from rb_flat_isa.h. */
#include "rb_flat_isa.h"
int rb_flat_native_cond1(const struct GameState *g, int actor, int host_cid,
                         const char *loc, int target_ord, const char *ctype,
                         const char *group, int has_count, int count,
                         const char *op, int negation, int has_cost_limit,
                         int cost_limit, const char *cost_op,
                         const char *state, int exclude_self, int all_members) {
    if (!g || !loc) return 0;
    int pl = (target_ord == RB_ISA_T_OPPONENT) ? (actor ^ 1) : actor;
    if (all_members) {
        /* Mirrors eval_all_members (condition.c:3281-3321): every card in
           `loc` must match `group`. Vacuously true on empty pool unless
           `has_count && !op` enforces exact cardinality. */
        int ids[RB_MAX_ZONE];
        int n = zone_ids(g, pl, loc, ids, RB_MAX_ZONE);
        if (!strcmp(loc, "revealed_cards") && ctype && *ctype) {
            int w = 0;
            for (int i = 0; i < n; i++)
                if (card_matches_card_type_filter(ids[i], ctype)) ids[w++] = ids[i];
            n = w;
        }
        int r = 1;
        if (has_count && !op && n != count) {
            r = 0;
        } else if (group && *group) {
            for (int i = 0; i < n; i++) {
                if (!rb_card_matches_group_str(ids[i], group)) { r = 0; break; }
            }
        }
        return negation ? !r : r;
    }
    int exclude_cid = -1;
    if (exclude_self) {
        if (g->activating_card >= 0) exclude_cid = g->activating_card;
        else if (host_cid >= 0) exclude_cid = host_cid;
    }
    int actual = 0;
    if (target_ord == RB_ISA_T_BOTH || target_ord == RB_ISA_T_EITHER) {
        /* eval_location:1425-1444 — both CONCATENATES both seats and counts
           once; either takes the max of the two seats. */
        int a0 = zone_count_filtered_ex(g, 0, loc, ctype, group, exclude_cid,
                                        has_cost_limit, cost_limit, cost_op, state, NULL);
        int a1 = zone_count_filtered_ex(g, 1, loc, ctype, group, exclude_cid,
                                        has_cost_limit, cost_limit, cost_op, state, NULL);
        actual = (target_ord == RB_ISA_T_EITHER) ? ((a0 > a1) ? a0 : a1) : (a0 + a1);
    } else if (ctype || group || exclude_cid >= 0 || has_cost_limit || state) {
        actual = zone_count_filtered_ex(g, pl, loc, ctype, group, exclude_cid,
                                        has_cost_limit, cost_limit, cost_op, state, NULL);
    } else {
        actual = count_in_zone(g, pl, loc);
    }
    /* eval_location:1561-1562 — absent operator defaults to ">=" (or "=="
       when threshold is 0). */
    const char *eff_op = op ? op : (count == 0 ? "==" : ">=");
    int r = eval_operator(actual, eff_op, count);
    /* eval_condition_inner_host exemption 4: plain location (no count field)
       + location="revealed_cards" + nothing revealed skips the negation fold. */
    int skip_negation = (!has_count && !strcmp(loc, "revealed_cards") && g->n_revealed == 0);
    return skip_negation ? r : (negation ? !r : r);
}
