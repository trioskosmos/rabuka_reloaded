#include "rabuka_internal.h"
#include "../per_unit.h"
#include <string.h>
#include <stdio.h>
#include <stdlib.h>

/* condition field reader (src/core/card.c): first group_names entry. */
const char *rb_condition_get_group_names(const Condition *c);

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

static int sc_count_extra(const AbilityEffect *e) {
    const char *v = rbe_count_str(e); return v ? atoi(v) : 0;
}
/* The host card currently resolving: score.rs reads gs.activating_card for the
   per-unit count pool and self.activating_card_id for the self_target
   recipient test. Both are the same card in the C queue model. */
static int sc_host(const GameState *g) {
    return rb_resolver_resume_host(g) >= 0 ? rb_resolver_resume_host(g) : g->activating_card;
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
    const char *g = rb_group_name_first(rbe_group_names_str(e), gbuf, sizeof gbuf);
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

/* single-card CardFilter::matches (util.rs CardFilter::matches, skip_empty) */
static int sc_filter_matches(const RbCardFilter *f, int cid) {
    int one = cid;
    int out[1];
    return rb_matching_ids(f, &one, 1, out, 1) == 1;
}

static int sc_matches(const RbCardFilter *f, int cid) {
    if (cid < 0) return 0;
    return sc_filter_matches(f, cid);
}

/* ── Typed score-operation and zone vocabularies ─────────────────────────
   Three separate score families (score, required_hearts, limit/yell_count)
   used to re-derive the operation from raw strings with up to four strcmp per
   call. One sorted table maps the closed wire vocabulary to a typed enum. */
typedef enum {
    RB_SOP_UNKNOWN = 0,
    RB_SOP_ADD, RB_SOP_DECREASE, RB_SOP_INCREASE,
    RB_SOP_REMOVE, RB_SOP_SET, RB_SOP_SUBTRACT
} RbScoreOp;

static const struct { const char *wire; uint16_t code; } sc_op_pairs[] = {
    { "add",      RB_SOP_ADD },
    { "decrease", RB_SOP_DECREASE },
    { "increase", RB_SOP_INCREASE },
    { "remove",   RB_SOP_REMOVE },
    { "set",      RB_SOP_SET },
    { "subtract", RB_SOP_SUBTRACT },
};

static int sc_op_from_str(const char *s) {
    if (!s) return RB_SOP_UNKNOWN;
    int lo = 0, hi = (int)(sizeof(sc_op_pairs) / sizeof(sc_op_pairs[0])) - 1;
    while (lo <= hi) {
        int mid = lo + (hi - lo) / 2;
        int cmp = strcmp(s, sc_op_pairs[mid].wire);
        if (cmp == 0) return sc_op_pairs[mid].code;
        if (cmp < 0) hi = mid - 1; else lo = mid + 1;
    }
    return RB_SOP_UNKNOWN;
}

/* score.rs-specific legacy zone aliases on top of the generated RbCoreZone
   table. Resolving once to a typed zone replaces the repeated rb_core_zone_is
   and strcmp chains in sc_zone_cards and the required-hearts per-unit picker. */
static const struct { const char *wire; int zone; } sc_zone_aliases[] = {
    { "card",                   RB_CORE_ZONE_HAND },
    { "live",                   RB_CORE_ZONE_LIVE_CARD_ZONE },
    { "live_zone",              RB_CORE_ZONE_LIVE_CARD_ZONE },
    { "member",                 RB_CORE_ZONE_STAGE },
    { "members",                RB_CORE_ZONE_STAGE },
    { "success",                RB_CORE_ZONE_SUCCESS_LIVE_ZONE },
    { "success_live_card_zone", RB_CORE_ZONE_SUCCESS_LIVE_ZONE },
    { "success_live_zone",      RB_CORE_ZONE_SUCCESS_LIVE_ZONE },
    { "\xE4\xB8\x8B",           RB_CORE_ZONE_UNDER_MEMBER }, /* 下 */
    { "\xE4\xBA\xBA",           RB_CORE_ZONE_STAGE },        /* 人 */
};

static int sc_zone_code(const char *zone) {
    if (!zone) return -1;
    int z = rb_core_zone_from_str(zone);
    if (z >= 0) return z;
    int lo = 0, hi = (int)(sizeof(sc_zone_aliases) / sizeof(sc_zone_aliases[0])) - 1;
    while (lo <= hi) {
        int mid = lo + (hi - lo) / 2;
        int cmp = strcmp(zone, sc_zone_aliases[mid].wire);
        if (cmp == 0) return sc_zone_aliases[mid].zone;
        if (cmp < 0) hi = mid - 1; else lo = mid + 1;
    }
    return -1;
}

/* util.rs::zone_cards for the per-unit zones score.rs can name. Returns -1 for
   an unknown zone so the caller can reproduce util.rs:2363 `_ => return 1`. */
static int sc_zone_cards(const RbPlayer *P, const char *zone, int *out, int max) {
    int n = 0;
    switch (sc_zone_code(zone)) {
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
    case RB_CORE_ZONE_DISCARD: case RB_CORE_ZONE_WAITROOM:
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

/* score.rs:219-223 — per_unit_type "heart_colors" wins; otherwise `location`
   is the zone override and per_unit_type is only a fallback. */
static const char *sc_per_unit_zone(const AbilityEffect *e) {
    const char *pt = rbe_per_unit_type_str(e);
    if (pt && !strcmp(pt, "heart_colors")) return pt;
    const char *loc = rbe_location_str(e);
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
    if (rbe_score_floor_has(e)) return 1;
    const char *ec = rbe_effect_constraint_str(e);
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
        if (rb_decode_card_by_index((uint32_t)P->live.v[i], &c)) {
            total += (int)c.score;
            rb_free_card(&c);
        }
    }
    for (int i = 0; i < P->success.n; i++) {
        Card c;
        if (rb_decode_card_by_index((uint32_t)P->success.v[i], &c)) {
            total += (int)c.score;
            rb_free_card(&c);
        }
    }
    return total;
}

int rb_execute_modify_score(GameState *gs, int actor, AbilityEffect *e) {
    if (!gs || !e) return -1;

    const char *op = rbe_operation_str(e); if (!op) op = "add";   /* score.rs:19-23 */
    int op_code = sc_op_from_str(op);
    int value = rbe_value_has(e) ? rbe_value_int(e)
                                     : (e->count >= 0 ? e->count : 0); /* score.rs:24 */
    const char *target = e->target ? e->target : "self";             /* target_name(), card.rs:2336 */
    const char *heart_colors = rbe_heart_colors_str(e);
    const char *state_filter = rbe_state_str(e);
    /* score.rs:181-182 `effect.per_unit_any()` / `effect.per_unit_count_any()`
       read the FILTER struct, and the C decoder carries them as the first-class
       AbilityEffect fields -- NOT as extras entries (a decoded modify_score
       carries `per_unit` in extras but only `per_unit_count` in the field).
       Reading per_unit_count out of the extras table therefore always yielded 0 and the
       `max(1)` clamp turned EVERY 「N枚につき」 into 「1枚につき」, so PL!SP-pb2-008-R
       (2 cards per +1) paid +1 per card and the max_repeats 2 cap hid it. */
    int per_unit = e->per_unit ? 1 : (rbe_per_unit_int(e) != 0);
    int per_unit_count_val = e->per_unit_count > 0 ? e->per_unit_count
                                                    : rbe_per_unit_count_str(e)
                                                        ? atoi(rbe_per_unit_count_str(e)) : 0;
    if (per_unit_count_val < 1) per_unit_count_val = 1;              /* score.rs:92/243 max(1) */
    int self_target = (!strcmp(e->self_target_field, "true") ||
                       rbe_self_target_int(e) == 1);      /* score.rs:36 */
    int exclude_self_id = rbe_exclude_self_int(e) == 1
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
        if (op_code == RB_SOP_SET) {
            if (rb_ability_debug_enabled())
                fprintf(stderr, "[SCORE_SET_REFUSED] live_total set of %d ignored (score.rs:274-287)\n", value);
            return 0;
        }
        int effective_value = value;
        if (per_unit) {
            const char *zone = sc_per_unit_zone(e);
            int matching_count = rb_score_per_unit_count(gs, owner, &sf, zone,
                                                      heart_colors,
                                                      rbe_per_unit_heart_colors_str(e),
                                                      state_filter,
                                                      rbe_per_unit_source_str(e));
            int units = matching_count / per_unit_count_val;
            if (cap > 0 && units > cap) units = cap;
            effective_value = value * units;
        }
        int delta = (op_code == RB_SOP_ADD || op_code == RB_SOP_SET) ? effective_value
                  : op_code == RB_SOP_REMOVE                         ? -effective_value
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
                               op_code == RB_SOP_SET ? RB_EFFECT_SCORE_SET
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
        int matching_count = rb_score_per_unit_count(gs, owner, &sf, zone,
                                                  heart_colors,
                                                  rbe_per_unit_heart_colors_str(e),
                                                  state_filter,
                                                  rbe_per_unit_source_str(e));
        int units = matching_count / per_unit_count_val;
        if (cap > 0 && units > cap) units = cap;
        final_value = value * units;                                /* score.rs:249 */
        if (rb_debug_enabled("RB_MOVE_DEBUG"))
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
    } else if (sf.card_type[0] && rb_effect_card_type_is(sf.card_type, RB_ECT_MEMBER_CARD)) {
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
            cand[ncand++] = P->live.v[i];
        for (int i = 0; i < P->success.n && ncand < RB_MAX_ZONE; i++)
            cand[ncand++] = P->success.v[i];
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
    if (rb_debug_enabled("RB_MOVE_DEBUG") && per_unit)
        fprintf(stderr, "[SCORE_PU_RECV] act=%d self_t=%d ncand=%d nr=%d\n",
                act, self_target, ncand, nr);

    int delta = (op_code == RB_SOP_ADD || op_code == RB_SOP_SET) ? final_value
              : op_code == RB_SOP_REMOVE                         ? -final_value
              : 0;                                                  /* score.rs:301-306 */
    if (rb_debug_enabled("RB_MOVE_DEBUG"))
        fprintf(stderr, "[SCORE_APPLY] host=%d self_t=%d ncand=%d nr=%d delta=%d op=%s recv0=%d\n",
                act, self_target, ncand, nr, delta, op, nr > 0 ? recv[0] : -1);
    int has_floor = sc_has_floor(e);
    int is_set = (op_code == RB_SOP_SET);
    const char *dur_s = rbe_duration_str(e);
    int temp_dur = (dur_s && strcmp(dur_s, "permanent") != 0)
                       ? rb_parse_duration(dur_s) : RB_TEMP_PERM;
    for (int i = 0; i < nr; i++) {
        if (!sc_apply_to_card(gs, e, recv[i], delta, has_floor, is_set))
            continue;
        /* score.rs:387-445 + effects.rs:312-325: a temporary score grant is
           registered with its applied delta so expiry removes it again. */
        if (temp_dur != RB_TEMP_PERM &&
            rb_push_temporary_effect(gs, recv[i], temp_dur, 0, delta, 0,
                                     NULL, NULL)) {
            RbTempEffect *te = &gs->temp_effects[gs->n_temp_effects - 1];
            if (is_set) te->revert_kind = RB_REVERT_SCORE_SET;
        }
    }
#ifdef RB_PROFILE_TIGHT
#undef sf
#endif
    return 0;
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

/* Printed base-heart colour mask (moved_member_included_colours). */
static uint32_t sc_card_base_colour_mask(int cid) {
    Card c;
    if (!rb_decode_card_by_index((uint32_t)cid, &c)) return 0;
    uint32_t mask = 0;
    for (int i = 0; i < c.num_base && i < c.n_hearts; i++) {
        if (c.heart_count[i] > 0 && c.heart_color[i] < 32)
            mask |= 1u << c.heart_color[i];
    }
    rb_free_card(&c);
    return mask;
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
    if (rb_debug_enabled("RB_MOVE_DEBUG"))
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
    const char *operation = rbe_operation_str(e); if (!operation) operation = "decrease";
    int op_code = sc_op_from_str(operation);
    /* card.rs:2457 `value_or_count` is `value_any().or(count)` -- `value` WINS
       over `count`. The C read `count` first, so an effect carrying both (the
       parser emits `count` alongside `value` on several modify_required_hearts
       sub-actions) applied the wrong number. */
    int value = rbe_value_has(e) ? rbe_value_int(e)
                                       : (e->count >= 0 ? e->count : 0);
    const char *target = e->target ? e->target : "self";
    int per_unit = e->per_unit ? 1 : (rbe_per_unit_int(e) != 0);
    int per_unit_count = e->per_unit_count > 0 ? e->per_unit_count
                                                : rbe_per_unit_count_str(e)
                                                    ? atoi(rbe_per_unit_count_str(e)) : 0;
    if (per_unit_count <= 0) per_unit_count = 1;
    /* required_hearts.rs:40 `let group_name = effect.group_name();` consumed at
       :159-161 `card_matches_group_str(db, card_id, Some(gn))` — ONE name, the
       first. `group` is not a key on any decoded effect, so reading it first
       was a dead key that also shadowed the real one. */
    char grp_buf[128];
    const char *group = rb_group_name_first(rbe_group_names_str(e),
                                            grp_buf, sizeof grp_buf);
    const char *location = rbe_location_str(e);
    const char *timing_condition = rbe_timing_condition_str(e);
    int original_value = (rbe_original_value_int(e) == 1);
    int original_count = rbe_original_count_int(e);
    /* OriginalScoreFilter.count / .operator are Option<u8> / Option<&str>: the
       threshold is only applied when the text stated BOTH. */
    int has_original_count = rbe_original_count_has(e);
    const char *original_operator = rbe_original_operator_str(e);
    int exclude_self = (rbe_exclude_self_int(e) == 1);
    int self_target = (!strcmp(e->self_target_field, "true") || rbe_self_target_int(e) == 1) ? 1 : 0;
    int exc_colors[8]; int n_exc = rb_parse_color_list(rbe_exclude_heart_colors_str(e), exc_colors, 8);
    int max_flag = (rbe_max_int(e) == 1);
    int repeat_limit = e->repeat_limit;
    int pu_colors[8]; int n_pu = rb_parse_color_list(rbe_per_unit_heart_colors_str(e), pu_colors, 8);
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
        const char *pu_type = rbe_per_unit_type_str(e);
        const char *pu_source = rbe_per_unit_source_str(e);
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
        } else if (pu_type && !strcmp(pu_type, "included_heart_colors")) {
            /* required_hearts.rs:99-113 / util::moved_member_included_colours:
               distinct base-heart colours of the moved member(s) that the
               target player's stage also covers. */
            int nm = rb_resolver_moved_count(gs);
            const int16_t *moved = rb_resolver_moved_cards(gs, NULL);
            uint32_t moved_mask = 0, stage_mask = 0;
            if (nm > 0 && moved) {
                for (int i = 0; i < nm; i++) {
                    int cid = moved[i];
                    if (!rb_card_is_member(cid)) continue;
                    moved_mask |= sc_card_base_colour_mask(cid);
                }
            } else {
                for (int i = 0; i < gs->recently_moved.n; i++) {
                    int cid = gs->recently_moved.v[i];
                    if (!rb_card_is_member(cid)) continue;
                    moved_mask |= sc_card_base_colour_mask(cid);
                }
            }
            for (int i = 0; i < RB_STAGE_SIZE; i++) {
                int cid = P->stage[i];
                if (cid == RB_EMPTY_SLOT || !rb_card_is_member(cid)) continue;
                stage_mask |= sc_card_base_colour_mask(cid);
            }
            uint32_t both = moved_mask & stage_mask;
            int included = 0;
            while (both) { included += (int)(both & 1u); both >>= 1; }
            RB_DEBUG_LOG("[DRESS_CODE_UNIT] included=%d moved_mask=%x stage_mask=%x\n",
                         included, (unsigned)moved_mask, (unsigned)stage_mask);
            units = included / (per_unit_count > 0 ? per_unit_count : 1);
            if (repeat_limit > 0 && units > repeat_limit) units = repeat_limit;
        } else if (n_pu > 0) {
            /* required_hearts.rs:123-183 -- the PRINTED BASE heart icon total of
               the named colours across stage members the filter accepts, but
               position/group-scoped prints count ONLY the member the print
               names: `position` narrows the counted slot (center), and when
               the effect itself carries no group the effect's CONDITION group
               (「センターエリアに『μ's』のメンバー」) filters the member.
               Summing the whole stage let side members inflate the reduction. */
            int pos_slot = -1;
            {
                const char *pos = rbe_position_str(e);
                if (pos && pos[0]) {
                    char pbuf[32];
                    size_t pl = strlen(pos);
                    if (pl >= sizeof pbuf) pl = sizeof pbuf - 1;
                    memcpy(pbuf, pos, pl); pbuf[pl] = '\0';
                    size_t sl = strlen(pbuf);
                    if (sl > 5 && !strcmp(pbuf + sl - 5, "_side")) pbuf[sl - 5] = '\0';
                    if (!strcmp(pbuf, "left")) pos_slot = 0;
                    else if (!strcmp(pbuf, "center")) pos_slot = 1;
                    else if (!strcmp(pbuf, "right")) pos_slot = 2;
                    else pos_slot = rb_stage_side_from_str(pos);
                }
            }
            const char *cond_group = e->condition ? rb_condition_get_group_names(e->condition) : NULL;
            int total = 0;
            for (int i = 0; i < RB_STAGE_SIZE; i++) {
                int cid = P->stage[i];
                if (cid == RB_EMPTY_SLOT) continue;
                if (pos_slot >= 0 && i != pos_slot) continue;
                if (!sc_puf_accepts(&puf, cid)) continue;
                if (!group && cond_group && cond_group[0] &&
                    !rb_card_matches_group_str(cid, cond_group)) continue;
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
            int loc_code = sc_zone_code(location);
            if (loc_code == RB_CORE_ZONE_SUCCESS_LIVE_ZONE) {
                for (int i = 0; i < P->success.n; i++) zone_cards[nz++] = P->success.v[i];
            } else if (loc_code == RB_CORE_ZONE_LIVE_CARD_ZONE) {
                for (int i = 0; i < P->live.n; i++) zone_cards[nz++] = P->live.v[i];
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
    if (act >= 0) for (int i = 0; i < P->success.n; i++) if (P->success.v[i] == act) { in_success = 1; break; }
#ifndef RB_PROFILE_TIGHT
    int card_ids[RB_MAX_ZONE];
#endif
    int nids = 0;
    if (self_target && in_success) {
        for (int i = 0; i < P->live.n && nids < RB_MAX_ZONE; i++) card_ids[nids++] = P->live.v[i];
        for (int i = 0; i < P->success.n && nids < RB_MAX_ZONE; i++) card_ids[nids++] = P->success.v[i];
    } else {
        for (int i = 0; i < P->live.n && nids < RB_MAX_ZONE; i++) card_ids[nids++] = P->live.v[i];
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
    int colors[8]; int ncol = rb_parse_color_list(rbe_heart_colors_str(e), colors, 8);
    if (ncol == 0) { colors[0] = 0; ncol = 1; }
    int per_color_value = value;
    for (int ci = 0; ci < ncol; ci++) {
        int color = colors[ci];
        for (int i = 0; i < nr; i++) {
            int cid = recv[i];
            int delta;
            if (op_code == RB_SOP_DECREASE) delta = -value;
            else if (op_code == RB_SOP_INCREASE) delta = value;
            else if (op_code == RB_SOP_SET) delta = per_color_value;
            else continue;
            if (op_code == RB_SOP_SET)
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
    int op_code = sc_op_from_str(operation);
    int colors[8]; int ncol = 0;
    if (!heart_colors || n_colors <= 0) { colors[0] = 0; ncol = 1; }
    else { for (int i = 0; i < n_colors && ncol < 8; i++) colors[ncol++] = (int)rb_parse_heart_color(heart_colors[i]); }

    int pl = rb_target_player_index(target, actor == 0 ? "p1" : "p2");
    if (pl < 0) pl = actor;
    const RbPlayer *P = &gs->p[pl];

    for (int ci = 0; ci < ncol; ci++) {
        int color = colors[ci];
        for (int i = 0; i < P->live.n; i++) {
            int cid = P->live.v[i];
            int modifier = op_code == RB_SOP_INCREASE ? value
                         : op_code == RB_SOP_DECREASE ? -value : 0;
            rb_mods_add_need_heart(&gs->mods, cid, color, (int16_t)modifier);
        }
    }
    (void)effect_text;
}

/* Queue a 登場 required-heart increase dated 「相手のライブ開始時」 until the
   target player's next live-start scan (mirrors required_hearts.rs:352-397). */
void rb_queue_opponent_live_start_heart_mod(GameState *g, int actor,
                                             const AbilityEffect *effect) {
    if (!g || !effect) return;
    const char *op = rbe_operation_str(effect);
    if (sc_op_from_str(op) != RB_SOP_INCREASE) return;
    if (g->n_pending_opp_live_start_heart_mods >= RB_PENDING_LIVE_START_HEART_MOD_CAP) {
        fprintf(stderr, "[OVERFLOW] pending_opp_live_start_heart_mods cap=%d\n",
                RB_PENDING_LIVE_START_HEART_MOD_CAP);
        return;
    }
    int target_pl = rb_target_player_index(effect->target ? effect->target : "self",
                                           actor == 0 ? "p1" : "p2");
    if (target_pl < 0 || target_pl > 1) target_pl = actor;
    if (target_pl < 0 || target_pl > 1) target_pl = 0;

    const char *csv = rbe_heart_colors_str(effect);
    if (!csv || !*csv) csv = rbe_heart_color_str(effect);
    char buf[128];
    if (!csv || !*csv) csv = "heart00";
    snprintf(buf, sizeof buf, "%s", csv);

    RbPendingLiveStartHeartMod *m =
        &g->pending_opp_live_start_heart_mods[g->n_pending_opp_live_start_heart_mods];
    memset(m, 0, sizeof *m);
    m->player_seat = target_pl;
    int all_cards = rbe_all_int(effect) == 1;
    if (!all_cards && effect->count >= 0) {
        m->has_card_count = 1;
        m->card_count = effect->count;
    }
    m->value = rbe_value_has(effect) ? rbe_value_int(effect)
                                     : (effect->count >= 0 ? effect->count : 1);
    char *tok = strtok(buf, ",");
    while (tok && m->n_colors < 8) {
        while (*tok == ' ' || *tok == '\t') tok++;
        if (*tok) m->colors[m->n_colors++] = (int)rb_parse_heart_color(tok);
        tok = strtok(NULL, ",");
    }
    if (m->n_colors == 0) m->colors[m->n_colors++] = 0;
    m->source_card_id = g->activating_card >= 0 ? g->activating_card : -1;
    if (effect->text)
        snprintf(m->effect_text, sizeof m->effect_text, "%s", effect->text);
    g->n_pending_opp_live_start_heart_mods++;
    RB_DEBUG_LOG("[DEFERRED_HEART_MOD] queued player=%d value=%d colors=%d count=%d\n",
                 target_pl, m->value, m->n_colors, m->card_count);
}

/* Apply queued heart increases for `pl` at the top of its live-start scan. */
void rb_apply_pending_live_start_heart_mods(GameState *g, int pl) {
    if (!g || pl < 0 || pl > 1 || g->n_pending_opp_live_start_heart_mods <= 0)
        return;
    int w = 0;
    int n = g->n_pending_opp_live_start_heart_mods;
    for (int i = 0; i < n; i++) {
        RbPendingLiveStartHeartMod m =
            g->pending_opp_live_start_heart_mods[i];
        if (m.player_seat != pl) {
            if (w != i) g->pending_opp_live_start_heart_mods[w] = m;
            w++;
            continue;
        }
        RbPlayer *P = &g->p[pl];
        int take = m.has_card_count ? m.card_count : P->live.n;
        if (take > P->live.n) take = P->live.n;
        if (take <= 0) continue;
        for (int ci = 0; ci < m.n_colors; ci++) {
            for (int k = 0; k < take; k++) {
                int cid = P->live.v[k];
                rb_mods_add_need_heart(&g->mods, cid, m.colors[ci], (int16_t)m.value);
                rb_gsc_record_ability_application(g, m.source_card_id, m.effect_text,
                                                  "need_heart_mod", cid,
                                                  m.colors[ci], m.value);
            }
        }
        rb_gsc_push_rule_log_fmt(g,
            "%s: [[log_required_hearts_std:op=increase,value=%d]] (deferred to live start)",
            pl == 0 ? "p1" : "p2", m.value);
    }
    g->n_pending_opp_live_start_heart_mods = w;
}

/* Faithful port of execute_modify_yell_count (score.rs:736-759).
   Q111: the delta is registered as data and the required count is derived at
   read time, so registration order relative to the base does not matter. */
int rb_execute_modify_yell_count(GameState *gs, int actor, AbilityEffect *e) {
    if (!gs || !e) return -1;
    const char *operation = rbe_operation_str(e); if (!operation) operation = "subtract";
    int op_code = sc_op_from_str(operation);
    int count = e->count >= 0 ? e->count : sc_count_extra(e);
    int slot = (actor == 1) ? 2 : 1;
    if (op_code == RB_SOP_ADD) rb_add_yell_count_modifier(gs, (uint8_t)slot, (int32_t)count);
    else if (op_code == RB_SOP_SUBTRACT) rb_add_yell_count_modifier(gs, (uint8_t)slot, -(int32_t)count);
    return 0;
}

/* Faithful port of execute_modify_limit (score.rs:761-790). */
int rb_execute_modify_limit(GameState *gs, int actor, AbilityEffect *e) {
    if (!gs || !e) return -1;
    const char *operation = rbe_operation_str(e); if (!operation) operation = "decrease";
    int op_code = sc_op_from_str(operation);
    int count = e->count >= 0 ? e->count : sc_count_extra(e);
    {
        /* restriction.rs:253-263 -- only the two known operations register an
           entry. The C pushed an EMPTY prohibition string for anything else,
           so an unknown op left a blank entry in the prohibition list. */
        char b[RB_PROHIBITION_WIDTH];
        if (op_code == RB_SOP_DECREASE) {
            snprintf(b, sizeof b, "limit_decrease:%d", count);
            rb_prohibition_add(gs, b);
        } else if (op_code == RB_SOP_INCREASE) {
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
    const char *operation = rbe_operation_str(e); if (!operation) operation = "increase";
    int op_code = sc_op_from_str(operation);
    int value = e->count >= 0 ? e->count : rbe_value_int(e);
    const char *target = e->target ? e->target : "self";
    /* vm.c:1098-1112 — `card_type` is stored in the STRUCT FIELD and the branch
       `continue`s, so it is NEVER in the extras table (MEASURED 0 of 1221 effect
       nodes across 1074 abilities carry it as an extra). The bare
       rb_effect_extra(e,"card_type") was therefore permanently NULL, `nids` stayed 0
       and the whole effect was a silent no-op. Rust reads the typed
       `effect.card_type_any()`; field-first-with-fallback, the shape
       look.c:976 and draw.c:444 already use. */
    const char *card_type = e->card_type_field[0] ? e->card_type_field
                                                  : rbe_card_type_str(e);
    const char *heart_colors = rbe_heart_colors_str(e);

    int pl = rb_target_player_index(target, actor == 0 ? "p1" : "p2");
    if (pl < 0) pl = actor;
    RbPlayer *P = &gs->p[pl];

    int card_ids[RB_MAX_ZONE]; int nids = 0;
    if (card_type && rb_effect_card_type_is(card_type, RB_ECT_LIVE_CARD)) {
        for (int i = 0; i < P->success.n && nids < RB_MAX_ZONE; i++) card_ids[nids++] = P->success.v[i];
    }

    int delta = op_code == RB_SOP_INCREASE ? value
              : op_code == RB_SOP_DECREASE ? -value : 0;
    if (delta == 0) return 0;

    int colors[8]; int ncol = rb_parse_color_list(heart_colors, colors, 8);
    if (ncol == 0) { for (int i = 0; i < 7; i++) colors[i] = i; ncol = 7; }

    for (int i = 0; i < nids; i++) {
        int cid = card_ids[i];
        for (int ci = 0; ci < ncol; ci++) {
            rb_mods_add_need_heart(&gs->mods, cid, colors[ci], (int16_t)delta);
        }
    }
    return 0;
}
