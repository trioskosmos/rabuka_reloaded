/* condition/movement_evidence.c — moved-card evidence resolution split out of
   src/ability/condition.c (R3 mega-file split).

   Verbatim port of engine/src/ability/condition/movement.rs:
     :20-33 `tm_event_matches`, :35-73 `MovedPoolLeg` / `MovedPoolEvidence`,
     :149-184 `preceding_moved_pool_evidence`, :301-414
     `moved_source_new_format`, plus `resolve_moved_cards_source`
     (card.rs::resolve_moved_cards_source) and its two private zone probes. */

#include "rabuka_internal.h"
#include "../condition_internal.h"
#include <string.h>
#include <stdlib.h>
#include <stdio.h>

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
        for (int i = 0; i < P->hand.n; i++) if (P->hand.v[i] == cid) return 1;
        for (int i = 0; i < P->discard.n; i++) if (P->discard.v[i] == cid) return 1;
        for (int i = 0; i < P->live.n; i++) if (P->live.v[i] == cid) return 1;
        for (int i = 0; i < P->success.n; i++) if (P->success.v[i] == cid) return 1;
        for (int i = 0; i < P->energy.n; i++) if (P->energy.v[i] == cid) return 1;
        for (int i = 0; i < P->deck.n; i++) if (P->deck.v[i] == cid) return 1;
        for (int i = 0; i < P->energy_deck.n; i++) if (P->energy_deck.v[i] == cid) return 1;
        for (int a = 0; a < RB_STAGE_SIZE; a++)
            for (int i = 0; i < P->under_cards[a].n; i++)
                if (P->under_cards[a].v[i] == cid) return 1;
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
                    if (g->p[pl].discard.v[i] == cid) return 1;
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
                    if (g->p[pl].hand.v[i] == cid) return 1;
            return 0;
        case RB_CORE_ZONE_ENERGY:
        case RB_CORE_ZONE_ENERGY_ZONE:
            for (int pl = 0; pl < 2; pl++)
                for (int i = 0; i < g->p[pl].energy.n; i++)
                    if (g->p[pl].energy.v[i] == cid) return 1;
            return 0;
        case RB_CORE_ZONE_DECK:
        case RB_CORE_ZONE_DECK_TOP:
        case RB_CORE_ZONE_DECK_BOTTOM:
            for (int pl = 0; pl < 2; pl++)
                for (int i = 0; i < g->p[pl].deck.n; i++)
                    if (g->p[pl].deck.v[i] == cid) return 1;
            return 0;
        case RB_CORE_ZONE_LIVE_CARD_ZONE:
            for (int pl = 0; pl < 2; pl++)
                for (int i = 0; i < g->p[pl].live.n; i++)
                    if (g->p[pl].live.v[i] == cid) return 1;
            return 0;
        case RB_CORE_ZONE_SUCCESS_LIVE_ZONE:
            for (int pl = 0; pl < 2; pl++)
                for (int i = 0; i < g->p[pl].success.n; i++)
                    if (g->p[pl].success.v[i] == cid) return 1;
            return 0;
        case RB_CORE_ZONE_ENERGY_DECK:
            for (int pl = 0; pl < 2; pl++)
                for (int i = 0; i < g->p[pl].energy_deck.n; i++)
                    if (g->p[pl].energy_deck.v[i] == cid) return 1;
            return 0;
        case RB_CORE_ZONE_UNDER_MEMBER:
            for (int pl = 0; pl < 2; pl++)
                for (int a = 0; a < RB_STAGE_SIZE; a++)
                    for (int i = 0; i < g->p[pl].under_cards[a].n; i++)
                        if (g->p[pl].under_cards[a].v[i] == cid) return 1;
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
    if (g && g->recently_moved.n > 0) {
        ev.leg = 2; /* Global */
        ev.n = g->recently_moved.n < RB_MAX_RECENTLY_MOVED
                   ? g->recently_moved.n : RB_MAX_RECENTLY_MOVED;
        for (int i = 0; i < ev.n; i++) ev.ids[i] = g->recently_moved.v[i];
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
        for (int i = 0; i < g->turn_movements.n; i++) {
            const RbBatchMovement *m = &g->turn_movements.v[i];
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
                keep = (ev.leg == 1) || (g->turn_movements.n == 0) ||
                       (!ev.has_snapshot && typed_hit);
            }
            if (keep && n_result < RB_MAX_RECENTLY_MOVED)
                result[n_result++] = cid;
        }
        int *chosen = n_from_tm > 0 ? from_tm : result;
        int count = n_from_tm > 0 ? n_from_tm : n_result;
        if (rb_debug_enabled("RB_MOVE_DEBUG"))
            RB_DEBUG_LOG( "[MOVED_SOURCE] new_format leg=%d ev_n=%d tm_n=%d from_tm=%d "
                    "result=%d has_snap=%d src=%s dst=%s self=%d\n",
                    ev.leg, ev.n, g ? g->turn_movements.n : -1, n_from_tm, n_result,
                    ev.has_snapshot, source_zone ? source_zone : "",
                    dest_zone ? dest_zone : "", self_target);
        int copied = 0;
        for (int i = 0; i < count && copied < max; i++) out[copied++] = chosen[i];
        return copied;
    } else if (g->turn_movements.n > 0) {
        int copied = 0;
        for (int i = 0; i < g->turn_movements.n && copied < max; i++) {
            const RbBatchMovement *m = &g->turn_movements.v[i];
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
        n = g->recently_moved.n;
        for (int i = 0; i < n && i < RB_MAX_ZONE; i++) ids[i] = g->recently_moved.v[i];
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
