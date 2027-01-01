#include "rabuka_internal.h"
#include "../condition_internal.h"
#include <string.h>
#include <stdlib.h>
#include <stdio.h>

/* ── R8/R9 typed wire vocabularies ──
   Closed-vocabulary spellings are decoded once through sorted tables and a
   binary lookup instead of linear strcmp chains. Every vocabulary has
   NONE = 0 so a NULL, empty or unknown spelling fails closed exactly where
   the old chains fell through. Card-data text (ability triggers, condition
   text) and debug labels stay string comparisons. */
typedef struct { const char *wire; int kind; } RbCondWirePair;

static int s_cond_wire_lookup(const char *s, const RbCondWirePair *t, int n) {
    if (!s) return 0;
    int lo = 0, hi = n - 1;
    while (lo <= hi) {
        int mid = lo + (hi - lo) / 2;
        int cmp = strcmp(s, t[mid].wire);
        if (cmp == 0) return t[mid].kind;
        if (cmp < 0) hi = mid - 1; else lo = mid + 1;
    }
    return 0;
}
#define RB_COND_LOOKUP(s, table) \
    s_cond_wire_lookup((s), (table), (int)(sizeof(table) / sizeof((table)[0])))

/* Phase gate, temporal scope and nested movement spellings. */
enum {
    RB_CTW_NONE = 0,
    RB_CTW_PHASE_MAIN,
    RB_CTW_PHASE_ACTIVE,
    RB_CTW_PHASE_IN_LIVE,
    RB_CTW_TEMP_LIVE_END,
    RB_CTW_TEMP_DURING_LIVE,
    RB_CTW_TEMP_BEFORE_LIVE,
    RB_CTW_TEMP_FIRST_TURN,
    RB_CTW_TEMP_THIS_TURN,
    RB_CTW_MOVE_NOT_MOVED,
    RB_CTW_MOVE_HAS_MOVED
};
static const RbCondWirePair s_temporal_wire_table[] = {
    { "active",           RB_CTW_PHASE_ACTIVE },
    { "before_live",      RB_CTW_TEMP_BEFORE_LIVE },
    { "during_live",      RB_CTW_TEMP_DURING_LIVE },
    { "first_turn",       RB_CTW_TEMP_FIRST_TURN },
    { "hasMoved",         RB_CTW_MOVE_HAS_MOVED },
    { "has_moved",        RB_CTW_MOVE_HAS_MOVED },
    { "live",             RB_CTW_PHASE_IN_LIVE },
    { "live_card_set",    RB_CTW_PHASE_IN_LIVE },
    { "live_end",         RB_CTW_TEMP_LIVE_END },
    { "live_performance", RB_CTW_PHASE_IN_LIVE },
    { "live_phase",       RB_CTW_PHASE_IN_LIVE },
    { "live_victory",     RB_CTW_PHASE_IN_LIVE },
    { "main",             RB_CTW_PHASE_MAIN },
    { "main_phase",       RB_CTW_PHASE_MAIN },
    { "notMoved",         RB_CTW_MOVE_NOT_MOVED },
    { "not_moved",        RB_CTW_MOVE_NOT_MOVED },
    { "this_live",        RB_CTW_TEMP_DURING_LIVE },
    { "this_turn",        RB_CTW_TEMP_THIS_TURN },
};

/* Aggregate heart-count mode. */
enum { RB_CAGG_NONE = 0, RB_CAGG_TOTAL };
static const RbCondWirePair s_aggregate_wire_table[] = {
    { "total", RB_CAGG_TOTAL },
};

/* Member / energy orientation and state spellings. */
enum { RB_CST_NONE = 0, RB_CST_WAIT_JA, RB_CST_ACTIVE, RB_CST_WAIT };
static const RbCondWirePair s_state_kind_table[] = {
    { "WAIT_JA", RB_CST_WAIT_JA },
    { "active",  RB_CST_ACTIVE },
    { "wait",    RB_CST_WAIT },
};

/* Boolean-ish wire spellings and resource_type. */
enum { RB_CBOOL_NONE = 0, RB_CBOOL_ONE, RB_CBOOL_TRUE };
static const RbCondWirePair s_bool_wire_table[] = {
    { "1",    RB_CBOOL_ONE },
    { "true", RB_CBOOL_TRUE },
};
enum { RB_CRES_NONE = 0, RB_CRES_ENERGY };
static const RbCondWirePair s_resource_wire_table[] = {
    { "energy", RB_CRES_ENERGY },
};

/* ability_filter and any_of probe vocabularies. */
enum {
    RB_AF_NONE = 0,
    RB_AF_HAS_ABILITY,
    RB_AF_NO_ABILITY,
    RB_AF_NO_ABILITY_TYPE
};
static const RbCondWirePair s_ability_filter_wire_table[] = {
    { "has_ability",     RB_AF_HAS_ABILITY },
    { "no_ability",      RB_AF_NO_ABILITY },
    { "no_ability_type", RB_AF_NO_ABILITY_TYPE },
};
enum {
    RB_AO_NONE = 0,
    RB_AO_HAS_BLADE_HEART,
    RB_AO_HAS_ENERGY,
    RB_AO_HAS_HAND,
    RB_AO_HAS_LIVE_CARD,
    RB_AO_HAS_MEMBER,
    RB_AO_IS_ACTIVE_PHASE,
    RB_AO_IS_MAIN_PHASE
};
static const RbCondWirePair s_any_of_wire_table[] = {
    { "has_blade_heart",  RB_AO_HAS_BLADE_HEART },
    { "has_energy",       RB_AO_HAS_ENERGY },
    { "has_hand",         RB_AO_HAS_HAND },
    { "has_live_card",    RB_AO_HAS_LIVE_CARD },
    { "has_member",       RB_AO_HAS_MEMBER },
    { "is_active_phase",  RB_AO_IS_ACTIVE_PHASE },
    { "is_main_phase",    RB_AO_IS_MAIN_PHASE },
};

/* Condition field-key vocabulary used by choice/complex dispatch. */
enum {
    RB_CFK_NONE = 0,
    RB_CFK_ANY,
    RB_CFK_ANY_OF,
    RB_CFK_CONDITION,
    RB_CFK_OR
};
static const RbCondWirePair s_cond_field_key_table[] = {
    { "any",       RB_CFK_ANY },
    { "any_of",    RB_CFK_ANY_OF },
    { "condition", RB_CFK_CONDITION },
    { "or",        RB_CFK_OR },
};

/* R7b: engine/src/ability/condition/state.rs + compound.rs family — moved
 * verbatim out of condition.c. */
int eval_temporal(const RbCondCtx *ctx, const Condition *c) {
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
    int phase_kind = RB_COND_LOOKUP(rb_cond_str(c, RB_CF_PHASE), s_temporal_wire_table);
    if (phase_kind == RB_CTW_PHASE_MAIN) return g->phase==RB_PHASE_MAIN;
    if (phase_kind == RB_CTW_PHASE_ACTIVE) return g->phase==RB_PHASE_ACTIVE;
    if (phase_kind == RB_CTW_PHASE_IN_LIVE) return phase_in_live(g);
    /* temporal scope strings */
    int temp_kind = RB_COND_LOOKUP(rb_cond_str(c, RB_CF_TEMPORAL), s_temporal_wire_table);
    if (temp_kind == RB_CTW_TEMP_LIVE_END) return g->phase==RB_PHASE_VICTORY;
    if (temp_kind == RB_CTW_TEMP_DURING_LIVE) {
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
            for (uint32_t i = 0; i < locs->arr_n; i++) {
                if (locs->arr[i].tag != RB_TAG_STR || !locs->arr[i].s) continue;
                int lk = rb_cond_zone_from_str(locs->arr[i].s);
                if (lk == RB_CORE_ZONE_LIVE_CARD_ZONE || lk == RB_CORE_ZONE_SUCCESS_LIVE_ZONE)
                    touches_live = 1;
            }
        } else if (loc1) {
            int lk = rb_cond_zone_from_str(loc1);
            if (lk == RB_CORE_ZONE_LIVE_CARD_ZONE || lk == RB_CORE_ZONE_SUCCESS_LIVE_ZONE)
                touches_live = 1;
        } else if (rb_cond_val(c, RB_CF_HEART_COLORS)) {
            touches_live = 1;   /* default zone is live_card_zone */
        }
        if (touches_live) {
            const char *agg = rb_cond_str(c, RB_CF_AGGREGATE);
            if (RB_COND_LOOKUP(agg, s_aggregate_wire_table) == RB_CAGG_TOTAL &&
                rb_cond_val(c, RB_CF_HEART_COLORS)) {
                int res = check_aggregate_total_at(ctx, c,
                                                  loc1 ? loc1 : "live_card_zone");
                return res < 0 ? 0 : res;   /* state.rs:239 unwrap_or(false) */
            }
        }
        return 1;
    }
    if (temp_kind == RB_CTW_TEMP_BEFORE_LIVE)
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
    if (temp_kind == RB_CTW_TEMP_FIRST_TURN) return g->turn==1;
    if (temp_kind == RB_CTW_TEMP_THIS_TURN) {
            /* Mirror state.rs::evaluate_temporal_condition "this_turn" branch. */
            int count = -1; int has_count = rb_cond_int(c, RB_CF_COUNT, &count);
            const char *loc = rb_cond_str(c, RB_CF_LOCATION);
            const char *ctype = rb_cond_str(c, RB_CF_CARD_TYPE);
            int tgt_kind = rb_target_player_from_str(rb_cond_str(c, RB_CF_TARGET));
            int who = (tgt_kind == RB_TARGET_OPPONENT) ? (actor^1) : actor;
            int lk = rb_cond_zone_from_str(loc);
            if (lk == RB_CORE_ZONE_DECK)
                return g->p[who].deck_refreshed_this_turn;
            if (has_count && (!loc || lk == RB_CORE_ZONE_STAGE) &&
                (!ctype || rb_effect_card_type_is(ctype, RB_ECT_MEMBER_CARD))) {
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
                if (rb_ability_debug_enabled())
                    fprintf(stderr, "[COND_TEMPORAL_DEBUT] who=%d debut_count=%d count=%d\n",
                            who, g->debut_count_this_turn[who], count);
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
                int mv_kind = RB_COND_LOOKUP(rb_cond_str(nested, RB_CF_MOVEMENT),
                                             s_temporal_wire_table);
                if (mv_kind == RB_CTW_MOVE_NOT_MOVED) {
                    /* Rust: Some(cid) => !has_card_moved_this_turn(cid); None => true. */
                    if (host_cid < 0) return 1;
                    return !card_moved_this_turn(g, host_cid);
                }
                if (mv_kind == RB_CTW_MOVE_HAS_MOVED) {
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
                    rb_cond_bool(c, RB_CF_SELF_TARGET, &os_v);
                    int has_ne = rb_cond_bool(nested, RB_CF_EXCLUDE_SELF, &ne_v);
                    rb_cond_bool(c, RB_CF_EXCLUDE_SELF, &oe_v);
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
    return 1;
}

/* ── state (variant 7) ──
   Mirror engine/src/ability/condition/state.rs:evaluate_state_condition +
   evaluate_energy_state_condition. Covers the `state_condition`,
   `energy_state_condition` and `state_change_condition` aliases (all share
   the State variant discriminant). resource_type=="energy" or the
   `energy_state` field gate on active/wait energy counts; otherwise the
   member orientation (stage_wait flag + orientation modifier) is matched. */
int state_idx(const char *s){
    if(!s) return 0;
    if(rb_effect_state_is(s, RB_ES_WAIT) || RB_COND_LOOKUP(s, s_state_kind_table)==RB_CST_WAIT_JA) return 1;
    return 0; /* active / none */
}
/* state_change_condition: a member transitioned from_state -> to_state this turn.
   Mirrors state.rs:evaluate_state_change_condition (primary recently_state_changed
   path; turn-scoped fallbacks approximated by the per-turn tracking set in
   rb_effect_change_state). */
/* Rule 5.2: activating or waiting a card is the specific action behind a
   from_state -> to_state transition; 4.3.2 defines the two states. */
int eval_state_change(const RbCondCtx *ctx, const Condition *c, const char *from, const char *to) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    int fi = state_idx(from), ti = state_idx(to);
    int pl = target_player_idx(actor, c);
    const RbPlayer *P = &g->p[pl];
    if (fi==1 && ti==0) {
        int cnt=1; rb_cond_int(c, RB_CF_COUNT, &cnt);
        const char *op=rb_cond_str(c, RB_CF_OPERATOR);
        int cmp = rb_compare_op_from_str(op);
        if (cmp >= 0) {
            int r = rb_compare_op(cmp, g->last_wait_to_active_count, cnt);
            if (r >= 0) return r;
        }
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
    int state_tgt_kind = rb_target_player_from_str(rb_cond_str(c, RB_CF_TARGET));
    int either_side = (state_tgt_kind == RB_TARGET_EITHER ||
                       state_tgt_kind == RB_TARGET_BOTH);
    char primary_cf = (fi == 1) ? 'w' : 'a';
    char primary_ct = (ti == 1) ? 'w' : 'a';
    /* state.rs:691-807 -- primary scan is the recently_state_changed WINDOW,
       not a turn-scoped bitset. Walk it so fixtures and engine transitions
       use the same window, and for target either/both accept a card on EITHER
       player's stage (Rust's stage_set union; the old single-P loop missed
       opponent members and broke PL!-PR-023-PR). */
    for (int wi = 0; wi < g->recently_state_changed.n; wi++) {
        const RbStateChangeRecord *rec = &g->recently_state_changed.v[wi];
        int cid = rec->card_id;
        if (rec->from_state != primary_cf || rec->to_state != primary_ct) continue;
        int on_stage = 0;
        for (int q = 0; q < RB_STAGE_SIZE && !on_stage; q++)
            if (P->stage[q] == cid) on_stage = 1;
        if (!on_stage && either_side) {
            const RbPlayer *other = &g->p[pl ^ 1];
            for (int q = 0; q < RB_STAGE_SIZE && !on_stage; q++)
                if (other->stage[q] == cid) on_stage = 1;
        }
        if (!on_stage) continue;
        /* The stage holds members only, so a condition that names another
           card_type can never be satisfied here. Rust's turn-scoped fallback
           applies exactly this kind filter (state.rs:836-846) and the Q203
           ruling depends on it: activating ONLY a member must not count as
           "energy activated" (int_extra B_t11). */
        const char *want_kind = rb_cond_str(c, RB_CF_CARD_TYPE);
        if (want_kind && *want_kind) {
            int kind_ok;
            if (rb_effect_card_type_is(want_kind, RB_ECT_ENERGY_CARD)) kind_ok = rb_card_is_energy(cid);
            else if (rb_effect_card_type_is(want_kind, RB_ECT_MEMBER_CARD))
                kind_ok = !rb_card_is_live(cid) && !rb_card_is_energy(cid);
            else if (rb_effect_card_type_is(want_kind, RB_ECT_LIVE_CARD)) kind_ok = rb_card_is_live(cid);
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
        const CondValue *gnv = cond_group_names(c);
        if (gnv && !cond_group_names_match(cid, gnv)) continue;
        /* state.rs:718-787 -- the cause player AND cause card are recorded on
       each window entry, so attribution is read directly here. A standalone
       activating_card may belong to no zone (fixtures use synthetic ids), so
       deriving the cause player from rb_owner_of_card(cause_card) is wrong. */
    if (p_self_only || p_has_cause_group) {
            int self_pl = g->activating_card >= 0
                              ? rb_owner_of_card(g, g->activating_card) : actor;
            if (self_pl < 0) self_pl = actor;
            int cause_pl = rec->cause_player;
            int cause_card = rec->cause_card;
            if (p_self_only && (cause_pl < 0 || cause_pl != self_pl)) {
                if (rb_debug_enabled("RB_MOVE_DEBUG"))
                    fprintf(stderr, "[STATE_CHANGE_COND] window=%d rejected: self_effect_only cause_pl=%d self_pl=%d\n",
                            wi, cause_pl, self_pl);
                continue;
            }
            if (p_has_cause_group) {
                int src_ok = 0;
                for (uint32_t k = 0; k < p_cause_gnv->arr_n && !src_ok; k++)
                    if (p_cause_gnv->arr[k].tag == RB_TAG_STR && p_cause_gnv->arr[k].s &&
                        cause_card >= 0 &&
                        rb_card_matches_group_str(cause_card, p_cause_gnv->arr[k].s))
                        src_ok = 1;
                if (!src_ok) {
                    if (rb_debug_enabled("RB_MOVE_DEBUG"))
                        fprintf(stderr, "[STATE_CHANGE_COND] window=%d rejected: cause_group_names cause_card=%d\n",
                                wi, cause_card);
                    continue;
                }
            }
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
        if (RB_COND_LOOKUP(temporal, s_temporal_wire_table) == RB_CTW_TEMP_THIS_TURN ||
            cause_scoped) {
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
                if (rb_debug_enabled("RB_MOVE_DEBUG"))
                    fprintf(stderr, "[STATE_CHANGE_COND] row=%d src=%d cid=%d %c->%c want='%s' self_only=%d\n",
                            i, src, cid, g->turn_state_changes[i][2], g->turn_state_changes[i][3],
                            want_kind ? want_kind : "-", self_only);
                if (g->turn_state_changes[i][2] != cf ||
                    g->turn_state_changes[i][3] != ct) continue;
                int owned = 0;
                for (int q = 0; q < RB_STAGE_SIZE; q++) if (P->stage[q] == cid) owned = 1;
                for (int q = 0; q < P->energy.n; q++) if (P->energy.v[q] == cid) owned = 1;
                for (int q = 0; q < P->hand.n; q++) if (P->hand.v[q] == cid) owned = 1;
                if (!owned) {
                    if (rb_debug_enabled("RB_MOVE_DEBUG"))
                        fprintf(stderr, "[STATE_CHANGE_COND] row=%d cid=%d rejected: not in P%d stage/energy/hand\n",
                                i, cid, pl);
                    continue;
                }
                if (want_kind && *want_kind) {
                    int kind_ok;
                    if (rb_effect_card_type_is(want_kind, RB_ECT_ENERGY_CARD)) kind_ok = rb_card_is_energy(cid);
                    else if (rb_effect_card_type_is(want_kind, RB_ECT_MEMBER_CARD))
                        kind_ok = !rb_card_is_live(cid) && !rb_card_is_energy(cid);
                    else if (rb_effect_card_type_is(want_kind, RB_ECT_LIVE_CARD)) kind_ok = rb_card_is_live(cid);
                    else kind_ok = 1;
                    if (!kind_ok) {
                        if (rb_debug_enabled("RB_MOVE_DEBUG"))
                            fprintf(stderr, "[STATE_CHANGE_COND] row=%d cid=%d rejected: kind '%s'\n",
                                    i, cid, want_kind);
                        continue;
                    }
                }
                /* state.rs:746-754 -- the cause must be the watcher's own card.
                   An unknown owner ("") does NOT satisfy the requirement. */
                if (cause_scoped) {
                    if (self_only && (src < 0 || rb_owner_of_card(g, src) != self_pl)) {
                        if (rb_debug_enabled("RB_MOVE_DEBUG"))
                            fprintf(stderr, "[STATE_CHANGE_COND] row=%d src=%d rejected: self_only src_owner=%d self_pl=%d\n",
                                    i, src, src < 0 ? -1 : rb_owner_of_card(g, src), self_pl);
                        continue;
                    }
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
                if (rb_debug_enabled("RB_MOVE_DEBUG"))
                    fprintf(stderr, "[STATE_CHANGE_COND] MATCH src=%d cid=%d %c->%c kind=%s\n",
                            src, cid, cf, ct, want_kind ? want_kind : "-");
                return 1;
            }
            if (rb_debug_enabled("RB_MOVE_DEBUG"))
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
int orientation_matches_state(const struct GameState *g, int pl, int slot, const char *state) {
    if (!state) return 0;
    const char *om = rb_mods_get_orientation((RbMods*)&g->mods, g->p[pl].stage[slot]);
    int state_kind = RB_COND_LOOKUP(state, s_state_kind_table);
    if (om && *om) return RB_COND_LOOKUP(om, s_state_kind_table) == state_kind;
    return state_kind == (g->p[pl].stage_wait[slot] ? RB_CST_WAIT : RB_CST_ACTIVE);
}
int eval_state(const RbCondCtx *ctx, const Condition *c) {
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
    if (rb_effect_state_is(es, RB_ES_ACTIVE)) return P->energy_active > 0;
    if (RB_COND_LOOKUP(res, s_resource_wire_table) == RB_CRES_ENERGY) {
        if (!st) st = "active";
        int is_all = 0; rb_cond_bool(c, RB_CF_ALL, &is_all);
        if (rb_effect_state_is(st, RB_ES_ACTIVE)) {
            if (is_all) return P->energy.n > 0 && P->energy_active == P->energy.n;
            return P->energy_active > 0;
        }
        if (rb_effect_state_is(st, RB_ES_WAIT)) {
            if (is_all) return P->energy_active == 0;
            return P->energy_active < P->energy.n;
        }
        return 1;
    }

    /* member active/wait state  Efaithful port of
       state.rs:evaluate_state_condition's non-energy branch. */
    if (st && (rb_effect_state_is(st, RB_ES_ACTIVE) || rb_effect_state_is(st, RB_ES_WAIT))) {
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
        if (cs) check_self = (RB_COND_LOOKUP(cs, s_bool_wire_table) != RB_CBOOL_NONE);
        rb_cond_bool(c, RB_CF_CHECK_SELF, &check_self);
        int is_self = self_target || check_self || (is_self_text && !cs);
        const char *ctype = rb_cond_str(c, RB_CF_CARD_TYPE);
        const CondValue *gns = cond_group_names(c);
        const CondValue *chars = rb_cond_val(c, RB_CF_CHARACTERS);
        int has_filter;
        if (is_self) has_filter = 0;
        else has_filter = (gns != NULL) || (ctype != NULL) ||
                          (chars && chars->tag == RB_TAG_ARRAY && chars->arr_n > 0);
        if (has_filter) {
            for (int i = 0; i < RB_STAGE_SIZE; i++) {
                int cid = P->stage[i];
                if (cid == RB_EMPTY_SLOT) continue;
                if (!orientation_matches_state(g, pl, i, st)) continue;
                if (ctype && !card_matches_card_type_filter(cid, ctype)) continue;
                if (gns && !cond_group_names_match(cid, gns)) continue;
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
int effective_blade(const struct GameState *g, int cid) {
    /* card_count.rs:424-471 evaluate_card_blade_condition — A2 unified
       effective_blade (set override replaces printed, additive stacks). */
    (void)g;
    return rb_effective_blade(cid, rb_modmap_val(&g->mods.blade, cid));
}
/* Collect effective cost (base + cost modifier, saturating u8) of each
   occupied stage member for `pl`. Returns the occupied count (0..STAGE_SIZE).
   Mirror engine/src/ability/condition/card.rs get_stage_costs closure. */
int collect_stage_costs(const struct GameState *g, int pl, int out[RB_STAGE_SIZE]) {
    const RbPlayer *P = &g->p[pl];
    int n = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++) {
        int cid = P->stage[i];
        if (cid == RB_EMPTY_SLOT) continue;
        Card cc; if (!rb_decode_card_by_index((uint32_t)cid, &cc)) continue;
        int base = (int)cc.cost;
        rb_free_card(&cc);
        int eff = rb_mods_effective_cost(g, cid, base);
        out[n++] = eff;
    }
    return n;
}

/* Map a stage position string to its stage index (mirror util::card_at_position). */
/* Rule 4.5.2.1: the three member areas are left side, center, right side, in
   that physical order (4.5.2.2). */
int stage_index_of_position(const char *pos) {
    return rb_stage_side_from_str(pos);
}

/* Rule 8.3.16.1.2: once a live's need hearts are met, the matching hearts are
   spent from the owned hearts; "no excess" records nothing was left over. */
int eval_no_excess(const RbCondCtx *ctx, const Condition *c){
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

/* condition/mod.rs:389-477 — evaluate_no_heart_color_from_choice, the flag
   arm of the Location variant. 優木せつ菜 bp8-019 (PL!N-bp8-019-N ab#0):
   「好きなハートの色を1つ指定する。…それらのメンバーが持つハートの中にその
   色のハートがない場合、…そのハートを1つ得る」. The chosen colour lives on
   the answered queue entry's conditional_choice (the specify_heart_color
   step's answer, choice_resume.c), NOT on the condition. Verdict:
   matching group members >= count AND none of them holds the colour.

   The scan reads ORIGINAL hearts (set-layer / copy / multiplier) plus the
   additive layer — stats_pipeline.rs member_original_hearts +
   apply_additive_heart_mods — with ONE suppression: the activating card's
   own heart_override (the specify bookkeeping Rust clones out of the map
   before scanning, mod.rs:410-420), because the specifying member is one of
   the inspected members and its override is not a heart it HAS. */
int eval_no_heart_color_from_choice(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *gstate = ctx->g;
    struct GameState *g = (struct GameState *)gstate;
    const char *chosen_str = rb_rules_get_conditional_choice(g);
    if (!chosen_str || !chosen_str[0]) {
        RB_DEBUG_LOG("[HEART_ABSENCE] no conditional_choice -> 0\n");
        return 0;
    }
    /* chosen.parse().unwrap_or(Heart00) (mod.rs:402-404): a parse miss lands
       on bucket 0, not on "no colour". */
    int color = rb_heart_name_to_index(chosen_str);
    if (color < 0) color = 0;
    const char *tgt = rb_cond_str(c, RB_CF_TARGET);
    int pl = rb_resolve_target_player(g, (tgt && tgt[0]) ? tgt : "self");
    if (pl < 0 || pl > 1) return 0;
    const RbPlayer *P = &g->p[pl];
    int act = g->activating_card;
    const CondValue *gv = rb_cond_val(c, RB_CF_GROUP_NAMES);
    int members = 0, has_color = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++) {
        int cid = P->stage[i];
        if (cid == RB_EMPTY_SLOT || cid < 0) continue;
        if (!rb_card_is_member(cid)) continue;
        if (gv && gv->tag == RB_TAG_ARRAY && gv->arr_n > 0) {
            int in_group = 0;
            for (uint32_t k = 0; k < gv->arr_n && !in_group; k++)
                if (gv->arr[k].tag == RB_TAG_STR && gv->arr[k].s &&
                    rb_card_matches_group_str(cid, gv->arr[k].s))
                    in_group = 1;
            if (!in_group) continue;
        }
        members++;
        int hearts[8];
        rb_member_original_hearts_ex(&g->mods, cid, hearts, act);
        for (int col = 0; col < 8; col++) {
            const RbModifierEntry *e = rb_modmap_get(&g->mods.heart, rb_modkey2(cid, col));
            if (!e) continue;
            int delta = rb_modifier_total_entry(e);
            if (!delta) continue;
            int v = rb_saturate_u8(hearts[col] + delta);
            hearts[col] = v > 0 ? v : 0;
        }
        if (color >= 0 && color < 8 && hearts[color] > 0) has_color = 1;
    }
    int need = 1;
    rb_cond_int(c, RB_CF_COUNT, &need);
    int verdict = (members >= need && !has_color) ? 1 : 0;
    RB_DEBUG_LOG("[HEART_ABSENCE] chosen=%s members=%d need=%d has_color=%d -> %d\n",
                 chosen_str, members, need, has_color, verdict);
    return verdict;
}

/* Read a string-array field (e.g. ability_filter_triggers / any_of). */
const CondValue *get_arr(const Condition *c, const char *key) {
    const CondValue *v = find_val(c, key);
    if (!v || v->tag != RB_TAG_ARRAY) return NULL;
    return v;
}
/* card.rs:3327-3346 ability_filter_scope, defined below next to its
   _with_card_check consumer. Declared here because variant 9's dispatch
   evaluator needs it too. */
const int16_t *ability_filter_scope(const struct GameState *g, int pl, const char *loc,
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
int eval_ability_filter(const RbCondCtx *ctx, const Condition *c) {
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

    switch (RB_COND_LOOKUP(filter, s_ability_filter_wire_table)) {
    case RB_AF_HAS_ABILITY: return has_ability;
    case RB_AF_NO_ABILITY:  return !has_ability;
    /* Rule 11.5-11.12: trigger tokens name the keyword events -- 登場 (11.5),
       ライブ開始時 (11.6), ライブ成功時 (11.7), センター (11.8), 左サイド
       (11.9), 右サイド (11.10), ポジションチェンジ (11.11),
       フォーメーションチェンジ (11.12). */
    case RB_AF_NO_ABILITY_TYPE: {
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
                const Ability *ab = rb_card_ability_get((uint32_t)cid, a);
                if (!ab) continue;
                if (ab->triggers) {
                    for (uint32_t t = 0; t < tv->arr_n && !excluded_match; t++) {
                        const char *et = tv->arr[t].tag == RB_TAG_STR ? tv->arr[t].s : NULL;
                        if (et && *et && !strncmp(ab->triggers, et, strlen(et)))
                            excluded_match = 1;
                    }
                }
            }
            if (!excluded_match) return 1;
        }
        return 0;
    }
    /* card.rs:133-138: unhandled variant fails closed. */
    default: return 0;
    }
}

/* ── any_of (variant 18) ──
   Mirror engine/src/ability/condition/compound.rs:any_of_matches. The
   condition carries an `any_of` string-array; each entry names a probe. */
int any_of_matches(const struct GameState *g, const char *ct) {
    switch (RB_COND_LOOKUP(ct, s_any_of_wire_table)) {
    case RB_AO_HAS_MEMBER:
        for (int i=0;i<RB_STAGE_SIZE;i++) if (g->p[g->active].stage[i]!=RB_EMPTY_SLOT) return 1;
        return 0;
    case RB_AO_HAS_ENERGY:     return g->p[g->active].energy.n > 0;
    case RB_AO_HAS_HAND:       return g->p[g->active].hand.n > 0;
    case RB_AO_HAS_LIVE_CARD:  return g->p[g->active].live.n > 0;
    case RB_AO_HAS_BLADE_HEART:
        for (int i=0;i<RB_STAGE_SIZE;i++) {
            int cid=g->p[g->active].stage[i]; if (cid==RB_EMPTY_SLOT) continue;
            Card c; if(!rb_decode_card_by_index((uint32_t)cid,&c)) continue;
            int hb = rb_card_has_blade_heart(&c);
            rb_free_card(&c);
            if (hb) return 1;
        }
        return 0;
    case RB_AO_IS_ACTIVE_PHASE: return g->phase==RB_PHASE_ACTIVE;
    case RB_AO_IS_MAIN_PHASE:   return g->phase==RB_PHASE_MAIN;
    default: return 0;
    }
}
int eval_any_of(const RbCondCtx *ctx, const Condition *c) {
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
int eval_score(const RbCondCtx *ctx, const Condition *c) {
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
int eval_choice(const RbCondCtx *ctx, const Condition *c) {
    /* Choice conditions are interactive; headless eval treats them as
       satisfiable. If a nested "condition" field is present, gate on it. */
    for (uint32_t i = 0; i < c->n_fields; i++) {
        const CondField *f = &c->fields[i];
        if (f->v.tag == RB_TAG_OBJVAR && f->v.cond &&
            RB_COND_LOOKUP(f->key, s_cond_field_key_table) == RB_CFK_CONDITION)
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
int eval_complex(const RbCondCtx *ctx, const Condition *c) {
    for (uint32_t i = 0; i < c->n_fields; i++) {
        const CondField *f = &c->fields[i];
        if (f->v.tag == RB_TAG_OBJVAR && f->v.cond) {
            if (!eval_condition_inner_host(ctx, f->v.cond)) return 0;
        } else if (f->v.tag == RB_TAG_ARRAY) {
            int key_kind = RB_COND_LOOKUP(f->key, s_cond_field_key_table);
            int combine_or = (key_kind == RB_CFK_OR || key_kind == RB_CFK_ANY_OF ||
                              key_kind == RB_CFK_ANY);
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


int eval_opponent_choice(const RbCondCtx *ctx, const Condition *c) {
    const struct GameState *g = ctx->g;
    int actor = ctx->actor;
    (void)actor;
    (void)c;
    return g && !g->opponent_choice_declined;
}

